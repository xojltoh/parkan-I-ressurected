//! What the launcher remembers, and where games may be.

use anyhow::{Context, Result};
use parkan_formats::installation::{is_game, is_russian};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};
use std::{env, fs, io};

const FILE: &str = "launcher.json";
/// Folders of shops and players that have games in them.
const SHELVES: [&str; 7] = [
    "GOG Games",
    "Games",
    "GOG Galaxy/Games",
    "Program Files (x86)/GOG Galaxy/Games",
    "Program Files/GOG Galaxy/Games",
    "Desktop",
    ".wine/drive_c/GOG Games",
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub games: Vec<PathBuf>,
    /// The one to play.
    pub game: Option<PathBuf>,
    /// None as long as the player has not said it.
    pub is_russian: Option<bool>,
}

impl Settings {
    /// With all games that are still there or are found.
    pub fn open(user: &Path) -> Result<Self> {
        let mut settings: Self = read(user, FILE)?.unwrap_or_default();
        settings.games.retain(|game| is_game(game).unwrap_or(false));
        for game in find(&roots()) {
            settings.add(game);
        }
        if settings.game.as_ref().is_none_or(|game| !settings.games.contains(game)) {
            settings.game = settings.games.first().cloned();
        }
        Ok(settings)
    }

    fn add(&mut self, game: PathBuf) {
        if !self.games.contains(&game) {
            self.games.push(game);
        }
    }

    /// Whether the folder has a game, which is played from now on.
    pub fn choose(&mut self, folder: PathBuf) -> bool {
        let is_game = is_game(&folder).unwrap_or(false);
        if is_game {
            self.add(folder.clone());
            self.game = Some(folder);
        }
        is_game
    }

    pub fn save(&self, user: &Path) -> Result<()> {
        write(user, FILE, self)
    }
}

/// A name with the language, as both editions are often in folders alike.
pub fn title(game: &Path) -> String {
    let language = if is_russian(game).unwrap_or(false) { "RU" } else { "EN" };
    let name = game.file_name().unwrap_or(game.as_os_str());
    format!("{language}: {}", name.to_string_lossy())
}

fn roots() -> Vec<PathBuf> {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let mut roots: Vec<PathBuf> = home.map(PathBuf::from).into_iter().collect();
    if cfg!(windows) {
        roots.extend(["C:/", "D:/", "E:/"].map(PathBuf::from));
    }
    roots
}

/// Games on the shelves; what cannot be read has none.
fn find(roots: &[PathBuf]) -> Vec<PathBuf> {
    let shelves = roots.iter().flat_map(|root| SHELVES.map(|shelf| root.join(shelf)));
    let folders = shelves.filter_map(|shelf| fs::read_dir(shelf).ok()).flatten().flatten();
    let mut games: Vec<_> =
        folders.map(|entry| entry.path()).filter(|path| is_game(path).unwrap_or(false)).collect();
    games.sort();
    games
}

pub fn read<T: DeserializeOwned>(user: &Path, name: &str) -> Result<Option<T>> {
    let path = user.join(name);
    let context = || format!("read {}", path.display());
    match fs::read(&path) {
        Ok(data) => serde_json::from_slice(&data).with_context(context).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(context),
    }
}

/// All of it or nothing.
pub fn write<T: Serialize>(user: &Path, name: &str, value: &T) -> Result<()> {
    let (path, new) = (user.join(name), user.join(format!("{name}.new")));
    let context = || format!("write {}", path.display());
    fs::create_dir_all(user).with_context(context)?;
    fs::write(&new, serde_json::to_vec_pretty(value).with_context(context)?)
        .with_context(context)?;
    fs::rename(&new, &path).with_context(context)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(folder: &Path) -> Result<()> {
        fs::create_dir_all(folder)?;
        for name in ["WLD.LIB", "COMP.LIB", "STARSEC1.DBN"] {
            fs::write(folder.join(name), "")?;
        }
        Ok(())
    }

    #[test]
    fn games_are_found_and_remembered() -> Result<()> {
        let home = tempfile::tempdir()?;
        let (english, other) = (home.path().join("GOG Games/Parkan"), home.path().join("own"));
        game(&english)?;
        game(&other)?;
        fs::create_dir_all(home.path().join("GOG Games/Arcanum"))?;
        assert_eq!(find(&[home.path().to_owned()]), std::slice::from_ref(&english));
        assert_eq!(title(&english), "EN: Parkan");

        let mut settings = Settings { games: vec![english], ..Settings::default() };
        assert!(!settings.choose(home.path().to_owned()));
        assert!(settings.choose(other.clone()));
        settings.save(home.path())?;
        assert_eq!(read(home.path(), FILE)?, Some(settings));
        fs::write(home.path().join(FILE), "{")?;
        assert!(read::<Settings>(home.path(), FILE).is_err());
        Ok(())
    }
}
