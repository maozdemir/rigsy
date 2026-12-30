use super::*;
use crate::manager::logitech::tests::{profile, start, Mouse};

fn playing() -> (Slot, Shared, Mouse, Arc<Device>, Profile) {
    let shared = Shared::default();
    let mut slot = Slot::new(Target::ReceiverSlot(1));
    let mut mouse = Mouse::default();
    let mut base = Profile::new("Everywhere");
    base.devices
        .insert(catalog::G502_X.into(), profile(Some(1400), Some(2)));
    let mut game = base.clone();
    game.devices
        .insert(catalog::G502_X.into(), profile(Some(2000), Some(4)));
    shared.selection.lock().unwrap().profiles = Some((base.clone(), game));
    let device = start(&mut slot, &shared, &mut mouse);
    slot.tick(&mut mouse, Instant::now());
    slot.tick(&mut mouse, Instant::now());
    assert_eq!(mouse.sim.dpi, 2000);
    (slot, shared, mouse, device, base)
}

#[test]
fn quit_waits_for_a_missed_dpi_write_and_the_queued_rate() {
    let (mut slot, _, mut mouse, device, _) = playing();
    let (done, result) = mpsc::channel();
    device.send(Cmd::Restore(done));
    mouse.drop_dpi_list = true;
    let now = Instant::now();
    slot.tick(&mut mouse, now);
    assert_eq!(mouse.sim.dpi, 2000);
    assert_eq!(device.status().live_pointer.interval_ms, Some(4));
    assert_eq!(slot.pending.dpi, Some(1400));
    assert_eq!(slot.pending.interval_ms, Some(2));
    assert!(result.try_recv().is_err());
    for offset in [500, 510, 520] {
        slot.tick(&mut mouse, now + Duration::from_millis(offset));
    }
    assert_eq!(mouse.sim.dpi, 1400);
    assert_eq!(device.status().live_pointer.interval_ms, Some(2));
    result.try_recv().unwrap();
}

#[test]
fn quitting_while_asleep_acknowledges_the_first_tick() {
    let (mut slot, _, mut mouse, device, _) = playing();
    slot.sleep();
    let (done, result) = mpsc::channel();
    device.send(Cmd::Restore(done));
    slot.tick(&mut mouse, Instant::now());
    result.try_recv().unwrap();
    assert_eq!(mouse.sim.dpi, 2000);
}

#[test]
fn a_missed_answer_during_leave_retries_the_everywhere_dpi() {
    let (mut slot, shared, mut mouse, device, base) = playing();
    {
        let mut selection = shared.selection.lock().unwrap();
        selection.profiles = Some((base.clone(), base));
        selection.send(&device);
    }
    mouse.drop_dpi_list = true;
    let now = Instant::now();
    slot.tick(&mut mouse, now);
    assert_eq!(mouse.sim.dpi, 2000);
    slot.tick(&mut mouse, now + RETRY);
    slot.tick(&mut mouse, now + RETRY);
    assert_eq!(mouse.sim.dpi, 1400);
}

#[test]
fn app_dpi_is_sent_again_after_sleep() {
    let (mut slot, shared, mut mouse, _, _) = playing();
    slot.sleep();
    mouse.sim.dpi = 1400;
    slot.discover(&shared, "sim:test", &mut mouse);
    slot.tick(&mut mouse, Instant::now());
    slot.tick(&mut mouse, Instant::now());
    assert_eq!(mouse.sim.dpi, 2000);
}
