use super::*;

#[derive(Default)]
pub(super) struct Scope {
    plan: Option<Box<scoped::Plan>>,
    restore: Vec<Sender<()>>,
    first: bool,
    pending: Option<crate::apps::hardware::Baseline>,
}

impl Scope {
    pub fn accept(&mut self, plan: Box<scoped::Plan>) {
        self.first |= self.plan.is_none();
        self.plan = Some(plan);
    }

    pub fn restore(&mut self, done: Sender<()>) {
        if let Some(plan) = &mut self.plan {
            plan.restore();
        }
        self.restore.push(done);
    }

    pub fn resolve(&mut self, status: &Status, woken: bool) -> Option<LivePointer> {
        let plan = self.plan.as_ref()?;
        if (std::mem::take(&mut self.first) || woken) && self.restore.is_empty() {
            return Some(plan.base.live_pointer.unwrap_or_default());
        }
        let (config, baseline) = plan.resolved(status);
        {
            let mut saved = plan.baseline.lock().unwrap();
            *saved = baseline.before_write(&saved);
        }
        self.pending = Some(baseline);
        Some(config.live_pointer.unwrap_or_default())
    }

    pub fn confirm(&mut self, desired: LivePointer, status: &Status) {
        if let (Some(plan), Some(mut baseline)) = (&self.plan, self.pending.take()) {
            let mut saved = plan.baseline.lock().unwrap();
            baseline.confirm_live_restore(&saved, desired, status);
            *saved = baseline;
        }
    }

    pub fn finish(&mut self) {
        for done in self.restore.drain(..) {
            let _ = done.send(());
        }
    }

    pub fn restoring(&self) -> bool {
        !self.restore.is_empty()
    }
}
