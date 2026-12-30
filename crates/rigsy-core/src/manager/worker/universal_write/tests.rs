use super::*;

struct Scripted {
    pending: std::collections::VecDeque<Vec<u8>>,
    answers: std::collections::VecDeque<Vec<u8>>,
    sent: Arc<Mutex<Vec<Report>>>,
}

impl Transport for Scripted {
    fn send(&mut self, report: &Report) -> Result<(), TransportError> {
        self.sent.lock().unwrap().push(report.clone());
        if report.bytes.starts_with(&[0x60, 2]) {
            self.pending.extend(self.answers.pop_front());
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        Ok(self.pending.pop_front())
    }
}

fn answer(bits: u8, filters: u8, reverse: u8) -> Vec<u8> {
    let mut data = vec![0; 64];
    data[..4].copy_from_slice(&[0x61, 2, bits, 2]);
    data[7] = filters;
    data[27] = reverse;
    data
}

fn worker(answers: impl IntoIterator<Item = Vec<u8>>) -> (Worker, Arc<Mutex<Vec<Report>>>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let io = Scripted {
        pending: [answer(4, 0, 0)].into(),
        answers: answers.into_iter().collect(),
        sent: sent.clone(),
    };
    let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
    (Worker::new(catalog::by_slug("solocast-2").unwrap(), Box::new(io), status), sent)
}

#[test]
fn reads_fresh_full_block_and_verifies_the_one_change() {
    let (mut w, log) = worker([answer(4, 2, 1), answer(4, 3, 1)]);
    w.act(Cmd::Headset(Setting::Filters(3))).unwrap();
    let sent = log.lock().unwrap();
    assert_eq!(sent.iter().map(|r| &r.bytes[..2]).collect::<Vec<_>>(),
        [&[0x60, 2], &[0x60, 1], &[0x60, 2]]);
    assert_eq!(&sent[1].bytes[..16], &[0x60, 1, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    assert_eq!(w.status.read().unwrap().audio_warning, None);
}

#[test]
fn only_an_explicit_command_repeats_a_fresh_matching_filter() {
    for explicit in [true, false] {
        let (mut w, log) = worker([answer(4, 2, 1), answer(4, 2, 1)]);
        if explicit {
            w.act(Cmd::Headset(Setting::Filters(2))).unwrap();
        } else {
            let config = DeviceConfig {
                headset: Some(HeadsetPrefs { filters: Some(2), ..Default::default() }),
                ..Default::default()
            };
            w.configure(config, Vec::new()).unwrap();
        }
        let writes = log.lock().unwrap().iter()
            .filter(|r| r.bytes.starts_with(&[0x60, 1]))
            .count();
        assert_eq!(writes, usize::from(explicit));
    }
}

#[test]
fn rejects_short_implausible_and_unconfirmed_replies() {
    for bad in [
        answer(4, 0, 0)[..28].to_vec(), answer(4, 4, 1), answer(4, 2, 2),
        answer(5, 2, 1), answer(12, 2, 1), answer(20, 2, 1),
    ] {
        let (mut w, log) = worker([bad]);
        w.act(Cmd::Headset(Setting::Filters(3))).unwrap();
        let sent = log.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(&sent[0].bytes[..2], &[0x60, 2]);
        assert!(w.status.read().unwrap().audio_warning.is_some());
    }
}

#[test]
fn a_different_untouched_field_blocks_all_further_writes() {
    let (mut w, log) = worker([answer(4, 2, 1), answer(4, 3, 0), answer(4, 3, 0)]);
    w.act(Cmd::Headset(Setting::Filters(3))).unwrap();
    assert!(w.status.read().unwrap().audio_write_locked);
    w.act(Cmd::Headset(Setting::Filters(1))).unwrap();
    assert_eq!(log.lock().unwrap().len(), 3);
}

#[test]
fn an_unanswered_query_cannot_supply_a_late_baseline() {
    let (mut w, log) = worker([]);
    w.update_audio().unwrap();
    w.act(Cmd::Headset(Setting::Filters(1))).unwrap();
    assert!(w.status.read().unwrap().audio_write_locked);
    assert_eq!(log.lock().unwrap().len(), 1);
}
