//! Starting the original game, which is a Windows program.

use crate::layout::{GAME_EXE, Layout};
use anyhow::{Context, Result, ensure};
use std::fs::File;
use std::process::{Command, ExitStatus, Stdio};

/// Runs the game and waits for it to exit. Its output goes to the log.
pub fn run_game(layout: &Layout) -> Result<ExitStatus> {
    ensure!(
        cfg!(windows),
        "the original game runs only on Windows; the native engine is not playable yet"
    );
    let path = layout.log_file();
    let log = File::create(&path).with_context(|| format!("open {}", path.display()))?;
    Command::new(layout.file(GAME_EXE)?)
        .current_dir(&layout.root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .with_context(|| format!("start {GAME_EXE}"))
}
