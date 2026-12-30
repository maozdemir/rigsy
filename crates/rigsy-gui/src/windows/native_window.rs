use crate::{lifecycle::CloseRequest, App};
use eframe::egui;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub struct NativeWindow {
    hwnd: HWND,
    messages: Rc<Messages>,
}

struct Messages {
    ctx: egui::Context,
    request: Cell<Option<CloseRequest>>,
    hidden: Cell<bool>,
    attached: Cell<bool>,
    app: RefCell<Weak<RefCell<App>>>,
}

impl NativeWindow {
    pub fn attach(ctx: &egui::Context) -> Option<Self> {
        let mut hwnd = HWND::default();
        // At creation this thread has one top-level window titled Rigsy.
        unsafe {
            let _ = EnumThreadWindows(
                GetCurrentThreadId(),
                Some(find_rigsy),
                LPARAM((&mut hwnd as *mut HWND) as isize),
            );
        }
        if hwnd.is_invalid() {
            return None;
        }
        let messages = Rc::new(Messages {
            ctx: ctx.clone(),
            request: Cell::new(None),
            hidden: Cell::new(false),
            attached: Cell::new(true),
            app: RefCell::new(Weak::new()),
        });
        let attached = unsafe {
            SetWindowSubclass(hwnd, Some(window_proc), 1, Rc::as_ptr(&messages) as usize)
        };
        attached.as_bool().then_some(Self { hwnd, messages })
    }

    pub fn bind(&self, app: &Rc<RefCell<App>>) {
        *self.messages.app.borrow_mut() = Rc::downgrade(app);
    }

    pub fn take_request(&self) -> Option<CloseRequest> {
        self.messages.request.take()
    }

    pub fn hidden(&self) -> bool {
        self.messages.hidden.get()
    }

    pub fn hide(&self) -> bool {
        self.messages.hidden.set(true);
        let hidden = unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            // Keep the hidden HWND iconic, so eframe selects its logic-only path.
            // The subclass suppresses the show flag while Windows minimises it.
            let _ = ShowWindow(self.hwnd, SW_SHOWMINNOACTIVE);
            !IsWindowVisible(self.hwnd).as_bool() && IsIconic(self.hwnd).as_bool()
        };
        if !hidden {
            self.open();
        }
        hidden
    }

    pub fn open(&self) {
        self.messages.hidden.set(false);
        unsafe {
            let command = if IsIconic(self.hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            let _ = ShowWindow(self.hwnd, command);
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.messages.ctx.request_repaint();
    }
}

impl Drop for NativeWindow {
    fn drop(&mut self) {
        if self.messages.attached.get() {
            let _ = unsafe { RemoveWindowSubclass(self.hwnd, Some(window_proc), 1) };
        }
    }
}

unsafe extern "system" fn find_rigsy(hwnd: HWND, target: LPARAM) -> windows::core::BOOL {
    let mut title = [0; 7];
    let count = unsafe { GetWindowTextW(hwnd, &mut title) };
    if count == 5 && title[..5].iter().copied().eq("Rigsy".encode_utf16()) {
        // The LPARAM points to the caller's HWND for this synchronous enumeration.
        unsafe { *(target.0 as *mut HWND) = hwnd };
        return false.into();
    }
    true.into()
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    state: usize,
) -> LRESULT {
    // The app owns this allocation until it detaches the same-thread subclass.
    let messages = unsafe { &*(state as *const Messages) };
    match msg {
        WM_SYSCOMMAND if wparam.0 & 0xfff0 == SC_CLOSE as usize => {
            // A title-bar close or Alt+F4 uses SC_CLOSE. External WM_CLOSE and
            // eframe's own close command continue down the normal quit path.
            if !matches!(messages.request.get(), Some(CloseRequest::Quit)) {
                messages.request.set(Some(CloseRequest::Window));
            }
            messages.ctx.request_repaint();
            return LRESULT(0);
        }
        WM_WINDOWPOSCHANGING if messages.hidden.get() && lparam.0 != 0 => {
            let placement = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
            placement.flags &= !SWP_SHOWWINDOW;
        }
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION if wparam.0 != 0 => {
            messages.request.set(Some(CloseRequest::Quit));
            // Windows may end the process after this message returns. Restore
            // sound and save edits synchronously when we're between app passes.
            if let Some(app) = messages.app.borrow().upgrade() {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.shutdown();
                }
            }
            let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            messages.ctx.request_repaint();
            return LRESULT(0);
        }
        WM_NCDESTROY => {
            messages.attached.set(false);
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(window_proc), id) };
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
