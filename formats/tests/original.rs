//! Reads every file of an original installation. Run with
//! `PARKAN="path/to/Parkan" cargo test -- --ignored`.

use anyhow::{Context, Result, ensure};
use parkan_formats::archive::Archive;
use parkan_formats::font::Font;
use parkan_formats::image::{is_texture, parse_texture};
use parkan_formats::level::Level;
use parkan_formats::lighting::Lighting;
use parkan_formats::model::Model;
use parkan_formats::script::Script;
use parkan_formats::sprite::{Sprite, is_sprite};
use parkan_formats::world::World;
use std::path::PathBuf;
use std::{env, fs};

fn archive(name: &str) -> Result<Archive> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    Archive::parse(fs::read(game.join(name)).with_context(|| name.to_owned())?)
}

/// Parses all entries with an extension; returns how many there were.
fn all<T>(name: &str, extension: &str, parse: fn(&[u8]) -> Result<T>) -> Result<usize> {
    let archive = archive(name)?;
    let entries = archive.entries().iter().filter(|entry| entry.name.ends_with(extension));
    let mut count = 0;
    for entry in entries {
        parse(&archive.read(entry)?).with_context(|| entry.name.clone())?;
        count += 1;
    }
    Ok(count)
}

#[test]
#[ignore = "needs an original installation"]
fn levels_worlds_models_and_fonts() -> Result<()> {
    assert_eq!(all("BIN.LIB", ".BIN", Level::parse)?, 204);
    assert_eq!(all("WLD.LIB", ".WLD", World::parse)?, 48);
    assert_eq!(all("OBJ3D.LIB", ".3D", Model::parse)?, 37);
    assert_eq!(all("TOOLS.LIB", ".NFT", Font::parse)?, 4);
    Ok(())
}

#[test]
#[ignore = "needs an original installation"]
fn lighting_belongs_to_the_levels() -> Result<()> {
    let levels = archive("BIN.LIB")?;
    for entry in levels.entries() {
        let Some(name) = entry.name.strip_suffix(".LGT") else { continue };
        let lighting = Lighting::parse(&levels.read(entry)?).with_context(|| entry.name.clone())?;
        let level = levels.find(&format!("{name}.BIN")).with_context(|| format!("no {name}"))?;
        let level = Level::parse(&levels.read(level)?)?;
        ensure!(level.polygons().count() == lighting.polygons.len(), "{name} has other polygons");
        let dark = lighting.polygons.iter().filter(|triangles| triangles.is_empty()).count();
        ensure!(dark <= 1, "{name} has {dark} polygons without light");
    }
    Ok(())
}

#[test]
#[ignore = "needs an original installation"]
fn pictures() -> Result<()> {
    for name in ["ROBOT.LIB", "HEAD.LIB", "SYS.LIB", "INVENT.LIB"] {
        let archive = archive(name)?;
        for entry in archive.entries() {
            let data = archive.read(entry)?;
            let result = if is_texture(&data) {
                parse_texture(&data).map(drop)
            } else if is_sprite(&data) {
                Sprite::parse(&data).map(drop)
            } else {
                Ok(())
            };
            result.with_context(|| format!("{name}: {}", entry.name))?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "needs an original installation"]
fn the_script_names_existing_files() -> Result<()> {
    let tools = archive("TOOLS.LIB")?;
    let script = tools.find("PARKAN.SCT").context("no script")?;
    let script = Script::parse(&tools.read(script)?)?;
    let sounds = archive("WSOUND.LIB")?;
    for sound in script.sounds.iter().flatten() {
        ensure!(sounds.find(sound).is_some(), "no {sound}");
    }
    let mut missing = Vec::new();
    for sequence in script.sequences.iter().filter(|sequence| sequence.length > 0) {
        let archive = archive(&sequence.library.to_ascii_uppercase())?;
        missing.extend(sequence.names()?.into_iter().filter(|name| archive.find(name).is_none()));
    }
    // Left over; no prototype uses them.
    assert_eq!(missing, ["EXPL10.NGB", "EXPL11.NGB", "EXPL12.NGB"]);
    Ok(())
}
