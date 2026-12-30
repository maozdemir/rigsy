//! Release metadata and verified installer staging.

mod download;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use download::cleanup_after_start;
pub use download::{cleanup, download, Installer, Verified};
#[cfg(windows)]
pub use windows::{updates_dir, WindowsInstaller};

use semver::Version;
use serde_json::Value;
use std::{
    io::{self, Read},
    time::Duration,
};

pub const RUNNING: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = "https://github.com/maozdemir/rigsy";
const LATEST: &str = "https://api.github.com/repos/maozdemir/rigsy/releases/latest";
const METADATA_LIMIT: u64 = 1024 * 1024;
const MSI_LIMIT: u64 = 100 * 1024 * 1024;

pub trait Http {
    fn get(&self, url: &str, timeout: Duration) -> io::Result<Box<dyn Read>>;
}

pub struct GitHub;

impl Http for GitHub {
    fn get(&self, url: &str, timeout: Duration) -> io::Result<Box<dyn Read>> {
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .proxy(None)
            .user_agent(concat!("rigsy/", env!("CARGO_PKG_VERSION")))
            .timeout_global(Some(timeout))
            .timeout_per_read(Some(Duration::from_secs(5)))
            .timeout_resolve(Some(Duration::from_secs(5)))
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(10)))
            // The asset endpoint redirects to GitHub's download server.
            .max_redirects(if url == LATEST { 0 } else { 5 })
            .build()
            .new_agent();
        let response = agent.get(url).call().map_err(io::Error::other)?;
        if response.status().as_u16() != 200 {
            return Err(io::Error::other("Unexpected download response."));
        }
        Ok(Box::new(response.into_body().into_reader()))
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Asset {
    url: String,
    size: u64,
    digest: [u8; 32],
}

impl Asset {
    pub fn size(&self) -> u64 {
        self.size
    }
}

pub struct Release {
    pub version: Version,
    pub asset: Option<Asset>,
}

impl Release {
    pub fn page(&self) -> String {
        format!("{REPO}/releases/tag/v{}", self.version)
    }
}

pub fn check(http: &impl Http, running: &str) -> io::Result<Option<Release>> {
    let mut body = http.get(LATEST, Duration::from_secs(15))?;
    let mut bytes = Vec::new();
    (&mut body).take(METADATA_LIMIT).read_to_end(&mut bytes)?;
    if body.read(&mut [0])? != 0 {
        return Err(invalid_release());
    }
    let data: Value = serde_json::from_slice(&bytes)?;
    if data["draft"].as_bool() == Some(true) || data["prerelease"].as_bool() == Some(true) {
        return Ok(None);
    }
    if data["draft"].as_bool() != Some(false) || data["prerelease"].as_bool() != Some(false) {
        return Err(invalid_release());
    }
    let version = data["tag_name"]
        .as_str()
        .and_then(|tag| tag.strip_prefix('v'))
        .and_then(|tag| Version::parse(tag).ok())
        .ok_or_else(invalid_release)?;
    let running = Version::parse(running).map_err(io::Error::other)?;
    if !version.pre.is_empty() || !version.cmp_precedence(&running).is_gt() {
        return Ok(None);
    }

    let asset = data["assets"].as_array().and_then(|assets| installer_asset(&version, assets));
    Ok(Some(Release { version, asset }))
}

fn invalid_release() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid release details.")
}

fn installer_asset(version: &Version, assets: &[Value]) -> Option<Asset> {
    let name = format!("rigsy-{version}-x64.msi");
    let url = format!("{REPO}/releases/download/v{version}/{name}");
    let mut matches = assets.iter().filter(|a| a["name"].as_str() == Some(&name));
    let asset = matches.next()?;
    if matches.next().is_some() || asset["browser_download_url"].as_str()? != url {
        return None;
    }
    let size = asset["size"].as_u64()?;
    if !(1..=MSI_LIMIT).contains(&size) {
        return None;
    }
    let hex = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    if hex.len() != 64 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut digest = [0; 32];
    for (i, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(Asset { url, size, digest })
}
