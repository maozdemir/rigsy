use super::*;
use std::{cell::RefCell, sync::Weak};
use windows::{
    core::w,
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
            PostThreadMessageW, RegisterClassW, UnregisterClassW, MSG, WINDOW_EX_STYLE,
            WINDOW_STYLE, WM_ENDSESSION, WM_QUERYENDSESSION, WM_QUIT, WNDCLASSW,
        },
    },
};

thread_local! {
    static MANAGER: RefCell<Weak<Shared>> = const { RefCell::new(Weak::new()) };
}

pub(super) struct Window(u32);

impl Window {
    pub fn start(shared: Weak<Shared>) -> std::io::Result<Self> {
        let (ready, result) = mpsc::sync_channel(0);
        thread::Builder::new()
            .name("rigsy-session".into())
            .spawn(move || {
                MANAGER.with(|manager| manager.replace(shared));
                let class = w!("RigsyManagerSession");
                let instance = match unsafe { GetModuleHandleW(None) } {
                    Ok(module) => HINSTANCE(module.0),
                    Err(error) => {
                        let _ = ready.send(Err(std::io::Error::other(error)));
                        return;
                    }
                };
                let registration = unsafe {
                    RegisterClassW(&WNDCLASSW {
                        lpfnWndProc: Some(message),
                        hInstance: instance,
                        lpszClassName: class,
                        ..Default::default()
                    })
                };
                if registration == 0 {
                    let _ = ready.send(Err(std::io::Error::last_os_error()));
                    return;
                }
                let window = unsafe {
                    CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        class,
                        class,
                        WINDOW_STYLE(0),
                        0,
                        0,
                        0,
                        0,
                        None,
                        None,
                        Some(instance),
                        None,
                    )
                };
                match window {
                    Ok(window) => {
                        if ready.send(Ok(unsafe { GetCurrentThreadId() })).is_ok() {
                            let mut msg = MSG::default();
                            while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                                unsafe { DispatchMessageW(&msg) };
                            }
                        }
                        let _ = unsafe { DestroyWindow(window) };
                    }
                    Err(error) => {
                        let _ = ready.send(Err(std::io::Error::other(error)));
                    }
                }
                let _ = unsafe { UnregisterClassW(class, Some(instance)) };
            })?;
        result.recv().map_err(std::io::Error::other)?.map(Self)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

unsafe extern "system" fn message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if w.0 != 0 {
                if let Some(shared) = MANAGER.with(|manager| manager.borrow().upgrade()) {
                    restore_devices(&shared, Instant::now() + Duration::from_secs(2));
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}
