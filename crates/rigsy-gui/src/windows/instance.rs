use crate::lifecycle::claim_instance;
use std::{fmt::Write, mem::MaybeUninit, slice};
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Security::{
            GetLengthSid, GetTokenInformation, TokenUser, SECURITY_MAX_SID_SIZE, TOKEN_QUERY,
            TOKEN_USER,
        },
        System::Threading::{
            CreateEventW, CreateMutexW, GetCurrentProcess, OpenProcessToken, ReleaseMutex,
            SetEvent, WaitForSingleObject,
        },
        UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY},
    },
};

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub struct Instance {
    mutex: Handle,
    open: Handle,
}

impl Instance {
    pub fn claim() -> anyhow::Result<Option<Self>> {
        // Keep each account independent, including when launched with different
        // credentials or from another Windows session.
        let name = format!("Global\\Rigsy-{}", user_sid()?);
        let mutex_name = wide(&format!("{name}-instance"));
        let event_name = wide(&format!("{name}-open"));
        // Have the event ready before another process can observe the held mutex.
        let open =
            Handle(unsafe { CreateEventW(None, false, false, PCWSTR(event_name.as_ptr())) }?);
        let mutex = Handle(unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) }?);
        let owner = claim_instance(
            |timeout| match unsafe { WaitForSingleObject(mutex.0, timeout) } {
                WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(true),
                WAIT_TIMEOUT => Ok(false),
                _ => Err(windows::core::Error::from_thread()),
            },
            || {
                // The second process may have been launched by the foreground app.
                let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                let _ = unsafe { SetEvent(open.0) };
            },
        )?;
        if !owner {
            return Ok(None);
        }
        Ok(Some(Self { mutex, open }))
    }

    pub fn take_open(&self) -> bool {
        unsafe { WaitForSingleObject(self.open.0, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = unsafe { ReleaseMutex(self.mutex.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn user_sid() -> anyhow::Result<String> {
    #[repr(C)]
    struct TokenBuffer {
        user: TOKEN_USER,
        sid: [u8; SECURITY_MAX_SID_SIZE as usize],
    }
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }?;
    let token = Handle(token);
    let mut buffer = MaybeUninit::<TokenBuffer>::uninit();
    let mut size = 0;
    // TOKEN_USER's SID points into this aligned buffer after a successful call.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size_of::<TokenBuffer>() as u32,
            &mut size,
        )?;
        let user = &*std::ptr::addr_of!((*buffer.as_ptr()).user);
        let sid = slice::from_raw_parts(
            user.User.Sid.0.cast::<u8>(),
            GetLengthSid(user.User.Sid) as usize,
        );
        let mut name = String::with_capacity(sid.len() * 2);
        for byte in sid {
            write!(name, "{byte:02x}")?;
        }
        Ok(name)
    }
}
