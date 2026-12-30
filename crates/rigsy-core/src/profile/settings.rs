use super::PictureColour;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnClose {
    #[default]
    Ask,
    Tray,
    Quit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Follow,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub active: String,
    #[serde(default)]
    pub theme: Theme,
    /// Follow running apps listed in profiles.
    #[serde(default)]
    pub follow_apps: bool,
    #[serde(default = "updates_on")]
    pub check_updates: bool,
    #[serde(default)]
    pub device_pictures: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub picture_colours: BTreeMap<String, PictureColour>,
    /// None means this user has never had a startup setting applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_at_startup: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installer_choice_seen: Option<String>,
    #[serde(default)]
    pub on_close: OnClose,
}

fn updates_on() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            active: "Default".into(),
            theme: Theme::default(),
            follow_apps: false,
            check_updates: updates_on(),
            device_pictures: false,
            picture_colours: BTreeMap::new(),
            launch_at_startup: None,
            installer_choice_seen: None,
            on_close: OnClose::Ask,
        }
    }
}
