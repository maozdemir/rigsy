use std::time::Duration;

use crate::{
    engine,
    profile::{Profile, SoundPrefs},
};

use super::{effective, entry, matching, Scope};

const DWELL: Duration = Duration::from_millis(400);
const GRACE: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppInfo {
    pub exe: String,
    pub name: String,
}

impl AppInfo {
    pub fn new(exe: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            exe: exe.into().to_lowercase(),
            name: name.into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Foreground {
    #[default]
    Unknown,
    App(AppInfo),
    Rigsy,
    Overlay,
}

impl Foreground {
    fn holds_settings(&self) -> bool {
        matches!(self, Self::Rigsy | Self::Overlay)
    }
}

#[derive(Default)]
pub struct Controller {
    foreground: Foreground,
    recent_app: Option<AppInfo>,
    before_rigsy: Option<AppInfo>,
    foreground_since: Duration,
    active: Option<String>,
    lost_since: Option<Duration>,
    hold_since: Option<Duration>,
    edit_scope: Option<Scope>,
    leaving_edit: bool,
}

impl Controller {
    pub fn current_app(&self) -> &Foreground {
        &self.foreground
    }

    pub fn last_app_before_rigsy(&self) -> Option<&AppInfo> {
        self.before_rigsy.as_ref()
    }

    pub fn edit_scope(&self) -> Option<&Scope> {
        self.edit_scope.as_ref()
    }

    pub fn set_edit_scope(&mut self, scope: Option<Scope>) {
        self.edit_scope = scope;
    }

    /// Timestamps are monotonic and share the clock used by `active_scope`.
    pub fn observe(&mut self, profile: &Profile, foreground: Foreground, now: Duration) {
        if self.foreground == foreground {
            return;
        }
        self.advance(profile, now);
        let same_scope = match (&self.foreground, &foreground) {
            (Foreground::App(before), Foreground::App(after)) => {
                let before = matching(profile, &before.exe);
                before != Scope::Everywhere && before == matching(profile, &after.exe)
            }
            _ => false,
        };
        if !same_scope {
            self.foreground_since = now;
        }
        if foreground.holds_settings() {
            self.hold_since.get_or_insert(now);
        } else if let Some(start) = self.hold_since.take() {
            if let Some(lost) = &mut self.lost_since {
                *lost = lost.saturating_add(now.saturating_sub(start));
            }
        }
        match &foreground {
            Foreground::App(app) => self.recent_app = Some(app.clone()),
            Foreground::Rigsy => self.before_rigsy.clone_from(&self.recent_app),
            Foreground::Unknown => self.recent_app = None,
            Foreground::Overlay => {}
        }
        if self.foreground == Foreground::Rigsy {
            self.leaving_edit = self.edit_scope.is_some();
        }
        if self.leaving_edit && !foreground.holds_settings() {
            self.leaving_edit = false;
            let returning = matches!(&foreground, Foreground::App(app) if self.active.as_ref()
                .is_some_and(|exe| matching(profile, exe) == matching(profile, &app.exe)));
            match &foreground {
                Foreground::App(app)
                    if self.edit_scope.as_ref().is_some_and(|scope| {
                        *scope != Scope::Everywhere && *scope == matching(profile, &app.exe)
                    }) =>
                {
                    // The editor already applies this app, including on its first return.
                    self.active = Some(app.exe.clone());
                    self.lost_since = None;
                }
                _ if !returning => {
                    self.active = None;
                    self.lost_since = None;
                }
                _ => {}
            }
        }
        self.foreground = foreground;
        self.advance(profile, now);
    }

    fn advance(&mut self, profile: &Profile, now: Duration) {
        let candidate = match &self.foreground {
            Foreground::Rigsy | Foreground::Overlay => return,
            Foreground::App(app) => Some(&app.exe),
            Foreground::Unknown => None,
        };
        let scope =
            |name: Option<&String>| name.map_or(Scope::Everywhere, |exe| matching(profile, exe));
        let active = scope(self.active.as_ref());
        let next = scope(candidate);
        if active == next {
            self.lost_since = None;
            if next != Scope::Everywhere {
                self.active = candidate.cloned();
            }
        } else if next != Scope::Everywhere && now.saturating_sub(self.foreground_since) >= DWELL {
            self.active = candidate.cloned();
            self.lost_since = None;
        } else if now.saturating_sub(*self.lost_since.get_or_insert(self.foreground_since)) >= GRACE
        {
            self.active = None;
            self.lost_since = None;
        }
    }

    pub fn active_scope(&mut self, profile: &Profile, now: Duration) -> Scope {
        self.advance(profile, now);
        if self.foreground == Foreground::Rigsy || self.leaving_edit {
            if let Some(scope) = &self.edit_scope {
                if entry(profile, scope).is_ok() {
                    return scope.clone();
                }
            }
        }
        self.active
            .as_ref()
            .map_or(Scope::Everywhere, |exe| matching(profile, exe))
    }

    /// Next dwell or grace deadline after the caller has advanced the controller.
    pub fn next_check(&self, profile: &Profile, now: Duration) -> Option<Duration> {
        if self.foreground.holds_settings() {
            return None;
        }
        let dwell = match &self.foreground {
            Foreground::App(app) if self.active.as_ref() != Some(&app.exe)
                && matching(profile, &app.exe) != Scope::Everywhere =>
            {
                Some(self.foreground_since + DWELL)
            }
            _ => None,
        };
        [dwell, self.lost_since.map(|lost| lost + GRACE)]
            .into_iter().flatten().filter(|&deadline| deadline > now).min()
    }

    /// Resolve what should be applied through the existing device and sound diffing.
    pub fn effective_profile(
        &mut self,
        profile: &Profile,
        now: Duration,
    ) -> Result<Profile, String> {
        effective(profile, &self.active_scope(profile, now))
    }
}

pub struct Transition {
    pub profile: Profile,
    pub slow: bool,
}

impl Transition {
    /// Build a transition only when the effective hardware or sound settings changed.
    pub fn between(previous: Option<&Profile>, profile: Profile) -> Option<Self> {
        if previous
            .is_some_and(|old| old.devices == profile.devices && old.macros == profile.macros)
        {
            return None;
        }
        fn sound_switches(profile: &Profile) -> (bool, bool, bool) {
            profile
                .devices
                .get(engine::DEVICE)
                .and_then(|d| d.sound.as_ref())
                .map_or((false, false, false), |sound: &SoundPrefs| {
                    (sound.surround == Some(true), sound.mic_active(), sound.active())
                })
        }
        let slow = previous.map_or((false, false, false), sound_switches) != sound_switches(&profile);
        Some(Self { profile, slow })
    }
}
