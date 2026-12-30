//! What the player can set in the menu, kept beside the saved games.

use crate::keys::Keys;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::{fs, io};

const FILE: &str = "options.json";
/// In percent. The next one follows, and the first one the last.
const VOLUMES: [u16; 5] = [0, 25, 50, 75, 100];
const SPEEDS: [u16; 6] = [25, 50, 75, 100, 150, 200];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Line {
    View,
    AimMark,
    Brightness,
    Music,
    Sound,
    MouseSpeed,
    MouseUpAndDown,
    Window,
    Introduction,
    Keys,
}

/// In the order of the menu.
pub const LINES: [Line; 10] = [
    Line::View,
    Line::AimMark,
    Line::Brightness,
    Line::Music,
    Line::Sound,
    Line::MouseSpeed,
    Line::MouseUpAndDown,
    Line::Window,
    Line::Introduction,
    Line::Keys,
];

// Each is a switch of its own.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Options {
    pub helmet: bool,
    pub aim_mark: bool,
    pub bright: bool,
    pub music: u16,
    pub sound: u16,
    pub mouse_speed: u16,
    pub is_mouse_reversed: bool,
    pub whole_screen: bool,
    pub introduction: bool,
    pub keys: Keys,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            helmet: true,
            aim_mark: true,
            bright: false,
            music: 100,
            sound: 100,
            mouse_speed: 100,
            is_mouse_reversed: false,
            whole_screen: false,
            introduction: true,
            keys: Keys::default(),
        }
    }
}

fn next(steps: &[u16], value: u16) -> u16 {
    steps.iter().copied().find(|&step| step > value).unwrap_or(steps[0])
}

impl Options {
    /// The usual ones if none were kept.
    pub fn read(folder: &Path) -> Result<Self> {
        let path = folder.join(FILE);
        let name = || path.display().to_string();
        match fs::read(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            result => serde_json::from_slice(&result.with_context(name)?).with_context(name),
        }
    }

    /// The old ones are kept until the new ones are complete.
    pub fn write(&self, folder: &Path) -> Result<()> {
        fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
        let (path, new) = (folder.join(FILE), folder.join(format!("{FILE}.new")));
        fs::write(&new, serde_json::to_vec_pretty(self)?)
            .with_context(|| new.display().to_string())?;
        fs::rename(&new, &path).with_context(|| path.display().to_string())
    }

    pub fn change(&mut self, line: Line) {
        match line {
            Line::View => self.helmet = !self.helmet,
            Line::AimMark => self.aim_mark = !self.aim_mark,
            Line::Brightness => self.bright = !self.bright,
            Line::Music => self.music = next(&VOLUMES, self.music),
            Line::Sound => self.sound = next(&VOLUMES, self.sound),
            Line::MouseSpeed => self.mouse_speed = next(&SPEEDS, self.mouse_speed),
            Line::MouseUpAndDown => self.is_mouse_reversed = !self.is_mouse_reversed,
            Line::Window => self.whole_screen = !self.whole_screen,
            Line::Introduction => self.introduction = !self.introduction,
            Line::Keys => {}
        }
    }

    pub fn toggle_music(&mut self) {
        self.music = if self.music == 0 { 100 } else { 0 };
    }

    /// What the menu shows.
    pub fn titles(&self) -> Vec<String> {
        let either = |is_first, first: &str, second: &str| {
            (if is_first { first } else { second }).to_owned()
        };
        let title = |line| match line {
            Line::View => either(self.helmet, "VIEW: HELMET", "VIEW: WITHOUT HELMET"),
            Line::AimMark => either(self.aim_mark, "AIM MARK: ON", "AIM MARK: OFF"),
            Line::Brightness => either(self.bright, "BRIGHTNESS: FULL", "BRIGHTNESS: NORMAL"),
            Line::Music => format!("MUSIC: {}%", self.music),
            Line::Sound => format!("SOUND: {}%", self.sound),
            Line::MouseSpeed => format!("MOUSE SPEED: {}%", self.mouse_speed),
            Line::MouseUpAndDown => {
                either(self.is_mouse_reversed, "MOUSE UP: LOOK DOWN", "MOUSE UP: LOOK UP")
            }
            Line::Window => either(self.whole_screen, "WINDOW: WHOLE SCREEN", "WINDOW: NORMAL"),
            Line::Introduction => {
                either(self.introduction, "FILMS AT THE START: ON", "FILMS AT THE START: OFF")
            }
            Line::Keys => "CHANGE THE KEYS".to_owned(),
        };
        LINES.map(title).to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_kept() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let folder = folder.path().join("new");
        let mut options = Options::read(&folder)?;
        assert_eq!(options, Options::default());
        for line in LINES {
            options.change(line);
        }
        assert!(options.keys.bind(&crate::keys::ACTIONS[0], winit::keyboard::KeyCode::KeyJ));
        options.write(&folder)?;
        assert_eq!(Options::read(&folder)?, options);
        fs::write(folder.join(FILE), "{\"music\": 50}")?;
        assert_eq!(Options::read(&folder)?, Options { music: 50, ..Options::default() });
        fs::write(folder.join(FILE), "{")?;
        assert!(Options::read(&folder).is_err());
        Ok(())
    }

    #[test]
    fn every_change_is_seen_and_leads_back() {
        for line in LINES.into_iter().filter(|&line| line != Line::Keys) {
            let mut options = Options::default();
            let first = options.titles();
            options.change(line);
            assert_ne!(options.titles(), first, "{line:?}");
            let changes = (0..10).take_while(|_| {
                options.change(line);
                options.titles() != first
            });
            assert!(changes.count() < 10);
            assert_eq!(options, Options::default(), "{line:?}");
        }
    }

    #[test]
    fn titles_are_translated() {
        let mut options = Options::default();
        for _ in 0..2 {
            for title in options.titles() {
                assert!(crate::russian::has(&title), "{title}");
            }
            for line in LINES {
                options.change(line);
            }
        }
    }
}
