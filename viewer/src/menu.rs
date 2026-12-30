//! The menu of the original: load, save, start again, quit; and options, which
//! the original has in another program.

use crate::hud::{self, GREEN, SCREEN, WHITE, font, paint, sprite, text};
use crate::keypage::KeyPage;
use crate::keys::{Keys, Place};
use crate::library::{is_russian, open_archive};
use crate::render::Frame;
use crate::save::SLOTS;
use anyhow::{Context, Result};
use parkan_formats::font::Font;
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use std::ops::Range;
use std::path::Path;
use winit::keyboard::KeyCode;

/// Lamps are a little brighter in each of these pictures.
const PULSE: usize = 3;
const PULSES_PER_SECOND: f32 = 6.0;
const LINES: usize = 4;
/// The rows of the words below the menu.
const MORE: Range<usize> = 280..302;

struct Words {
    lines: [&'static str; LINES],
    back: &'static str,
    /// Below the menu, on the left and on the right.
    more: [&'static str; 2],
    options: &'static str,
}

const ENGLISH: Words = Words {
    lines: ["Load Game", "Save Game", "New Game", "Exit Game"],
    back: "Back",
    more: ["F1: keys", "F2: options"],
    options: "Options",
};
const RUSSIAN: Words = Words {
    lines: ["Загрузить игру", "Сохранить игру", "Новая игра", "Выйти из игры"],
    back: "Назад",
    more: ["F1: клавиши", "F2: настройки"],
    options: "Настройки",
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum View {
    #[default]
    Main,
    Load,
    Save,
    Options,
    Keys,
}

/// What the player chose.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Choice {
    Continue,
    /// The titles of the saved games are needed.
    ShowSlots,
    Load(usize),
    Save(usize),
    /// The titles of the options are needed.
    ShowOptions,
    Change(usize),
    ShowKeys,
    /// Gives an action another key.
    Bind(usize, KeyCode),
    ResetKeys,
    Restart,
    Quit,
}

pub struct Menu {
    /// Backgrounds of the menu and of the saved games.
    backs: [Sprite; 2],
    /// By line: the pictures with green lamps, then those with red ones.
    lines: Vec<Vec<Sprite>>,
    slots: Vec<Vec<Sprite>>,
    small: Font,
    palette: Palette,
    words: &'static Words,
    view: View,
    keys: KeyPage,
    cursor: usize,
    clock: f32,
    /// What is saved, by slot, or the options.
    pub titles: Vec<String>,
}

impl Menu {
    pub fn open(game: &Path) -> Result<Self> {
        let archive = open_archive(game, "MMENU.LIB")?;
        let space = open_archive(game, "SPACE.LIB")?;
        let picture =
            |name: &str, number: usize| sprite(&archive, &format!("{name}{number:02}.NGB"));
        let lamps = |name: &str, count: usize| -> Result<Vec<Vec<Sprite>>> {
            let first = 1 + PULSE;
            let line = |line: usize| {
                let of =
                    |lit: usize| (0..PULSE).map(move |i| first + (lit * count + line) * PULSE + i);
                of(0).chain(of(1)).map(|number| picture(name, number)).collect()
            };
            (0..count).map(line).collect()
        };
        let palette = space.find("P.COL").context("no palette of space")?;
        Ok(Self {
            backs: [picture("SMENU", 0)?, picture("LMENU", 0)?],
            lines: lamps("SMENU", LINES)?,
            slots: lamps("LMENU", SLOTS)?,
            small: font(&open_archive(game, "TOOLS.LIB")?, "SMALL.NFT")?,
            palette: Palette::parse(&space.read(palette)?)?,
            words: if is_russian(game)? { &RUSSIAN } else { &ENGLISH },
            view: View::Main,
            keys: KeyPage::default(),
            cursor: 0,
            clock: 0.0,
            titles: Vec::new(),
        })
    }

    pub fn reset(&mut self) {
        (self.view, self.cursor) = (View::Main, 0);
    }

    pub fn advance(&mut self, seconds: f32) {
        self.clock = (self.clock + seconds) % 60.0;
    }

    /// Whether the next key is one that the player chooses for something.
    pub fn is_asking(&self) -> bool {
        self.view == View::Keys && self.keys.is_asking()
    }

    fn rows(&self) -> &[Vec<Sprite>] {
        match self.view {
            View::Main => &self.lines,
            View::Load | View::Save | View::Options => &self.slots,
            View::Keys => &[],
        }
    }

    /// Chooses the line at a place on the screen of the original.
    pub fn point(&mut self, [x, y]: [usize; 2]) {
        if self.view == View::Keys {
            self.keys.point([x, y]);
            return;
        }
        let inside = |row: &Vec<Sprite>| {
            let top = usize::try_from(row[0].top).unwrap_or(0);
            (top..top + row[0].height).contains(&y)
        };
        if let Some(row) = self.rows().iter().position(inside) {
            self.cursor = row;
        }
    }

    pub fn show_keys(&mut self, place: Place) {
        (self.view, self.keys) = (View::Keys, KeyPage::new(place));
    }

    pub fn show_options(&mut self) -> Choice {
        (self.view, self.cursor) = (View::Options, 0);
        Choice::ShowOptions
    }

    pub fn click(&mut self, [x, y]: [usize; 2]) -> Option<Choice> {
        if self.view == View::Keys {
            return self.keys.click([x, y]);
        }
        if self.view == View::Main && MORE.contains(&y) {
            if x >= SCREEN[0] / 2 {
                return Some(self.show_options());
            }
            return Some(Choice::ShowKeys);
        }
        // The field above the lines, or outside of the menu.
        let back = &self.backs[usize::from(self.view != View::Main)];
        let [left, top] = [back.left, back.top].map(|side| usize::try_from(side).unwrap_or(0));
        let inside = (left..left + back.width).contains(&x) && y >= top && y < top + back.height;
        let is_row =
            self.rows().iter().any(|row| usize::try_from(row[0].top).is_ok_and(|at| y >= at));
        if inside && is_row { self.choose() } else { self.back() }
    }

    pub fn press(&mut self, key: KeyCode) -> Option<Choice> {
        if self.view == View::Keys {
            return self.keys.press(key);
        }
        let count = self.rows().len().max(1);
        match key {
            KeyCode::Escape => return self.back(),
            KeyCode::F1 => return Some(Choice::ShowKeys),
            KeyCode::F2 => return Some(self.show_options()),
            KeyCode::ArrowDown => self.cursor = (self.cursor + 1) % count,
            KeyCode::ArrowUp => self.cursor = (self.cursor + count - 1) % count,
            KeyCode::Enter | KeyCode::Space => return self.choose(),
            KeyCode::KeyQ => return Some(Choice::Quit),
            _ => {}
        }
        None
    }

    fn back(&mut self) -> Option<Choice> {
        let is_main = self.view == View::Main;
        self.reset();
        is_main.then_some(Choice::Continue)
    }

    fn choose(&mut self) -> Option<Choice> {
        match (self.view, self.cursor) {
            (View::Main, 2) => Some(Choice::Restart),
            (View::Main, 3) => Some(Choice::Quit),
            (View::Main, line) => {
                (self.view, self.cursor) = (if line == 0 { View::Load } else { View::Save }, 0);
                Some(Choice::ShowSlots)
            }
            (View::Load, slot) => Some(Choice::Load(slot)),
            (View::Save, slot) => Some(Choice::Save(slot)),
            (View::Options, line) => Some(Choice::Change(line)),
            (View::Keys, _) => self.back(),
        }
    }

    pub fn draw(&self, frame: &mut Frame, keys: &Keys) {
        if self.view == View::Keys {
            self.keys.draw(frame, &self.small, keys);
            return;
        }
        let is_main = self.view == View::Main;
        paint(frame, &self.backs[usize::from(!is_main)], &self.palette);
        let pulse = (self.clock * PULSES_PER_SECOND) as usize % PULSE;
        for (i, row) in self.rows().iter().enumerate() {
            let is_chosen = i == self.cursor;
            let picture = &row[usize::from(is_chosen) * PULSE + pulse];
            paint(frame, picture, &self.palette);
            let line = match self.titles.get(i).filter(|_| !is_main) {
                Some(title) if self.view == View::Options => title.clone(),
                Some(title) => format!("{}. {title}", i + 1),
                None => self.words.lines.get(i).copied().unwrap_or_default().to_owned(),
            };
            let color = if is_chosen { WHITE } else { GREEN };
            let top = usize::try_from(picture.top).unwrap_or(0);
            let y = top + picture.height.saturating_sub(self.small.height) / 2;
            hud::centered(frame, &self.small, y, color, &line);
        }
        let mut label = |[middle, y]: [usize; 2], color, line: &str| {
            let left = middle.saturating_sub(hud::width(&self.small, line) / 2);
            text(frame, &self.small, [left, y], color, line);
        };
        if is_main {
            label([381, 92], GREEN, self.words.back);
            label([261, MORE.start + 5], WHITE, self.words.more[0]);
            label([379, MORE.start + 5], WHITE, self.words.more[1]);
        } else {
            let title = match self.view {
                View::Options => self.words.options,
                view => self.words.lines[usize::from(view == View::Save)],
            };
            label([211, 82], WHITE, title);
            label([511, 82], GREEN, self.words.back);
        }
    }
}
