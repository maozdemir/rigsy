use super::*;

impl Worker {
    pub(super) fn accept(&mut self, plan: Box<scoped::Plan>) -> Result<(), TransportError> {
        let first = self.plan.is_none();
        self.plan = Some(plan);
        if first {
            self.configure_base(false)?;
        }
        self.listen()?;
        if !self.woke || !self.model.is_headset() {
            self.resolve_plan()?;
        }
        Ok(())
    }

    pub(super) fn configure_base(&mut self, woke: bool) -> Result<(), TransportError> {
        let Some(plan) = &self.plan else {
            return Ok(());
        };
        if self.status.read().unwrap().link != Link::Ready {
            return Ok(());
        }
        if self.model.is_headset() {
            if woke && !self.model.protocol.single_write_audio() {
                self.config.headset = None;
            }
            return Ok(());
        }
        if woke {
            self.config = DeviceConfig::default();
            self.last_sent.clear();
            self.last_frame_at = None;
        }
        self.configure(plan.base.clone(), plan.base_macros.clone())?;
        self.light()
    }

    pub(super) fn resolve_plan(&mut self) -> Result<(), TransportError> {
        let Some(plan) = &self.plan else {
            return Ok(());
        };
        let status = self.status.read().unwrap();
        if self.waiting_for_headset_status || status.link != Link::Ready {
            return Ok(());
        }
        let (config, baseline) = plan.resolved(&status);
        drop(status);
        let saved = plan.baseline.clone();
        if self.config != config || self.macros != plan.macros {
            // Retain the original even when the transport fails during a write.
            {
                let mut saved = saved.lock().unwrap();
                *saved = baseline.before_write(&saved);
            }
            self.configure(config, plan.macros.clone())?;
        }
        *saved.lock().unwrap() = baseline;
        Ok(())
    }

    pub(super) fn restore(&mut self) -> Result<(), TransportError> {
        self.waiting_for_headset_status = false;
        self.listen()?;
        if let Some(plan) = &mut self.plan {
            plan.restore();
            self.resolve_plan()?;
            self.light()?;
        }
        Ok(())
    }

    pub(super) fn save_onboard(&mut self) -> Result<(), TransportError> {
        let (base, macros) = self.plan.as_ref().map_or_else(
            || (self.config.clone(), self.macros.clone()),
            |plan| {
                (
                    plan.baseline.lock().unwrap().for_save(&plan.base),
                    plan.base_macros.clone(),
                )
            },
        );
        let mut out = vec![dart::onboard_lighting(&base.onboard.unwrap_or_default())];
        out.extend(pointer::reports(&base, &macros, None));
        out.push(dart::save());
        // Repeat only settings changed by sending the memory configuration.
        out.extend(self.pointer_reports(Some((&base, &macros))));
        self.send(out)?;
        self.last_sent.clear();
        self.status.write().unwrap().saves += 1;
        Ok(())
    }
}
