use std::{fs, io::Write, path::Path};

use serde::{Deserialize, Serialize};

pub(super) const ROLE_COUNT: usize = 3;

#[derive(Clone, Copy)]
pub(super) enum Direction {
    Render,
    Capture,
}

impl Direction {
    pub(super) const ALL: [Self; 2] = [Self::Render, Self::Capture];
}

pub(super) type Restored = [[bool; ROLE_COUNT]; Direction::ALL.len()];

pub(super) struct DefaultEndpoint {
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
struct SavedDefaults {
    // An empty ID means the role had no usable default when the engine started.
    // Keep the original key for output journals from older versions.
    ids: [String; ROLE_COUNT],
    #[serde(default)]
    inputs: [String; ROLE_COUNT],
}

pub(super) fn remember(
    path: &Path,
    audio: &mut dyn DefaultAudio,
    restored: Restored,
) -> Result<(), String> {
    let mut saved = read_saved(path);
    for ((direction, ids), restored) in Direction::ALL
        .into_iter()
        .zip([&mut saved.ids, &mut saved.inputs])
        .zip(restored)
    {
        for (role, (id, restored)) in ids.iter_mut().zip(restored).enumerate() {
            if restored {
                *id = match (current_id(audio, direction, role), direction) {
                    (Ok(id), _) => id,
                    // A broken microphone must not keep the sound from starting.
                    (Err(_), Direction::Capture) => String::new(),
                    (Err(e), Direction::Render) => return Err(e),
                };
            }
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
        format!("Can't save the Windows sound defaults. {e}")
    })
}

fn current_id(
    audio: &mut dyn DefaultAudio,
    direction: Direction,
    role: usize,
) -> Result<String, String> {
    Ok(match audio.default_endpoint(direction, role)? {
        Some(current) if is_virtual(&current.name) => {
            audio.headset_endpoint(direction)?.unwrap_or_default()
        }
        Some(current) => current.id,
        None => String::new(),
    })
}

fn read_saved(path: &Path) -> SavedDefaults {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str(&text).ok())
        .unwrap_or_default()
}

pub(super) fn restore(path: &Path, audio: &mut dyn DefaultAudio) -> Restored {
    let saved = read_saved(path);
    Direction::ALL.map(|direction| {
        let ids = match direction {
            Direction::Render => &saved.ids,
            Direction::Capture => &saved.inputs,
        };
        std::array::from_fn(|role| restore_role(audio, direction, role, &ids[role]).is_ok())
    })
}

/// Saves the current microphones, except where Windows is already on a virtual one.
pub(super) fn refresh_inputs(path: &Path, audio: &mut dyn DefaultAudio) -> Result<(), String> {
    let real = std::array::from_fn(|role| {
        matches!(virtual_default(audio, Direction::Capture, role), Ok(false))
    });
    remember(path, audio, [[false; ROLE_COUNT], real])
}

/// Puts only the microphones back, for when clean-up ends but the engine stays.
pub(super) fn restore_inputs(path: &Path, audio: &mut dyn DefaultAudio) -> bool {
    let saved = read_saved(path);
    let mut restored = true;
    for (role, id) in saved.inputs.iter().enumerate() {
        restored &= restore_role(audio, Direction::Capture, role, id).is_ok();
    }
    restored
}

pub(super) fn no_virtual_defaults(audio: &dyn DefaultAudio, direction: Direction) -> bool {
    (0..ROLE_COUNT).all(|role| matches!(virtual_default(audio, direction, role), Ok(false)))
}

fn restore_role(
    audio: &mut dyn DefaultAudio,
    direction: Direction,
    role: usize,
    id: &str,
) -> Result<(), String> {
    if !virtual_default(audio, direction, role)? {
        return Ok(());
    }
    let target = if !id.is_empty() && audio.active_endpoint(direction, id)? {
        id.to_owned()
    } else {
        audio
            .headset_endpoint(direction)?
            .ok_or("The headset is unavailable.")?
    };
    // Finding the fallback can take time, so check the default again before writing.
    if virtual_default(audio, direction, role)? {
        audio.set_default_endpoint(direction, role, &target)?;
    }
    Ok(())
}

fn virtual_default(
    audio: &dyn DefaultAudio,
    direction: Direction,
    role: usize,
) -> Result<bool, String> {
    Ok(audio
        .default_endpoint(direction, role)?
        .is_some_and(|out| is_virtual(&out.name)))
}

pub(super) trait DefaultAudio {
    fn default_endpoint(
        &self,
        direction: Direction,
        role: usize,
    ) -> Result<Option<DefaultEndpoint>, String>;
    fn headset_endpoint(&mut self, direction: Direction) -> Result<Option<String>, String>;
    fn active_endpoint(&self, direction: Direction, id: &str) -> Result<bool, String>;
    fn set_default_endpoint(&self, direction: Direction, role: usize, id: &str) -> Result<(), String>;
}
