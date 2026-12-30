use super::*;
use std::time::Instant;

pub(super) fn command(m: &Manager, store: &Store, d: &Device, args: PointerArgs) -> Result<()> {
    if args.save || args.stage.is_some() || args.dpi.len() > 1 {
        bail!(
            "Use one live DPI value. DPI stages and on-board saves are unavailable for this mouse."
        );
    }
    let status = d.status();
    if status.link != Link::Ready {
        bail!("Wake the mouse first.");
    }
    let before = status.live_pointer;
    if args.dpi.is_empty() && args.poll_rate.is_none() {
        return show(before);
    }
    if args.poll_rate.is_some() && before.onboard == Some(true) {
        bail!("The mouse is using its own memory, which decides the polling rate. DPI can still be changed.");
    }
    let mut profile = active(store)?;
    let settings = profile
        .devices
        .entry(d.id.clone())
        .or_default()
        .live_pointer
        .get_or_insert_with(Default::default);
    if let Some(&dpi) = args.dpi.first() {
        if !before
            .choices
            .as_ref()
            .is_some_and(|list| list.supports(dpi))
        {
            bail!("{dpi} DPI is outside the mouse's advertised choices.");
        }
        settings.dpi = Some(dpi);
    }
    if let Some(hz) = args.poll_rate {
        settings.interval_ms = Some(
            before
                .intervals()
                .find(|ms| 1000 / u16::from(*ms) == hz)
                .context("Polling rate is outside the mouse's advertised choices.")?,
        );
    }
    store.save(&profile)?;
    m.apply(&profile);

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let state = d.status().live_pointer;
        if state.changes != before.changes {
            say!("Saved to the {} profile.", profile.name);
            return show(state);
        }
        thread::sleep(Duration::from_millis(20));
    }
    bail!("The profile was saved. The mouse did not confirm the change.")
}

fn show(state: rigsy_core::manager::LivePointerStatus) -> Result<()> {
    if let Some(dpi) = state.dpi {
        say!("{dpi} DPI");
    }
    if let Some(ms) = state.interval_ms.filter(|ms| *ms > 0) {
        say!("{} Hz ({} ms)", 1000 / u16::from(ms), ms);
    }
    if state.onboard == Some(true) {
        say!("The mouse's own memory is in charge of its settings.");
    }
    let notices: Vec<_> = [state.dpi_notice, state.rate_notice]
        .into_iter()
        .flatten()
        .collect();
    if !notices.is_empty() {
        bail!("{}", notices.join(". "));
    }
    if state.dpi.is_none() && state.interval_ms.is_none() {
        bail!("The mouse has not reported its DPI or polling rate.");
    }
    Ok(())
}
