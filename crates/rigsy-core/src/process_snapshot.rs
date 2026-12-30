use windows::Win32::{
    Foundation::{CloseHandle, ERROR_NO_MORE_FILES, HANDLE},
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    },
};

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Visits process IDs and executable names without opening any process.
pub(crate) fn visit(mut found: impl FnMut(u32, &str) -> bool) -> windows::core::Result<bool> {
    let snapshot = Handle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)? });
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    unsafe { Process32FirstW(snapshot.0, &mut entry)? };
    loop {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        if found(
            entry.th32ProcessID,
            &String::from_utf16_lossy(&entry.szExeFile[..len]),
        ) {
            return Ok(true);
        }
        if let Err(e) = unsafe { Process32NextW(snapshot.0, &mut entry) } {
            if e.code() == ERROR_NO_MORE_FILES.to_hresult() {
                return Ok(false);
            }
            return Err(e);
        }
    }
}
