use super::*;

impl Worker {
    /// Reports for pointer and button settings that differ from `old`.
    pub(super) fn pointer_reports(&self, old: Option<(&DeviceConfig, &[Macro])>) -> Vec<Report> {
        reports(&self.config, &self.macros, old)
    }
}

pub(super) fn reports(config: &DeviceConfig, macros: &[Macro], old: Option<(&DeviceConfig, &[Macro])>) -> Vec<Report> {
        let mut out = Vec::new();
        if let Some(p) = &config.pointer {
            let previous = |managed: fn(crate::profile::PointerFields) -> bool| {
                old.and_then(|(config, _)| config.pointer.as_ref()
                    .filter(|_| config.pointer_fields.is_none_or(managed)))
            };
            let manages = |field: fn(crate::profile::PointerFields) -> bool| config.pointer_fields.is_none_or(field);
            let poll_rate = |fields: crate::profile::PointerFields| fields.poll_rate;
            let warning = |fields: crate::profile::PointerFields| fields.low_battery_warning;
            let dpi = |fields: crate::profile::PointerFields| fields.dpi;
            if manages(poll_rate) && previous(poll_rate).map(|w| w.poll_rate) != Some(p.poll_rate) {
                out.push(dart::poll_rate(p.poll_rate));
            }
            if manages(warning) && previous(warning).map(|w| w.low_battery_warning) != Some(p.low_battery_warning) {
                out.push(dart::low_battery_warning(p.low_battery_warning));
            }
            if manages(dpi) && previous(dpi).map(|w| w.stages) != Some(p.stages) {
                out.extend(dart::dpi_stages(&p.stages));
                out.push(dart::select_stage(p.active_stage));
            } else if manages(dpi) && previous(dpi).map(|w| w.active_stage) != Some(p.active_stage) {
                out.push(dart::select_stage(p.active_stage));
            }
        }
        if let Some(b) = config.buttons.as_ref().filter(|b| b.has_left_click()) {
            let was = old.and_then(|(c, m)| c.buttons.as_ref().map(|b| (b, m)));
            for button in Button::ALL {
                let new = dart::bind(button, b.get(button), macros);
                let same = was.is_some_and(|(b, m)| dart::bind(button, b.get(button), m) == new);
                if !same {
                    out.extend(new);
                }
            }
        }
        out
    }
