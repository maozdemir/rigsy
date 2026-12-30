use rigsy_core::updater::{check, cleanup, download, Http, Installer, Release};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs,
    io::{self, Cursor, Read, Seek, SeekFrom},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

const API: &str = "https://api.github.com/repos/maozdemir/rigsy/releases/latest";
const MSI: &str = "https://github.com/maozdemir/rigsy/releases/download/v2.0.0/rigsy-2.0.0-x64.msi";
const PAGE: &str = "https://github.com/maozdemir/rigsy/releases/tag/v2.0.0";
const PAYLOAD: &[u8] = b"installer";

fn metadata() -> Value {
    let digest: String = Sha256::digest(PAYLOAD).iter().map(|b| format!("{b:02x}")).collect();
    json!({
        "tag_name": "v2.0.0", "draft": false, "prerelease": false,
        "html_url": "https://example.invalid/untrusted",
        "assets": [{
            "name": "rigsy-2.0.0-x64.msi", "size": PAYLOAD.len(),
            "digest": format!("sha256:{digest}"),
            "browser_download_url": MSI
        }]
    })
}

struct FakeHttp {
    metadata: Value,
    payload: &'static [u8],
    downloads: Cell<usize>,
}

impl FakeHttp {
    fn new(metadata: Value) -> Self {
        Self { metadata, payload: PAYLOAD, downloads: Cell::new(0) }
    }

    fn check(&self) -> io::Result<Option<Release>> {
        check(self, "1.0.0")
    }
}

impl Http for FakeHttp {
    fn get(&self, url: &str, timeout: Duration) -> io::Result<Box<dyn Read>> {
        match url {
            API => {
                assert_eq!(timeout, Duration::from_secs(15));
                Ok(Box::new(Cursor::new(self.metadata.to_string().into_bytes())))
            }
            MSI => {
                assert_eq!(timeout, Duration::from_secs(600));
                self.downloads.set(self.downloads.get() + 1);
                Ok(Box::new(Cursor::new(self.payload)))
            }
            _ => panic!("unexpected URL {url}"),
        }
    }
}

#[test]
fn compares_strict_semver_and_ignores_unreleased_versions() {
    for tag in ["v0.9.0", "v1.0.0", "v1.0.0+build", "v2.0.0-rc.1"] {
        let mut data = metadata();
        data["tag_name"] = json!(tag);
        assert!(FakeHttp::new(data).check().unwrap().is_none(), "{tag}");
    }
    for tag in ["garbage", "2.0.0", "v2.0", "v02.0.0", "v2.0.0 "] {
        let mut data = metadata();
        data["tag_name"] = json!(tag);
        assert!(FakeHttp::new(data).check().is_err(), "{tag}");
    }
    for flag in ["draft", "prerelease"] {
        let mut data = metadata();
        data[flag] = json!(true);
        assert!(FakeHttp::new(data).check().unwrap().is_none(), "{flag}");
    }
    let http = FakeHttp::new(metadata());
    let release = http.check().unwrap().unwrap();
    assert_eq!(release.version.to_string(), "2.0.0");
    assert_eq!(release.page(), PAGE);
    assert!(release.asset.is_some());
    assert_eq!(http.downloads.get(), 0);
}

#[test]
fn rejects_bad_or_missing_asset_fields_but_keeps_the_release_link() {
    for (field, value) in [
        ("name", json!("rigsy-2.0.0-arm64.msi")),
        ("size", json!(0)),
        ("size", json!(100 * 1024 * 1024 + 1)),
        ("size", json!(1.5)),
        ("digest", json!("sha256:abc")),
        ("digest", json!(format!("sha256:{}", "g".repeat(64)))),
        ("digest", json!(format!("sha512:{}", "0".repeat(64)))),
        ("browser_download_url", json!(format!("{MSI}?token=none"))),
        ("browser_download_url", json!(MSI.replace("https", "http"))),
    ] {
        let mut data = metadata();
        data["assets"][0][field] = value;
        let release = FakeHttp::new(data).check().unwrap().unwrap();
        assert!(release.asset.is_none(), "{field}");
        assert_eq!(release.page(), PAGE);
    }
    for field in ["name", "size", "digest", "browser_download_url"] {
        let mut data = metadata();
        data["assets"][0].as_object_mut().unwrap().remove(field);
        assert!(FakeHttp::new(data).check().unwrap().unwrap().asset.is_none());
    }
    let mut data = metadata();
    data["assets"] = Value::Null;
    assert!(FakeHttp::new(data).check().unwrap().unwrap().asset.is_none());
}

#[test]
fn rejects_oversize_release_metadata() {
    let mut data = metadata();
    data["body"] = json!("a".repeat(1024 * 1024));
    assert!(FakeHttp::new(data).check().is_err());
}

#[test]
fn removes_overruns_short_downloads_and_wrong_hashes() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    for (payload, message) in [
        (b"installer extra".as_slice(), "The file was a different size than expected."),
        (b"short".as_slice(), "The file was a different size than expected."),
        (b"bad bytes".as_slice(), "The file did not match its checksum."),
    ] {
        let mut http = FakeHttp::new(metadata());
        http.payload = payload;
        let asset = http.check().unwrap().unwrap().asset.unwrap();
        let mut largest = 0;
        let error = download(&http, &asset, dir.path(), &AtomicBool::new(false), |n| {
            largest = largest.max(n);
        })
        .err()
        .unwrap();
        assert_eq!(error.to_string(), message);
        assert!(largest <= PAYLOAD.len() as u64);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn cancelling_a_download_removes_its_file() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let http = FakeHttp::new(metadata());
    let asset = http.check().unwrap().unwrap().asset.unwrap();
    let cancel = AtomicBool::new(true);
    assert_eq!(
        download(&http, &asset, dir.path(), &cancel, |_| {}).err().unwrap().kind(),
        io::ErrorKind::Interrupted,
    );
    assert_eq!(http.downloads.get(), 0);
    cancel.store(false, Ordering::Relaxed);
    assert_eq!(
        download(&http, &asset, dir.path(), &cancel, |_| cancel.store(true, Ordering::Relaxed))
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::Interrupted,
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

struct FakeInstaller<'a>(&'a Cell<usize>, bool);

impl Installer for FakeInstaller<'_> {
    fn start(&self, path: &Path, mut locked: &fs::File) -> io::Result<()> {
        self.0.set(self.0.get() + 1);
        locked.seek(SeekFrom::Start(0))?;
        let mut bytes = Vec::new();
        locked.read_to_end(&mut bytes)?;
        assert_eq!(bytes, PAYLOAD);
        assert!(path.is_file());
        #[cfg(windows)]
        {
            assert!(fs::OpenOptions::new().write(true).open(path).is_err());
            assert!(fs::remove_file(path).is_err());
        }
        if self.1 {
            Ok(())
        } else {
            Err(io::Error::other("can't start"))
        }
    }
}

#[test]
fn launch_holds_the_verified_file_and_cleanup_only_removes_our_files() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let http = FakeHttp::new(metadata());
    let asset = http.check().unwrap().unwrap().asset.unwrap();
    let calls = Cell::new(0);
    let stage = || download(&http, &asset, dir.path(), &AtomicBool::new(false), |_| {}).unwrap();
    let verified = stage();
    assert_eq!(calls.get(), 0);
    assert!(verified.start(&FakeInstaller(&calls, false)).is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    let verified = stage();
    assert_eq!(calls.get(), 1);
    #[cfg(windows)]
    {
        cleanup(dir.path());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
    verified.start(&FakeInstaller(&calls, true)).unwrap();
    assert_eq!(calls.get(), 2);
    fs::write(dir.path().join("rigsy-2.0.0-x64.msi"), "").unwrap();
    fs::write(dir.path().join("rigsy-update-0000000000000000000000000000000z.msi"), "").unwrap();
    fs::create_dir(dir.path().join("rigsy-update-00000000000000000000000000000000.msi")).unwrap();
    cleanup(dir.path());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
}
