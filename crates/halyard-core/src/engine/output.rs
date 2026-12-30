use std::{fs, io::Write, path::Path};

use serde::{Deserialize, Serialize};

pub(super) const ROLE_COUNT: usize = 3;

pub(super) struct Output {
    pub id: String,
    pub name: String,
}

pub(super) fn is_virtual(name: &str) -> bool {
    let Some((_, label)) = name.rsplit_once('(') else {
        return false;
    };
    let label = match label.split_once("- ") {
        Some((number, label)) if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) => label,
        _ => label,
    };
    label == "HyperX Virtual Audio Device)"
}

#[derive(Default, Deserialize, Serialize)]
struct SavedOutputs {
    // An empty ID means the role had no usable default when the engine started.
    ids: [String; ROLE_COUNT],
}

pub(super) fn remember(
    path: &Path,
    audio: &mut dyn OutputAudio,
    restored: [bool; ROLE_COUNT],
) -> Result<(), String> {
    let mut saved = read_saved(path);
    for (role, id) in saved.ids.iter_mut().enumerate() {
        if restored[role] {
            *id = match audio.default_output(role)? {
                Some(current) if is_virtual(&current.name) => audio.headset_output()?.unwrap_or_default(),
                Some(current) => current.id,
                None => String::new(),
            };
        }
    }
    let contents = toml::to_string(&saved).map_err(|e| e.to_string())?;
    let staging = path.with_extension(format!("{}.tmp", std::process::id()));
    let write = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut file = fs::File::create(&staging)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&staging, path)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&staging);
        format!("Can't save the Windows sound outputs. {e}")
    })
}

fn read_saved(path: &Path) -> SavedOutputs {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str(&text).ok())
        .unwrap_or_default()
}

pub(super) fn restore(path: &Path, audio: &mut dyn OutputAudio) -> [bool; ROLE_COUNT] {
    let saved = read_saved(path);
    std::array::from_fn(|role| restore_role(audio, role, &saved.ids[role]).is_ok())
}

pub(super) fn no_virtual_defaults(audio: &dyn OutputAudio) -> bool {
    (0..ROLE_COUNT).all(|role| matches!(virtual_default(audio, role), Ok(false)))
}

fn restore_role(audio: &mut dyn OutputAudio, role: usize, id: &str) -> Result<(), String> {
    if !virtual_default(audio, role)? {
        return Ok(());
    }
    let target = if !id.is_empty() && audio.active_output(id)? {
        id.to_owned()
    } else {
        audio
            .headset_output()?
            .ok_or("The headset is unavailable.")?
    };
    // Finding the fallback can take time, so check the default again before writing.
    if virtual_default(audio, role)? {
        audio.set_default_output(role, &target)?;
    }
    Ok(())
}

fn virtual_default(audio: &dyn OutputAudio, role: usize) -> Result<bool, String> {
    Ok(audio
        .default_output(role)?
        .is_some_and(|out| is_virtual(&out.name)))
}

pub(super) trait OutputAudio {
    fn default_output(&self, role: usize) -> Result<Option<Output>, String>;
    fn headset_output(&mut self) -> Result<Option<String>, String>;
    fn active_output(&self, id: &str) -> Result<bool, String>;
    fn set_default_output(&self, role: usize, id: &str) -> Result<(), String>;
}
