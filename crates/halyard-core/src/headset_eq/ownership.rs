pub(crate) trait HubLock {
    type Lease<'a>
    where
        Self: 'a;

    fn try_acquire(&self) -> Result<Option<Self::Lease<'_>>, String>;
}

pub(crate) struct IdleHubLock;

impl HubLock for IdleHubLock {
    type Lease<'a> = ();

    fn try_acquire(&self) -> Result<Option<()>, String> {
        Ok(Some(()))
    }
}

#[cfg(windows)]
mod windows_lock {
    use std::{marker::PhantomData, rc::Rc};
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
            System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
        },
    };

    use super::HubLock;

    pub(crate) struct WindowsHubLock(HANDLE);

    impl WindowsHubLock {
        pub(crate) fn new() -> Result<Self, String> {
            Self::named(r"Local\Halyard.HeadsetEq")
        }

        pub(super) fn named(name: &str) -> Result<Self, String> {
            let name: Vec<_> = name.encode_utf16().chain([0]).collect();
            unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
                .map(Self)
                .map_err(|why| format!("Can't open Halyard's headset hub mutex. {why}"))
        }
    }

    impl Drop for WindowsHubLock {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    pub(crate) struct Lease<'a> {
        lock: &'a WindowsHubLock,
        // Windows requires the owning thread to release the mutex.
        _thread: PhantomData<Rc<()>>,
    }

    impl Drop for Lease<'_> {
        fn drop(&mut self) {
            unsafe {
                let _ = ReleaseMutex(self.lock.0);
            }
        }
    }

    impl HubLock for WindowsHubLock {
        type Lease<'a> = Lease<'a>;

        fn try_acquire(&self) -> Result<Option<Lease<'_>>, String> {
            match unsafe { WaitForSingleObject(self.0, 0) } {
                WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Some(Lease {
                    lock: self,
                    _thread: PhantomData,
                })),
                WAIT_TIMEOUT => Ok(None),
                _ => Err(format!(
                    "Can't check Halyard's headset hub ownership. {}",
                    windows::core::Error::from_thread()
                )),
            }
        }
    }
}

#[cfg(windows)]
pub(crate) use windows_lock::WindowsHubLock;

#[cfg(all(test, windows))]
mod tests;
