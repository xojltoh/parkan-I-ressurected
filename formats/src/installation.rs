//! Folders: the one of an original installation, and the user's own.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::{env, fs};

/// Finds a file or folder; its name may have any case on disk.
pub fn find_file(folder: &Path, name: &str) -> Result<Option<PathBuf>> {
    let context = || format!("open {}", folder.display());
    for entry in fs::read_dir(folder).with_context(context)? {
        let entry = entry.with_context(context)?;
        if entry.file_name().eq_ignore_ascii_case(name) {
            return Ok(Some(entry.path()));
        }
    }
    Ok(None)
}

/// Whether the game speaks Russian; it has the manual of its language only.
pub fn is_russian(game: &Path) -> Result<bool> {
    Ok(find_file(game, "PARKANR.HLP")?.is_some())
}

/// Whether a folder has the game, as far as its main archives tell.
pub fn is_game(folder: &Path) -> Result<bool> {
    for name in ["WLD.LIB", "COMP.LIB", "STARSEC1.DBN"] {
        if find_file(folder, name)?.is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Where programs keep the user's files on this system.
pub fn user_folder() -> Result<PathBuf> {
    let variable = |name| env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let home = || variable("HOME").context("HOME is not set");
    let base = if cfg!(windows) {
        variable("APPDATA").context("APPDATA is not set")?
    } else if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support")
    } else if let Some(data) = variable("XDG_DATA_HOME") {
        data
    } else {
        home()?.join(".local/share")
    };
    Ok(base.join("parkan-resurrected"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_known_by_its_files() -> Result<()> {
        let folder = tempfile::tempdir()?;
        assert!(!is_game(folder.path())?);
        for name in ["wld.lib", "Comp.LIB", "STARSEC1.DBN"] {
            fs::write(folder.path().join(name), "")?;
        }
        assert!(is_game(folder.path())? && !is_russian(folder.path())?);
        assert!(is_game(&folder.path().join("nowhere")).is_err());
        Ok(())
    }
}
