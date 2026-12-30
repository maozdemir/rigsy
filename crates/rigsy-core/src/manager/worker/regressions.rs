use super::*;
use crate::protocol::dart::{Binding, Buttons};

fn rig(id: &str) -> (Worker, Arc<Mutex<Vec<Report>>>) {
    let model = catalog::by_slug(id).unwrap();
    let sim = Sim::new(model.protocol);
    let log = sim.log();
    let worker = Worker::new(model, Box::new(sim), Arc::new(RwLock::new(Status::new(Link::Ready))));
    (worker, log)
}

fn plan(base: DeviceConfig, desired: DeviceConfig) -> Box<scoped::Plan> {
    Box::new(scoped::Plan {
        base,
        desired,
        base_macros: Vec::new(),
        macros: Vec::new(),
        baseline: Arc::default(),
    })
}

#[test]
fn removing_dart_buttons_writes_the_factory_reports() {
    let (mut worker, log) = rig("pulsefire-dart");
    let mapped = DeviceConfig {
        buttons: Some(Buttons { back: Binding::Key(4), ..Default::default() }),
        ..Default::default()
    };
    worker.accept(plan(mapped.clone(), mapped)).unwrap();
    assert!(!log.lock().unwrap().is_empty());
    log.lock().unwrap().clear();
    worker.accept(plan(DeviceConfig::default(), DeviceConfig::default())).unwrap();
    let defaults: Vec<_> = Button::ALL.into_iter()
        .flat_map(|b| dart::bind(b, &b.default_binding(), &[]))
        .collect();
    assert_eq!(*log.lock().unwrap(), defaults);
}

fn voice_prompts(value: bool) -> DeviceConfig {
    DeviceConfig {
        headset: Some(HeadsetPrefs { voice_prompts: Some(value), ..Default::default() }),
        ..Default::default()
    }
}

fn prompt_writes(log: &Mutex<Vec<Report>>) -> Vec<u8> {
    log.lock().unwrap().iter()
        .filter(|r| r.bytes.starts_with(&[0x21, 0xbb, 0x13]))
        .map(|r| r.bytes[3])
        .collect()
}

#[test]
fn reported_app_value_is_owned_without_a_write() {
    let (mut worker, log) = rig("cloud-alpha-wireless");
    worker.note(Reading::VoicePrompts(false));
    worker.accept(plan(voice_prompts(true), voice_prompts(false))).unwrap();
    assert_eq!(prompt_writes(&log), [] as [u8; 0]);
    worker.restore().unwrap();
    assert_eq!(prompt_writes(&log), [1]);
}

#[test]
fn headset_writes_only_the_final_value_on_connect_wake_and_exit() {
    let (mut worker, log) = rig("cloud-alpha-wireless");
    worker.note(Reading::VoicePrompts(true));
    worker.accept(plan(voice_prompts(true), voice_prompts(false))).unwrap();
    assert_eq!(prompt_writes(&log), [0]);
    log.lock().unwrap().clear();

    worker.note(Reading::VoicePrompts(true));
    worker.configure_base(true).unwrap();
    worker.resolve_plan().unwrap();
    assert_eq!(prompt_writes(&log), [0]);
    worker.restore().unwrap();
    assert_eq!(prompt_writes(&log), [0, 1]);
    worker.restore().unwrap();
    assert_eq!(prompt_writes(&log), [0, 1]);
}

#[test]
fn single_write_headsets_are_not_configured_again_on_wake() {
    let (mut worker, log) = rig("cloud-iii");
    let config = DeviceConfig {
        headset: Some(HeadsetPrefs { sidetone: Some(false), ..Default::default() }),
        ..Default::default()
    };
    worker.accept(plan(config.clone(), config)).unwrap();
    let reports = std::mem::take(&mut *log.lock().unwrap());
    assert_eq!(reports, headset::set(worker.model.protocol, Setting::Sidetone(false)));
    worker.note(Reading::Sidetone(true));
    worker.configure_base(true).unwrap();
    worker.resolve_plan().unwrap();
    assert!(log.lock().unwrap().is_empty());
}

fn ask_prompts(worker: &mut Worker) {
    let reports = headset::ask_all(worker.model.protocol)
        .into_iter()
        .filter(|r| r.bytes.starts_with(&[0x21, 0xbb, 0x09]))
        .collect();
    worker.send(reports).unwrap();
}

#[test]
fn a_late_reply_cannot_skip_the_next_app_write_or_restoration() {
    let (mut worker, log) = rig("cloud-alpha-wireless");
    let base = voice_prompts(false);
    ask_prompts(&mut worker);
    worker.configure(base.clone(), Vec::new()).unwrap();
    // The question took a snapshot of On before Off was written.
    worker.accept(plan(base.clone(), voice_prompts(true))).unwrap();
    assert_eq!(prompt_writes(&log), [0, 1]);

    worker.note_audio_input(&[0x21, 0xbb, 0x09, 0]);
    worker.accept(plan(base.clone(), base.clone())).unwrap();
    assert_eq!(prompt_writes(&log), [0, 1, 0]);

    worker.accept(plan(base, voice_prompts(true))).unwrap();
    worker.note_audio_input(&[0x21, 0xbb, 0x09, 0]);
    worker.restore().unwrap();
    assert_eq!(prompt_writes(&log), [0, 1, 0, 1, 0]);
}

#[test]
fn accept_drains_a_waiting_reply_before_resolving() {
    let (mut worker, log) = rig("cloud-alpha-wireless");
    ask_prompts(&mut worker);
    // Without the queued On reading, the app's Off has no known original.
    worker.accept(plan(DeviceConfig::default(), voice_prompts(false))).unwrap();
    assert_eq!(prompt_writes(&log), [0]);
}

#[test]
fn restore_drains_a_waiting_reply_before_comparing() {
    let (mut worker, log) = rig("cloud-alpha-wireless");
    worker.note(Reading::VoicePrompts(false));
    worker.accept(plan(voice_prompts(true), voice_prompts(false))).unwrap();
    ask_prompts(&mut worker);
    // The actual headset already reports the Everywhere value.
    worker.restore().unwrap();
    assert!(prompt_writes(&log).is_empty());
}

#[test]
fn quitting_before_the_first_poll_applies_only_known_values() {
    let (mut worker, log) = rig("cloud-alpha-wireless");
    worker.waiting_for_headset_status = true;
    let base = DeviceConfig {
        headset: Some(HeadsetPrefs { sidetone: Some(false), ..Default::default() }),
        ..Default::default()
    };
    let mut app = base.clone();
    app.headset.as_mut().unwrap().voice_prompts = Some(false);
    worker.accept(plan(base, app)).unwrap();
    worker.restore().unwrap();
    assert_eq!(*log.lock().unwrap(), headset::set(worker.model.protocol, Setting::Sidetone(false)));
}

#[test]
fn explicit_headset_commands_send_even_when_status_matches() {
    let (mut worker, log) = rig("cloud-alpha-wireless");
    worker.note(Reading::VoicePrompts(true));
    worker.act(Cmd::Headset(Setting::VoicePrompts(true))).unwrap();
    assert_eq!(prompt_writes(&log), [1]);
}

#[test]
fn wake_resends_without_a_fresh_reading_but_skips_a_fresh_match() {
    for fresh in [false, true] {
        let (mut worker, log) = rig("cloud-alpha-wireless");
        let config = voice_prompts(true);
        worker.note(Reading::VoicePrompts(true));
        worker.accept(plan(config.clone(), config)).unwrap();
        worker.linked(false);
        worker.linked(true);
        worker.configure_base(true).unwrap();
        if fresh {
            ask_prompts(&mut worker);
            worker.listen().unwrap();
        }
        worker.resolve_plan().unwrap();
        assert_eq!(prompt_writes(&log), if fresh { &[][..] } else { &[1] });
    }
}

#[test]
fn a_pre_sleep_reading_cannot_become_the_original_after_wake() {
    let (mut worker, log) = rig("cloud-alpha-wireless");
    worker.note(Reading::VoicePrompts(true));
    let idle = plan(DeviceConfig::default(), DeviceConfig::default());
    worker.accept(idle.clone()).unwrap();
    worker.linked(false);
    worker.linked(true);
    worker.configure_base(true).unwrap();
    let mut app = idle;
    app.desired = voice_prompts(false);
    worker.accept(app).unwrap();
    worker.resolve_plan().unwrap();
    assert!(prompt_writes(&log).is_empty());
}

#[test]
fn cloud_ii_sidetone_is_sent_once_again_on_wake() {
    let (mut worker, log) = rig("cloud-ii-wireless");
    let config = DeviceConfig {
        headset: Some(HeadsetPrefs { sidetone: Some(false), ..Default::default() }),
        ..Default::default()
    };
    let reports = headset::set(worker.model.protocol, Setting::Sidetone(false));
    worker.accept(plan(config.clone(), config)).unwrap();
    assert_eq!(std::mem::take(&mut *log.lock().unwrap()), reports);
    worker.linked(false);
    worker.linked(true);
    worker.configure_base(true).unwrap();
    worker.resolve_plan().unwrap();
    worker.resolve_plan().unwrap();
    assert_eq!(*log.lock().unwrap(), reports);
}
