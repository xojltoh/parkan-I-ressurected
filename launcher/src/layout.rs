//! Where the launcher keeps its data inside a managed game folder.
//!
//! ```text
//! <game>/                      active locale's files + shared game files
//! <game>/parkan-launcher/
//!     state.json               locales and their tracked files
//!     switch.json              journal of an unfinished locale switch
//!     launcher.lock            held while the launcher (or the game) runs
//!     launcher.log
//!     locales/<id>/...         files of inactive locales
//! ```

use crate::fsx;
use anyhow::{Context, Result};
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};

pub const DATA_DIR: &str = "parkan-launcher";
pub const GAME_EXE: &str = "PARKAN.EXE";

#[derive(Clone, Debug)]
pub struct Layout {
    pub root: PathBuf,
}

impl Layout {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn data(&self) -> PathBuf {
        self.root.join(DATA_DIR)
    }

    pub fn state_file(&self) -> PathBuf {
        self.data().join("state.json")
    }

    pub fn journal_file(&self) -> PathBuf {
        self.data().join("switch.json")
    }

    pub fn log_file(&self) -> PathBuf {
        self.data().join("launcher.log")
    }

    pub fn is_managed(&self) -> bool {
        self.state_file().is_file()
    }

    /// Relative path (from the game root) of a stashed locale file.
    pub fn stashed(locale: &str, rel: &str) -> String {
        format!("{DATA_DIR}/locales/{locale}/{rel}")
    }

    pub fn stash_dir(&self, locale: &str) -> PathBuf {
        self.data().join("locales").join(locale)
    }

    pub fn file(&self, rel: &str) -> Result<PathBuf> {
        fsx::join(&self.root, rel)
    }

    /// Takes the per-installation lock; released when the guard drops.
    pub fn lock(&self) -> Result<Lock> {
        fs::create_dir_all(self.data())?;
        let path = self.data().join("launcher.lock");
        let file = File::create(&path).with_context(|| format!("open {}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(Lock(file)),
            Err(TryLockError::WouldBlock) => {
                anyhow::bail!(
                    "Parkan or another launcher is already running for {}",
                    self.root.display()
                )
            }
            Err(TryLockError::Error(e)) => Err(e).context("lock the game folder"),
        }
    }
}

/// Holds the installation lock.
#[derive(Debug)]
pub struct Lock(#[allow(dead_code)] File);

/// Whether `dir` looks like a Parkan game folder.
pub fn has_game(dir: &Path) -> bool {
    dir.join(GAME_EXE).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_is_exclusive_per_installation() -> Result<()> {
        let first = tempfile::tempdir()?;
        let second = tempfile::tempdir()?;
        let a = Layout::new(first.path());
        let guard = a.lock()?;
        assert!(a.lock().is_err());
        assert!(Layout::new(second.path()).lock().is_ok());
        drop(guard);
        assert!(a.lock().is_ok());
        Ok(())
    }
}
