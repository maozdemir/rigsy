use super::*;

#[test]
fn late_mode_lookup_cannot_redirect_a_profile_dpi_change() {
    let shared = Shared::default();
    let mut io = Mouse {
        drop_mode_lookup: true,
        ..Default::default()
    };
    let mut slot = Slot::new(Target::Cable);
    slot.discover(&shared, "sim:test", &mut io);
    assert!(io.late.is_some());
    io.release_late = true;
    if slot.client.is_none() {
        slot.discover(&shared, "sim:test", &mut io);
    }
    let device = &slot.client.as_ref().unwrap().0;
    device.send(Cmd::Configure(
        Box::new(profile(Some(1250), None)),
        Vec::new(),
    ));
    slot.tick(&mut io, Instant::now());
    assert!(io
        .requests
        .iter()
        .filter(|r| r[2] == 9)
        .all(|r| r[3] >> 4 == 2));
    assert_eq!(io.sim.dpi, 1250);
}

#[test]
fn a_single_missed_mode_lookup_does_not_reapply_the_saved_dpi() {
    let shared = Shared::default();
    let mut io = Mouse::default();
    let mut slot = Slot::new(Target::ReceiverSlot(1));
    let device = start(&mut slot, &shared, &mut io);
    device.send(Cmd::Configure(
        Box::new(profile(Some(1250), None)),
        Vec::new(),
    ));
    slot.tick(&mut io, Instant::now());
    io.sim.dpi = 2100;
    io.drop_mode_lookup = true;
    slot.cache.forget_features();
    let missed_at = Instant::now() + LIVE;
    slot.tick(&mut io, missed_at);
    assert_eq!(device.status().link, Link::Ready);
    io.release_late = true;
    slot.tick(&mut io, missed_at + Duration::from_secs(2));
    assert_eq!(device.status().live_pointer.dpi, Some(2100));
    assert_eq!(io.sim.dpi, 2100);
}

#[test]
fn a_later_matching_read_clears_the_change_notice() {
    let shared = Shared::default();
    let mut io = Mouse {
        override_dpi: Some(1600),
        ..Default::default()
    };
    let mut slot = Slot::new(Target::ReceiverSlot(1));
    let device = start(&mut slot, &shared, &mut io);
    device.send(Cmd::Configure(
        Box::new(profile(Some(1250), None)),
        Vec::new(),
    ));
    slot.tick(&mut io, Instant::now());
    assert!(device.status().live_pointer.dpi_notice.is_some());
    io.sim.dpi = 1250;
    slot.tick(&mut io, Instant::now() + LIVE);
    assert_eq!(device.status().live_pointer.dpi, Some(1250));
    assert_eq!(device.status().live_pointer.dpi_notice, None);
}
