use std::sync::Arc;

use eframe::egui::{self, Color32, Id, Ui};
use rigsy_core::apps::{self, Scope, Setting, SettingValue};

use super::{button, device_controls::text_field, Palette};
use rigsy_core::profile::Profile;

#[derive(Clone)]
pub struct Question {
    pub id: u64,
    pub setting: Setting,
    pub suggested: SettingValue,
}

pub enum ScopeEdit {
    Reset(Setting),
    Save(String),
    Cancel,
}

struct Rows {
    editing_app: bool,
    values: Vec<(Setting, String)>,
    last: Option<(String, Vec<Setting>)>,
    question: Option<Question>,
    action: std::sync::Mutex<Option<ScopeEdit>>,
}

const ROWS: &str = "per-app setting rows";

pub struct ScopedRows(Option<Arc<Rows>>);

impl ScopedRows {
    pub fn new(
        base: &Profile,
        scope: &Scope,
        last: &Scope,
        device: &str,
        question: Option<Question>,
    ) -> Self {
        let settings = Setting::DEVICE_SETTINGS
            .iter()
            .copied()
            .chain([Setting::Macros]);
        let values: Vec<_> = settings
            .clone()
            .filter(|&setting| apps::is_own(base, scope, device, setting))
            .map(|setting| {
                (
                    setting,
                    display(
                        setting,
                        apps::everywhere_value(base, device, setting).as_ref(),
                    ),
                )
            })
            .collect();
        let last = match (scope, last) {
            (Scope::Everywhere, Scope::App(name)) => Some((
                name.clone(),
                settings
                    .filter(|&setting| apps::is_own(base, last, device, setting))
                    .collect(),
            )),
            _ => None,
        };
        let editing_app = *scope != Scope::Everywhere;
        let rows = (editing_app || last.is_some() || question.is_some()).then(|| {
            Arc::new(Rows {
                editing_app,
                values,
                last,
                question,
                action: Default::default(),
            })
        });
        Self(rows)
    }

    pub fn show<R>(self, ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> (R, Option<ScopeEdit>) {
        let Some(rows) = self.0 else {
            return (body(ui), None);
        };
        let key = Id::unique(ROWS);
        ui.data_mut(|data| data.insert_temp(key, Arc::clone(&rows)));
        let result = body(ui);
        ui.data_mut(|data| data.remove::<Arc<Rows>>(key));
        let action = rows.action.lock().unwrap().take();
        (result, action)
    }
}

pub(super) fn editing_app(ui: &Ui) -> bool {
    ui.data(|data| data.get_temp::<Arc<Rows>>(Id::unique(ROWS)))
        .is_some_and(|rows| rows.editing_app)
}

pub(super) fn row_scope(ui: &Ui, setting: Option<Setting>) -> Option<RowScope> {
    let setting = setting?;
    let rows = ui.data(|data| data.get_temp::<Arc<Rows>>(Id::unique(ROWS)))?;
    let own = rows
        .values
        .iter()
        .find(|(key, _)| *key == setting)
        .map(|(_, value)| value.clone());
    let last = rows
        .last
        .as_ref()
        .filter(|(_, settings)| settings.contains(&setting))
        .map(|(name, _)| name.clone());
    let question = rows
        .question
        .as_ref()
        .filter(|q| q.setting == setting)
        .cloned();
    (own.is_some() || last.is_some() || question.is_some()).then_some(RowScope {
        setting,
        own,
        last,
        question,
        rows,
    })
}

pub(super) struct RowScope {
    setting: Setting,
    own: Option<String>,
    last: Option<String>,
    question: Option<Question>,
    rows: Arc<Rows>,
}

impl RowScope {
    pub(super) fn fill(&self, palette: Palette) -> Color32 {
        if self.own.is_some() {
            palette.row.lerp_to_gamma(palette.focus, 0.12)
        } else {
            palette.row
        }
    }

    pub(super) fn show(self, ui: &mut Ui) {
        if let Some(value) = &self.own {
            ui.horizontal_wrapped(|ui| {
                ui.weak(format!("Everywhere: {value}"));
                if button(ui, "Reset").clicked() {
                    self.send(ScopeEdit::Reset(self.setting));
                }
            });
        } else if let Some(app) = &self.last {
            ui.weak(format!("{app} uses its own value"));
        }
        if let Some(question) = &self.question {
            self.question(ui, question);
        }
    }

    fn send(&self, action: ScopeEdit) {
        *self.rows.action.lock().unwrap() = Some(action);
    }

    fn question(&self, ui: &mut Ui, question: &Question) {
        let setting = self.setting;
        ui.label(format!("What should {} be in other apps?", setting.label()));
        let initial = question.suggested.to_string();
        let id = ui.make_persistent_id(("everywhere answer", question.id));
        let mut answer = ui
            .data(|data| data.get_temp::<String>(id))
            .unwrap_or(initial);
        ui.horizontal_wrapped(|ui| {
            if question.suggested.is_bool() {
                let mut on = answer == "true";
                if super::drop_down(
                    ui,
                    setting.label(),
                    &mut on,
                    &[(false, "Off"), (true, "On")],
                )
                .changed()
                {
                    answer = on.to_string();
                }
            } else {
                text_field(ui, setting.label(), &mut answer, 260.0);
            }
            if super::main_button(ui, "Save").clicked() {
                self.send(ScopeEdit::Save(answer.clone()));
            }
            if button(ui, "Cancel").clicked() {
                self.send(ScopeEdit::Cancel);
            }
        });
        ui.data_mut(|data| data.insert_temp(id, answer));
    }
}

pub fn own_setting_row<R>(ui: &mut Ui, setting: Setting, body: impl FnOnce(&mut Ui) -> R) -> R {
    let Some(row) = row_scope(ui, Some(setting)) else {
        return body(ui);
    };
    let fill = row.fill(Palette::of(ui));
    egui::Frame::new()
        .fill(fill)
        .corner_radius(5)
        .inner_margin(7)
        .show(ui, |ui| {
            row.show(ui);
            body(ui)
        })
        .inner
}

pub(super) fn setting_for_row(title: &str) -> Option<Setting> {
    Some(match title {
        "DPI" => Setting::LiveDpi,
        "Polling interval" | "Polling interval (ms)" => Setting::LivePollRate,
        "Polling rate" => Setting::PollRate,
        "Low battery warning" => Setting::LowBatteryWarning,
        "Lighting" => Setting::Lighting,
        "Brightness" => Setting::Brightness,
        "Sidetone" | "Mic monitoring" => Setting::Sidetone,
        "Monitoring level" => Setting::SidetoneVolume,
        "Auto off" => Setting::AutoOff,
        "Voice prompts" => Setting::VoicePrompts,
        "Polar pattern" => Setting::PolarPattern,
        "Monitor balance" => Setting::MonitorBalance,
        "High-pass filter" | "Low-pass filter" => Setting::Filters,
        "Engine status" | "Sound engine" => Setting::SoundEngine,
        "Surround" => Setting::Surround,
        "Room" => Setting::Room,
        "Distance" => Setting::Distance,
        "Front width" => Setting::FrontWidth,
        "Rear width" => Setting::RearWidth,
        "Engine equaliser" => Setting::SoundEqualiser,
        "Bass" => Setting::Bass,
        "Mic clean-up" => Setting::MicCleanup,
        "Microphone" => Setting::MicMute,
        _ => return None,
    })
}

fn display(setting: Setting, value: Option<&SettingValue>) -> String {
    use Setting::*;
    let Some(value) = value else {
        return match setting {
            Macros => "No macros",
            SoundEngine => "On",
            _ if setting.key().starts_with("sound.") => "Default",
            _ => "Device setting",
        }
        .into();
    };
    match (setting, value) {
        (SoundEngine, SettingValue::Boolean(paused)) => if *paused { "Off" } else { "On" }.into(),
        (MicMute, SettingValue::Boolean(muted)) => if *muted { "Muted" } else { "Live" }.into(),
        (_, SettingValue::Boolean(on)) => if *on { "On" } else { "Off" }.into(),
        (PollRate, SettingValue::Integer(rate)) => format!("{rate} Hz"),
        (LivePollRate, SettingValue::Integer(ms)) if *ms > 0 => format!("{} Hz", 1000 / ms),
        (LiveDpi, SettingValue::Integer(dpi)) => format!("{dpi} DPI"),
        (Brightness, SettingValue::Float(brightness)) => format!("{:.0}%", brightness * 100.0),
        (Lighting, SettingValue::Table(state)) if state.get("off").and_then(SettingValue::as_bool) == Some(true) => "Off".into(),
        (Lighting, SettingValue::Array(layers)) if layers.is_empty() => "Off".into(),
        (Lighting, SettingValue::Array(layers)) => layers
            .iter()
            .filter_map(|layer| layer.get("effect")?.get("kind")?.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        (Macros, SettingValue::Array(macros)) => format!("{} macros", macros.len()),
        (Dpi, _) => "Profile DPI stages".into(),
        (Buttons, _) => "Profile button bindings".into(),
        (Equaliser | SoundEqualiser, SettingValue::Array(gains)) => gains
            .iter()
            .map(|gain| gain.as_float().unwrap_or_default().to_string())
            .collect::<Vec<_>>()
            .join(", "),
        (_, SettingValue::String(text)) => text.replace('_', " "),
        _ => value.to_string(),
    }
}
