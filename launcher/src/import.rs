//! Building a managed installation out of ordinary game folders.
//!
//! The first source becomes the base; every further locale contributes only
//! the files that differ from it. Sources are never modified.

use crate::fsx;
use crate::layout::{self, Layout};
use crate::state::{self, Locale, State};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// An installed game to take a locale from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub locale: String,
    pub dir: PathBuf,
}

impl Source {
    /// Parses `DIR` (locale detected from GOG metadata) or `ID=DIR`.
    pub fn parse(arg: &str) -> Result<Self> {
        let (id, dir) = match arg.split_once('=') {
            Some((id, dir)) if state::valid_id(id) => (Some(id), dir),
            _ => (None, arg),
        };
        let dir = fs::canonicalize(dir).with_context(|| format!("open {dir}"))?;
        ensure!(layout::has_game(&dir), "no {} in {}", layout::GAME_EXE, dir.display());
        ensure!(
            !Layout::new(&dir).is_managed(),
            "{} is already managed by the launcher; use an original installation",
            dir.display()
        );
        let locale = match id {
            Some(id) => id.to_owned(),
            None => detect_locale(&dir)?.with_context(|| {
                format!("cannot detect the language of {0}; pass it as ID={0}", dir.display())
            })?,
        };
        Ok(Self { locale, dir })
    }
}

fn detect_locale(dir: &Path) -> Result<Option<String>> {
    #[derive(serde::Deserialize)]
    struct Info {
        language: String,
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        let is_info = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("info"));
        if is_info && name.starts_with("goggame-") {
            let info: Info = serde_json::from_slice(&fs::read(&path)?)
                .with_context(|| format!("parse {}", path.display()))?;
            return Ok(state::from_gog_language(&info.language).map(str::to_owned));
        }
    }
    Ok(None)
}

/// Installer leftovers and saves: they are neither shared nor localized.
fn ignored(rel: &str) -> bool {
    let rel = rel.to_ascii_lowercase();
    let ends = |suffix| rel.ends_with(suffix);
    rel.starts_with("unins000.")
        || rel.starts_with("goggame")
        || matches!(rel.as_str(), "goglog.ini" | "webcache.zip" | "gameuxinstallhelper.dll")
        || ends(".lnk")
        || ends(".sav")
}

/// Relevant files of an installation with their checksums.
fn scan(dir: &Path) -> Result<BTreeMap<String, String>> {
    fsx::files(dir, &|rel| rel == layout::DATA_DIR)?
        .into_iter()
        .filter(|rel| !ignored(rel))
        .map(|rel| {
            let sha = fsx::sha256_file(&fsx::join(dir, &rel)?)?;
            Ok((rel, sha))
        })
        .collect()
}

/// Creates a managed installation in `dest`, which must not exist yet or be
/// empty. It is assembled next to `dest` and appears only once complete.
pub fn create(dest: &Path, sources: &[Source]) -> Result<State> {
    let Some((base, others)) = sources.split_first() else {
        bail!("no source installation given");
    };
    let mut ids = BTreeSet::new();
    for source in sources {
        ensure!(ids.insert(&source.locale), "locale {} given twice", source.locale);
    }
    let dest = std::path::absolute(dest)?;
    if dest.exists() {
        ensure!(
            fs::read_dir(&dest)?.next().is_none(),
            "{} is not empty; choose a new folder",
            dest.display()
        );
    }
    let mut name = dest.file_name().context("invalid destination folder")?.to_owned();
    name.push(".partial");
    let staging = dest.with_file_name(name);
    ensure!(
        !staging.exists(),
        "{} is left from an interrupted import; delete it and try again",
        staging.display()
    );
    fs::create_dir_all(&staging).with_context(|| format!("create {}", staging.display()))?;

    let result = assemble(&staging, base, others).and_then(|state| {
        if dest.exists() {
            fs::remove_dir(&dest)?;
        }
        fs::rename(&staging, &dest).with_context(|| format!("create {}", dest.display()))?;
        Ok(state)
    });
    if result.is_err() {
        // Created above by this very call, so nothing of the user's is in it.
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

fn assemble(root: &Path, base: &Source, others: &[Source]) -> Result<State> {
    ensure!(
        !fs::canonicalize(root)?.starts_with(&base.dir),
        "the destination must be outside {}",
        base.dir.display()
    );
    let layout = Layout::new(root);
    let mut state = State::new(&base.locale);
    state.shared = scan(&base.dir)?;
    for rel in state.shared.keys() {
        fsx::copy(&fsx::join(&base.dir, rel)?, &layout.file(rel)?)?;
    }
    state.save(&layout)?;
    for source in others {
        add(&layout, &mut state, source)?;
    }
    Ok(state)
}

/// Adds a locale to a managed installation.
///
/// Files are only copied into the stash until the state is saved, so a
/// failure leaves the installation as it was.
pub fn add(layout: &Layout, state: &mut State, source: &Source) -> Result<()> {
    let id = &source.locale;
    ensure!(
        !state.locales.contains_key(id),
        "locale {id} is already installed; remove it first to replace it"
    );
    let stash = layout.stash_dir(id);
    if stash.exists() {
        // Unknown to the state: left from an interrupted `add` or `remove`.
        fs::remove_dir_all(&stash)?;
    }

    // File names are compared the way Windows does.
    let incoming = scan(&source.dir)?;
    let by_name: BTreeMap<_, _> =
        incoming.iter().map(|(rel, sha)| (rel.to_ascii_lowercase(), sha)).collect();
    let (shared, split): (BTreeMap<_, _>, BTreeMap<_, _>) = state
        .shared
        .clone()
        .into_iter()
        .partition(|(rel, sha)| by_name.get(&rel.to_ascii_lowercase()) == Some(&sha));
    let still_shared: BTreeSet<_> = shared.keys().map(|rel| rel.to_ascii_lowercase()).collect();

    let mut next = state.clone();
    next.shared = shared;
    // What stops being shared now belongs to each locale installed so far.
    for (other, locale) in &mut next.locales {
        for (rel, sha) in &split {
            if *other != state.active {
                fsx::copy(&layout.file(rel)?, &layout.file(&Layout::stashed(other, rel))?)?;
            }
            locale.files.insert(rel.clone(), sha.clone());
        }
    }
    let files: BTreeMap<_, _> = incoming
        .into_iter()
        .filter(|(rel, _)| !still_shared.contains(&rel.to_ascii_lowercase()))
        .collect();
    for rel in files.keys() {
        fsx::copy(&fsx::join(&source.dir, rel)?, &layout.file(&Layout::stashed(id, rel))?)?;
    }
    let name = state::display_name(id).to_owned();
    next.locales.insert(id.clone(), Locale { name, files });
    next.save(layout)?;
    *state = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale;
    use crate::testing::{Fixture, read};

    #[test]
    fn import_tracks_only_differences() -> Result<()> {
        let fx = Fixture::imported()?;
        let state = State::load(&fx.layout)?;
        let files =
            |id: &str| state.locales[id].files.keys().map(String::as_str).collect::<Vec<_>>();
        assert_eq!(state.active, "en");
        assert_eq!(files("en"), ["MANUAL.pdf", "PARKAN.EXE", "SPVOICE.LIB"]);
        assert_eq!(files("ru"), ["PARKAN.EXE", "SPVOICR.LIB", "manual.PDF"]);
        assert_eq!(state.shared.keys().collect::<Vec<_>>(), ["BIN.LIB", "MUSIC/Track02.ogg"]);
        assert!(!fx.layout.file("GAME1.SAV")?.exists());
        assert!(!fx.layout.file("unins000.exe")?.exists());
        assert_eq!(locale::verify(&fx.layout, &state)?, []);
        Ok(())
    }

    #[test]
    fn third_locale_splits_a_shared_file_for_everyone() -> Result<()> {
        let fx = Fixture::imported()?;
        let mut state = State::load(&fx.layout)?;
        let de = fx.source("de");
        fs::create_dir_all(de.dir.join("MUSIC"))?;
        for (rel, text) in
            [("PARKAN.EXE", "exe de"), ("BIN.LIB", "bin de"), ("MUSIC/Track02.ogg", "ogg")]
        {
            fs::write(de.dir.join(rel), text)?;
        }
        add(&fx.layout, &mut state, &de)?;
        assert_eq!(state.shared.keys().collect::<Vec<_>>(), ["MUSIC/Track02.ogg"]);
        for (id, bin) in [("de", "bin de"), ("ru", "bin"), ("en", "bin")] {
            locale::switch(&fx.layout, &mut state, id)?;
            assert_eq!(read(&fx.layout, "BIN.LIB")?, bin);
            assert_eq!(locale::verify(&fx.layout, &state)?, []);
        }
        Ok(())
    }

    #[test]
    fn edited_shared_files_stay_shared() -> Result<()> {
        let fx = Fixture::imported()?;
        let mut state = State::load(&fx.layout)?;
        locale::remove(&fx.layout, &mut state, "ru")?;
        fs::write(fx.layout.file("BIN.LIB")?, "modded")?;
        add(&fx.layout, &mut state, &fx.source("ru"))?;
        assert!(state.shared.contains_key("BIN.LIB"));
        Ok(())
    }

    #[test]
    fn failed_import_leaves_nothing_behind() -> Result<()> {
        let fx = Fixture::new()?;
        let gone = Source { locale: "ru".into(), dir: fx.source("missing").dir };
        assert!(create(&fx.layout.root, &[fx.source("en"), gone]).is_err());
        assert!(!fx.layout.root.exists());
        assert!(!fx.layout.root.with_file_name("game.partial").exists());
        Ok(())
    }

    #[test]
    fn import_refuses_occupied_or_nested_destination() -> Result<()> {
        let fx = Fixture::imported()?;
        assert!(create(&fx.layout.root, &[fx.source("en")]).is_err());
        let en = fx.source("en");
        assert!(create(&en.dir.join("nested"), std::slice::from_ref(&en)).is_err());
        assert!(!en.dir.join("nested.partial").exists());
        Ok(())
    }

    #[test]
    fn source_locale_comes_from_prefix_or_metadata() -> Result<()> {
        let fx = Fixture::new()?;
        let dir = fx.source("en").dir;
        let text = dir.to_str().context("path")?;
        assert_eq!(Source::parse(text)?.locale, "en");
        assert_eq!(Source::parse(&format!("de={text}"))?.locale, "de");
        fs::remove_file(dir.join("goggame-1.info"))?;
        assert!(Source::parse(text).is_err());
        Ok(())
    }
}
