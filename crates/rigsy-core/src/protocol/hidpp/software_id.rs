//! Reserve one reply address for the lifetime of this process.

use std::{io, sync::OnceLock};

const IDS: [u8; 13] = [2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15];

pub(super) fn get() -> Option<u8> {
    static CLAIM: OnceLock<Option<(u8, Claim)>> = OnceLock::new();
    CLAIM
        .get_or_init(|| {
            let start = std::process::id() as usize % IDS.len();
            IDS.iter()
                .cycle()
                .skip(start)
                .take(IDS.len())
                .find_map(|&id| claim(id).ok().map(|claim| (id, claim)))
        })
        .as_ref()
        .map(|&(id, _)| id)
}

#[cfg(windows)]
type Claim = std::os::windows::io::OwnedHandle;

#[cfg(windows)]
fn claim(id: u8) -> io::Result<Claim> {
    use std::os::windows::io::FromRawHandle;
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::{GetLastError, SetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS},
            System::Threading::CreateEventW,
        },
    };

    let name: Vec<u16> = format!("Global\\Rigsy-Hidpp-SoftwareId-{id}\0")
        .encode_utf16()
        .collect();
    // The handle keeps the named event alive even after this thread exits.
    unsafe {
        SetLastError(ERROR_SUCCESS);
        let handle =
            CreateEventW(None, false, false, PCWSTR(name.as_ptr())).map_err(io::Error::other)?;
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let claim = Claim::from_raw_handle(handle.0);
        if exists {
            Err(io::ErrorKind::AlreadyExists.into())
        } else {
            Ok(claim)
        }
    }
}

#[cfg(not(windows))]
type Claim = std::fs::File;

#[cfg(not(windows))]
fn claim(id: u8) -> io::Result<Claim> {
    use std::fs::{self, OpenOptions};

    let base = directories::BaseDirs::new().ok_or(io::ErrorKind::NotFound)?;
    let dir = base
        .runtime_dir()
        .unwrap_or_else(|| base.cache_dir())
        .join("rigsy");
    fs::create_dir_all(&dir)?;
    let claim = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(format!("hidpp-id-{id}.lock")))?;
    claim.try_lock()?;
    Ok(claim)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_id_is_stable_allowed_and_already_claimed() {
        let id = get().unwrap();
        assert!(IDS.contains(&id));
        assert_eq!(get(), Some(id));
        assert!(claim(id).is_err());
    }
}
