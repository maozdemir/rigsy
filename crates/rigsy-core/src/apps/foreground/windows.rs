use std::{
    cell::RefCell,
    collections::BTreeSet,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use windows::{
    core::{BOOL, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, WPARAM},
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        System::{
            SystemInformation::GetWindowsDirectoryW,
            Threading::{
                GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{
            Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK},
            WindowsAndMessaging::{
                DispatchMessageW, EnumChildWindows, EnumWindows, GetClassNameW,
                GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, IsWindowVisible,
                PeekMessageW, PostThreadMessageW, EVENT_SYSTEM_FOREGROUND, MSG, PM_NOREMOVE,
                KillTimer, SetTimer, WINEVENT_OUTOFCONTEXT, WM_QUIT, WM_TIMER,
            },
        },
    },
};

use super::{AppInfo, Foreground, ForegroundEvent, ForegroundSource};

mod version;

pub(super) struct Watch {
    receiver: Receiver<ForegroundEvent>,
    recent: Arc<Mutex<Vec<AppInfo>>>,
    system: Arc<PathBuf>,
    stop: Arc<AtomicBool>,
    id: u32,
    thread: Option<JoinHandle<()>>,
}

struct Listener {
    start: Instant,
    sender: Sender<ForegroundEvent>,
    recent: Arc<Mutex<Vec<AppInfo>>>,
    system: Arc<PathBuf>,
    last: Option<Foreground>,
    last_window: Option<(usize, u32)>,
}

thread_local! {
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

impl Watch {
    pub(super) fn start(start: Instant) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let (ready, id) = mpsc::sync_channel(0);
        let recent = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let mut system = [0; 32768];
        let size = unsafe { GetWindowsDirectoryW(Some(&mut system)) } as usize;
        let system = Arc::new(PathBuf::from(
            OsString::from_wide(system.get(..size).unwrap_or_default())
                .to_string_lossy()
                .to_lowercase(),
        ));
        let listener = Listener {
            start,
            sender,
            recent: recent.clone(),
            system: system.clone(),
            last: None,
            last_window: None,
        };
        let quit = stop.clone();
        let thread = thread::Builder::new()
            .name("rigsy-foreground".into())
            .spawn(move || {
                LISTENER.with(|slot| *slot.borrow_mut() = Some(listener));
                let mut message = MSG::default();
                // Create the thread's queue before publishing its ID to Drop.
                let _ = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE) };
                if ready.send(unsafe { GetCurrentThreadId() }).is_err() {
                    return;
                }
                let hook = unsafe {
                    SetWinEventHook(
                        EVENT_SYSTEM_FOREGROUND,
                        EVENT_SYSTEM_FOREGROUND,
                        None,
                        Some(foreground_event),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT,
                    )
                };
                record(unsafe { GetForegroundWindow() }, false);
                let timer = unsafe { SetTimer(None, 0, 1000, None) };
                if timer != 0 {
                    loop {
                        // The out-of-context callback is delivered while the queue is pumped.
                        let result = unsafe { GetMessageW(&mut message, None, 0, 0) }.0;
                        if result <= 0 {
                            break;
                        }
                        if message.message == WM_TIMER && message.wParam.0 == timer {
                            record(unsafe { GetForegroundWindow() }, true);
                        }
                        unsafe { DispatchMessageW(&message) };
                    }
                }
                if timer != 0 {
                    let _ = unsafe { KillTimer(None, timer) };
                }
                if !hook.is_invalid() {
                    let _ = unsafe { UnhookWinEvent(hook) };
                }
                while !quit.load(Ordering::Acquire) {
                    thread::park_timeout(Duration::from_secs(1));
                    if !quit.load(Ordering::Acquire) {
                        record(unsafe { GetForegroundWindow() }, true);
                    }
                }
            })?;
        let id = id.recv().map_err(std::io::Error::other)?;
        Ok(Self {
            receiver,
            recent,
            system,
            stop,
            id,
            thread: Some(thread),
        })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

impl ForegroundSource for Watch {
    fn available(&self) -> bool {
        true
    }

    fn drain(&mut self) -> Vec<ForegroundEvent> {
        self.receiver.try_iter().collect()
    }

    fn suggestions(&self) -> Vec<AppInfo> {
        let mut apps = self.recent();
        for app in self.running() {
            if !apps.iter().any(|old| old.exe == app.exe) {
                apps.push(app);
            }
        }
        apps
    }

    fn recent(&self) -> Vec<AppInfo> {
        self.recent.lock().unwrap().clone()
    }

    fn running(&self) -> Vec<AppInfo> {
        let mut windows = Visible {
            system: &self.system,
            seen: BTreeSet::new(),
            apps: Vec::new(),
        };
        let arg = LPARAM((&mut windows as *mut Visible<'_>) as isize);
        let _ = unsafe { EnumWindows(Some(visible_window), arg) };
        windows.include_background();
        windows
            .apps
            .sort_by_cached_key(|app| (app.name.to_lowercase(), app.exe.clone()));
        windows.apps
    }
}

unsafe extern "system" fn foreground_event(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    record(hwnd, false);
}

fn record(hwnd: HWND, periodic: bool) {
    LISTENER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(listener) = slot.as_mut() else {
            return;
        };
        let window = (hwnd.0.addr(), pid(hwnd));
        if periodic && listener.last_window == Some(window) {
            return;
        }
        listener.last_window = Some(window);
        let at = listener.start.elapsed();
        let (foreground, suggest) = classify(hwnd, &listener.system);
        if listener.last.as_ref() == Some(&foreground) {
            return;
        }
        if let (Foreground::App(app), true) = (&foreground, suggest) {
            let mut recent = listener.recent.lock().unwrap();
            recent.retain(|old| old.exe != app.exe);
            recent.insert(0, app.clone());
            recent.truncate(24);
        }
        listener.last = Some(foreground.clone());
        let _ = listener.sender.send(ForegroundEvent { at, foreground });
    });
}

fn pid(hwnd: HWND) -> u32 {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut id)) };
    id
}

fn image(id: u32) -> Option<PathBuf> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()? };
    let mut buffer = vec![0; 32768];
    let mut size = buffer.len() as u32;
    let result = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        )
    };
    let _ = unsafe { CloseHandle(process) };
    result.ok()?;
    Some(OsString::from_wide(buffer.get(..size as usize)?).into())
}

fn exe(path: &Path) -> Option<String> {
    Some(path.file_name()?.to_str()?.to_lowercase())
}

fn rigsy(exe: &str) -> bool {
    matches!(exe, "rigsy.exe" | "rigsy-gui.exe")
}

fn in_windows(path: &Path, system: &Path) -> bool {
    !system.as_os_str().is_empty()
        && Path::new(&path.to_string_lossy().to_lowercase()).starts_with(system)
}

fn classify(hwnd: HWND, system: &Path) -> (Foreground, bool) {
    let id = pid(hwnd);
    if id == std::process::id() {
        return (Foreground::Rigsy, false);
    }
    let Some(mut path) = image(id) else {
        return (Foreground::Unknown, false);
    };
    let Some(mut name) = exe(&path) else {
        return (Foreground::Unknown, false);
    };
    if name == "applicationframehost.exe" && in_windows(&path, system) {
        let Some(child) = frame_app(hwnd, id) else {
            return (Foreground::Unknown, false);
        };
        path = child;
        let Some(child_name) = exe(&path) else {
            return (Foreground::Unknown, false);
        };
        name = child_name;
    }
    let system_app = in_windows(&path, system);
    if rigsy(&name) {
        return (Foreground::Rigsy, false);
    }
    let game_bar = matches!(name.as_str(), "gamebar.exe" | "gamebarftserver.exe"
        | "gamebarpresencewriter.exe")
        && (system_app || path.ancestors().any(|part| part.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.to_ascii_lowercase().starts_with("microsoft.xboxgamingoverlay_"))));
    if game_bar || system_app && shell_overlay(hwnd, &name) {
        return (Foreground::Overlay, false);
    }
    let display = version::description(&path).unwrap_or_else(|| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    let suggest = !system_app && super::suggestible(&name);
    (Foreground::App(AppInfo::new(name, display)), suggest)
}

fn shell_overlay(hwnd: HWND, exe: &str) -> bool {
    if matches!(
        exe,
        "shellexperiencehost.exe"
            | "shellhost.exe"
            | "startmenuexperiencehost.exe"
            | "textinputhost.exe"
            | "searchhost.exe"
            | "searchapp.exe"
            | "lockapp.exe"
            | "sndvol.exe"
    ) {
        return true;
    }
    if !matches!(exe, "explorer.exe" | "dwm.exe") {
        return false;
    }
    let mut class = [0; 128];
    let count = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    let class = String::from_utf16_lossy(class.get(..count).unwrap_or_default());
    matches!(
        class.as_str(),
        "MultitaskingViewFrame"
            | "TaskSwitcherWnd"
            | "XamlExplorerHostIslandWindow"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "TopLevelWindowForOverflowXamlIsland"
            | "Windows.UI.Core.CoreWindow"
            | "NativeHWNDHost"
            | "ForegroundStaging"
            | "AudioFlyout"
    )
}

fn frame_app(hwnd: HWND, host: u32) -> Option<PathBuf> {
    let mut frame = (host, None::<PathBuf>);
    let arg = LPARAM((&mut frame as *mut (u32, Option<PathBuf>)) as isize);
    let _ = unsafe { EnumChildWindows(Some(hwnd), Some(frame_child), arg) };
    frame.1
}

unsafe extern "system" fn frame_child(hwnd: HWND, arg: LPARAM) -> BOOL {
    // EnumChildWindows calls synchronously, while the stack context remains live.
    let (host, found) = unsafe { &mut *(arg.0 as *mut (u32, Option<PathBuf>)) };
    let id = pid(hwnd);
    if id != *host && unsafe { IsWindowVisible(hwnd) }.as_bool() {
        *found = image(id);
    }
    BOOL::from(found.is_none())
}

struct Visible<'a> {
    system: &'a Path,
    seen: BTreeSet<String>,
    apps: Vec<AppInfo>,
}

impl Visible<'_> {
    fn include_background(&mut self) {
        let _ = crate::process_snapshot::visit(|id, exe| {
            let name = exe.to_lowercase();
            if super::suggestible(&name) && !self.seen.contains(&name) {
                if let Some(path) = image(id).filter(|path| !in_windows(path, self.system)) {
                    let display = version::description(&path).unwrap_or_else(|| exe.into());
                    self.seen.insert(name.clone());
                    self.apps.push(AppInfo::new(name, display));
                }
            }
            false
        });
    }
}

unsafe extern "system" fn visible_window(hwnd: HWND, arg: LPARAM) -> BOOL {
    // EnumWindows calls synchronously, while the stack context remains live.
    let visible = unsafe { &mut *(arg.0 as *mut Visible<'_>) };
    if is_visible(hwnd) {
        if let (Foreground::App(app), true) = classify(hwnd, visible.system) {
            if visible.seen.insert(app.exe.clone()) {
                visible.apps.push(app);
            }
        }
    }
    BOOL(1)
}

fn is_visible(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        IsWindowVisible(hwnd).as_bool()
            && (DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4)
                .is_err()
                || cloaked == 0)
    }
}
