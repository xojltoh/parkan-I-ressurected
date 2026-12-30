//! The game's archives, and levels loaded from them.

use crate::light;
use crate::movers;
use crate::render::Camera;
use crate::rooms::Rivals;
use crate::scene::{
    Gate, Lamp, Scene, Screen, Sprite, Surface, Texture, Vertex, WAYPOINTS, start, texel_density,
};
use crate::walk::{EYE_HEIGHT, Solid};
use crate::works;
use anyhow::{Context, Result};
use parkan_formats::archive::Archive;
use parkan_formats::image::Palette;
use parkan_formats::level::{Level, Object};
use parkan_formats::lighting::Lighting;
use parkan_formats::world::World;
use parkan_space::visit::Works;
use std::collections::HashMap;
use std::fs;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

const ITEMS: i16 = 1001;
const ROBOTS: i16 = 1002;
const SECRETS: i16 = 1003;
/// The first is `BS1.WAV`.
const NOISES: RangeInclusive<i16> = 400..=444;

/// What `TOOLS.LIB/PARKAN.SCT` and `WALK3D.DLL` say about objects that are
/// always there: kinds, size, pictures in `SYS.LIB`.
const SPRITES: [(RangeInclusive<i16>, f32, &[&str]); 4] = [
    (30..=30, 256.0, &["TREE00.NGB"]),
    (31..=31, 256.0, &["TREE10.NGB"]),
    (32..=32, 256.0, &["TREE20.NGB"]),
    (33..=33, 256.0, &["TREE30.NGB"]),
];
/// Places for things that nobody can get to (found by `explore.rs`). What is
/// put there would be lost.
const OUT_OF_REACH: [(&str, [f32; 2]); 6] = [
    ("034N", [3242.0, 298.0]),
    ("ZH_Z5", [-4927.0, 4339.0]),
    ("031", [1916.0, 4404.0]),
    ("031", [2070.0, 5402.0]),
    ("ZONE_42", [1951.0, 736.0]),
    ("ZONE_45", [-3202.0, -608.0]),
];
const LAMPS: RangeInclusive<i16> = 300..=304;
const LAMP_SIZE: f32 = 64.0;
const LAMP_PICTURES: [&str; 4] = ["LUSTRE1.NGB", "LUSTRE2.NGB", "LUSTRE3.NGB", "LUSTRE4.NGB"];

/// How many levels there are that one can get to, and how many of them have
/// places for robots, for items, for what is hidden, and computers.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Extent {
    pub levels: usize,
    pub with_robots: usize,
    pub with_items: usize,
    pub with_secrets: usize,
    pub with_screens: usize,
}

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
        crate::russian::choose(is_russian(game)?);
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

    fn level(&self, name: &str) -> Result<Level> {
        let file = format!("{name}.BIN");
        let entry = self.levels.find(&file).with_context(|| format!("no level {name}"))?;
        Level::parse(&self.levels.read(entry)?).with_context(|| file)
    }

    /// What there is in the levels of a station that one can get to.
    pub fn survey(&self, world: &World, works: Option<Works>) -> Result<Extent> {
        let levels = world.zones.iter().map(|zone| self.level(&zone.level));
        let levels: Vec<_> = levels.collect::<Result<_>>()?;
        let reachable = works::reachable(world, &levels, works);
        let mut extent = Extent::default();
        for level in
            levels.iter().zip(reachable).filter_map(|(level, is_there)| is_there.then_some(level))
        {
            let has = |kind| {
                let is_open =
                    |object: &Object| works::is_open(level.rooms[usize::from(object.zone)], works);
                usize::from(
                    level.objects.iter().any(|object| object.kind == kind && is_open(object)),
                )
            };
            extent.levels += 1;
            extent.with_robots += has(ROBOTS);
            extent.with_items += has(ITEMS);
            extent.with_secrets += has(SECRETS);
            extent.with_screens += usize::from(level.screens().any(|(_, is_ours)| !is_ours));
        }
        Ok(extent)
    }

    /// Without what a planet does not have, if it is one.
    pub fn load(&self, name: &str, works: Option<Works>) -> Result<(Scene, Camera)> {
        let mut level = self.level(name)?;
        if let Some(works) = works {
            works::close(&mut level, works);
        }
        let file = format!("{name}.LGT");
        let lighting = match self.levels.find(&file) {
            Some(entry) => Lighting::parse(&self.levels.read(entry)?).with_context(|| file)?,
            None => Lighting::default(),
        };
        let mut scene = self.build(&level, &lighting)?;
        scene.places.items.retain(|[x, y, _]| {
            let is_lost = |place: [f32; 2]| (x - place[0]).hypot(y - place[1]) < 2.0;
            let lost = OUT_OF_REACH.iter().filter(|(level, _)| level.eq_ignore_ascii_case(name));
            !lost.into_iter().any(|&(_, place)| is_lost(place))
        });
        let camera = start(&level, &scene);
        Ok((scene, camera))
    }

    #[cfg(test)]
    pub fn world_names(&self) -> Vec<String> {
        let names = self.worlds.entries().iter().filter_map(|e| e.name.strip_suffix(".WLD"));
        names.map(str::to_owned).collect()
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

    fn build(&self, level: &Level, lighting: &Lighting) -> Result<Scene> {
        let mut known = HashMap::new();
        let whiteness = Palette::whiteness();
        let (movers, slides) = movers::find(level);
        let lamps = level.objects.iter().filter(|object| LAMPS.contains(&object.kind)).count();
        let rivals = Rivals::find(level);
        let mut scene = Scene { movers, rooms: level.rooms.clone(), rivals, ..Scene::default() };
        for (i, polygon) in level.polygons().enumerate() {
            let name = polygon.texture.as_str();
            let texture = if let Some(&index) = known.get(name) {
                index
            } else {
                let first = scene.textures.len();
                let palette = if polygon.water { &whiteness } else { &self.palette };
                // Some archives lack the first ones.
                let exists = |frame: &String| frame == name || self.textures.find(frame).is_some();
                for frame in frames(name).into_iter().filter(exists) {
                    scene.textures.push(Self::texture(&self.textures, &frame, palette, None)?);
                }
                scene.textures[first].frames = scene.textures.len() - first;
                known.insert(name, first);
                first
            };
            let corners: Vec<_> = polygon
                .corners
                .iter()
                .map(|c| Vertex { position: level.vertices[c.vertex], uv: c.uv, light: c.light })
                .collect();
            let texel_density = texel_density(&corners, &scene.textures[texture]);
            let slide = slides.get(&i).copied();
            let [a, b, c, d] = level.positions(polygon);
            let triangles = [[a, b, c], [a, c, d]];
            if let Some(room) = polygon.zones[0].filter(|_| i >= level.walls.len()) {
                scene.grounds.extend(triangles.map(|corners| (corners, room)));
            }
            if !polygon.water {
                let solid = |corners| Solid::new(corners, slide).of(polygon.zones);
                scene.solids.extend(triangles.map(solid));
            }
            if let Some(number) = polygon.gate {
                let leaves = movers::leaves(level, polygon);
                let leaf = leaves.first().map(|&i| level.positions(&level.walls[i]));
                let mut gate = Gate::new(number, [a, b, c, d], leaf);
                gate.room = polygon.zones[0];
                scene.gates.push(gate);
            }
            let rooms = polygon.zones;
            let surface =
                Surface { corners, texture, texel_density, slide, lamplight: Vec::new(), rooms };
            let triangles = lighting.polygons.get(i).map_or(&[][..], Vec::as_slice);
            let surfaces = if polygon.water { &mut scene.water } else { &mut scene.surfaces };
            surfaces.extend(light::apply(surface, triangles, lamps));
        }
        for (kinds, size, names) in SPRITES {
            scene.sprites.extend(self.sprites(level, &kinds, size, names, &mut scene.textures)?);
        }
        let lamps = self.sprites(level, &LAMPS, LAMP_SIZE, &LAMP_PICTURES, &mut scene.textures)?;
        let lamp = |sprite| Lamp { sprite: Sprite { glow: true, ..sprite }, broken: false };
        scene.lamps = lamps.into_iter().map(lamp).collect();
        let center = |wall| {
            let [a, _, c, _] = level.positions(wall);
            std::array::from_fn(|i| f32::midpoint(a[i], c[i]))
        };
        let screen = |(wall, is_ours)| Screen { center: center(wall), is_ours };
        scene.screens = level.screens().map(screen).collect();
        scene.healers = level.healers().map(center).collect();
        for object in &level.objects {
            if NOISES.contains(&object.kind) {
                let number = usize::try_from(object.kind - NOISES.start() + 1)?;
                scene.places.noises.push((number, object.position));
            } else if WAYPOINTS.contains(&object.kind) {
                let [x, y, z] = object.position;
                let Some([x, y, eye]) = scene.stand([x, y, z + EYE_HEIGHT]) else { continue };
                let places = match object.kind {
                    ROBOTS => &mut scene.places.robots,
                    SECRETS => &mut scene.places.secrets,
                    _ => &mut scene.places.items,
                };
                let place = [x, y, eye - EYE_HEIGHT];
                places.push(place);
                scene.rivals.places.push((place, object.zone));
            }
        }
        Ok(scene)
    }

    /// Pictures of the objects of some kinds, in the order of the objects.
    fn sprites(
        &self,
        level: &Level,
        kinds: &RangeInclusive<i16>,
        size: f32,
        names: &[&str],
        textures: &mut Vec<Texture>,
    ) -> Result<Vec<Sprite>> {
        let objects = level.objects.iter().filter(|object| kinds.contains(&object.kind));
        let mut objects = objects.peekable();
        let first = textures.len();
        if objects.peek().is_some() {
            for name in names {
                textures.push(Self::texture(&self.system, name, &self.palette, Some(0))?);
            }
        }
        let frames: Vec<_> = (first..textures.len()).collect();
        let sprite = |&Object { position: [x, y, z], .. }: &Object| Sprite {
            center: [x, y, z + size / 2.0],
            size,
            frames: frames.clone(),
            glow: false,
            mirrored: false,
        };
        Ok(objects.map(sprite).collect())
    }

    fn texture(
        archive: &Archive,
        name: &str,
        palette: &Palette,
        transparent: Option<u8>,
    ) -> Result<Texture> {
        let entry = archive.find(name).with_context(|| format!("no texture {name}"))?;
        Texture::parse(&archive.read(entry)?, palette, transparent)
            .with_context(|| format!("texture {name}"))
    }
}

/// Whether the game speaks Russian; it has the manual of its language only.
pub fn is_russian(game: &Path) -> Result<bool> {
    Ok(find_file(game, "PARKANR.HLP")?.is_some())
}

/// The entries of an animated texture: `X.A4` is the last of four.
pub fn frames(name: &str) -> Vec<String> {
    let last = name.rsplit_once('.').and_then(|(stem, end)| {
        let number = end.strip_prefix(['A', 'a'])?.parse::<u8>().ok()?;
        (2..=9).contains(&number).then_some((stem, number))
    });
    match last {
        Some((stem, last)) => {
            let frames = (1..last).map(|frame| format!("{stem}.A{frame}"));
            frames.chain([name.to_owned()]).collect()
        }
        None => vec![name.to_owned()],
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
