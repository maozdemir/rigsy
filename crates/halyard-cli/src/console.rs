use std::{
    ffi::c_void,
    io,
    mem::MaybeUninit,
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Condvar, Mutex,
    },
    thread,
    time::Duration,
};

const LIMIT: Duration = Duration::from_secs(4);
static SHUTDOWN: Shutdown = Shutdown {
    requested: AtomicBool::new(false),
    finished: Mutex::new(false),
    complete: Condvar::new(),
};

#[derive(Default)]
struct Shutdown {
    requested: AtomicBool,
    finished: Mutex<bool>,
    complete: Condvar,
}

impl Shutdown {
    fn notify(&self, wait: Duration) -> bool {
        self.requested.store(true, Ordering::Release);
        let finished = self.finished.lock().unwrap();
        let (finished, _) = self
            .complete
            .wait_timeout_while(finished, wait, |done| !*done)
            .unwrap();
        *finished
    }

    fn finish(&self) {
        *self.finished.lock().unwrap() = true;
        self.complete.notify_all();
    }
}

pub fn install() -> io::Result<&'static AtomicBool> {
    if unsafe { SetConsoleCtrlHandler(Some(console_handler), 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let (ready, started) = mpsc::sync_channel(0);
    thread::Builder::new()
        .name("session-end".into())
        .spawn(move || {
            let result = session_window();
            let listening = result.is_ok();
            let _ = ready.send(result);
            if listening {
                let mut message = MaybeUninit::<Message>::uninit();
                while unsafe { GetMessageW(message.as_mut_ptr(), null_mut(), 0, 0) } > 0 {
                    unsafe { DispatchMessageW(message.as_ptr()) };
                }
            }
        })?;
    started.recv().map_err(io::Error::other)??;
    Ok(&SHUTDOWN.requested)
}

pub fn finish() {
    SHUTDOWN.finish();
}

unsafe extern "system" fn console_handler(event: u32) -> i32 {
    match event {
        0 | 1 => SHUTDOWN.requested.store(true, Ordering::Release), // Ctrl+C, Ctrl+Break
        2 | 5 | 6 => {
            // Close, logoff, shutdown
            SHUTDOWN.notify(LIMIT);
        }
        _ => return 0,
    }
    1
}

// Windows sends session-end messages to a top-level window when USER32 is loaded.
fn session_window() -> io::Result<()> {
    let class_name: Vec<_> = "HalyardSessionEnd\0".encode_utf16().collect();
    let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let class = WindowClass {
        proc: Some(session_handler),
        instance,
        class_name: class_name.as_ptr(),
        // Zero selects the default style and leaves the optional resources unset.
        ..unsafe { std::mem::zeroed() }
    };
    if unsafe { RegisterClassW(&class) } == 0
        || unsafe {
            CreateWindowExW(
                0,
                class.class_name,
                class.class_name,
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            )
        }
        .is_null()
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

unsafe extern "system" fn session_handler(
    window: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    match message {
        0x0011 => 1, // WM_QUERYENDSESSION
        0x0016 => {
            // WM_ENDSESSION
            if wparam != 0 {
                SHUTDOWN.notify(LIMIT);
            }
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

type Handle = *mut c_void;

#[repr(C)]
struct WindowClass {
    style: u32,
    proc: Option<unsafe extern "system" fn(Handle, u32, usize, isize) -> isize>,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu_name: *const u16,
    class_name: *const u16,
}

#[repr(C)]
struct Message {
    window: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: [i32; 2],
}

#[link(name = "kernel32")]
extern "system" {
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: Handle,
    ) -> Handle;
    fn DefWindowProcW(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    fn GetMessageW(message: *mut Message, window: Handle, first: u32, last: u32) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn close_waits_for_cleanup_and_has_a_deadline() {
        let shutdown = Shutdown::default();
        let (returned, handler) = mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(|| {
                returned
                    .send(shutdown.notify(Duration::from_secs(4)))
                    .unwrap();
            });
            while !shutdown.requested.load(Ordering::Acquire) {
                thread::yield_now();
            }
            let early = handler.recv_timeout(Duration::from_millis(50));
            shutdown.finish();
            assert_eq!(early, Err(mpsc::RecvTimeoutError::Timeout));
            assert!(handler.recv_timeout(Duration::from_secs(1)).unwrap());
        });

        let stalled = Shutdown::default();
        let start = Instant::now();
        assert!(!stalled.notify(Duration::from_millis(30)));
        assert!(start.elapsed() >= Duration::from_millis(30));
        assert!(start.elapsed() < Duration::from_secs(1));
    }
}
