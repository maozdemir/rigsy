use super::Installer;
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
};
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        Foundation::{HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT, MAX_PATH, SetHandleInformation},
        Storage::FileSystem::{GetFinalPathNameByHandleW, GetFullPathNameW, VOLUME_NAME_DOS},
        System::{
            SystemInformation::GetSystemDirectoryW,
            Threading::{
                CreateProcessW, DeleteProcThreadAttributeList, InitializeProcThreadAttributeList,
                UpdateProcThreadAttribute, CREATE_NO_WINDOW, EXTENDED_STARTUPINFO_PRESENT,
                LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                STARTUPINFOEXW,
            },
        },
    },
};

pub struct WindowsInstaller {
    pub relaunch: bool,
}

pub fn updates_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "rigsy").map(|dirs| dirs.data_local_dir().join("updates"))
}

impl Installer for WindowsInstaller {
    fn start(&self, _path: &Path, locked: &File) -> io::Result<()> {
        let exe = system_dir()?.join("msiexec.exe");
        let path = final_path(locked)?;
        spawn_locked(&exe, &installer_args(&path, self.relaunch), locked)?;
        // The child holds the read-only lock through the permission prompt and installation.
        Ok(())
    }
}

fn system_dir() -> io::Result<PathBuf> {
    let mut dir = vec![0; 32768];
    let len = unsafe { GetSystemDirectoryW(Some(&mut dir)) } as usize;
    if len == 0 {
        return Err(io::Error::last_os_error());
    }
    if len >= dir.len() {
        return Err(io::Error::other("The Windows system folder path is too long."));
    }
    Ok(OsString::from_wide(&dir[..len]).into())
}

fn final_path(file: &File) -> io::Result<PathBuf> {
    let mut name = [0; MAX_PATH as usize + 8];
    let len = unsafe { GetFinalPathNameByHandleW(HANDLE(file.as_raw_handle()), &mut name, VOLUME_NAME_DOS) }
        as usize;
    if len == 0 {
        return Err(io::Error::last_os_error());
    }
    name.get(..len)
        .and_then(normal_path)
        .ok_or_else(|| io::Error::other("The installer path cannot be used by Windows Installer."))
}

fn normal_path(name: &[u16]) -> Option<PathBuf> {
    const SEPARATOR: u16 = b'\\' as u16;
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let name = name.strip_prefix(wide(r"\\?\").as_slice())?;
    let normal = if let Some(unc) = name.strip_prefix(wide(r"UNC\").as_slice()) {
        [wide(r"\\"), unc.to_vec()].concat()
    } else if name.len() > 3
        && matches!(name[0], 65..=90 | 97..=122)
        && name[1..3] == [b':' as u16, SEPARATOR]
    {
        name.to_vec()
    } else {
        return None;
    };
    // A verbatim path can contain names that Win32 would rewrite when opening it.
    let parts = if normal.starts_with(&[SEPARATOR; 2]) { &normal[2..] } else { &normal[3..] };
    if normal.len() >= MAX_PATH as usize
        || parts.split(|&unit| unit == SEPARATOR).any(|part| {
            part.is_empty()
                || part.ends_with(&[b' ' as u16])
                || part.ends_with(&[b'.' as u16])
                || part.iter().any(|&unit| {
                    u8::try_from(unit).is_ok_and(|byte| byte < b' ' || b"\"*/:<>?|".contains(&byte))
                })
        })
    {
        return None;
    }
    let mut input = normal.clone();
    input.push(0);
    let mut resolved = [0; MAX_PATH as usize];
    let len = unsafe { GetFullPathNameW(PCWSTR(input.as_ptr()), Some(&mut resolved), None) } as usize;
    (resolved.get(..len) == Some(normal.as_slice())).then(|| OsString::from_wide(&normal).into())
}

fn installer_args(path: &Path, relaunch: bool) -> OsString {
    let mut args = OsString::from("/i \"");
    args.push(path);
    args.push("\" /passive /norestart");
    if relaunch {
        args.push(" RIGSY_RELAUNCH=1");
    }
    args
}

struct AttributeList(LPPROC_THREAD_ATTRIBUTE_LIST);

impl Drop for AttributeList {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.0) };
    }
}

fn spawn_locked(exe: &Path, args: &OsStr, file: &File) -> io::Result<OwnedHandle> {
    let exe_name: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    let mut line = OsString::from("\"");
    line.push(exe);
    line.push("\" ");
    line.push(args);
    let mut line: Vec<_> = line.encode_wide().chain([0]).collect();
    let handle = HANDLE(file.as_raw_handle());
    let mut size = 0;
    let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut size) };
    let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>())];
    let list = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast());
    unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &mut size) }?;
    let attributes = AttributeList(list);
    let mut startup = STARTUPINFOEXW { lpAttributeList: attributes.0, ..Default::default() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    let mut child = PROCESS_INFORMATION::default();
    // The attribute list limits inheritance to the verified file, even if
    // another handle in the parent happens to be inheritable.
    unsafe {
        UpdateProcThreadAttribute(
            attributes.0, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            Some((&raw const handle).cast()), size_of::<HANDLE>(), None, None,
        )?;
        SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
        let spawned = CreateProcessW(
            PCWSTR(exe_name.as_ptr()), Some(PWSTR(line.as_mut_ptr())), None, None, true,
            CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT, None, PCWSTR::null(),
            &startup.StartupInfo, &mut child,
        );
        let cleared = SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0));
        if let Err(e) = spawned {
            cleared?;
            return Err(e.into());
        }
        drop(OwnedHandle::from_raw_handle(child.hThread.0));
        Ok(OwnedHandle::from_raw_handle(child.hProcess.0))
    }
}

#[cfg(test)]
mod tests;
