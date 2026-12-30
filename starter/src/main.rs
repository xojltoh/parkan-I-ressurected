//! Starts the game, shows what is new, and gets new versions by itself.

// Without a console beside the window.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod install;
mod notes;
#[cfg(test)]
mod picture;
mod play;
mod release;
mod settings;
mod ui;
mod update;

use anyhow::{Result, anyhow};
use release::Version;
use std::env;
use std::process::ExitCode;

/// Tells a newer launcher that it was already chosen.
const STAY: &str = "--stay";

fn main() -> ExitCode {
    let Err(error) = run() else { return ExitCode::SUCCESS };
    eprintln!("error: {error:#}");
    // Who starts it from the desktop sees nothing else.
    let dialog = rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error);
    dialog.set_title(ui::TITLE).set_description(format!("{error:#}")).show();
    ExitCode::FAILURE
}

fn run() -> Result<()> {
    let arg = env::args_os().nth(1);
    if arg.as_ref().is_some_and(|arg| arg == "--version") {
        println!("{}", Version::own());
        return Ok(());
    }
    let user = parkan_formats::installation::user_folder()?;
    let versions = install::Versions::new(&user);
    if arg.is_none_or(|arg| arg != STAY)
        && let Some(program) = versions.newer(Version::own())
        && play::launcher(&program)
    {
        return Ok(());
    }
    ui::run(user).map_err(|error| anyhow!("no window: {error}"))
}
