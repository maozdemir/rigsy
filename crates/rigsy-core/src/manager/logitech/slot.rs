use super::*;

#[cfg(test)]
mod tests;

const RETRY: Duration = Duration::from_millis(1500);
const RESTORE_RETRY: Duration = Duration::from_millis(150);
const MISSES_BEFORE_SLEEP: u8 = 3;
const WRITE_ATTEMPTS: u8 = 5;

pub(super) struct Slot {
    target: Target,
    pub(super) cache: Cache,
    pub(super) client: Option<(Arc<Device>, Receiver<Cmd>)>,
    desired: LivePointer,
    pending: LivePointer,
    dpi_attempts: u8,
    rate_attempts: u8,
    scope: slot_scope::Scope,
    /// Commands kept until the mouse answers again.
    waiting: Vec<Cmd>,
    reapply: bool,
    misses: u8,
    discovery_retries: u8,
    pub(super) retry_at: Instant,
    live_at: Instant,
    battery_at: Instant,
}

impl Slot {
    pub(super) fn new(target: Target) -> Self {
        let now = Instant::now();
        Self {
            target,
            cache: Cache::default(),
            client: None,
            desired: LivePointer::default(),
            pending: LivePointer::default(),
            dpi_attempts: 0,
            rate_attempts: 0,
            scope: slot_scope::Scope::default(),
            waiting: Vec::new(),
            reapply: false,
            misses: 0,
            discovery_retries: 0,
            retry_at: now,
            live_at: now,
            battery_at: now,
        }
    }

    pub(super) fn run<T>(
        &mut self,
        io: &mut dyn Transport,
        act: impl FnOnce(&mut Session<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.cache.run(
            io,
            self.target,
            Options {
                report_size: ReportSize::Long,
                ..Options::default()
            },
            act,
        )
    }

    pub(super) fn ready(&self) -> bool {
        self.client
            .as_ref()
            .is_some_and(|(d, _)| d.status.read().unwrap().link == Link::Ready)
    }

    pub(super) fn sleep(&mut self) {
        if let Some((device, _)) = &self.client {
            device.status.write().unwrap().link = Link::Asleep;
        }
        self.misses = 0;
        self.discovery_retries = 0;
        self.reapply = true;
        self.cache.disconnect();
    }

    pub(super) fn retry_discovery(&self, now: Instant) -> bool {
        self.discovery_retries != 0 && now >= self.retry_at
    }

    pub(super) fn discover(&mut self, shared: &Shared, path: &str, io: &mut dyn Transport) {
        let retrying = self.discovery_retries != 0;
        self.discovery_retries = self.discovery_retries.saturating_sub(1);
        self.retry_at = Instant::now() + RETRY;
        self.cache.forget_features();
        let mut version = self.run(io, |s| s.version());
        if self.client.is_none()
            && self.target == Target::Cable
            && matches!(version, Err(Error::Timeout))
        {
            self.target = Target::CableIndexZero;
            version = self.run(io, |s| s.version());
            if version.is_err() {
                self.target = Target::Cable;
            }
        }
        if !version.is_ok_and(|v| v.major >= 2) {
            self.discovery_missed();
            return;
        }
        let (name, model, mut status) = match self.run(io, identify) {
            Ok(Some(found)) => found,
            Err(error) if reading::link_fault(&error) => {
                if !self.ready() && !retrying {
                    self.discovery_retries = MISSES_BEFORE_SLEEP - 1;
                }
                self.discovery_missed();
                return;
            }
            _ => {
                if let Some((device, _)) = self.client.take() {
                    remove(shared, &device);
                }
                return;
            }
        };
        self.discovery_retries = 0;
        self.misses = 0;
        let mut devices = shared.devices.lock().unwrap();
        if let Some((device, _)) = &self.client {
            if devices.iter().any(|d| Arc::ptr_eq(d, device)) && device.name() == name {
                let was = device.status();
                status.live_pointer.changes = was.live_pointer.changes;
                status.live_pointer.dpi_notice = was.live_pointer.dpi_notice;
                status.live_pointer.rate_notice = was.live_pointer.rate_notice;
                self.clear_matching_notices(&mut status);
                *device.status.write().unwrap() = status;
                self.live_at = Instant::now() + LIVE;
                self.battery_at = Instant::now() + BATTERY;
                return;
            }
            devices.retain(|d| !Arc::ptr_eq(d, device));
        }
        self.client = publish(shared, &mut devices, path, model, name, status);
        self.desired = LivePointer::default();
        self.pending = LivePointer::default();
        self.dpi_attempts = 0;
        self.rate_attempts = 0;
        self.scope = slot_scope::Scope::default();
        self.waiting.clear();
        self.reapply = false;
        self.live_at = Instant::now() + LIVE;
        self.battery_at = Instant::now() + BATTERY;
    }

    pub(super) fn tick(&mut self, io: &mut dyn Transport, now: Instant) {
        let Some((device, rx)) = &self.client else {
            return;
        };
        let device = device.clone();
        self.waiting.extend(rx.try_iter());
        if !self.ready() {
            self.scope.finish();
            // Nothing can be put back on a mouse that is off, so quitting need not wait.
            self.waiting.retain(|cmd| match cmd {
                Cmd::Restore(done) => {
                    let _ = done.send(());
                    false
                }
                _ => true,
            });
            return;
        }
        let mut status = device.status();
        if self.misses != 0 {
            let retry_margin = if self.scope.restoring()
                || self.waiting.iter().any(|cmd| matches!(cmd, Cmd::Restore(_)))
            {
                RETRY - RESTORE_RETRY
            } else {
                Duration::ZERO
            };
            if now + retry_margin >= self.retry_at {
                self.refresh(io, now, &mut status, device.model.has_live_pointer(), true);
                if status.link == Link::Asleep {
                    self.scope.finish();
                }
                *device.status.write().unwrap() = status;
            }
            return;
        }
        let mut desired = self.desired;
        let mut retry = LivePointer::default();
        for cmd in std::mem::take(&mut self.waiting) {
            match cmd {
                Cmd::Scoped(plan) => self.scope.accept(plan),
                Cmd::Restore(done) => self.scope.restore(done),
                #[cfg(test)]
                Cmd::Configure(config, _) => desired = config.live_pointer.unwrap_or_default(),
                Cmd::RetryLivePointer(values) => {
                    retry.dpi = values.dpi.or(retry.dpi);
                    retry.interval_ms = values.interval_ms.or(retry.interval_ms);
                }
                _ => {}
            }
        }
        desired = self.scope.resolve(&status, self.reapply).unwrap_or(desired);
        let before = std::mem::replace(&mut self.desired, desired);
        if device.model.has_live_pointer() {
            let reapply = std::mem::take(&mut self.reapply);
            if reapply || desired.dpi != before.dpi {
                self.dpi_attempts = 0;
            }
            if reapply || desired.interval_ms != before.interval_ms {
                self.rate_attempts = 0;
            }
            self.pending.dpi = desired.dpi.filter(|_| {
                self.dpi_attempts < WRITE_ATTEMPTS
                    && (reapply
                        || desired.dpi != before.dpi
                        || retry.dpi == desired.dpi
                        || self.pending.dpi == desired.dpi)
            });
            self.pending.interval_ms = desired.interval_ms.filter(|_| {
                self.rate_attempts < WRITE_ATTEMPTS
                    && (reapply
                        || desired.interval_ms != before.interval_ms
                        || retry.interval_ms == desired.interval_ms
                        || self.pending.interval_ms == desired.interval_ms)
            });
            let mut changed = false;
            if let Some(dpi) = self.pending.dpi.take() {
                self.dpi_attempts += 1;
                if self.run(io, |s| change_dpi(s, dpi, &mut status)).is_err_and(|error| reading::link_fault(&error)) {
                    self.pending.dpi = (self.dpi_attempts < WRITE_ATTEMPTS).then_some(dpi);
                }
                changed = true;
            }
            if status.link == Link::Ready {
                if let Some(ms) = self.pending.interval_ms.take() {
                    self.rate_attempts += 1;
                    if self
                        .run(io, |s| change_rate(s, ms, &mut status))
                        .is_err_and(|error| reading::link_fault(&error))
                    {
                        self.pending.interval_ms =
                            (self.rate_attempts < WRITE_ATTEMPTS).then_some(ms);
                    }
                    changed = true;
                }
            }
            status.live_pointer.changes += u64::from(changed);
            self.refresh(io, now, &mut status, !changed, false);
        } else {
            self.refresh(io, now, &mut status, false, false);
        }
        self.scope.confirm(desired, &status);
        if status.link == Link::Asleep
            || (self.misses == 0 && self.pending == LivePointer::default())
        {
            self.scope.finish();
        }
        *device.status.write().unwrap() = status;
    }

    fn refresh(
        &mut self,
        io: &mut dyn Transport,
        now: Instant,
        status: &mut Status,
        live: bool,
        retry: bool,
    ) {
        if status.link == Link::Ready && live && (retry || now >= self.live_at) {
            self.live_at = now + LIVE;
            let _ = self.run(io, |s| read_live(s, status));
        }
        if status.link == Link::Ready && (retry || now >= self.battery_at) {
            self.battery_at = now + BATTERY;
            let _ = self.run(io, |s| read_battery(s, status));
        }
        self.clear_matching_notices(status);
        if status.link == Link::Ready {
            self.misses = 0;
        } else {
            self.missed(now, status);
        }
    }

    fn clear_matching_notices(&self, status: &mut Status) {
        let live = &mut status.live_pointer;
        if self.desired.dpi.is_none() || self.desired.dpi == live.dpi {
            live.dpi_notice = None;
        }
        if self.desired.interval_ms.is_none() || self.desired.interval_ms == live.interval_ms {
            live.rate_notice = None;
        }
    }

    fn discovery_missed(&mut self) {
        if let Some((device, _)) = &self.client {
            let device = device.clone();
            let mut status = device.status();
            if status.link == Link::Ready {
                self.missed(Instant::now(), &mut status);
                *device.status.write().unwrap() = status;
            }
        }
    }

    fn missed(&mut self, now: Instant, status: &mut Status) {
        self.misses += 1;
        self.retry_at = now + RETRY;
        if self.misses < MISSES_BEFORE_SLEEP {
            status.link = Link::Ready;
        } else {
            status.link = Link::Asleep;
            self.reapply = true;
            self.cache.disconnect();
        }
    }
}
