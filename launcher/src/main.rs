//! Launcher for Parkan: The Imperial Chronicles.

mod fsx;
mod import;
mod layout;
mod locale;
mod platform;
mod state;
#[cfg(test)]
mod testing;

use anyhow::{Context, Result, bail, ensure};
use import::Source;
use layout::Layout;
use locale::Problem;
use state::State;
use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: parkan-launcher [--game DIR] [COMMAND]

Commands:
  play [LOCALE]            start the game, switching locale first if given (default)
  status                   show installed locales
  switch LOCALE            make LOCALE active
  import DEST SOURCE...    create a managed game folder from installed games
  add SOURCE               add another locale to the managed folder
  remove LOCALE            delete an inactive locale
  verify                   check game files against their checksums

SOURCE is a game folder, or ID=DIR to name its locale (en, ru, ...).
Without --game, the launcher's own folder is used, then the current one.
";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Play(Option<String>),
    Status,
    Switch(String),
    Import(PathBuf, Vec<String>),
    Add(String),
    Remove(String),
    Verify,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode> {
    let args = env::args_os()
        .skip(1)
        .map(|arg| arg.into_string().ok().context("arguments must be valid Unicode"))
        .collect::<Result<Vec<_>>>()?;
    let (game, command) = parse(args)?;
    match command {
        Command::Help => print!("{USAGE}"),
        Command::Import(dest, sources) => {
            ensure!(game.is_none(), "import takes the folder as DEST, not --game");
            let sources = sources.iter().map(|s| Source::parse(s)).collect::<Result<Vec<_>>>()?;
            println!("Importing into {}...", dest.display());
            print_status(&dest, &import::create(&dest, &sources)?);
        }
        command => return manage(&Layout::new(find_game(game)?), command),
    }
    Ok(ExitCode::SUCCESS)
}

/// Commands that work on an existing managed folder.
fn manage(layout: &Layout, command: Command) -> Result<ExitCode> {
    let mut state = State::load(layout)?;
    if command == Command::Status {
        print_status(&layout.root, &state);
        return Ok(ExitCode::SUCCESS);
    }
    let _lock = layout.lock()?;
    // Another launcher may have changed it before the lock was taken.
    state = State::load(layout)?;
    if locale::recover(layout, &mut state)? {
        println!("Finished an interrupted switch to {}", state.active);
    }
    match command {
        Command::Play(target) => {
            if let Some(target) = target {
                switch(layout, &mut state, &target)?;
            }
            let status = platform::run_game(layout)?;
            ensure!(
                status.success(),
                "the game ended with {status}; see {}",
                layout.log_file().display()
            );
        }
        Command::Switch(target) => switch(layout, &mut state, &target)?,
        Command::Add(source) => {
            let source = Source::parse(&source)?;
            import::add(layout, &mut state, &source)?;
            println!("Added {}", source.locale);
        }
        Command::Remove(id) => {
            locale::remove(layout, &mut state, &id)?;
            println!("Removed {id}");
        }
        Command::Verify => {
            let problems = locale::verify(layout, &state)?;
            for problem in &problems {
                match problem {
                    Problem::Missing(rel) => println!("missing   {rel}"),
                    Problem::Modified(rel) => println!("modified  {rel}"),
                }
            }
            if !problems.is_empty() {
                return Ok(ExitCode::FAILURE);
            }
            println!("All files are intact");
        }
        Command::Help | Command::Status | Command::Import(..) => unreachable!("handled earlier"),
    }
    Ok(ExitCode::SUCCESS)
}

fn switch(layout: &Layout, state: &mut State, target: &str) -> Result<()> {
    if locale::switch(layout, state, target)? {
        println!("Switched to {target}");
    } else {
        println!("{target} is already active");
    }
    Ok(())
}

fn print_status(root: &Path, state: &State) {
    println!("{}", root.display());
    for (id, locale) in &state.locales {
        let mark = if *id == state.active { '*' } else { ' ' };
        println!("{mark} {id}  {} ({} files)", locale.name, locale.files.len());
    }
}

fn parse(args: Vec<String>) -> Result<(Option<PathBuf>, Command)> {
    let mut game = None;
    let mut words = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--game" => game = Some(args.next().context("--game needs a folder")?.into()),
            "-h" | "--help" => return Ok((game, Command::Help)),
            option if option.starts_with('-') => bail!("unknown option {option}\n\n{USAGE}"),
            _ => words.push(arg),
        }
    }
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    let command = match words[..] {
        [] | ["play"] => Command::Play(None),
        ["play", id] => Command::Play(Some(id.to_owned())),
        ["status"] => Command::Status,
        ["switch", id] => Command::Switch(id.to_owned()),
        ["import", dest, ref sources @ ..] if !sources.is_empty() => {
            Command::Import(dest.into(), sources.iter().map(|&s| s.to_owned()).collect())
        }
        ["add", source] => Command::Add(source.to_owned()),
        ["remove", id] => Command::Remove(id.to_owned()),
        ["verify"] => Command::Verify,
        ["help"] => Command::Help,
        _ => bail!("invalid command: {}\n\n{USAGE}", words.join(" ")),
    };
    Ok((game, command))
}

fn find_game(explicit: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(dir) = explicit {
        return Ok(dir);
    }
    let own = env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_owned));
    own.into_iter()
        .chain(env::current_dir().ok())
        .find(|dir| Layout::new(dir).is_managed())
        .with_context(|| {
            format!("no managed Parkan folder here; pass --game DIR or import one\n\n{USAGE}")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<(Option<PathBuf>, Command)> {
        parse(line.split_whitespace().map(str::to_owned).collect())
    }

    #[test]
    fn parses_commands() -> Result<()> {
        assert_eq!(parsed("")?, (None, Command::Play(None)));
        assert_eq!(
            parsed("play ru --game g")?,
            (Some("g".into()), Command::Play(Some("ru".into())))
        );
        assert_eq!(
            parsed("import d a ru=b")?.1,
            Command::Import("d".into(), vec!["a".into(), "ru=b".into()])
        );
        for bad in ["import d", "switch", "play a b", "--nope", "--game"] {
            assert!(parsed(bad).is_err(), "{bad}");
        }
        Ok(())
    }
}
