//! Starting programs: the game, and a newer launcher.

use anyhow::{Context, Result, bail};
use std::fs::{self, File};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// How long a program has to live to count as started.
const START: Duration = Duration::from_secs(3);

/// Starts the game beside this program, and returns once it plays. What it
/// says goes to a file.
pub fn game(user: &Path, game: &Path) -> Result<()> {
    let own = std::env::current_exe().context("where is this program?")?;
    let program = own.with_file_name(format!("parkan-viewer{}", std::env::consts::EXE_SUFFIX));
    start(&program, user, game)
}

fn start(program: &Path, user: &Path, game: &Path) -> Result<()> {
    let path = user.join("game.log");
    fs::create_dir_all(user).with_context(|| user.display().to_string())?;
    let log = File::create(&path).with_context(|| path.display().to_string())?;
    let mut command = Command::new(program);
    command.arg(game).stdin(Stdio::null());
    command.stdout(log.try_clone().context("log")?).stderr(log);
    hide_console(&mut command);
    let mut child = command.spawn().with_context(|| format!("start {}", program.display()))?;
    if !lives(&mut child)? {
        let log = fs::read_to_string(&path).unwrap_or_default();
        bail!("{}", log.trim());
    }
    Ok(())
}

/// Whether a newer launcher took over.
pub fn launcher(program: &Path) -> bool {
    let child = Command::new(program).arg(crate::STAY).stdin(Stdio::null()).spawn();
    child.is_ok_and(|mut child| lives(&mut child).unwrap_or(false))
}

/// Whether a program is still there after a while, or ended well.
fn lives(child: &mut Child) -> Result<bool> {
    let start = Instant::now();
    while start.elapsed() < START {
        if let Some(status) = child.try_wait().context("wait for a program")? {
            return Ok(status.success());
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(true)
}

/// The game is a program with a console there, which nobody needs.
#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_: &mut Command) {}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_game_that_fails_says_why() -> Result<()> {
        let user = tempfile::tempdir()?;
        let program = user.path().join("game");
        let run = |script: &str| -> Result<()> {
            fs::write(&program, format!("#!/bin/sh\n{script}\n"))?;
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
            start(&program, user.path(), Path::new("/my games/Parkan"))
        };
        let error = run("echo \"no WLD.LIB in $1\" >&2; exit 1").unwrap_err();
        assert_eq!(error.to_string(), "no WLD.LIB in /my games/Parkan");
        assert!(run("exit 0").is_ok());
        Ok(())
    }
}
