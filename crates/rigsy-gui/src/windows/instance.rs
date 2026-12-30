use crate::lifecycle::{claim_instance, InstanceWait};
use std::{
    fmt::Write,
    mem::MaybeUninit,
    slice,
    time::{Duration, Instant},
};
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ACCESS_DENIED, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        Security::{
            GetLengthSid, GetTokenInformation, TokenUser, SECURITY_MAX_SID_SIZE, TOKEN_QUERY,
            TOKEN_USER,
        },
        System::Threading::{
            CreateEventW, CreateMutexW, GetCurrentProcess, OpenProcessToken, ReleaseMutex,
            ResetEvent, SetEvent, WaitForSingleObject,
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
        // The Local namespace is scoped to the Windows session.
        let name = format!("Local\\Rigsy-{}", user_sid()?);
        match Self::claim_named(&name) {
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => {
                show_message("Another copy of Rigsy is running. It may be running as administrator.");
                Ok(None)
            }
            result => Ok(result?),
        }
    }

    fn claim_named(name: &str) -> windows::core::Result<Option<Self>> {
        let mutex_name = wide(&format!("{name}-instance"));
        let event_name = wide(&format!("{name}-open"));
        // A manual-reset event lets all launchers observe when the owner consumes the request.
        let open = Handle(unsafe { CreateEventW(None, true, false, PCWSTR(event_name.as_ptr())) }?);
        let mutex = Handle(unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) }?);
        match claim_instance(
            || wait_for_mutex(&mutex, 0),
            || {
                // The second process may have been launched by the foreground app.
                let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                unsafe { SetEvent(open.0) }
            },
            |timeout| wait_for_response(&mutex, &open, timeout),
        )? {
            InstanceWait::Acquired => Ok(Some(Self { mutex, open })),
            InstanceWait::Opened => Ok(None),
            InstanceWait::Pending => {
                show_message("Rigsy is already running but does not answer. Close any open file window in Rigsy. If that does not help, end Rigsy in Task Manager and try again.");
                Ok(None)
            }
        }
    }

    pub fn take_open(&self) -> bool {
        unsafe {
            WaitForSingleObject(self.open.0, 0) == WAIT_OBJECT_0 && ResetEvent(self.open.0).is_ok()
        }
    }
}

fn wait_for_mutex(mutex: &Handle, timeout: u32) -> windows::core::Result<bool> {
    match unsafe { WaitForSingleObject(mutex.0, timeout) } {
        WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(windows::core::Error::from_thread()),
    }
}

fn wait_for_response(
    mutex: &Handle,
    open: &Handle,
    timeout: u32,
) -> windows::core::Result<InstanceWait> {
    let deadline = Instant::now() + Duration::from_millis(timeout.into());
    loop {
        if wait_for_mutex(mutex, 0)? {
            return Ok(InstanceWait::Acquired);
        }
        match unsafe { WaitForSingleObject(open.0, 0) } {
            WAIT_TIMEOUT => return Ok(InstanceWait::Opened),
            WAIT_OBJECT_0 => {}
            _ => return Err(windows::core::Error::from_thread()),
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(InstanceWait::Pending);
        }
        // Wait on ownership in short intervals so we can also observe the event being reset.
        if wait_for_mutex(mutex, remaining.as_millis().clamp(1, 50) as u32)? {
            return Ok(InstanceWait::Acquired);
        }
    }
}

fn show_message(message: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title("Rigsy")
        .set_description(message)
        .show();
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
