//! Switching the active locale by moving its files in and out of the game
//! folder. Moves are renames inside one volume, so a switch is instant and
//! needs no extra disk space. A journal makes an interrupted switch resume.

use crate::fsx;
use crate::layout::Layout;
use crate::state::State;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;

#[derive(Debug, Serialize, Deserialize)]
struct Journal {
    to: String,
    /// Paths relative to the game root, applied in order.
    moves: Vec<(String, String)>,
}

/// Finishes a switch that was interrupted (crash, power loss).
pub fn recover(layout: &Layout, state: &mut State) -> Result<bool> {
    let path = layout.journal_file();
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
    };
    let journal: Journal =
        serde_json::from_slice(&bytes).with_context(|| format!("parse {}", path.display()))?;
    state.locale(&journal.to)?;
    apply(layout, &journal.moves)?;
    state.active = journal.to;
    state.save(layout)?;
    fs::remove_file(&path)?;
    Ok(true)
}

/// Makes `target` the active locale. Returns false if it already was.
pub fn switch(layout: &Layout, state: &mut State, target: &str) -> Result<bool> {
    recover(layout, state)?;
    if state.active == target {
        return Ok(false);
    }
    let from = state.locale(&state.active)?;
    let to = state.locale(target)?;
    let outgoing = from.files.keys().map(|rel| (rel.clone(), Layout::stashed(&state.active, rel)));
    let incoming = to.files.keys().map(|rel| (Layout::stashed(target, rel), rel.clone()));
    let moves: Vec<_> = outgoing.chain(incoming).collect();

    // Check everything before touching anything.
    for (src, dst) in &moves {
        ensure!(fsx::exists(&layout.file(src)?), "missing {src}; run `parkan-launcher verify`");
        // Case-insensitive file systems see MANUAL.pdf where manual.PDF is
        // about to arrive; that file leaves first, so it is no conflict.
        let leaving = from.files.keys().any(|rel| rel.eq_ignore_ascii_case(dst));
        if fsx::exists(&layout.file(dst)?) && !leaving {
            bail!("{dst} already exists; move it away before switching locale");
        }
    }

    let journal = Journal { to: target.to_owned(), moves };
    fsx::write_atomic(&layout.journal_file(), &serde_json::to_vec(&journal)?)?;
    recover(layout, state)
}

/// Each move is idempotent: an existing destination means it is done. That
/// holds because `switch` checked that no destination existed beforehand.
fn apply(layout: &Layout, moves: &[(String, String)]) -> Result<()> {
    for (src, dst) in moves {
        let (src_path, dst_path) = (layout.file(src)?, layout.file(dst)?);
        if fsx::exists(&dst_path) {
            continue;
        }
        ensure!(fsx::exists(&src_path), "cannot continue locale switch: {src} is missing");
        fsx::rename(&src_path, &dst_path)?;
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum Problem {
    Missing(String),
    Modified(String),
}

/// Compares every tracked file with the checksum recorded at import.
pub fn verify(layout: &Layout, state: &State) -> Result<Vec<Problem>> {
    let shared = state.shared.iter().map(|(rel, sha)| (rel.clone(), sha));
    let localized = state.locales.iter().flat_map(|(id, locale)| {
        locale.files.iter().map(move |(rel, sha)| {
            let rel = if *id == state.active { rel.clone() } else { Layout::stashed(id, rel) };
            (rel, sha)
        })
    });
    let mut problems = Vec::new();
    for (rel, sha) in shared.chain(localized) {
        let path = layout.file(&rel)?;
        if !path.is_file() {
            problems.push(Problem::Missing(rel));
        } else if fsx::sha256_file(&path)? != *sha {
            problems.push(Problem::Modified(rel));
        }
    }
    Ok(problems)
}

/// Deletes an inactive locale's files.
pub fn remove(layout: &Layout, state: &mut State, id: &str) -> Result<()> {
    state.locale(id)?;
    ensure!(state.active != id, "{id} is active; switch to another locale first");
    state.locales.remove(id);
    state.save(layout)?;
    let dir = layout.stash_dir(id);
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import;
    use crate::testing::{Fixture, read};

    #[test]
    fn switch_round_trip_restores_every_file() -> Result<()> {
        let fx = Fixture::imported()?;
        let layout = &fx.layout;
        let mut state = State::load(layout)?;
        assert!(!switch(layout, &mut state, "en")?);
        assert!(switch(layout, &mut state, "ru")?);
        assert_eq!(read(layout, "PARKAN.EXE")?, "exe ru");
        assert_eq!(read(layout, "SPVOICR.LIB")?, "voice ru");
        assert!(!layout.file("SPVOICE.LIB")?.exists());
        assert_eq!(read(layout, "manual.PDF")?, "manual ru");
        assert_eq!(State::load(layout)?.active, "ru");
        assert_eq!(verify(layout, &state)?, []);

        assert!(switch(layout, &mut state, "en")?);
        assert_eq!(read(layout, "MANUAL.pdf")?, "manual en");
        assert_eq!(verify(layout, &state)?, []);
        Ok(())
    }

    #[test]
    fn interrupted_switch_resumes_from_any_move() -> Result<()> {
        let total = {
            let fx = Fixture::imported()?;
            let state = State::load(&fx.layout)?;
            state.locales.values().map(|l| l.files.len()).sum::<usize>()
        };
        for done in 0..=total {
            let fx = Fixture::imported()?;
            let layout = &fx.layout;
            let mut state = State::load(layout)?;
            let moves: Vec<_> = (state.locales["en"].files.keys())
                .map(|rel| (rel.clone(), Layout::stashed("en", rel)))
                .chain(
                    (state.locales["ru"].files.keys())
                        .map(|rel| (Layout::stashed("ru", rel), rel.clone())),
                )
                .collect();
            apply(layout, &moves[..done])?;
            let journal = Journal { to: "ru".into(), moves };
            fsx::write_atomic(&layout.journal_file(), &serde_json::to_vec(&journal)?)?;

            assert!(recover(layout, &mut state)?);
            assert_eq!(state.active, "ru");
            assert_eq!(verify(layout, &state)?, [], "after {done} moves");
            assert!(!recover(layout, &mut state)?);
        }
        Ok(())
    }

    #[test]
    fn switch_refuses_to_overwrite_unknown_files() -> Result<()> {
        let fx = Fixture::imported()?;
        let mut state = State::load(&fx.layout)?;
        fs::write(fx.layout.file("SPVOICR.LIB")?, "mine")?;
        assert!(switch(&fx.layout, &mut state, "ru").is_err());
        assert_eq!(read(&fx.layout, "SPVOICR.LIB")?, "mine");
        assert_eq!(read(&fx.layout, "PARKAN.EXE")?, "exe en");
        Ok(())
    }

    #[test]
    fn verify_reports_missing_and_modified() -> Result<()> {
        let fx = Fixture::imported()?;
        let state = State::load(&fx.layout)?;
        fs::remove_file(fx.layout.file("BIN.LIB")?)?;
        fs::write(fx.layout.file("PARKAN.EXE")?, "patched")?;
        assert_eq!(
            verify(&fx.layout, &state)?,
            [Problem::Missing("BIN.LIB".into()), Problem::Modified("PARKAN.EXE".into())]
        );
        Ok(())
    }

    #[test]
    fn removed_locale_can_be_added_again() -> Result<()> {
        let fx = Fixture::imported()?;
        let mut state = State::load(&fx.layout)?;
        assert!(remove(&fx.layout, &mut state, "en").is_err());
        remove(&fx.layout, &mut state, "ru")?;
        assert!(!fx.layout.stash_dir("ru").exists());
        assert!(switch(&fx.layout, &mut state, "ru").is_err());

        import::add(&fx.layout, &mut state, &fx.source("ru"))?;
        assert!(switch(&fx.layout, &mut state, "ru")?);
        assert_eq!(verify(&fx.layout, &state)?, []);
        Ok(())
    }
}
