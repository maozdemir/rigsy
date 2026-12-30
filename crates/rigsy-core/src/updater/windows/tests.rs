use super::*;
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use windows::Win32::{
    Foundation::{GetHandleInformation, WAIT_OBJECT_0},
    Storage::FileSystem::FILE_SHARE_READ,
    System::Threading::{CreateEventW, GetExitCodeProcess, SetEvent, WaitForSingleObject},
};

#[test]
fn passes_the_msi_path_as_one_argument_without_a_shell() {
    let path = Path::new(r"C:\A & B (local)\%updates%\a file.msi");
    let args = r#"/i "C:\A & B (local)\%updates%\a file.msi" /passive /norestart"#;
    assert_eq!(installer_args(path, false), args);
    assert_eq!(installer_args(path, true), format!("{args} RIGSY_RELAUNCH=1").as_str());
}

#[test]
fn converts_only_normal_drive_and_unc_paths() {
    let convert = |name: &str| normal_path(&name.encode_utf16().collect::<Vec<_>>());
    assert_eq!(convert(r"\\?\C:\a b\file.msi").unwrap(), Path::new(r"C:\a b\file.msi"));
    assert_eq!(
        convert(r"\\?\UNC\server\share\a b\file.msi").unwrap(),
        Path::new(r"\\server\share\a b\file.msi"),
    );
    for path in [r"\\?\Volume{guid}\file.msi", r"\\?\C:\a.\file.msi", r"\\?\C:\..\file.msi"] {
        assert!(convert(path).is_none(), "{path}");
    }
}

#[test]
fn the_child_holds_the_lock_after_the_parent_drops_it() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = dir.path().join("locked & verified.msi");
    let renamed = dir.path().join("renamed.msi");
    fs::write(&path, b"fixture").unwrap();
    let locked = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(&path).unwrap();
    assert_eq!(final_path(&locked).unwrap(), normal_path(
        &fs::canonicalize(&path).unwrap().as_os_str().encode_wide().collect::<Vec<_>>()
    ).unwrap());

    let event_name = format!(r"Local\RigsyUpdaterTest-{}", std::process::id());
    let wide_name: Vec<_> = event_name.encode_utf16().chain([0]).collect();
    let event = unsafe {
        OwnedHandle::from_raw_handle(CreateEventW(None, true, false, PCWSTR(wide_name.as_ptr())).unwrap().0)
    };
    let exe = system_dir().unwrap().join(r"WindowsPowerShell\v1.0\powershell.exe");
    let args = format!(
        r#"-NoProfile -NonInteractive -Command "if ([Threading.EventWaitHandle]::OpenExisting('{event_name}').WaitOne(15000)) {{ exit 0 }}; exit 1""#
    );
    let child = spawn_locked(&exe, OsStr::new(&args), &locked).unwrap();
    drop(locked);
    let write = fs::write(&path, b"blocked");
    let rename = fs::rename(&path, &renamed);
    let delete = fs::remove_file(&path);
    unsafe { SetEvent(HANDLE(event.as_raw_handle())) }.unwrap();
    assert_eq!(unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), 20000) }, WAIT_OBJECT_0);
    let mut status = 0;
    unsafe { GetExitCodeProcess(HANDLE(child.as_raw_handle()), &mut status) }.unwrap();
    assert_eq!(status, 0);
    assert!(write.is_err(), "the child allowed a write");
    assert!(rename.is_err(), "the child allowed a rename");
    assert!(delete.is_err(), "the child allowed a deletion");
    fs::write(&path, b"released").unwrap();
    fs::rename(&path, &renamed).unwrap();
    fs::remove_file(&renamed).unwrap();
}

#[test]
fn a_spawn_failure_clears_the_inherit_flag() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = dir.path().join("file.msi");
    fs::write(&path, b"fixture").unwrap();
    let file = File::open(path).unwrap();
    assert!(spawn_locked(&dir.path().join("missing.exe"), OsStr::new(""), &file).is_err());
    let mut flags = 0;
    unsafe { GetHandleInformation(HANDLE(file.as_raw_handle()), &mut flags) }.unwrap();
    assert_eq!(flags & HANDLE_FLAG_INHERIT.0, 0);
}
