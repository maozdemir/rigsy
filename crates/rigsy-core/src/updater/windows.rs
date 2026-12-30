use super::Installer;
use std::{
    ffi::OsString,
    io,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};
use windows::Win32::System::{SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW};

pub struct WindowsInstaller;

pub fn updates_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "rigsy").map(|dirs| dirs.data_local_dir().join("updates"))
}

impl Installer for WindowsInstaller {
    fn start(&self, path: &Path) -> io::Result<()> {
        let mut dir = vec![0; 32768];
        let len = unsafe { GetSystemDirectoryW(Some(&mut dir)) } as usize;
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        if len >= dir.len() {
            return Err(io::Error::other("The Windows system folder path is too long."));
        }
        let exe = PathBuf::from(OsString::from_wide(&dir[..len])).join("msiexec.exe");
        installer_command(&exe, path).spawn()?;
        // Rigsy still holds the verified read-only handle. Give Windows Installer
        // time to open the MSI. A slow start or permission prompt can outlast
        // this wait. After Rigsy exits its lock cannot protect a later open.
        thread::sleep(Duration::from_secs(3));
        Ok(())
    }
}

fn installer_command(exe: &Path, path: &Path) -> Command {
    let mut command = Command::new(exe);
    command.arg("/i").arg(path).args(["/passive", "RIGSY_RELAUNCH=1"]).creation_flags(CREATE_NO_WINDOW.0);
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn passes_the_msi_path_as_one_argument_without_a_shell() {
        let exe = Path::new(r"C:\Windows\System32\msiexec.exe");
        let path = Path::new(r"C:\A & B (local)\%updates%\a file.msi");
        let command = installer_command(exe, path);
        assert_eq!(command.get_program(), exe.as_os_str());
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [OsStr::new("/i"), path.as_os_str(), OsStr::new("/passive"), OsStr::new("RIGSY_RELAUNCH=1")],
        );
    }
}
