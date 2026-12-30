use super::*;
use crate::sim::G502;

mod safety;

#[derive(Default)]
pub(super) struct Mouse {
    pub(super) sim: G502,
    pub(super) requests: Vec<Vec<u8>>,
    override_dpi: Option<u16>,
    reply: Option<Vec<u8>>,
    other_type: Option<u8>,
    pub(super) drop_mode_lookup: bool,
    pub(super) drop_dpi_list: bool,
    pub(super) drop_live_writes: bool,
    late: Option<Vec<u8>>,
    release_late: bool,
}

impl Transport for Mouse {
    fn send(&mut self, report: &Report) -> Result<(), TransportError> {
        let b = &report.bytes;
        self.requests.push(b.clone());
        if self.drop_live_writes && matches!((b[2], b[3] >> 4), (7, 3) | (11, 2)) {
            self.reply = None;
            return Ok(());
        }
        self.sim.send(report)?;
        self.reply = self.sim.poll()?;
        if self.drop_dpi_list && b[2] == 7 && b[3] >> 4 == 1 {
            self.drop_dpi_list = false;
            self.reply = None;
        }
        if self.drop_mode_lookup && b[2] == 0 && b[3] >> 4 == 0 && b[4..6] == [0x81, 0] {
            self.drop_mode_lookup = false;
            self.late = self.reply.take();
        }
        if let Some(kind) = self.other_type {
            let reply = self.reply.as_mut().unwrap();
            match (b[2], b[3] >> 4) {
                (3, 0) => reply[4] = 11,
                (3, 1) => reply[4..15].copy_from_slice(b"Other Mouse"),
                (3, 2) => reply[4] = kind,
                _ => {}
            }
        }
        if let Some(dpi) = self.override_dpi.filter(|_| (b[2], b[3] >> 4) == (7, 3)) {
            self.sim.dpi = dpi;
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        if self.release_late && self.reply.is_some() && self.late.is_some() {
            return Ok(self.late.take());
        }
        Ok(self.reply.take())
    }
}

pub(super) fn start(slot: &mut Slot, shared: &Shared, io: &mut Mouse) -> Arc<Device> {
    slot.discover(shared, "sim:test", io);
    slot.client.as_ref().unwrap().0.clone()
}

fn messages(io: &Mouse) -> Vec<Vec<u8>> {
    io.requests
        .iter()
        .map(|r| {
            assert_eq!(r.len(), 20);
            assert_eq!(r[0], 0x11);
            assert!(!matches!(r[3] & 0xf, 0 | 1 | 8));
            [r[1], r[2], r[3] >> 4, r[4], r[5], r[6]].to_vec()
        })
        .collect()
}

pub(super) fn profile(dpi: Option<u16>, interval_ms: Option<u8>) -> DeviceConfig {
    DeviceConfig {
        live_pointer: Some(LivePointer { dpi, interval_ms }),
        ..Default::default()
    }
}

#[test]
fn startup_is_read_only_and_uses_the_mouse_choices() {
    let mut slot = Slot::new(Target::ReceiverSlot(1));
    let mut io = Mouse::default();
    let shared = Shared::default();
    let d = start(&mut slot, &shared, &mut io);
    slot.tick(&mut io, Instant::now());
    assert_eq!(d.id, catalog::G502_X);
    let st = d.status();
    assert_eq!(
        (st.link, st.battery, st.charging),
        (Link::Ready, Some(62), Some(false))
    );
    assert_eq!(st.live_pointer.dpi, Some(1200));
    assert_eq!(st.live_pointer.interval_ms, Some(2));
    assert_eq!(
        st.live_pointer.intervals().collect::<Vec<_>>(),
        [1, 2, 4, 8]
    );
    assert_eq!(
        st.live_pointer.choices.unwrap().values,
        [crate::protocol::hidpp::DpiValue::Range {
            min: 100,
            max: 25600,
            step: 50
        },]
    );
    let mut expected = vec![[1, 0, 1, 0, 0, 1], [1, 0, 0, 0, 1, 0], [1, 1, 0, 0, 0, 0]];
    expected.extend((0..=28).map(|index| [1, 1, 1, index, 0, 0]));
    expected.extend([
        [1, 0, 0, 0, 5, 0],
        [1, 3, 0, 0, 0, 0],
        [1, 3, 1, 0, 0, 0],
        [1, 3, 1, 16, 0, 0],
        [1, 0, 0, 0x10, 4, 0],
        [1, 6, 1, 0, 0, 0],
        [1, 0, 0, 0x22, 1, 0],
        [1, 7, 0, 0, 0, 0],
        [1, 7, 1, 0, 0, 0],
        [1, 0, 0, 0x80, 0x60, 0],
        [1, 11, 0, 0, 0, 0],
        [1, 7, 2, 0, 0, 0],
        [1, 11, 1, 0, 0, 0],
        [1, 0, 0, 0x81, 0, 0],
        [1, 9, 2, 0, 0, 0],
    ]);
    assert_eq!(
        messages(&io),
        expected.into_iter().map(Vec::from).collect::<Vec<_>>()
    );
}

#[test]
fn writes_once_then_reports_actual_values_and_reapplies_once_after_sleep() {
    let mut io = Mouse {
        override_dpi: Some(1600),
        ..Default::default()
    };
    let shared = Shared::default();
    let mut slot = Slot::new(Target::ReceiverSlot(1));
    let d = start(&mut slot, &shared, &mut io);
    io.requests.clear();
    d.send(Cmd::Configure(
        Box::new(profile(Some(1250), None)),
        Vec::new(),
    ));
    slot.tick(&mut io, Instant::now());
    assert_eq!(
        messages(&io),
        [
            [1, 7, 1, 0, 0, 0],
            [1, 7, 3, 0, 4, 226],
            [1, 7, 2, 0, 0, 0],
            [1, 9, 2, 0, 0, 0],
        ]
        .map(Vec::from)
    );
    assert_eq!(d.status().live_pointer.dpi, Some(1600));
    assert_eq!(d.status().live_pointer.dpi_notice, Some(OTHER_APP));
    io.requests.clear();
    d.retry_live_pointer(LivePointer {
        dpi: Some(1250),
        interval_ms: None,
    });
    slot.tick(&mut io, Instant::now());
    assert_eq!(
        io.requests
            .iter()
            .filter(|r| r[2] == 7 && r[3] >> 4 == 3)
            .count(),
        1
    );
    io.requests.clear();
    io.sim.dpi = 2100;
    slot.tick(&mut io, Instant::now() + LIVE);
    assert_eq!(d.status().live_pointer.dpi, Some(2100));
    assert!(io.requests.iter().all(|r| r[2] != 7 || r[3] >> 4 != 3));
    slot.sleep();
    slot.discover(&shared, "sim:test", &mut io);
    io.requests.clear();
    slot.tick(&mut io, Instant::now());
    slot.tick(&mut io, Instant::now());
    assert_eq!(
        io.requests
            .iter()
            .filter(|r| r[2] == 7 && r[3] >> 4 == 3)
            .count(),
        1
    );
}

#[test]
fn shows_onboard_mode_and_refusal_without_switching_modes() {
    let mut io = Mouse::default();
    io.sim.mode = 1;
    let mut slot = Slot::new(Target::Cable);
    let d = start(&mut slot, &Shared::default(), &mut io);
    assert_eq!(d.status().live_pointer.onboard, Some(true));
    d.send(Cmd::Configure(
        Box::new(profile(Some(1300), Some(4))),
        Vec::new(),
    ));
    slot.tick(&mut io, Instant::now());
    let status = d.status().live_pointer;
    assert_eq!(
        status.dpi_notice,
        Some("The mouse's own memory is in charge of its settings.")
    );
    assert_eq!(status.dpi, Some(1200));
    assert_eq!(status.interval_ms, Some(4));
    assert!(io
        .requests
        .iter()
        .filter(|r| r[2] == 9)
        .all(|r| r[3] >> 4 == 2));
    assert_eq!(d.id, catalog::G502_X);
}

#[test]
fn only_the_named_g502_writes_and_other_mice_are_battery_only() {
    let shared = Shared::default();
    let mut io = Mouse {
        other_type: Some(3),
        ..Default::default()
    };
    let mut slot = Slot::new(Target::ReceiverSlot(1));
    let d = start(&mut slot, &shared, &mut io);
    assert_eq!(d.name(), "Other Mouse");
    assert!(!d.model.tested);
    assert!(!d.model.has_live_pointer());
    assert_eq!(d.status().battery, Some(62));
    d.send(Cmd::Configure(
        Box::new(profile(Some(1250), Some(4))),
        Vec::new(),
    ));
    d.save_onboard();
    io.requests.clear();
    slot.tick(&mut io, Instant::now());
    assert!(io.requests.is_empty());
    io.other_type = Some(0);
    slot.discover(&shared, "sim:test", &mut io);
    assert!(shared.devices.lock().unwrap().is_empty());
}

#[test]
fn public_session_builders_emit_only_allow_listed_pairs() {
    let mut io = Mouse::default();
    let mut slot = Slot::new(Target::ReceiverSlot(1));
    let features = slot
        .run(&mut io, |s| {
            s.version().unwrap();
            let features = s.features().unwrap();
            s.name().unwrap();
            s.device_type().unwrap();
            s.battery().unwrap();
            s.sensor_count().unwrap();
            s.dpi_list(0).unwrap();
            s.dpi(0).unwrap();
            s.set_dpi(0, 1250).unwrap();
            s.report_rate_mask().unwrap();
            s.report_rate().unwrap();
            s.set_report_rate(4).unwrap();
            s.onboard_mode().unwrap();
            for id in [
                0x0003, 0x1802, 0x1803, 0x1806, 0x1811, 0x1805, 0x1830, 0x1875, 0x1861, 0x1890,
                0x18a1, 0x1801, 0x1e00, 0x1e22, 0x1eb0, 0x18b1, 0x18c0,
            ] {
                assert!(matches!(s.feature_index(id), Err(Error::CommandNotAllowed)));
            }
            Ok(features)
        })
        .unwrap();
    let expected = [
        (0, 1),
        (0, 0),
        (1, 0),
        (1, 1),
        (5, 0),
        (5, 1),
        (5, 2),
        (0x1004, 1),
        (0x2201, 0),
        (0x2201, 1),
        (0x2201, 2),
        (0x2201, 3),
        (0x8060, 0),
        (0x8060, 1),
        (0x8060, 2),
        (0x8100, 2),
    ];
    for request in &io.requests {
        let id = features[usize::from(request[2])].id;
        assert!(expected.contains(&(id, request[3] >> 4)));
    }
    for (id, function) in expected {
        assert!(io
            .requests
            .iter()
            .any(|r| features[usize::from(r[2])].id == id && r[3] >> 4 == function));
    }
}

#[test]
fn receiver_disconnect_carries_a_protocol_byte_and_is_routed_by_slot() {
    let mut io = Input {
        io: Box::new(Mouse {
            reply: Some(vec![0x10, 4, 0x41, 0x04, 0x43, 0, 0]),
            ..Default::default()
        }),
        events: [None; 6],
        disconnected: [false; 6],
        receiver: true,
    };
    io.drain().unwrap();
    assert_eq!(io.events, [None, None, None, Some(false), None, None]);
    assert!(io.disconnected[3]);
}

#[test]
fn app_dpi_restores_everywhere_and_uses_idle_device_readings() {
    let shared = Shared::default();
    let mut slot = Slot::new(Target::ReceiverSlot(1));
    let mut mouse = Mouse::default();
    let mut base = Profile::new("Everywhere");
    let mut app = base.clone();
    base.devices.insert(catalog::G502_X.into(), profile(Some(1400), None));
    app.devices.insert(catalog::G502_X.into(), profile(Some(2000), None));
    shared.selection.lock().unwrap().profiles = Some((base, app.clone()));

    let device = start(&mut slot, &shared, &mut mouse);
    slot.tick(&mut mouse, Instant::now());
    assert_eq!(mouse.sim.dpi, 1400);
    slot.tick(&mut mouse, Instant::now());
    assert_eq!(mouse.sim.dpi, 2000);
    let (done, result) = mpsc::channel();
    device.send(Cmd::Restore(done));
    slot.tick(&mut mouse, Instant::now());
    result.try_recv().unwrap();
    assert_eq!(mouse.sim.dpi, 1400);

    let base = Profile::new("Everywhere");
    {
        let mut selection = shared.selection.lock().unwrap();
        selection.profiles = Some((base.clone(), base.clone()));
        selection.send(&device);
    }
    slot.tick(&mut mouse, Instant::now());
    mouse.sim.dpi = 1500;
    slot.tick(&mut mouse, Instant::now() + LIVE);
    {
        let mut selection = shared.selection.lock().unwrap();
        selection.profiles = Some((base, app));
        selection.send(&device);
    }
    slot.tick(&mut mouse, Instant::now() + LIVE);
    assert_eq!(mouse.sim.dpi, 2000);
    let (done, _) = mpsc::channel();
    device.send(Cmd::Restore(done));
    slot.tick(&mut mouse, Instant::now() + LIVE);
    assert_eq!(mouse.sim.dpi, 1500);
}
