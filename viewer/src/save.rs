//! Saved games: files in the user's own folder, as the game folder may be
//! shared or read-only.

use crate::game::Game;
use crate::render::{Camera, Point};
use crate::voyage::State;
use crate::walk::Walker;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{env, fs, io};

const VERSION: u32 = 2;
/// As many as in the original.
pub const SLOTS: usize = 10;

fn file(slot: usize) -> String {
    match slot {
        // From when there was only one.
        0 => "save.json".to_owned(),
        _ => format!("save-{}.json", slot + 1),
    }
}

#[derive(Deserialize, Serialize)]
pub struct Save {
    version: u32,
    /// The station and the level's number there, if it is part of one.
    pub station: Option<(String, usize)>,
    pub level: String,
    pub camera: Camera,
    /// Nothing when flying.
    pub walker: Option<Walker>,
    /// How far doors are open and lifts down.
    pub movers: Vec<f32>,
    pub game: Game,
    /// Where the visit began.
    #[serde(default)]
    pub entrance: Option<Point>,
    /// The space game, if it is played.
    #[serde(default)]
    pub voyage: Option<State>,
}

impl Save {
    pub fn new(
        station: Option<(String, usize)>,
        level: String,
        (camera, walker): (Camera, Option<Walker>),
        movers: Vec<f32>,
        game: Game,
        entrance: Point,
    ) -> Self {
        let entrance = Some(entrance);
        let version = VERSION;
        Self { version, station, level, camera, walker, movers, game, entrance, voyage: None }
    }

    /// Nothing if no game was saved there.
    pub fn read(folder: &Path, slot: usize) -> Result<Option<Self>> {
        let path = folder.join(file(slot));
        let name = || path.display().to_string();
        let text = match fs::read(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            result => result.with_context(name)?,
        };
        let save: Self = serde_json::from_slice(&text).with_context(name)?;
        ensure!(save.version == VERSION, "{} is from another version", name());
        let valid = save.game.is_valid() && save.voyage.as_ref().is_none_or(State::is_valid);
        ensure!(valid, "{} is damaged", name());
        Ok(Some(save))
    }

    /// The old one is kept until the new one is complete.
    pub fn write(&self, folder: &Path, slot: usize) -> Result<()> {
        fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
        let name = file(slot);
        let (path, new) = (folder.join(&name), folder.join(format!("{name}.new")));
        fs::write(&new, serde_json::to_vec(self)?).with_context(|| new.display().to_string())?;
        fs::rename(&new, &path).with_context(|| path.display().to_string())
    }

    /// Where the player is, in a few words.
    pub fn title(&self) -> String {
        match &self.voyage {
            Some(state) => state.title(),
            None => format!("LEVEL {}", self.level),
        }
    }
}

/// Where programs keep the user's files on this system.
pub fn folder() -> Result<PathBuf> {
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

    fn save(level: &str) -> Save {
        let camera = Camera { position: [1.0, 2.0, 3.0], yaw: 0.5, pitch: 0.0 };
        let place = (camera, Some(Walker::new(&camera)));
        let station = Some(("LAB1".to_owned(), 4));
        Save::new(station, level.to_owned(), place, vec![0.0, 0.25], Game::new(7, 1), [0.0; 3])
    }

    #[test]
    fn saves_are_read_back_and_replaced() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let folder = folder.path().join("new");
        assert!(Save::read(&folder, 0)?.is_none());
        save("01A").write(&folder, 0)?;
        save("01B").write(&folder, 0)?;
        save("01C").write(&folder, SLOTS - 1)?;
        let read = Save::read(&folder, 0)?.context("no save")?;
        assert_eq!((read.level.as_str(), read.camera.position), ("01B", [1.0, 2.0, 3.0]));
        assert_eq!(read.station, Some(("LAB1".to_owned(), 4)));
        assert_eq!(read.movers, [0.0, 0.25]);
        let other = Save::read(&folder, SLOTS - 1)?.context("no other save")?;
        assert_eq!(other.title(), "LEVEL 01C");
        assert_eq!(fs::read_dir(&folder)?.count(), 2);
        Ok(())
    }

    #[test]
    fn damaged_saves_are_refused() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let good = serde_json::to_string(&save("01A"))?;
        let bad = [
            good.replace("\"version\":2", "\"version\":1"),
            good.replace("\"weapon\":1", "\"weapon\":9"),
            good[..good.len() / 2].to_owned(),
        ];
        for text in bad {
            assert_ne!(text, good);
            fs::write(folder.path().join(file(0)), text)?;
            assert!(Save::read(folder.path(), 0).is_err());
        }
        Ok(())
    }

    #[test]
    fn old_games_know_only_how_many_robots_there_are() -> Result<()> {
        use parkan_space::visit::Robots;
        assert_eq!(serde_json::from_str::<Robots>("7")?, Robots::guards(7));
        let robots = Robots { guards: 1, miners: 2, workers: 3 };
        assert_eq!(serde_json::from_str::<Robots>(&serde_json::to_string(&robots)?)?, robots);
        Ok(())
    }
}
