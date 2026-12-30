use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Room {
    #[serde(rename = "Near-Field")]
    NearField,
    #[serde(rename = "Near-Field Flat")]
    NearFieldFlat,
    #[serde(rename = "Mid-Field A")]
    MidFieldA,
    #[serde(rename = "Mid-Field B")]
    MidFieldB,
    #[serde(rename = "Mid-Field Dialog")]
    MidFieldDialog,
    #[serde(rename = "Mid-Field Flat")]
    MidFieldFlat,
}

impl Room {
    pub const ALL: [Self; 6] = [
        Self::NearField,
        Self::NearFieldFlat,
        Self::MidFieldA,
        Self::MidFieldB,
        Self::MidFieldDialog,
        Self::MidFieldFlat,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::NearField => "Near-Field",
            Self::NearFieldFlat => "Near-Field Flat",
            Self::MidFieldA => "Mid-Field A",
            Self::MidFieldB => "Mid-Field B",
            Self::MidFieldDialog => "Mid-Field Dialog",
            Self::MidFieldFlat => "Mid-Field Flat",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MicCleanup {
    Off,
    Low,
    Moderate,
    High,
    #[serde(rename = "Very High")]
    VeryHigh,
}

impl MicCleanup {
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::Low,
        Self::Moderate,
        Self::High,
        Self::VeryHigh,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::Moderate => "Moderate",
            Self::High => "High",
            Self::VeryHigh => "Very High",
        }
    }
}

/// Optional software audio processing for the Cloud III S.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundPrefs {
    /// Keep the settings in the profile while the worker runs with neutral values.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surround: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room: Option<Room>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<(f32, f32)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eq: Option<[f32; 10]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bass: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mic_cleanup: Option<MicCleanup>,
}

impl SoundPrefs {
    pub fn neutral() -> Self {
        Self {
            paused: false,
            surround: Some(false),
            room: Some(Room::NearField),
            distance: Some(1.0),
            width: Some((1.0, 1.0)),
            eq: Some([0.0; 10]),
            bass: Some(0.0),
            mic_cleanup: Some(MicCleanup::Off),
        }
    }

    /// Resolve missing fields without changing the stored preferences.
    pub fn effective(&self) -> Self {
        let neutral = Self::neutral();
        Self {
            paused: self.paused,
            surround: self.surround.or(neutral.surround),
            room: self.room.or(neutral.room),
            distance: self.distance.or(neutral.distance),
            width: self.width.or(neutral.width),
            eq: self.eq.or(neutral.eq),
            bass: self.bass.or(neutral.bass),
            mic_cleanup: self.mic_cleanup.or(neutral.mic_cleanup),
        }
    }

    pub fn set_running(&mut self, running: bool) {
        self.paused = !running;
        if running && !self.active() {
            self.surround = Some(true);
        }
    }

    pub fn for_engine(&self) -> Self {
        if self.paused {
            // Match the existing Stop request while keeping the saved processing values.
            let effective = self.effective();
            Self {
                room: effective.room,
                distance: effective.distance,
                width: effective.width,
                ..Self::neutral()
            }
        } else {
            self.effective()
        }
    }

    pub fn active(&self) -> bool {
        !self.paused
            && (self.surround == Some(true)
                || self.eq.is_some_and(eq_active)
                || self.bass.is_some_and(|gain| gain != 0.0)
                || self.mic_active())
    }

    pub fn mic_active(&self) -> bool {
        self.mic_cleanup
            .is_some_and(|level| level != MicCleanup::Off)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let range = |name, value, low, high| {
            (low..=high)
                .contains(&value)
                .then_some(())
                .ok_or_else(|| format!("{name} must be between {low} and {high}."))
        };
        if let Some(distance) = self.distance {
            range("Distance", distance, 0.1, 1.0)?;
        }
        if let Some((front, rear)) = self.width {
            range("Front width", front, 0.0, 1.0)?;
            range("Rear width", rear, 0.0, 1.0)?;
        }
        for gain in self.eq.iter().flatten() {
            range("EQ gain", *gain, -8.0, 8.0)?;
        }
        if let Some(bass) = self.bass {
            range("Bass", bass, -6.0, 6.0)?;
        }
        Ok(())
    }
}

pub(crate) fn eq_active(gains: [f32; 10]) -> bool {
    gains.iter().any(|&gain| gain != 0.0)
}
