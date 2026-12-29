//! Reads every file of an original installation. Run with
//! `PARKAN="path/to/Parkan" cargo test -- --ignored`.

use anyhow::{Context, Result, bail, ensure};
use parkan_formats::archive::Archive;
use parkan_formats::dialogue::Dialogue;
use parkan_formats::film::Film;
use parkan_formats::font::Font;
use parkan_formats::image::{is_texture, parse_texture};
use parkan_formats::level::Level;
use parkan_formats::lighting::Lighting;
use parkan_formats::manual;
use parkan_formats::model::Model;
use parkan_formats::scenario;
use parkan_formats::script::Script;
use parkan_formats::sprite::{Sprite, is_sprite};
use parkan_formats::starmap::StarMap;
use parkan_formats::world::World;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::{env, fs};

/// Names have a different case in different editions.
fn read(name: &str) -> Result<Vec<u8>> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    for entry in fs::read_dir(game)? {
        let entry = entry?;
        if entry.file_name().eq_ignore_ascii_case(name) {
            return fs::read(entry.path()).with_context(|| name.to_owned());
        }
    }
    bail!("no {name}")
}

fn archive(name: &str) -> Result<Archive> {
    Archive::parse(read(name)?).with_context(|| name.to_owned())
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

#[test]
#[ignore = "needs an original installation"]
fn data_of_the_space_game() -> Result<()> {
    assert_eq!(all("SP3DOB.LIB", ".3D", Model::parse)?, 19);
    assert_eq!(all("SPSCENAR.LIB", ".EVE", scenario::parse)?, 10);
    assert_eq!(all("SPDIALOG.LIB", ".ROB", Dialogue::parse)?, 18);
    let map = StarMap::parse(&read("STARSEC1.DBN")?)?;
    assert_eq!((map.systems.len(), map.planets.len()), (281, 449));
    // The game makes this one up when it is first played.
    let start = read("STARSEC0.DBN").ok().map(|data| StarMap::parse(&data)).transpose()?;
    for map in start.iter().chain([&map]) {
        for (i, system) in map.systems.iter().enumerate() {
            assert!(system.planets.clone().all(|planet| map.planets[planet].system == i));
        }
        for (i, planet) in map.planets.iter().enumerate() {
            assert!(planet.satellites.clone().all(|moon| map.satellites[moon].planet == i));
        }
    }
    Ok(())
}

#[test]
#[ignore = "needs an original installation"]
fn films() -> Result<()> {
    let folder = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?).join("MUSIC");
    let mut count = 0;
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if !path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("nav")) {
            continue;
        }
        let name = || path.display().to_string();
        let mut film = Film::open(BufReader::new(File::open(&path)?)).with_context(name)?;
        assert_eq!(film.width, 640);
        // The sound of some films ends a second before the pictures.
        let sound = film.sound().with_context(name)?.len() * 500 / usize::try_from(film.rate)?;
        let pictures = film.len() * usize::try_from(film.pause)?;
        assert!(
            sound < pictures + 300 && pictures < sound + 1300,
            "{path:?}: {sound} and {pictures} ms"
        );
        match film.decoder()? {
            Some(mut decoder) => {
                for i in 0..film.len() {
                    decoder.decode(&film.picture(i)?).with_context(name)?;
                }
                count += 1;
            }
            None => assert_eq!(&film.codec, b"iv41", "{path:?}"),
        }
    }
    // The introduction differs between languages.
    assert!(matches!(count, 50 | 54), "{count} films");
    Ok(())
}

#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_manual_has_its_pictures() -> Result<()> {
    let manual = read("PARKANE.HLP").or_else(|_| read("PARKANR.HLP"))?;
    let pages = manual::parse(&manual)?;
    let library = archive("HELP.LIB")?;
    let pictures: Vec<_> = pages.iter().filter_map(|page| page.picture.as_deref()).collect();
    for name in &pictures {
        let entry = library.find(name).with_context(|| format!("no {name}"))?;
        Sprite::parse(&library.read(entry)?).with_context(|| (*name).to_owned())?;
    }
    ensure!(pages.len() > 20 && pictures.len() > 10, "{} pages", pages.len());
    Ok(())
}
