use super::*;

impl Worker {
    /// Reports for pointer and button settings that differ from `old`.
    pub(super) fn pointer_reports(&self, old: Option<(&DeviceConfig, &[Macro])>) -> Vec<Report> {
        let mut out = Vec::new();
        if let Some(p) = &self.config.pointer {
            let was = old.and_then(|(c, _)| c.pointer.as_ref());
            if was.map(|w| w.poll_rate) != Some(p.poll_rate) {
                out.push(dart::poll_rate(p.poll_rate));
            }
            if was.map(|w| w.low_battery_warning) != Some(p.low_battery_warning) {
                out.push(dart::low_battery_warning(p.low_battery_warning));
            }
            if was.map(|w| w.stages) != Some(p.stages) {
                out.extend(dart::dpi_stages(&p.stages));
                out.push(dart::select_stage(p.active_stage));
            } else if was.map(|w| w.active_stage) != Some(p.active_stage) {
                out.push(dart::select_stage(p.active_stage));
            }
        }
        if let Some(b) = self.config.buttons.as_ref().filter(|b| b.has_left_click()) {
            let was = old.and_then(|(c, m)| c.buttons.as_ref().map(|b| (b, m)));
            for button in Button::ALL {
                let new = dart::bind(button, b.get(button), &self.macros);
                let same = was.is_some_and(|(b, m)| dart::bind(button, b.get(button), m) == new);
                if !same {
                    out.extend(new);
                }
            }
        }
        out
    }
}
