use super::*;
use crate::sim::G502;

#[derive(Default)]
struct Unreliable {
    mouse: G502,
    requests: Vec<Vec<u8>>,
    pending: VecDeque<Vec<u8>>,
    late_mode: Option<Vec<u8>>,
    drop_mode: bool,
    drop_ping: bool,
    duplicate_mode: bool,
    seed: Option<u64>,
}

impl Unreliable {
    fn random(&mut self) -> u64 {
        let Some(seed) = &mut self.seed else {
            return 0;
        };
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        *seed >> 32
    }
}

impl Transport for Unreliable {
    fn send(&mut self, report: &Report) -> Result<(), TransportError> {
        let b = &report.bytes;
        self.requests.push(b.clone());
        let pair = (b[2], b[3] >> 4);
        assert!(
            matches!(
                pair,
                (0 | 1, 0..=1) | (3, 0..=2) | (6, 1) | (7, 0..=3) | (9, 2) | (11, 0..=2)
            ),
            "unsafe request at real index: {b:02x?}"
        );
        self.mouse.send(report)?;
        let reply = self.mouse.poll()?.unwrap();
        if self.drop_mode && pair == (0, 0) && b[4..6] == [0x81, 0] {
            self.drop_mode = false;
            self.late_mode = Some(reply);
            return Ok(());
        }
        if self.duplicate_mode && pair == (0, 0) && b[4..6] == [0x81, 0] {
            self.duplicate_mode = false;
            self.late_mode = Some(reply.clone());
            self.pending.push_back(reply);
            return Ok(());
        }
        if pair == (9, 2) && self.late_mode.is_some() {
            self.pending.push_back(reply);
            return Ok(());
        }
        self.pending.extend(self.late_mode.take());
        if pair == (0, 1) && std::mem::take(&mut self.drop_ping) {
            return Ok(());
        }
        if self.seed.is_some() {
            let mut foreign = reply.clone();
            foreign[3] = (b[3] & 0xf0) | if b[3] & 0xf == 3 { 4 } else { 3 };
            if pair == (0, 0) {
                foreign[4] = 9;
            }
            self.pending.push_back(foreign);
            if self.random().is_multiple_of(41) {
                return Ok(());
            }
            if self.random().is_multiple_of(7) {
                self.pending.push_back(reply.clone());
            }
        }
        self.pending.push_back(reply);
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        if self.seed.is_some() && self.random().is_multiple_of(5) {
            return Ok(None);
        }
        Ok(self.pending.pop_front())
    }
}

#[test]
fn a_duplicate_after_success_cannot_replace_another_feature_index() {
    let mut io = Unreliable {
        duplicate_mode: true,
        ..Default::default()
    };
    let mut s = Session::new(&mut io, Target::Cable, options()).unwrap();
    assert!(!s.onboard_mode().unwrap());
    assert!(matches!(s.report_rate(), Err(Error::IndexMismatch)));
    assert_eq!(s.report_rate().unwrap(), 2);
}

fn options() -> Options {
    Options {
        report_size: ReportSize::Long,
        timeout: Duration::from_millis(8),
        ..Options::default()
    }
}

#[test]
fn late_mode_lookup_is_fenced_before_battery_or_rate_discovery() {
    for expected in [[0x10, 4], [0x80, 0x60]] {
        let mut io = Unreliable {
            drop_mode: true,
            ..Default::default()
        };
        let mut s = Session::new(&mut io, Target::Cable, options()).unwrap();
        assert!(matches!(s.onboard_mode(), Err(Error::Timeout)));
        if expected == [0x10, 4] {
            s.battery().unwrap();
        } else {
            assert_eq!(s.report_rate().unwrap(), 2);
        }
        let late_at = io
            .requests
            .iter()
            .position(|b| b[2] == 0 && b[4..6] == [0x81, 0])
            .unwrap();
        assert_eq!(io.requests[late_at + 1][3] >> 4, 1);
        assert!(io.requests[late_at + 2..]
            .iter()
            .any(|b| b[2] == 0 && b[4..6] == expected));
    }
}

#[test]
fn a_failed_recovery_ping_blocks_the_next_feature_request() {
    let mut io = Unreliable {
        drop_mode: true,
        drop_ping: true,
        ..Default::default()
    };
    let mut s = Session::new(&mut io, Target::Cable, options()).unwrap();
    assert!(matches!(s.onboard_mode(), Err(Error::Timeout)));
    assert!(matches!(s.report_rate(), Err(Error::Timeout)));
    assert_eq!(io.requests.last().unwrap()[3] >> 4, 1);
}

#[test]
fn randomized_reply_faults_never_send_an_unlisted_real_pair() {
    for seed in 0..12 {
        let mut io = Unreliable {
            seed: Some(seed),
            ..Default::default()
        };
        let mut s = Session::new(&mut io, Target::Cable, options()).unwrap();
        for _ in 0..16 {
            let _ = s.name();
            let _ = s.onboard_mode();
            let _ = s.battery();
            let _ = s.set_dpi(0, 1250);
            let _ = s.set_report_rate(4);
        }
        assert!(!io.requests.is_empty());
    }
}
