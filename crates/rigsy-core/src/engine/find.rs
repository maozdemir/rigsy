use std::{
    env,
    path::{Path, PathBuf},
};

use windows::{
    core::{w, PCWSTR, PWSTR},
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{
            RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE,
            KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_SAM_FLAGS, RRF_RT_REG_SZ,
        },
    },
};

pub const EXE: &str = "ngenuity3-srv-audio-engine.exe";

pub fn engine() -> Option<PathBuf> {
    locate(from_dir)
}

pub fn pictures() -> Option<PathBuf> {
    locate(|dir| installed_file(dir, "NGENUITY3.dll"))
}

fn locate(in_dir: fn(&Path) -> Option<PathBuf>) -> Option<PathBuf> {
    [KEY_WOW64_64KEY, KEY_WOW64_32KEY]
        .into_iter()
        .find_map(|view| installed(view, in_dir))
        .or_else(|| in_dir(&PathBuf::from(env::var_os("ProgramFiles")?).join("NGENUITY")))
}

fn from_dir(dir: &Path) -> Option<PathBuf> {
    installed_file(dir, Path::new("Assets/Services/AudioEngineService").join(EXE))
}

fn installed_file(dir: &Path, name: impl AsRef<Path>) -> Option<PathBuf> {
    if !dir.is_absolute() {
        return None;
    }
    let path = dir.join(name);
    path.is_file().then_some(path)
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // Each successful RegOpenKeyExW owns one handle.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn installed(view: REG_SAM_FLAGS, in_dir: fn(&Path) -> Option<PathBuf>) -> Option<PathBuf> {
    let mut key = HKEY::default();
    let path = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
    // The output handle is valid only after a successful open.
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, None, KEY_READ | view, &mut key) }
        != ERROR_SUCCESS
    {
        return None;
    }
    let key = Key(key);
    let mut name = [0u16; 256];
    for index in 0.. {
        let mut len = name.len() as u32;
        // Windows limits key names to 255 UTF-16 units.
        if unsafe {
            RegEnumKeyExW(
                key.0,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        } != ERROR_SUCCESS
        {
            break;
        }
        *name.get_mut(len as usize)? = 0;
        let sub = PCWSTR(name.as_ptr());
        if value(&key, sub, w!("DisplayName")).as_deref() == Some("NGENUITY") {
            if let Some(path) =
                value(&key, sub, w!("InstallLocation")).and_then(|dir| in_dir(Path::new(&dir)))
            {
                return Some(path);
            }
        }
    }
    None
}

fn value(key: &Key, sub: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buf = vec![0u16; 32768];
    let mut bytes = (buf.len() * 2) as u32;
    // The registry API writes at most the supplied buffer size.
    if unsafe {
        RegGetValueW(
            key.0,
            sub,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    } != ERROR_SUCCESS
    {
        return None;
    }
    let chars = buf.get(..bytes as usize / 2)?;
    String::from_utf16(chars.strip_suffix(&[0])?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn needs_the_installed_program_itself() {
        let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        assert_eq!(from_dir(dir.path()), None);
        let services = dir.path().join("Assets/Services/AudioEngineService");
        fs::create_dir_all(&services).unwrap();
        assert_eq!(from_dir(dir.path()), None);
        let exe = services.join(EXE);
        fs::write(&exe, "").unwrap();
        assert!(from_dir(dir.path()).is_some_and(|found| found.is_file()));
        fs::remove_file(&exe).unwrap();
        assert_eq!(from_dir(dir.path()), None);
        assert_eq!(from_dir(Path::new("NGENUITY")), None);
    }
}
