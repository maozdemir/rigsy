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

#[test]
fn unanswered_live_writes_stop_after_five_until_change_or_wake() {
    for (dpi, rate, feature, function) in [(Some(2000), None, 7, 3), (None, Some(4), 11, 2)] {
        let mut slot = Slot::new(Target::ReceiverSlot(1));
        let shared = Shared::default();
        let mut mouse = Mouse::default();
        let device = start(&mut slot, &shared, &mut mouse);
        mouse.drop_live_writes = true;
        let now = Instant::now();
        let writes = |mouse: &Mouse| {
            mouse
                .requests
                .iter()
                .filter(|r| r[2] == feature && r[3] >> 4 == function)
                .count()
        };
        let tick = |slot: &mut Slot, mouse: &mut Mouse, from: u64, to: u64| {
            for i in from..to {
                slot.tick(mouse, now + Duration::from_secs(i * 2));
            }
        };
        device.send(Cmd::Configure(Box::new(profile(dpi, rate)), Vec::new()));
        tick(&mut slot, &mut mouse, 0, 20);
        assert_eq!(writes(&mouse), 5);
        let live = device.status().live_pointer;
        assert!(if dpi.is_some() {
            live.dpi_notice
        } else {
            live.rate_notice
        }
        .is_some());
        assert!(slot.ready());
        device.retry_live_pointer(LivePointer {
            dpi,
            interval_ms: rate,
        });
        tick(&mut slot, &mut mouse, 20, 30);
        assert_eq!(writes(&mouse), 5);

        slot.sleep();
        slot.discover(&shared, "sim:test", &mut mouse);
        tick(&mut slot, &mut mouse, 30, 50);
        assert_eq!(writes(&mouse), 10);
        device.send(Cmd::Configure(
            Box::new(profile(dpi.map(|_| 2200), rate.map(|_| 8))),
            Vec::new(),
        ));
        tick(&mut slot, &mut mouse, 50, 70);
        assert_eq!(writes(&mouse), 15);
    }
}
