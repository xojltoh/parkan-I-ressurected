//! Versions beside each other in the user's own folder.
//!
//! Nothing is ever replaced: a new version gets a folder of its own, which has
//! its name only when it is complete. The program the player installed starts
//! the newest one, so that it can stay where it is, also where nobody may write.

use crate::release::{Package, Source, Version};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const MOST_PACKED: u64 = 300 << 20;
const MOST_UNPACKED: u64 = 1 << 30;
/// A folder that is not complete.
const UNFINISHED: &str = "new";

/// This program inside a package.
const PROGRAM: &str = if cfg!(target_os = "macos") {
    "Parkan.app/Contents/MacOS/parkan"
} else if cfg!(windows) {
    "Parkan/parkan.exe"
} else {
    "Parkan/parkan"
};

pub struct Versions {
    folder: PathBuf,
}

impl Versions {
    pub fn new(user: &Path) -> Self {
        Self { folder: user.join("versions") }
    }

    /// The program of the newest version, if it is newer than another.
    pub fn newer(&self, than: Version) -> Option<PathBuf> {
        let newest = self.all().into_iter().max().filter(|&version| version > than)?;
        Some(self.folder.join(newest.to_string()).join(PROGRAM))
    }

    fn all(&self) -> Vec<Version> {
        let entries = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let versions = entries.filter_map(|entry| {
            let version = Version::parse(entry.file_name().to_str()?)?;
            entry.path().join(PROGRAM).is_file().then_some(version)
        });
        versions.collect()
    }

    /// Downloads, checks and unpacks a version, and returns its program.
    pub fn install(
        &self,
        source: &Source,
        package: &Package,
        progress: impl FnMut(u64),
    ) -> Result<PathBuf> {
        let folder = &self.folder;
        fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
        let lock = folder.join("lock");
        let lock = File::create(&lock).with_context(|| lock.display().to_string())?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => bail!("another launcher is installing it"),
            Err(TryLockError::Error(error)) => return Err(error).context("lock"),
        }
        let done = folder.join(package.version.to_string());
        if !done.join(PROGRAM).is_file() {
            let new = folder.join(UNFINISHED);
            // What an interrupted installation left.
            remove(&new)?;
            fs::create_dir(&new).with_context(|| new.display().to_string())?;
            let archive = new.join("package.zip");
            download(source, package, &archive, progress)?;
            let unpacked = new.join("files");
            unpack(&archive, &unpacked)?;
            check(&unpacked.join(PROGRAM), package.version)?;
            remove(&done)?;
            fs::rename(&unpacked, &done).with_context(|| done.display().to_string())?;
            remove(&new)?;
        }
        self.clean(package.version);
        Ok(done.join(PROGRAM))
    }

    /// Keeps the last two versions, and the one that is running. Others may
    /// be in use as well, and go another time then.
    fn clean(&self, newest: Version) {
        let mut others = self.all();
        others.retain(|&version| version != newest && version != Version::own());
        others.sort_unstable();
        others.pop();
        for version in others {
            let _ = fs::remove_dir_all(self.folder.join(version.to_string()));
        }
    }
}

fn remove(folder: &Path) -> Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("remove {}", folder.display()))
        }
        _ => Ok(()),
    }
}

fn download(
    source: &Source,
    package: &Package,
    to: &Path,
    mut progress: impl FnMut(u64),
) -> Result<()> {
    ensure!(package.size <= MOST_PACKED, "the package is too big");
    let expected = source.checksum(package)?;
    let mut from = source.open(package)?.take(package.size + 1);
    let mut file = File::create(to).with_context(|| to.display().to_string())?;
    let (mut hash, mut size) = (Sha256::new(), 0);
    let mut buffer = vec![0; 1 << 16];
    loop {
        let count = from.read(&mut buffer).context("the download was interrupted")?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        file.write_all(&buffer[..count]).with_context(|| to.display().to_string())?;
        size += count as u64;
        progress(size);
    }
    ensure!(size == package.size, "the package has another size than announced");
    ensure!(hex::encode(hash.finalize()) == expected, "the package has a wrong checksum");
    file.sync_all().with_context(|| to.display().to_string())
}

/// Only plain files and folders, all of them inside.
fn unpack(archive: &Path, to: &Path) -> Result<()> {
    let file = File::open(archive).with_context(|| archive.display().to_string())?;
    let mut archive = zip::ZipArchive::new(file).context("the package is damaged")?;
    let mut left = MOST_UNPACKED;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).context("the package is damaged")?;
        let name = entry.enclosed_name().context("the package has a file outside of itself")?;
        ensure!(!entry.is_symlink(), "the package has a link: {}", name.display());
        let path = to.join(&name);
        if entry.is_dir() {
            fs::create_dir_all(&path).with_context(|| path.display().to_string())?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| parent.display().to_string())?;
        }
        let is_program = entry.unix_mode().is_some_and(|mode| mode & 0o100 != 0);
        let mut file = File::create_new(&path).with_context(|| path.display().to_string())?;
        let size = io::copy(&mut entry.take(left + 1), &mut file)
            .with_context(|| format!("unpack {}", name.display()))?;
        left = left.checked_sub(size).context("the package is too big inside")?;
        if is_program {
            allow_to_run(&path)?;
        }
        file.sync_all().with_context(|| path.display().to_string())?;
    }
    Ok(())
}

#[cfg(unix)]
fn allow_to_run(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .with_context(|| path.display().to_string())
}

#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "it can fail on other systems")]
fn allow_to_run(_: &Path) -> Result<()> {
    Ok(())
}

/// A version that does not even start here must not take over.
fn check(program: &Path, version: Version) -> Result<()> {
    let mut child = Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("the new version does not start")?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().context("the new version")? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(30) {
            child.kill().context("stop the new version")?;
            child.wait().context("stop the new version")?;
            bail!("the new version does not answer");
        }
        thread::sleep(Duration::from_millis(20));
    };
    let mut answer = String::new();
    child.stdout.context("no answer")?.read_to_string(&mut answer).context("no answer")?;
    ensure!(status.success(), "the new version ended with {status}");
    ensure!(answer.trim() == version.to_string(), "it says it is version {:?}", answer.trim());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::release::newer;
    use std::io::{BufRead, BufReader, Cursor};
    use std::net::TcpListener;
    use zip::write::SimpleFileOptions;

    /// Answers with the same files, whoever asks how often.
    fn serve(package: Vec<u8>, sum: &str, tag: &str) -> Result<Source> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = format!("http://{}", listener.local_addr()?);
        let name = format!("parkan-{}-{}.zip", std::env::consts::OS, std::env::consts::ARCH);
        let asset = |name: &str, size: usize| {
            let url = format!("{address}/files/{name}");
            serde_json::json!({ "name": name, "size": size, "browser_download_url": url })
        };
        let assets = [asset(&name, package.len()), asset("SHA256SUMS.txt", 9)];
        let list = serde_json::json!([{ "tag_name": tag, "body": "News", "assets": assets }]);
        let (list, sums) = (list.to_string().into_bytes(), format!("{sum}  {name}\n").into_bytes());
        thread::spawn(move || -> Result<()> {
            for stream in listener.incoming() {
                let mut stream = stream?;
                let mut lines = BufReader::new(stream.try_clone()?).lines();
                let first = lines.next().context("nothing asked")??;
                for line in lines {
                    if line?.is_empty() {
                        break;
                    }
                }
                let body = match first.split(' ').nth(1) {
                    Some("/releases") => &list,
                    Some(path) if path.ends_with("SUMS.txt") => &sums,
                    _ => &package,
                };
                let head = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length:";
                write!(stream, "{head} {}\r\n\r\n", body.len())?;
                stream.write_all(body)?;
            }
            Ok(())
        });
        Ok(Source::local(&address))
    }

    fn pack(files: &[(&str, &str)]) -> Result<Vec<u8>> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, SimpleFileOptions::default().unix_permissions(0o755))?;
            zip.write_all(text.as_bytes())?;
        }
        Ok(zip.finish()?.into_inner())
    }

    fn install(versions: &Versions, package: Vec<u8>, sum: Option<&str>) -> Result<PathBuf> {
        let right = hex::encode(Sha256::digest(&package));
        let source = serve(package, sum.unwrap_or(&right), "v9.0.0")?;
        let package = newer(&source.releases()?, Version::own()).context("no package")?;
        let mut last = 0;
        let program = versions.install(&source, &package, |size| last = size)?;
        assert_eq!(last, package.size);
        Ok(program)
    }

    /// A program for a test: a script, so not on Windows.
    #[cfg(unix)]
    #[test]
    fn a_new_version_is_installed_beside_the_old_ones() -> Result<()> {
        let user = tempfile::tempdir()?;
        let versions = Versions::new(user.path());
        for old in ["6.0.0", "7.0.0", "8.0.0"] {
            let program = versions.folder.join(old).join(PROGRAM);
            fs::create_dir_all(program.parent().context("no folder")?)?;
            fs::write(program, "")?;
        }
        // Left by an installation that was killed.
        fs::create_dir_all(versions.folder.join(UNFINISHED).join("files/x"))?;
        let script = "#!/bin/sh\necho 9.0.0\n";
        let program = install(&versions, pack(&[(PROGRAM, script)])?, None)?;
        assert_eq!(fs::read_to_string(&program)?, script);
        assert_eq!(versions.newer(Version::own()), Some(program));
        assert_eq!(versions.newer(Version::parse("9.0.0").context("no version")?), None);
        let mut left = versions.all();
        left.sort_unstable();
        assert_eq!(left.iter().map(ToString::to_string).collect::<Vec<_>>(), ["8.0.0", "9.0.0"]);
        assert!(!versions.folder.join(UNFINISHED).exists());
        Ok(())
    }

    #[test]
    fn a_damaged_package_changes_nothing() -> Result<()> {
        let user = tempfile::tempdir()?;
        let versions = Versions::new(user.path());
        let fails = |package: Vec<u8>, sum: Option<&str>, reason: &str| {
            let error = format!("{:#}", install(&versions, package, sum).unwrap_err());
            assert!(error.contains(reason), "{error}");
            assert_eq!(versions.newer(Version::own()), None);
        };
        let good = pack(&[(PROGRAM, "#!/bin/sh\necho 9.0.0\n")])?;
        fails(good, Some(&"0".repeat(64)), "wrong checksum");
        fails(b"no archive".to_vec(), None, "damaged");
        fails(pack(&[("../outside", "")])?, None, "outside");
        assert!(!versions.folder.join("outside").exists());
        fails(pack(&[(PROGRAM, "#!/bin/sh\nexit 1\n")])?, None, "new version");
        fails(pack(&[("readme", "")])?, None, "does not start");
        Ok(())
    }

    /// The package of this system, as it is about to be released.
    #[test]
    #[ignore = "needs a package in PACKAGE"]
    fn a_real_package_is_installed() -> Result<()> {
        let package = fs::read(std::env::var_os("PACKAGE").context("PACKAGE is not set")?)?;
        let sum = hex::encode(Sha256::digest(&package));
        // It says its own version, so it can only be offered to an older one.
        let source = serve(package, &sum, &format!("v{}", Version::own()))?;
        let older = Version::parse("0.0.0").context("no version")?;
        let package = newer(&source.releases()?, older).context("no package")?;
        let user = tempfile::tempdir()?;
        let program = Versions::new(user.path()).install(&source, &package, |_| {})?;
        let game = program.with_file_name(format!("parkan-viewer{}", std::env::consts::EXE_SUFFIX));
        assert!(program.is_file() && game.is_file());
        Ok(())
    }
}
