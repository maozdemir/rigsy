use super::{Asset, Http};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[cfg(windows)]
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
#[cfg(windows)]
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};

const PREFIX: &str = "rigsy-update-";
const SUFFIX: &str = ".msi";
static NEXT_FILE: AtomicU32 = AtomicU32::new(0);

struct Staged {
    path: PathBuf,
    keep: bool,
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub trait Installer {
    fn start(&self, path: &Path, locked: &File) -> io::Result<()>;
}

pub struct Verified {
    // Drop the lock before attempting to remove the file on error or cancellation.
    locked: File,
    staged: Staged,
}

impl Verified {
    /// Start the installer while the verified file is still locked.
    pub fn start(mut self, installer: &impl Installer) -> io::Result<()> {
        installer.start(&self.staged.path, &self.locked)?;
        self.staged.keep = true;
        Ok(())
    }
}

pub fn download(
    http: &impl Http,
    asset: &Asset,
    dir: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(u64),
) -> io::Result<Verified> {
    check_cancel(cancel)?;
    let body = http.get(&asset.url, Duration::from_secs(600))?;
    check_cancel(cancel)?;
    fs::create_dir_all(dir)?;
    let dir = std::path::absolute(dir)?;
    if !fs::symlink_metadata(&dir)?.is_dir() {
        return Err(io::Error::other("Could not open the updates folder."));
    }
    let (staged, writer) = create_file(&dir)?;
    write_body(body, writer, asset.size, cancel, progress)?;

    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    options.share_mode(FILE_SHARE_READ.0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    let mut locked = options.open(&staged.path)?;
    #[cfg(windows)]
    if locked.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "The downloaded file was replaced."));
    }
    let digest = hash_file(&mut locked, asset.size, cancel)?;
    if digest != asset.digest {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "The file did not match its checksum."));
    }
    check_cancel(cancel)?;
    Ok(Verified { locked, staged })
}

fn create_file(dir: &Path) -> io::Result<(Staged, File)> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let pid = std::process::id();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    options.share_mode(0);
    loop {
        let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("{PREFIX}{now:016x}{pid:08x}{id:08x}{SUFFIX}"));
        match options.open(&path) {
            Ok(file) => return Ok((Staged { path, keep: false }, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

fn write_body(
    mut body: impl Read,
    mut file: File,
    size: u64,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> io::Result<()> {
    read_exact_size(&mut body, size, cancel, |buf, total| {
        file.write_all(buf)?;
        progress(total);
        Ok(())
    })?;
    file.flush()
}

fn hash_file(file: &mut File, size: u64, cancel: &AtomicBool) -> io::Result<[u8; 32]> {
    let mut digest = Sha256::new();
    read_exact_size(file, size, cancel, |buf, _| {
        digest.update(buf);
        Ok(())
    })?;
    Ok(digest.finalize().into())
}

fn read_exact_size(
    mut input: impl Read,
    size: u64,
    cancel: &AtomicBool,
    mut consume: impl FnMut(&[u8], u64) -> io::Result<()>,
) -> io::Result<()> {
    let mut buf = [0; 16 * 1024];
    let mut total = 0;
    while total < size {
        check_cancel(cancel)?;
        let limit = (size - total).min(buf.len() as u64) as usize;
        let read = input.read(&mut buf[..limit])?;
        check_cancel(cancel)?;
        if read == 0 {
            return Err(wrong_size());
        }
        total += read as u64;
        consume(&buf[..read], total)?;
    }
    check_cancel(cancel)?;
    let extra = input.read(&mut buf[..1])?;
    check_cancel(cancel)?;
    if extra != 0 {
        return Err(wrong_size());
    }
    Ok(())
}

fn check_cancel(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "Download cancelled."));
    }
    Ok(())
}

fn wrong_size() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "The file was a different size than expected.")
}

pub fn cleanup(dir: &Path) {
    for path in staged_files(dir, None) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(windows)]
pub fn cleanup_after_start(dir: &Path) {
    use std::thread;
    use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;

    // Retry only the original leftovers. This process may start its own download.
    let mut paths = staged_files(dir, Some(std::process::id()));
    let delays = [0, 15, 45, 60, 60];
    for delay in delays {
        if paths.is_empty() {
            break;
        }
        thread::sleep(Duration::from_secs(delay));
        paths.retain(|path| {
            fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
                && fs::remove_file(path)
                    .is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32))
        });
    }
}

fn staged_files(dir: &Path, skip_pid: Option<u32>) -> Vec<PathBuf> {
    if !fs::symlink_metadata(dir).is_ok_and(|metadata| metadata.is_dir()) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut paths = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let id = name.to_str().and_then(|n| n.strip_prefix(PREFIX)?.strip_suffix(SUFFIX));
        if id.is_some_and(|id| {
            id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                && u32::from_str_radix(&id[16..24], 16).ok() != skip_pid
        }) && entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            paths.push(entry.path());
        }
    }
    paths
}
