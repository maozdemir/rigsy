use std::{
    env, fs, io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

use windows::{
    core::{Result as WinResult, PCWSTR, PWSTR},
    Win32::{
        Foundation::{
            CloseHandle, HANDLE, WAIT_OBJECT_0,
            WAIT_TIMEOUT,
        },
        System::{
            JobObjects::{
                CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            },
            Threading::{
                CreateProcessW, DeleteProcThreadAttributeList, InitializeProcThreadAttributeList,
                UpdateProcThreadAttribute, WaitForSingleObject, CREATE_NO_WINDOW,
                CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT,
                LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_JOB_LIST,
                STARTUPINFOEXW,
            },
        },
    },
};

use super::{
    check_shutdown, endpoint, find, link::Link, Child, DefaultAudio, Endpoints, Launcher, Transport,
    POLL,
};

const REQ: std::ops::Range<u16> = 2245..2250;
const SUB: std::ops::Range<u16> = 2251..2255;

pub struct Windows {
    exe: Option<PathBuf>,
    discovery: Option<endpoint::Discovery>,
}

impl Windows {
    pub fn new(worker: bool) -> Self {
        let exe = find::engine();
        let discovery = if worker && exe.is_some() {
            endpoint::Discovery::new().ok()
        } else {
            None
        };
        Self { exe, discovery }
    }

    #[cfg(test)]
    pub(super) fn without_install() -> Self {
        Self { exe: None, discovery: None }
    }

    fn discovery(&mut self) -> Result<&mut endpoint::Discovery, String> {
        if self.discovery.is_none() {
            self.discovery = Some(endpoint::Discovery::new()
                .map_err(|e| format!("Can't list Windows audio devices. {e}"))?);
        }
        self.discovery.as_mut().ok_or_else(|| "Can't list Windows audio devices.".into())
    }
}

fn engine_dir(app: &str) -> Option<PathBuf> {
    Some(directories::ProjectDirs::from("", "", app)?.data_local_dir().join("engine"))
}

impl Launcher for Windows {
    fn available(&self) -> Result<(), String> {
        self.exe
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| "Install NGENUITY to use the sound engine (it can stay closed).".into())
    }

    fn in_use(&self) -> Result<bool, String> {
        another_engine(None)
    }

    fn endpoints(&mut self) -> Result<Endpoints, String> {
        self.discovery()?.discover().map_err(|e| format!("Can't list Windows audio devices. {e}"))
    }

    fn audio_journal(&self) -> Option<PathBuf> {
        Some(engine_dir("rigsy")?.join("output.toml"))
    }

    fn legacy_audio_journal(&self) -> Option<PathBuf> {
        Some(engine_dir("halyard")?.join("output.toml"))
    }

    fn default_audio(&mut self) -> Result<&mut dyn DefaultAudio, String> {
        Ok(self.discovery()?)
    }

    fn launch(&mut self) -> Result<Box<dyn Child>, String> {
        let exe = self
            .exe
            .as_ref()
            .ok_or("The installed sound engine was not found.")?;
        let dir = engine_dir("rigsy").ok_or("Can't find Rigsy's local data folder.")?;
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Can't create the sound engine log folder. {e}"))?;
        let child = start(exe, "2245 2250 2251 2255", Some(&environment(&dir)))
            .map_err(|e| format!("Can't launch the sound engine. {e}"))?;
        Ok(Box::new(child))
    }
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // These handles are owned by Rigsy and never inherited.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct Attributes {
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
    _storage: Vec<usize>,
}

impl Attributes {
    fn new() -> WinResult<Self> {
        let mut len = 0;
        // The first call reports the required size without initializing a list.
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut len) };
        let mut storage = vec![0usize; len.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_mut_ptr().cast());
        unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &mut len)? };
        Ok(Self {
            list,
            _storage: storage,
        })
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.list) };
    }
}

struct OwnedChild {
    process: Handle,
    pid: u32,
    job: Option<Handle>,
}

fn start(exe: &Path, args: &str, env: Option<&[u16]>) -> WinResult<OwnedChild> {
    let exe_w: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    let cwd: Vec<_> = exe
        .parent()
        .unwrap_or(exe)
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let mut command: Vec<_> = [b'"' as u16]
        .into_iter()
        .chain(exe.as_os_str().encode_wide())
        .chain("\" ".encode_utf16())
        .chain(args.encode_utf16())
        .chain([0])
        .collect();

    let job = Handle(unsafe { CreateJobObjectW(None, PCWSTR::null())? });
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            ptr::from_ref(&limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )?;
    }
    let attrs = Attributes::new()?;
    let mut info = PROCESS_INFORMATION::default();
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.lpAttributeList = attrs.list;
    // Attach at creation so the process is owned even if Rigsy exits during launch.
    unsafe {
        UpdateProcThreadAttribute(
            attrs.list,
            0,
            PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
            Some(ptr::from_ref(&job.0).cast()),
            size_of::<HANDLE>(),
            None,
            None,
        )?;
        CreateProcessW(
            PCWSTR(exe_w.as_ptr()),
            Some(PWSTR(command.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            env.map(|env| env.as_ptr().cast()),
            PCWSTR(cwd.as_ptr()),
            &startup.StartupInfo,
            &mut info,
        )?;
    }
    let _thread = Handle(info.hThread);
    Ok(OwnedChild {
        process: Handle(info.hProcess),
        pid: info.dwProcessId,
        job: Some(job),
    })
}

#[test]
fn finish_reaps_a_running_owned_child() {
    let exe = PathBuf::from(env::var_os("SystemRoot").unwrap()).join("System32/cmd.exe");
    let mut child = start(&exe, "/d /c ping.exe -n 30 127.0.0.1", None).unwrap();
    assert!(!child.exited().unwrap());
    child.finish(&AtomicBool::new(true));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !child.exited().unwrap() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(child.exited().unwrap());
}

fn environment(app_data: &Path) -> Vec<u16> {
    let mut vars: Vec<_> = env::vars_os()
        .filter(|(k, _)| !k.eq_ignore_ascii_case("APP_DATA_ROOT"))
        .collect();
    vars.push(("APP_DATA_ROOT".into(), app_data.as_os_str().into()));
    vars.sort_by_cached_key(|(k, _)| k.to_string_lossy().to_uppercase());
    vars.iter()
        .flat_map(|(k, v)| {
            k.encode_wide()
                .chain([b'=' as u16])
                .chain(v.encode_wide())
                .chain([0])
        })
        .chain([0])
        .collect()
}

impl Child for OwnedChild {
    fn connect(&mut self, shutdown: &AtomicBool) -> Result<Box<dyn Transport>, String> {
        for _ in 0..3 {
            let until = Instant::now() + POLL;
            while Instant::now() < until {
                check_shutdown(shutdown).map_err(|e| e.to_string())?;
                match unsafe { WaitForSingleObject(self.process.0, 200) } {
                    WAIT_OBJECT_0 => return Err("Sound engine exited during startup.".into()),
                    WAIT_TIMEOUT => {}
                    _ => {
                        return Err(format!(
                            "Can't wait for the sound engine. {}",
                            io::Error::last_os_error()
                        ))
                    }
                }
            }
            check_shutdown(shutdown).map_err(|e| e.to_string())?;
            let ports = listeners()?;
            let mine = |l: &&Listener| l.ipv4 && l.pid == self.pid;
            let req = ports.iter().filter(mine).find(|l| REQ.contains(&l.port));
            let sub = ports.iter().filter(mine).find(|l| SUB.contains(&l.port));
            if let (Some(req), Some(sub)) = (req, sub) {
                let mut check = || {
                    check_shutdown(shutdown)?;
                    if self.exited().map_err(io::Error::other)? {
                        return Err(io::Error::other("Sound engine exited during startup."));
                    }
                    Ok(())
                };
                let addr = |port| (std::net::Ipv4Addr::LOCALHOST, port).into();
                return Ok(Box::new(Link::connect(
                    addr(req.port),
                    addr(sub.port),
                    &mut check,
                )?));
            }
        }
        Err("Sound engine did not open its sockets.".into())
    }

    fn competing(&self) -> Result<bool, String> {
        another_engine(Some(self.pid))
    }

    fn exited(&mut self) -> Result<bool, String> {
        match unsafe { WaitForSingleObject(self.process.0, 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(format!(
                "Can't check the sound engine process. {}",
                io::Error::last_os_error()
            )),
        }
    }

    fn finish(&mut self, shutdown: &AtomicBool) {
        let started = Instant::now();
        loop {
            let grace = if check_shutdown(shutdown).is_err() {
                500
            } else {
                2000
            };
            let remaining = Duration::from_millis(grace).saturating_sub(started.elapsed());
            if remaining.is_zero()
                || unsafe {
                    WaitForSingleObject(self.process.0, remaining.as_millis().clamp(1, 50) as u32)
                } != WAIT_TIMEOUT
            {
                break;
            }
        }
        // Closing the private job ends any processes still in it. Reap the child
        // before another start can mistake its process or listeners for a foreign engine.
        self.job = None;
        let reap_ms = if check_shutdown(shutdown).is_err() {
            1500
        } else {
            2000
        };
        unsafe { WaitForSingleObject(self.process.0, reap_ms) };
    }
}

fn another_engine(ours: Option<u32>) -> Result<bool, String> {
    if engine_exists(ours).map_err(|e| format!("Can't check for a running sound engine. {e}"))? {
        return Ok(true);
    }
    Ok(listeners()?
        .iter()
        .any(|l| Some(l.pid) != ours && REQ.contains(&l.port)))
}

fn engine_exists(ours: Option<u32>) -> WinResult<bool> {
    crate::process_snapshot::visit(|pid, name| {
        Some(pid) != ours && name.eq_ignore_ascii_case(find::EXE)
    })
}

mod listeners;
use listeners::{listeners, Listener};
