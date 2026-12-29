//! The game's archives, and levels loaded from them.

use crate::movers;
use crate::render::Camera;
use crate::scene::{
    Gate, Scene, Sprite, Surface, Texture, Vertex, WAYPOINTS, start, texel_density,
};
use crate::walk::{EYE_HEIGHT, Solid};
use anyhow::{Context, Result};
use parkan_formats::archive::Archive;
use parkan_formats::image::Palette;
use parkan_formats::level::Level;
use parkan_formats::world::World;
use std::collections::HashMap;
use std::fs;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

const ROBOTS: i16 = 1002;
/// The first is `BS1.WAV`.
const NOISES: std::ops::RangeInclusive<i16> = 400..=444;

/// What `TOOLS.LIB/PARKAN.SCT` and `WALK3D.DLL` say about objects that are
/// always there: kinds, size, pictures in `SYS.LIB`.
const SPRITES: [(RangeInclusive<i16>, f32, &[&str]); 6] = [
    (30..=30, 256.0, &["TREE00.NGB"]),
    (31..=31, 256.0, &["TREE10.NGB"]),
    (32..=32, 256.0, &["TREE20.NGB"]),
    (33..=33, 256.0, &["TREE30.NGB"]),
    (300..=304, 64.0, LUSTRE),
    (350..=350, 64.0, LUSTRE),
];
const LUSTRE: &[&str] = &["LUSTRE1.NGB", "LUSTRE2.NGB", "LUSTRE3.NGB", "LUSTRE4.NGB"];

/// The game's archives needed to show levels.
pub struct Library {
    pub system: Archive,
    worlds: Archive,
    levels: Archive,
    textures: Archive,
    pub palette: Palette,
}

impl Library {
    pub fn open(game: &Path) -> Result<Self> {
        let system = open_archive(game, "SYS.LIB")?;
        let entry = system.find("PAL1.PAL").context("no PAL1.PAL in SYS.LIB")?;
        Ok(Self {
            worlds: open_archive(game, "WLD.LIB")?,
            levels: open_archive(game, "BIN.LIB")?,
            textures: open_archive(game, "TEXTURES.LIB")?,
            palette: Palette::parse(&system.read(entry)?)?,
            system,
        })
    }

    pub fn level_names(&self) -> Vec<String> {
        let names = self.levels.entries().iter().filter_map(|e| e.name.strip_suffix(".BIN"));
        let mut names: Vec<_> = names.map(str::to_owned).collect();
        names.sort();
        names
    }

    pub fn load(&self, name: &str) -> Result<(Scene, Camera)> {
        let file = format!("{name}.BIN");
        let entry = self.levels.find(&file).with_context(|| format!("no level {name}"))?;
        let level = Level::parse(&self.levels.read(entry)?).with_context(|| file)?;
        let scene = self.build(&level)?;
        let camera = start(&level, &scene);
        Ok((scene, camera))
    }

    pub fn world(&self, name: &str) -> Result<Option<World>> {
        let Some(entry) = self.worlds.find(&format!("{name}.WLD")) else { return Ok(None) };
        World::parse(&self.worlds.read(entry)?).with_context(|| format!("world {name}")).map(Some)
    }

    /// The first world with a level: its name, and the level's number there.
    pub fn world_of(&self, level: &str) -> Result<Option<(String, World, usize)>> {
        for entry in self.worlds.entries() {
            let world = World::parse(&self.worlds.read(entry)?)
                .with_context(|| format!("world {}", entry.name))?;
            let zone = world.zones.iter().position(|zone| zone.level.eq_ignore_ascii_case(level));
            if let Some(zone) = zone {
                let name = entry.name.trim_end_matches(".WLD").to_owned();
                return Ok(Some((name, world, zone)));
            }
        }
        Ok(None)
    }

    fn build(&self, level: &Level) -> Result<Scene> {
        let mut known = HashMap::new();
        let (movers, slides) = movers::find(level);
        let mut scene = Scene { movers, ..Scene::default() };
        for (i, polygon) in level.polygons().enumerate() {
            let name = polygon.texture.as_str();
            let texture = if let Some(&index) = known.get(name) {
                index
            } else {
                let texture = self.texture(&self.textures, name, None)?;
                scene.textures.push(texture);
                known.insert(name, scene.textures.len() - 1);
                scene.textures.len() - 1
            };
            let corners: Vec<_> = polygon
                .corners
                .iter()
                .map(|c| Vertex { position: level.vertices[c.vertex], uv: c.uv, light: c.light })
                .collect();
            let texel_density = texel_density(&corners, &scene.textures[texture]);
            let slide = slides.get(&i).copied();
            let [a, b, c, d] = level.positions(polygon);
            scene.solids.extend([[a, b, c], [a, c, d]].map(|corners| Solid::new(corners, slide)));
            if let Some(number) = polygon.gate {
                scene.gates.push(Gate::new(number, [a, b, c, d]));
            }
            scene.surfaces.push(Surface { corners, texture, texel_density, slide });
        }
        for (kinds, size, names) in SPRITES {
            let objects: Vec<_> =
                level.objects.iter().filter(|object| kinds.contains(&object.kind)).collect();
            if objects.is_empty() {
                continue;
            }
            let first = scene.textures.len();
            for name in names {
                scene.textures.push(self.texture(&self.system, name, Some(0))?);
            }
            let frames: Vec<_> = (first..scene.textures.len()).collect();
            scene.sprites.extend(objects.iter().map(|object| {
                let [x, y, z] = object.position;
                let center = [x, y, z + size / 2.0];
                Sprite {
                    center,
                    size,
                    frames: frames.clone(),
                    glow: names == LUSTRE,
                    mirrored: false,
                }
            }));
        }
        for object in &level.objects {
            if NOISES.contains(&object.kind) {
                let number = usize::try_from(object.kind - NOISES.start() + 1)?;
                scene.places.noises.push((number, object.position));
            } else if WAYPOINTS.contains(&object.kind) {
                let [x, y, z] = object.position;
                let Some([x, y, eye]) = scene.stand([x, y, z + EYE_HEIGHT]) else { continue };
                let robots = object.kind == ROBOTS;
                let places =
                    if robots { &mut scene.places.robots } else { &mut scene.places.items };
                places.push([x, y, eye - EYE_HEIGHT]);
            }
        }
        Ok(scene)
    }

    fn texture(&self, archive: &Archive, name: &str, transparent: Option<u8>) -> Result<Texture> {
        let entry = archive.find(name).with_context(|| format!("no texture {name}"))?;
        Texture::parse(&archive.read(entry)?, &self.palette, transparent)
            .with_context(|| format!("texture {name}"))
    }
}

/// Finds a file or folder; its name may have any case on disk.
pub fn find_file(folder: &Path, name: &str) -> Result<Option<PathBuf>> {
    let context = || format!("open {}", folder.display());
    for entry in fs::read_dir(folder).with_context(context)? {
        let entry = entry.with_context(context)?;
        if entry.file_name().eq_ignore_ascii_case(name) {
            return Ok(Some(entry.path()));
        }
    }
    Ok(None)
}

pub fn open_archive(game: &Path, name: &str) -> Result<Archive> {
    let path =
        find_file(game, name)?.with_context(|| format!("no {name} in {}", game.display()))?;
    let data = fs::read(&path).with_context(|| format!("read {}", path.display()))?;
    Archive::parse(data).with_context(|| format!("open {}", path.display()))
}
