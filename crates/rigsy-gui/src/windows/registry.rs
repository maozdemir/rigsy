use crate::startup::{run_command, StartupRegistry};
use std::{
    ffi::OsString,
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR},
        System::Registry::*,
    },
};

const PRODUCT: PCWSTR = w!("Software\\Rigsy");
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVED: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const RIGSY: PCWSTR = w!("Rigsy");

pub struct Registry;

impl StartupRegistry for Registry {
    fn install_dir(&mut self) -> io::Result<Option<PathBuf>> {
        Ok(machine_string(w!("InstallDir"))?.map(PathBuf::from))
    }

    fn same_dir(&self, left: &Path, right: &Path) -> bool {
        // Compare the existing directories, including long/short names and junctions.
        left.canonicalize()
            .ok()
            .zip(right.canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
    }

    fn installer_choice(&mut self) -> io::Result<Option<(String, bool)>> {
        let Some(stamp) =
            machine_string(w!("StartupChoiceStamp"))?.filter(|stamp| !stamp.is_empty())
        else {
            return Ok(None);
        };
        let choice = match machine_string(w!("StartupChoice"))?
            .as_deref()
            .and_then(|s| s.to_str())
        {
            Some("yes") => true,
            Some("no") => false,
            _ => return Ok(None),
        };
        Ok(Some((stamp.to_string_lossy().into_owned(), choice)))
    }

    fn windows_disabled(&mut self) -> io::Result<bool> {
        let value = read(HKEY_CURRENT_USER, APPROVED, RIGSY, RRF_RT_REG_BINARY)?;
        Ok(value
            .and_then(|bytes| bytes.first().copied())
            .is_some_and(|byte| byte & 1 != 0))
    }

    fn set_run(&mut self, exe: &Path, enabled: bool, explicit: bool) -> io::Result<()> {
        if !enabled {
            return remove(RUN);
        }
        let command = run_command(exe);
        let current = read(HKEY_CURRENT_USER, RUN, RIGSY, RRF_RT_REG_SZ)?.map(decode_string);
        if current.as_ref() != Some(&command) {
            let wide: Vec<_> = command.encode_wide().chain([0]).collect();
            // The buffer is a NUL-terminated UTF-16 string and lives through the call.
            check(unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    RUN,
                    RIGSY,
                    REG_SZ.0,
                    Some(wide.as_ptr().cast()),
                    (wide.len() * size_of::<u16>()) as u32,
                )
            })?;
        }
        if explicit && self.windows_disabled()? {
            // Removing the approval override makes Windows use the Run entry again.
            remove(APPROVED)?;
        }
        Ok(())
    }
}

fn machine_string(name: PCWSTR) -> io::Result<Option<OsString>> {
    Ok(read(
        HKEY_LOCAL_MACHINE,
        PRODUCT,
        name,
        RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
    )?
    .map(decode_string))
}

fn decode_string(bytes: Vec<u8>) -> OsString {
    let wide: Vec<_> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .take_while(|&word| word != 0)
        .collect();
    OsString::from_wide(&wide)
}

fn read(
    root: HKEY,
    key: PCWSTR,
    name: PCWSTR,
    flags: REG_ROUTINE_FLAGS,
) -> io::Result<Option<Vec<u8>>> {
    let mut size = 0;
    // All names are static NUL-terminated strings. The second call bounds the write by size.
    let result = unsafe { RegGetValueW(root, key, name, flags, None, None, Some(&mut size)) };
    if missing(result) {
        return Ok(None);
    }
    check(result)?;
    let mut bytes = vec![0_u8; size as usize];
    let result = unsafe {
        RegGetValueW(
            root,
            key,
            name,
            flags,
            None,
            Some(bytes.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if missing(result) {
        return Ok(None);
    }
    check(result)?;
    bytes.truncate(size as usize);
    Ok(Some(bytes))
}

fn remove(key: PCWSTR) -> io::Result<()> {
    let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, RIGSY) };
    if missing(result) {
        Ok(())
    } else {
        check(result)
    }
}

fn missing(result: WIN32_ERROR) -> bool {
    matches!(result, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)
}

fn check(result: WIN32_ERROR) -> io::Result<()> {
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result.0 as i32))
    }
}
