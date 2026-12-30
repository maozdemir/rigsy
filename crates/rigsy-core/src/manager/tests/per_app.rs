use super::*;
use crate::{apps, profile::PointerFields};

fn manager() -> Manager {
    let (stop, stopped) = mpsc::channel();
    Manager {
        shared: Arc::new(Shared::default()),
        stop,
        scanner: Some(thread::spawn(move || {
            let _ = stopped.recv();
        })),
        #[cfg(windows)]
        session: None,
    }
}

fn connect(manager: &Manager, slug: &str) -> Arc<Mutex<Vec<Report>>> {
    let model = catalog::by_slug(slug).unwrap();
    let sim = Sim::new(model.protocol);
    let log = sim.log();
    add(
        &manager.shared,
        model,
        format!("sim:{slug}"),
        Ok(Box::new(sim)),
    );
    log
}

fn selected(log: &Mutex<Vec<Report>>) -> Vec<u8> {
    log.lock()
        .unwrap()
        .iter()
        .filter(|r| r.bytes.starts_with(&[0, 0xd3, 0, 0, 1]))
        .map(|r| r.bytes[5])
        .collect()
}

#[test]
fn late_dart_gets_everywhere_first_and_saves_everywhere_during_app_use() {
    let mut manager = manager();
    let slug = "pulsefire-dart";
    let mut base = Profile::new("Desktop");
    base.devices.insert(
        slug.into(),
        DeviceConfig {
            pointer: Some(Pointer::default()),
            pointer_fields: Some(PointerFields {
                dpi: true,
                poll_rate: false,
                low_battery_warning: false,
            }),
            buttons: Some(Buttons {
                back: Binding::Key(4),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    let mut game = base.clone();
    let override_config = game.devices.get_mut(slug).unwrap();
    override_config.pointer.as_mut().unwrap().active_stage = 2;
    override_config.buttons.as_mut().unwrap().back = Binding::Key(5);
    manager.apply_scoped(&base, &game);
    let log = connect(&manager, slug);
    wait("Everywhere followed by app settings", || {
        selected(&log) == [1, 2]
    });
    let device = manager.devices().pop().unwrap();
    device.save_onboard();
    wait("memory save", || device.status().saves == 1);
    let reports = log.lock().unwrap();
    let save = reports.iter().position(|r| r.bytes[1] == 0xde).unwrap();
    let stage_before_save = reports[..save]
        .iter()
        .rev()
        .find(|r| r.bytes.starts_with(&[0, 0xd3, 0, 0, 1]))
        .unwrap();
    assert_eq!(stage_before_save.bytes[5], 1);
    let back = |r: &&Report| r.bytes.starts_with(&[0, 0xd4, Button::Back as u8, 2, 2]);
    assert_eq!(reports[..save].iter().rev().find(back).unwrap().bytes[5], 4);
    assert!(reports.iter().all(|r| !matches!(r.bytes[1], 0xd0 | 0xd1)));
    drop(reports);
    manager.shutdown();
    assert_eq!(selected(&log), [1, 2, 1, 2, 1]);
    assert_eq!(
        log.lock().unwrap().iter().rev().find(back).unwrap().bytes[5],
        4
    );
}

#[test]
fn a_reconnect_does_not_capture_the_app_as_its_original_value() {
    let manager = manager();
    let slug = "cloud-alpha-wireless";
    let base = Profile::new("Desktop");
    let mut game = base.clone();
    game.devices.insert(
        slug.into(),
        DeviceConfig {
            headset: Some(HeadsetPrefs {
                voice_prompts: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    manager.apply_scoped(&base, &game);
    connect(&manager, slug);
    let device = manager.devices().pop().unwrap();
    wait("first read followed by game value", || {
        device.status().voice_prompts == Some(false)
    });

    // Unplug and change scope before it returns.
    manager.shared.devices.lock().unwrap().clear();
    device.stop();
    manager.apply_scoped(&base, &base);
    let log = connect(&manager, slug);
    wait("restored voice prompts on the new worker", || {
        log.lock()
            .unwrap()
            .iter()
            .any(|r| r.bytes.starts_with(&[0x21, 0xbb, 0x13, 1]))
    });
}

#[test]
fn late_reads_are_required_and_unowned_changes_become_the_next_baseline() {
    let mut baseline = apps::hardware::Baseline::default();
    let base = DeviceConfig::default();
    let app = DeviceConfig {
        headset: Some(HeadsetPrefs {
            voice_prompts: Some(false),
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut status = Status::new(Link::Ready);
    let voice = |config: DeviceConfig| config.headset.and_then(|h| h.voice_prompts);
    assert_eq!(voice(baseline.resolve(&base, &app, &status)), None);
    status.voice_prompts = Some(true);
    assert_eq!(voice(baseline.resolve(&base, &app, &status)), Some(false));
    status.voice_prompts = Some(false);
    assert_eq!(voice(baseline.resolve(&base, &base, &status)), Some(true));

    // The next idle reading comes from a hardware-side change.
    status.voice_prompts = Some(false);
    assert_eq!(voice(baseline.resolve(&base, &base, &status)), None);
    assert_eq!(voice(baseline.resolve(&base, &app, &status)), Some(false));
    assert_eq!(voice(baseline.resolve(&base, &base, &status)), Some(false));
}
