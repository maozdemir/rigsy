use super::*;

impl Profile {
    /// Checks what serde cannot, so hand-edited and imported files are safe.
    pub fn validate(&self) -> Result<(), String> {
        if slug(&self.name).is_empty() {
            return Err("A profile needs a name with at least one letter or digit.".into());
        }
        self.validate_settings()
    }

    pub(crate) fn validate_settings(&self) -> Result<(), String> {
        for (id, d) in &self.devices {
            if let Some(sound) = &d.sound {
                sound.validate().map_err(|e| format!("{id}: {e}"))?;
            }
            if let Some(b) = &d.buttons {
                if !b.has_left_click() {
                    return Err(format!("{id}: keep a left click on at least one button."));
                }
                for button in Button::ALL {
                    if let Binding::Macro(name) = b.get(button) {
                        if !button.takes_macro() {
                            return Err(format!(
                                "{id}: the {} cannot hold a macro.",
                                button.label().to_lowercase()
                            ));
                        }
                        match self.macros.iter().find(|m| m.name == *name) {
                            None => {
                                return Err(format!("{id}: there is no macro named \"{name}\"."))
                            }
                            Some(m) => {
                                if let Some(p) = m.problem() {
                                    return Err(format!("Macro \"{name}\": {p}"));
                                }
                            }
                        }
                    }
                }
            }
            if let Some(c) = d.headset.as_ref().and_then(|h| h.equalizer) {
                // Written so that NaN fails too.
                if !c.iter().all(|g| g.abs() <= GAIN_MAX) {
                    return Err(format!(
                        "{id}: equaliser bands go from -{GAIN_MAX} to +{GAIN_MAX} dB."
                    ));
                }
            }
            if let Some(p) = &d.pointer {
                if !p.stages.get(p.active_stage).is_some_and(|s| s.enabled) {
                    return Err(format!(
                        "{id}: the active DPI stage must be one that is on."
                    ));
                }
            }
        }
        Ok(())
    }
}
