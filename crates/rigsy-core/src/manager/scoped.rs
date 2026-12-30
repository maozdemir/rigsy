use super::*;
use crate::apps::hardware::Baseline;

#[derive(Clone)]
pub(super) struct Plan {
    pub base: DeviceConfig,
    pub base_macros: Vec<Macro>,
    pub desired: DeviceConfig,
    pub macros: Vec<Macro>,
    pub baseline: Arc<Mutex<Baseline>>,
}

impl Plan {
    pub fn restore(&mut self) {
        self.desired.clone_from(&self.base);
        self.macros.clone_from(&self.base_macros);
    }

    pub fn resolved(&self, status: &Status) -> (DeviceConfig, Baseline) {
        let mut baseline = self.baseline.lock().unwrap().clone();
        (
            baseline.resolve(&self.base, &self.desired, status),
            baseline,
        )
    }
}

#[derive(Default)]
pub(super) struct Selection {
    pub profiles: Option<(Profile, Profile)>,
    baselines: HashMap<String, Arc<Mutex<Baseline>>>,
}

impl Selection {
    pub fn send(&mut self, device: &Device) {
        let Some((base, desired)) = &self.profiles else {
            return;
        };
        let baseline = self.baselines.entry(device.id.clone()).or_default().clone();
        device.send(Cmd::Scoped(Box::new(Plan {
            base: base.devices.get(&device.id).cloned().unwrap_or_default(),
            base_macros: base.macros.clone(),
            desired: desired.devices.get(&device.id).cloned().unwrap_or_default(),
            macros: desired.macros.clone(),
            baseline,
        })));
    }
}
