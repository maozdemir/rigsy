use super::*;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path} is not a valid profile: {reason}")]
    Invalid { path: PathBuf, reason: String },
    #[error("a profile named \"{0}\" already exists")]
    Exists(String),
    #[error("there is no profile named \"{0}\"")]
    Missing(String),
    #[error("{path}: {warning}")]
    AppWarning { path: PathBuf, warning: String },
    #[error("{0}")]
    Refused(String),
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn open(dir: impl Into<PathBuf>) -> Self {
        Store { dir: dir.into() }
    }

    /// Resolve the configuration folder and copy the old default on first use.
    pub fn config_dir(config: Option<PathBuf>, demo: bool) -> io::Result<PathBuf> {
        let default = user_config_dir("rigsy");
        let legacy = user_config_dir("halyard");
        resolve_config_dir(config, demo, &default, &legacy).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("Can't copy settings from {} to {}. {e}", legacy.display(), default.display()),
            )
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path_of(&self, name: &str) -> PathBuf {
        self.dir.join("profiles").join(format!("{}.toml", slug(name)))
    }

    /// Readable profiles by name, plus unreadable files and app warnings.
    pub fn load_all(&self) -> (Vec<Profile>, Vec<StoreError>) {
        let (mut ok, mut bad) = (Vec::new(), Vec::new());
        let Ok(entries) = fs::read_dir(self.dir.join("profiles")) else {
            return (ok, bad);
        };
        for path in entries.flatten().map(|e| e.path()) {
            if path.extension().is_some_and(|e| e == "toml") {
                match read_profile(&path) {
                    Ok(p) => {
                        bad.extend(crate::apps::warnings(&p).into_iter()
                            .map(|warning| StoreError::AppWarning { path: path.clone(), warning }));
                        ok.push(p);
                    }
                    Err(e) => bad.push(e),
                }
            }
        }
        ok.sort_by_key(|p| p.name.to_lowercase());
        (ok, bad)
    }

    pub fn load(&self, name: &str) -> Result<Profile, StoreError> {
        let path = self.path_of(name);
        match path.symlink_metadata() {
            Ok(_) => read_profile(&path),
            Err(source) if source.kind() == io::ErrorKind::NotFound => Err(StoreError::Missing(name.into())),
            Err(source) => Err(StoreError::Io { path, source }),
        }
    }

    pub fn save(&self, p: &Profile) -> Result<(), StoreError> {
        save_profile(&self.path_of(&p.name), p)
    }

    /// Saves a profile that must not replace another.
    pub fn create(&self, p: &Profile) -> Result<(), StoreError> {
        let path = self.path_of(&p.name);
        match path.symlink_metadata() {
            Ok(_) => Err(StoreError::Exists(p.name.clone())),
            Err(source) if source.kind() == io::ErrorKind::NotFound => self.save(p),
            Err(source) => Err(StoreError::Io { path, source }),
        }
    }

    pub fn rename(&self, p: &mut Profile, to: &str) -> Result<(), StoreError> {
        let old = self.path_of(&p.name);
        let mut renamed = p.clone();
        renamed.name = to.trim().into();
        if self.path_of(to) == old {
            self.save(&renamed)?;
        } else {
            self.create(&renamed)?;
            if old.exists() {
                fs::remove_file(&old).map_err(|source| StoreError::Io { path: old, source })?;
            }
        }
        *p = renamed;
        Ok(())
    }

    pub fn delete(&self, name: &str) -> Result<(), StoreError> {
        let path = self.path_of(name);
        fs::remove_file(&path).map_err(|source| StoreError::Io { path, source })
    }

    pub fn settings(&self) -> Settings {
        self.load_settings().unwrap_or_default()
    }

    /// Defaults are valid for a missing file. Existing settings must be readable.
    pub fn load_settings(&self) -> Result<Settings, StoreError> {
        let path = self.dir.join("settings.toml");
        let text = match path.symlink_metadata() {
            Ok(_) => fs::read_to_string(&path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => Err(e),
        }
        .map_err(|source| StoreError::Io { path: path.clone(), source })?;
        toml::from_str(&text)
            .map_err(|e| StoreError::Refused(format!("{}: {}", path.display(), e.message())))
    }

    pub fn save_settings(&self, s: &Settings) -> Result<(), StoreError> {
        self.load_settings()?;
        write(&self.dir.join("settings.toml"), s)
    }
}

fn user_config_dir(app: &str) -> PathBuf {
    directories::ProjectDirs::from("", "", app)
        .map_or_else(|| PathBuf::from(format!(".{app}")), |d| d.config_dir().to_path_buf())
}

fn resolve_config_dir(
    config: Option<PathBuf>,
    demo: bool,
    default: &Path,
    legacy: &Path,
) -> io::Result<PathBuf> {
    if let Some(dir) = config {
        return Ok(dir);
    }
    if !config_exists(default)? && legacy.try_exists()? {
        copy_config(legacy, default)?;
    }
    Ok(if demo { default.join("demo") } else { default.to_path_buf() })
}

fn config_exists(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn copy_config(legacy: &Path, default: &Path) -> io::Result<()> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    if let Some(parent) = default.parent() {
        fs::create_dir_all(parent)?;
    }
    let staging = loop {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = default.with_extension(format!("migrate-{}-{id}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => break path,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = copy_config_contents(legacy, &staging).and_then(|()| {
        if config_exists(default)? {
            return Ok(());
        }
        match fs::rename(&staging, default) {
            Err(_) if config_exists(default)? => Ok(()),
            result => result,
        }
    });
    // The staging directory is gone after a successful rename.
    let _ = fs::remove_dir_all(&staging);
    result
}

fn copy_config_contents(from: &Path, to: &Path) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        // Follows links, as reading the profiles does.
        let kind = fs::metadata(entry.path())?;
        let dest = to.join(entry.file_name());
        if kind.is_dir() {
            fs::create_dir(&dest)?;
            copy_config_contents(&entry.path(), &dest)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), dest)?;
        } else {
            return Err(io::Error::other(format!("Can't copy {}.", entry.path().display())));
        }
    }
    Ok(())
}

pub fn read_profile(path: &Path) -> Result<Profile, StoreError> {
    let text =
        fs::read_to_string(path).map_err(|source| StoreError::Io { path: path.into(), source })?;
    let invalid = |reason: String| StoreError::Invalid { path: path.into(), reason };
    let mut p: Profile = toml::from_str(&text).map_err(|e| invalid(e.message().into()))?;
    let raw: toml::Table = toml::from_str(&text).map_err(|e| invalid(e.message().into()))?;
    let known = toml::Table::try_from(&p).map_err(|e| invalid(e.to_string()))?;
    p.extra = preservation::unknown(raw, &known);
    let headset_gains = p.devices.values_mut()
        .filter_map(|d| d.headset.as_mut()?.equalizer.as_mut())
        .flatten();
    for gain in headset_gains {
        if gain.is_finite() {
            *gain = gain.clamp(-GAIN_MAX, GAIN_MAX);
        }
    }
    p.validate().map_err(invalid)?;
    Ok(p)
}

/// Saves a profile, preserving any existing file that cannot be loaded.
pub fn save_profile(path: &Path, p: &Profile) -> Result<(), StoreError> {
    p.validate().map_err(StoreError::Refused)?;
    match path.symlink_metadata() {
        Ok(_) if read_profile(path)? == *p => return Ok(()),
        Ok(_) => {}
        Err(source) if source.kind() == io::ErrorKind::NotFound => {}
        Err(source) => return Err(StoreError::Io { path: path.into(), source }),
    }
    write_profile(path, p)
}

/// Writes a profile to the destination selected for export.
pub fn export_profile(path: &Path, p: &Profile) -> Result<(), StoreError> {
    p.validate().map_err(StoreError::Refused)?;
    write_profile(path, p)
}

fn write_profile(path: &Path, p: &Profile) -> Result<(), StoreError> {
    if p.extra.is_empty() {
        return write(path, p);
    }
    let mut known = toml::Table::try_from(p).map_err(|e| StoreError::Refused(e.to_string()))?;
    preservation::keep(&mut known, &p.extra);
    let text = toml::to_string_pretty(&known).map_err(|e| StoreError::Refused(e.to_string()))?;
    let merged: Profile = toml::from_str(&text).map_err(|e| StoreError::Refused(e.to_string()))?;
    merged.validate().map_err(StoreError::Refused)?;
    write_text(path, text)
}

/// Writes next to the target and renames, so a crash cannot leave half a file.
pub fn write<T: Serialize>(path: &Path, value: &T) -> Result<(), StoreError> {
    let text = toml::to_string_pretty(value)
        .map_err(|e| StoreError::Invalid { path: path.into(), reason: e.to_string() })?;
    write_text(path, text)
}

fn write_text(path: &Path, text: String) -> Result<(), StoreError> {
    let io = |source| StoreError::Io { path: path.into(), source };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(io)?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text).and_then(|_| fs::rename(&tmp, path)).map_err(io)
}

#[cfg(test)]
mod tests;
