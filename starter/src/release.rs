//! What was released: versions, their notes and the package for this system.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::Read;
use std::time::Duration;
use ureq::Agent;

const API: &str = "https://api.github.com/repos/xojltoh/parkan-I-ressurected/releases?per_page=10";
const DOWNLOADS: &str = "https://github.com/xojltoh/parkan-I-ressurected/releases/download/";
pub const PAGE: &str = "https://github.com/xojltoh/parkan-I-ressurected/releases";
const SUMS: &str = "SHA256SUMS.txt";
const MOST_TEXT: u64 = 2 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    /// Of this program.
    pub fn own() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION"))
            .expect("the version of the workspace has three parts")
    }

    /// `1.2.3` or `v1.2.3`; anything else is not for everybody.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
        let mut next = || {
            let part = parts.next()?;
            let is_number = part.bytes().all(|byte| byte.is_ascii_digit());
            // Written in one way only, as it is the name of a folder too.
            (is_number && (part == "0" || !part.starts_with('0'))).then(|| part.parse().ok())?
        };
        let version = Self([next()?, next()?, next()?]);
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
}

/// What to download for a version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub version: Version,
    name: String,
    url: String,
    sums: String,
    pub size: u64,
}

impl Release {
    pub fn version(&self) -> Option<Version> {
        Version::parse(&self.tag_name).filter(|_| !self.draft && !self.prerelease)
    }

    fn package(&self, name: &str) -> Option<Package> {
        let asset = |name: &str| self.assets.iter().find(|asset| asset.name == name);
        let (package, sums) = (asset(name)?, asset(SUMS)?);
        Some(Package {
            version: self.version()?,
            name: name.to_owned(),
            url: package.browser_download_url.clone(),
            sums: sums.browser_download_url.clone(),
            size: package.size,
        })
    }
}

/// The package that brings something newer than a version to this system.
pub fn newer(releases: &[Release], than: Version) -> Option<Package> {
    let name = format!("parkan-{}-{}.zip", std::env::consts::OS, std::env::consts::ARCH);
    let packages = releases.iter().filter_map(|release| release.package(&name));
    packages.filter(|package| package.version > than).max_by_key(|package| package.version)
}

/// Where releases come from.
pub struct Source {
    agent: Agent,
    api: String,
    downloads: String,
}

impl Source {
    pub fn github() -> Self {
        Self::new(API, DOWNLOADS, true)
    }

    fn new(api: &str, downloads: &str, is_secure: bool) -> Self {
        let config = Agent::config_builder()
            .https_only(is_secure)
            .user_agent("parkan-launcher")
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            // Of a whole package too, so that a dead line does not last forever.
            .timeout_recv_body(Some(Duration::from_mins(30)));
        Self { agent: config.build().into(), api: api.to_owned(), downloads: downloads.to_owned() }
    }

    #[cfg(test)]
    pub fn local(address: &str) -> Self {
        Self::new(&format!("{address}/releases"), &format!("{address}/files/"), false)
    }

    /// The last releases for everybody, the newest first.
    pub fn releases(&self) -> Result<Vec<Release>> {
        let text = self.text(&self.api)?;
        let mut releases: Vec<Release> =
            serde_json::from_str(&text).context("the list of releases is damaged")?;
        releases.retain(|release| release.version().is_some());
        releases.sort_by_key(|release| std::cmp::Reverse(release.version()));
        Ok(releases)
    }

    /// The checksum a package has to have.
    pub fn checksum(&self, package: &Package) -> Result<String> {
        self.check(&package.sums)?;
        let sums = self.text(&package.sums)?;
        checksum(&sums, &package.name)
            .with_context(|| format!("no checksum of {} in {SUMS}", package.name))
    }

    pub fn open(&self, package: &Package) -> Result<impl Read + use<>> {
        self.check(&package.url)?;
        let response = self.agent.get(&package.url).call().context("download")?;
        Ok(response.into_body().into_reader())
    }

    /// The list only names files of the same project.
    fn check(&self, url: &str) -> Result<()> {
        ensure!(url.starts_with(&self.downloads), "{url} is not a file of this project");
        Ok(())
    }

    fn text(&self, url: &str) -> Result<String> {
        let mut response = self.agent.get(url).call().with_context(|| format!("read {url}"))?;
        let body = response.body_mut().with_config().limit(MOST_TEXT);
        body.read_to_string().with_context(|| format!("read {url}"))
    }
}

/// Lines of `sha256sum`: the sum, then the name, with a star if binary.
fn checksum(sums: &str, name: &str) -> Option<String> {
    let mut lines = sums.lines().filter_map(|line| line.split_once(' '));
    let (sum, _) = lines.find(|(_, file)| file.trim_start_matches([' ', '*']) == name)?;
    let is_sum = sum.len() == 64 && sum.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_sum.then(|| sum.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_by_number() {
        let version = |text| Version::parse(text);
        assert!(version("v0.10.0") > version("0.9.12"));
        assert_eq!(version("v1.2.3").unwrap().to_string(), "1.2.3");
        for bad in ["1.2", "1.2.3.4", "1.2.3-beta", "v1..3", "", "1.2.+3", "1.02.3", "../1"] {
            assert_eq!(version(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_what_everybody_can_use_is_offered() -> Result<()> {
        let ours = format!("parkan-{}-{}.zip", std::env::consts::OS, std::env::consts::ARCH);
        let release = |tag: &str, package: &str, is_trial: bool| -> Result<Release> {
            let file = |name: &str| serde_json::json!({ "name": name, "size": 5, "browser_download_url": name });
            Ok(serde_json::from_value(serde_json::json!({
                "tag_name": tag, "prerelease": is_trial, "assets": [file(package), file(SUMS)],
            }))?)
        };
        let releases = [
            release("v0.2.0", &ours, false)?,
            release("v0.3.0", &ours, false)?,
            release("v0.4.0", "parkan-amiga.zip", false)?,
            release("v0.5.0", &ours, true)?,
        ];
        let offer = newer(&releases, Version([0, 1, 0])).context("nothing")?;
        assert_eq!(offer.version, Version([0, 3, 0]));
        assert_eq!(newer(&releases, Version([0, 3, 0])), None);
        Ok(())
    }

    #[test]
    fn checksums_are_found_by_name() {
        let sum = "AB".repeat(32);
        let sums = format!("{}  other.zip\n{sum} *a.zip\nshort  b.zip\n", "0".repeat(64));
        assert_eq!(checksum(&sums, "a.zip"), Some(sum.to_lowercase()));
        assert_eq!(checksum(&sums, "b.zip"), None);
        assert_eq!(checksum(&sums, "zip"), None);
    }

    #[test]
    fn files_of_others_are_refused() {
        let source = Source::github();
        assert!(source.check("https://github.com/someone/else/releases/download/v1/a").is_err());
        assert!(source.check(&format!("{DOWNLOADS}v1.0.0/a.zip")).is_ok());
    }
}
