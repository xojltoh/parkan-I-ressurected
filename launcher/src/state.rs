//! Persistent description of a managed installation.

use crate::fsx;
use crate::layout::Layout;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;

const FORMAT: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub format: u32,
    /// Locale whose files are currently in the game folder.
    pub active: String,
    pub locales: BTreeMap<String, Locale>,
    /// Files every locale uses, with their SHA-256 at import time.
    pub shared: BTreeMap<String, String>,
}

/// Files that differ between locales, with the SHA-256 recorded when they
/// were added. Files not listed here are shared by every locale.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Locale {
    pub name: String,
    pub files: BTreeMap<String, String>,
}

impl State {
    pub fn new(active: &str) -> Self {
        let locale = Locale { name: display_name(active).to_owned(), files: BTreeMap::new() };
        Self {
            format: FORMAT,
            active: active.to_owned(),
            locales: BTreeMap::from([(active.to_owned(), locale)]),
            shared: BTreeMap::new(),
        }
    }

    pub fn load(layout: &Layout) -> Result<Self> {
        let path = layout.state_file();
        let bytes = fs::read(&path).with_context(|| {
            format!(
                "{} is not a managed Parkan folder (run `parkan-launcher import` first)",
                layout.root.display()
            )
        })?;
        let state: Self =
            serde_json::from_slice(&bytes).with_context(|| format!("parse {}", path.display()))?;
        ensure!(state.format == FORMAT, "unsupported state format {}", state.format);
        state.locale(&state.active)?;
        Ok(state)
    }

    pub fn save(&self, layout: &Layout) -> Result<()> {
        fs::create_dir_all(layout.data())?;
        fsx::write_atomic(&layout.state_file(), &serde_json::to_vec_pretty(self)?)
    }

    pub fn locale(&self, id: &str) -> Result<&Locale> {
        self.locales.get(id).with_context(|| {
            let known: Vec<_> = self.locales.keys().map(String::as_str).collect();
            format!("unknown locale {id:?} (installed: {})", known.join(", "))
        })
    }
}

pub fn display_name(id: &str) -> &str {
    match id {
        "en" => "English",
        "ru" => "Русский",
        "de" => "Deutsch",
        "pl" => "Polski",
        _ => id,
    }
}

/// Maps the `language` field of GOG's `goggame-*.info` to a locale id.
pub fn from_gog_language(language: &str) -> Option<&'static str> {
    Some(match language.to_ascii_lowercase().as_str() {
        "english" => "en",
        "russian" => "ru",
        "german" => "de",
        "polish" => "pl",
        _ => return None,
    })
}

pub fn valid_id(id: &str) -> bool {
    (2..=8).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
}
