use super::{AudioBlock, Lighting, LivePointerStatus, Rgb, ShellColour, STAGES};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Open and answering, or at least accepting writes.
    Ready,
    /// The dongle is here but the device itself is off or out of range.
    Asleep,
    /// The operating system will not let us open it.
    Blocked(String),
    Failed(String),
}

/// What is currently known about a device.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub link: Link,
    /// A wireless Universal dongle starts asleep until it reports its link.
    pub awaiting_link: bool,
    pub battery: Option<u8>,
    pub shell_colour: Option<ShellColour>,
    pub charging: Option<bool>,
    pub mic_muted: Option<bool>,
    pub mic_attached: Option<bool>,
    pub sidetone: Option<bool>,
    pub sidetone_volume: Option<u8>,
    pub auto_off: Option<u8>,
    pub voice_prompts: Option<bool>,
    pub surround: Option<bool>,
    pub firmware: Option<String>,
    pub secondary_firmware: Option<u16>,
    pub feature_bits: Option<u32>,
    pub device_profile: Option<u8>,
    pub audio: Option<AudioBlock>,
    pub polar_pattern: Option<crate::protocol::quadcast::PolarPattern>,
    pub monitor_balance: Option<u8>,
    pub balance_status: Option<u8>,
    pub audio_warning: Option<&'static str>,
    pub audio_write_locked: bool,
    pub auto_off_seconds: Option<u32>,
    pub low_battery: bool,
    pub battery_details: Option<BatteryDetails>,
    /// DPI stages read back from the mouse's memory.
    pub stored_stages: Option<[(u16, Rgb); STAGES]>,
    pub active_stage: Option<u8>,
    pub live_pointer: LivePointerStatus,
    /// Counts completed saves to on-board memory.
    pub saves: u32,
    /// The colours showing now, in layout order; empty while Rigsy is not
    /// controlling the lights.
    pub frame: Vec<Rgb>,
    pub controlled_lighting: Option<Lighting>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryDetails {
    pub charging: u8,
    pub temperature: i16,
    pub voltage: u16,
    pub low_threshold: u8,
}

impl Status {
    pub(super) fn new(link: Link) -> Self {
        Status {
            awaiting_link: link == Link::Asleep,
            link,
            battery: None,
            shell_colour: None,
            charging: None,
            mic_muted: None,
            mic_attached: None,
            sidetone: None,
            sidetone_volume: None,
            auto_off: None,
            voice_prompts: None,
            surround: None,
            firmware: None,
            secondary_firmware: None,
            feature_bits: None,
            device_profile: None,
            audio: None,
            polar_pattern: None,
            monitor_balance: None,
            balance_status: None,
            audio_warning: None,
            audio_write_locked: false,
            auto_off_seconds: None,
            low_battery: false,
            battery_details: None,
            stored_stages: None,
            active_stage: None,
            live_pointer: LivePointerStatus::default(),
            saves: 0,
            frame: Vec::new(),
            controlled_lighting: None,
        }
    }
}
