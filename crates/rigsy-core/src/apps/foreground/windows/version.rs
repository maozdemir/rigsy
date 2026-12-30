use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path};

use windows::{
    core::{w, PCWSTR},
    Win32::Storage::FileSystem::{
        GetDriveTypeW, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    },
};

pub(super) fn description(path: &Path) -> Option<String> {
    // Version information is optional. Skip network paths and remote drive mappings.
    let drive: Vec<_> = path.as_os_str().encode_wide().take(3).collect();
    if drive.get(1..3) != Some(&[b':' as u16, b'\\' as u16]) {
        return None;
    }
    let root = [drive[0], drive[1], drive[2], 0];
    // DRIVE_FIXED and DRIVE_REMOVABLE.
    if !matches!(unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) }, 2 | 3) {
        return None;
    }
    let file: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let file = PCWSTR(file.as_ptr());
    let size = unsafe { GetFileVersionInfoSizeW(file, None) };
    if size == 0 || size > 16 * 1024 * 1024 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    unsafe { GetFileVersionInfoW(file, None, size, data.as_mut_ptr().cast()) }.ok()?;
    let translations = query(&data, w!("\\VarFileInfo\\Translation"), 1).unwrap_or_default();
    let translations = translations
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pair| (word(pair), word(&pair[2..])));
    for (language, codepage) in translations.chain([(0x0409, 0x04b0), (0x0409, 0x04e4)]) {
        let key: Vec<_> =
            format!("\\StringFileInfo\\{language:04x}{codepage:04x}\\FileDescription")
                .encode_utf16()
                .chain([0])
                .collect();
        if let Some(text) = query(&data, PCWSTR(key.as_ptr()), 2) {
            let text: Vec<_> = text
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .take_while(|&c| c != 0)
                .collect();
            let description = String::from_utf16_lossy(&text);
            if !description.trim().is_empty() {
                return Some(description.trim().into());
            }
        }
    }
    None
}

fn word(pair: &[u8]) -> u16 {
    u16::from_le_bytes([pair[0], pair[1]])
}

fn query(data: &[u8], key: PCWSTR, unit: usize) -> Option<&[u8]> {
    let mut value = std::ptr::null_mut::<c_void>();
    let mut length = 0;
    if !unsafe { VerQueryValueW(data.as_ptr().cast(), key, &mut value, &mut length) }.as_bool() {
        return None;
    }
    let start = value.addr().checked_sub(data.as_ptr().addr())?;
    let end = start.checked_add((length as usize).checked_mul(unit)?)?;
    data.get(start..end)
}
