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
