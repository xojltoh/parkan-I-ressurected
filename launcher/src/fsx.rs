//! Filesystem helpers: hashing, walking and crash-safe writes.
//!
//! Relative paths are stored as `/`-separated UTF-8 strings so that state
//! files stay portable between Windows and Unix.

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut hasher = Sha256::new();
    io::copy(&mut file, &mut hasher).with_context(|| format!("read {}", path.display()))?;
    Ok(hex::encode(hasher.finalize()))
}

/// Joins a stored relative path onto `root`, rejecting anything that could
/// escape it.
pub fn join(root: &Path, rel: &str) -> Result<PathBuf> {
    let mut path = root.to_owned();
    for part in rel.split('/') {
        ensure!(
            !part.is_empty() && part != "." && part != ".." && !part.contains(['\\', ':']),
            "unsafe relative path {rel:?}"
        );
        path.push(part);
    }
    Ok(path)
}

/// Every regular file below `root`, as sorted relative paths. Directories for
/// which `skip_dir` returns true are not entered; symlinks are ignored.
pub fn files(root: &Path, skip_dir: &dyn Fn(&str) -> bool) -> Result<Vec<String>> {
    let mut out = Vec::new();
    walk(root, root, skip_dir, &mut out)?;
    out.sort();
    Ok(out)
}

fn walk(
    root: &Path,
    dir: &Path,
    skip_dir: &dyn Fn(&str) -> bool,
    out: &mut Vec<String>,
) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("list {}", dir.display()))? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        let rel = relative(root, &path)?;
        if kind.is_dir() {
            if !skip_dir(&rel) {
                walk(root, &path, skip_dir, out)?;
            }
        } else if kind.is_file() {
            out.push(rel);
        }
    }
    Ok(())
}

fn relative(root: &Path, path: &Path) -> Result<String> {
    let mut parts = Vec::new();
    for component in path.strip_prefix(root)?.components() {
        match component {
            Component::Normal(name) => match name.to_str() {
                Some(name) => parts.push(name),
                None => bail!("non-UTF-8 file name in {}", path.display()),
            },
            _ => bail!("unexpected path component in {}", path.display()),
        }
    }
    Ok(parts.join("/"))
}

pub fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Writes through a temporary sibling and renames it into place, so readers
/// see either the old or the new content.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = sibling(path, "tmp")?;
    let result = (|| {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.with_context(|| format!("write {}", path.display()))
}

/// Copies a file, creating parent directories; the target appears only once
/// complete.
pub fn copy(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = sibling(to, "part")?;
    let result = fs::copy(from, &tmp).and_then(|_| fs::rename(&tmp, to));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map(drop).with_context(|| format!("copy {} to {}", from.display(), to.display()))
}

/// Renames a file, creating the target's parent directories.
pub fn rename(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(from, to).with_context(|| format!("move {} to {}", from.display(), to.display()))
}

fn sibling(path: &Path, suffix: &str) -> Result<PathBuf> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .with_context(|| format!("invalid file name {}", path.display()))?;
    Ok(path.with_file_name(format!(".{name}.{suffix}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_rejects_escapes() {
        let root = Path::new("root");
        assert!(join(root, "MUSIC/Track02.ogg").is_ok());
        for bad in ["", "../x", "a//b", "./a", "a\\b", "C:x"] {
            assert!(join(root, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn files_are_relative_sorted_and_skip_dirs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::create_dir_all(dir.path().join("MUSIC"))?;
        fs::create_dir_all(dir.path().join("skip"))?;
        fs::write(dir.path().join("B.LIB"), "b")?;
        fs::write(dir.path().join("MUSIC/A.NAV"), "a")?;
        fs::write(dir.path().join("skip/x"), "x")?;
        assert_eq!(files(dir.path(), &|d| d == "skip")?, ["B.LIB", "MUSIC/A.NAV"]);
        Ok(())
    }
}
