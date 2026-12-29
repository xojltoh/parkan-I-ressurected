//! A level prepared for rendering.

use crate::movers::{self, Mover, Slide};
use crate::render::{Camera, Point, cross, dot, subtract};
use crate::walk::{EYE_HEIGHT, Solid, floor_below};
use anyhow::{Context, Result};
use parkan_formats::archive::Archive;
use parkan_formats::image::{self, Palette};
use parkan_formats::level::Level;
use parkan_formats::world::World;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// The object that marks where the player starts.
const START: i16 = 0;
/// Robots walk between these; they are always on the floor.
const WAYPOINTS: std::ops::RangeInclusive<i16> = 1001..=1003;
const ROBOTS: i16 = 1002;
/// The first is `BS1.WAV`.
const NOISES: std::ops::RangeInclusive<i16> = 400..=444;
/// How far from a gate players arrive, and how near they come to leave.
const ARRIVAL: f32 = 110.0;
/// A door's front may be 16 before the gate, and players are 36 wide.
const DEPARTURE: f32 = 60.0;

/// What `TOOLS.LIB/PARKAN.SCT` and `WALK3D.DLL` say about objects that are
/// always there: kinds, size, pictures in `SYS.LIB`.
const SPRITES: [(std::ops::RangeInclusive<i16>, f32, &[&str]); 6] = [
    (30..=30, 256.0, &["TREE00.NGB"]),
    (31..=31, 256.0, &["TREE10.NGB"]),
    (32..=32, 256.0, &["TREE20.NGB"]),
    (33..=33, 256.0, &["TREE30.NGB"]),
    (300..=304, 64.0, LUSTRE),
    (350..=350, 64.0, LUSTRE),
];
const LUSTRE: &[&str] = &["LUSTRE1.NGB", "LUSTRE2.NGB", "LUSTRE3.NGB", "LUSTRE4.NGB"];

#[derive(Default)]
pub struct Scene {
    pub surfaces: Vec<Surface>,
    pub textures: Vec<Texture>,
    pub sprites: Vec<Sprite>,
    pub movers: Vec<Mover>,
    pub solids: Vec<Solid>,
    pub gates: Vec<Gate>,
    pub places: Places,
}

/// Places on the floor that the level marks for a purpose.
#[derive(Default)]
pub struct Places {
    /// Where robots appear and walk to.
    pub robots: Vec<Point>,
    pub items: Vec<Point>,
    /// Sources of a noise, by its number.
    pub noises: Vec<(usize, Point)>,
}

/// A closed door that leads to another level.
pub struct Gate {
    pub number: usize,
    /// The middle of its lower edge.
    pub center: Point,
    /// Direction into the level.
    pub normal: Point,
    half_width: f32,
}

/// A square picture that always faces the camera.
pub struct Sprite {
    pub center: Point,
    pub size: f32,
    pub frames: Vec<usize>,
    /// It adds light to what is behind it.
    pub glow: bool,
    pub mirrored: bool,
}

pub struct Surface {
    pub corners: Vec<Vertex>,
    pub texture: usize,
    /// Texels per unit of length.
    pub texel_density: f32,
    pub slide: Option<Slide>,
}

#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub light: f32,
}

/// Mip levels, the largest first.
pub struct Texture {
    levels: Vec<Mip>,
}

struct Mip {
    width: usize,
    height: usize,
    /// `None` is transparent.
    pixels: Vec<Option<[u8; 3]>>,
}

impl Texture {
    pub fn parse(data: &[u8], palette: &Palette, transparent: Option<u8>) -> Result<Self> {
        let levels = image::parse_texture(data)?
            .into_iter()
            .map(|level| Mip {
                width: level.width,
                height: level.height,
                pixels: level
                    .pixels
                    .iter()
                    .map(|&index| (Some(index) != transparent).then(|| palette.color(index)))
                    .collect(),
            })
            .collect();
        Ok(Self { levels })
    }

    #[cfg(test)]
    pub fn solid(color: [u8; 3]) -> Self {
        Self { levels: vec![Mip { width: 1, height: 1, pixels: vec![Some(color)] }] }
    }

    pub fn width(&self) -> f32 {
        self.levels[0].width as f32
    }

    /// The nearest texel at repeating coordinates.
    pub fn sample(&self, u: f32, v: f32, texels_per_pixel: f32) -> Option<[u8; 3]> {
        let level = (texels_per_pixel as usize).max(1).ilog2() as usize;
        let mip = &self.levels[level.min(self.levels.len() - 1)];
        let at = |value: f32, size: usize| {
            ((value.rem_euclid(1.0) * size as f32) as usize).min(size - 1)
        };
        mip.pixels[at(v, mip.height) * mip.width + at(u, mip.width)]
    }
}

impl Scene {
    /// How far something is now from its place in the level file.
    pub fn offset(&self, slide: Option<Slide>) -> Point {
        slide.map_or([0.0; 3], |slide| {
            let open = self.movers[slide.mover].open;
            std::array::from_fn(|i| slide.start[i] + slide.distance[i] * open)
        })
    }

    /// The view of a player who comes through a gate.
    pub fn arrival(&self, gate: usize) -> Option<Camera> {
        let gate = self.gates.iter().find(|g| g.number == gate)?;
        let eye = [
            gate.center[0] + gate.normal[0] * ARRIVAL,
            gate.center[1] + gate.normal[1] * ARRIVAL,
            gate.center[2] + EYE_HEIGHT,
        ];
        let position = self.stand(eye)?;
        Some(Camera { position, yaw: gate.normal[1].atan2(gate.normal[0]), pitch: 0.0 })
    }

    /// The gate a player walks into.
    pub fn departure(&self, position: Point, feet: f32) -> Option<usize> {
        let at = |gate: &&Gate| {
            let away = subtract(position, gate.center);
            let ahead = away[0] * gate.normal[0] + away[1] * gate.normal[1];
            let aside = away[0] * gate.normal[1] - away[1] * gate.normal[0];
            (0.0..DEPARTURE).contains(&ahead)
                && aside.abs() < gate.half_width
                && (feet - gate.center[2]).abs() < EYE_HEIGHT
        };
        self.gates.iter().find(at).map(|gate| gate.number)
    }

    /// Puts the eye above the floor below it.
    pub fn stand(&self, [x, y, z]: Point) -> Option<Point> {
        floor_below(self, [x, y, z]).map(|floor| [x, y, floor + EYE_HEIGHT])
    }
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
            scene.solids.extend([[a, b, c], [a, c, d]].map(|corners| Solid { corners, slide }));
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

impl Gate {
    fn new(number: usize, corners: [Point; 4]) -> Self {
        let bound = |axis: usize, pick: fn(f32, f32) -> f32| {
            corners.iter().map(|c| c[axis]).reduce(pick).unwrap_or(0.0)
        };
        let [x, y] = [0, 1].map(|axis| [bound(axis, f32::min), bound(axis, f32::max)]);
        Self {
            number,
            center: [f32::midpoint(x[0], x[1]), f32::midpoint(y[0], y[1]), bound(2, f32::min)],
            normal: movers::normal(corners),
            half_width: (x[1] - x[0]).hypot(y[1] - y[0]) / 2.0,
        }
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

pub fn texel_density(corners: &[Vertex], texture: &Texture) -> f32 {
    let base = &texture.levels[0];
    let sides = [
        subtract(corners[1].position, corners[0].position),
        subtract(corners[2].position, corners[0].position),
    ];
    let normal = cross(sides[0], sides[1]);
    let area = dot(normal, normal).sqrt();
    let uv = |i: usize, axis: usize| corners[i].uv[axis] - corners[0].uv[axis];
    let uv_area = (uv(1, 0) * uv(2, 1) - uv(2, 0) * uv(1, 1)).abs();
    if area > 0.0 { (uv_area * (base.width * base.height) as f32 / area).sqrt() } else { 0.0 }
}

/// The start of the level, looking where the view is longest. Levels that are
/// always entered from another one have none: takes a place where robots walk
/// or a gate.
fn start(level: &Level, scene: &Scene) -> Camera {
    let marked = |kinds: std::ops::RangeInclusive<i16>| {
        let objects = level.objects.iter().filter(move |object| kinds.contains(&object.kind));
        objects.filter_map(|object| {
            let [x, y, z] = object.position;
            scene.stand([x, y, z + EYE_HEIGHT])
        })
    };
    let Some(position) = marked(START..=START).chain(marked(WAYPOINTS)).next() else {
        let nowhere = || {
            let position = level.vertices.first().copied().unwrap_or_default();
            Camera { position, yaw: 0.0, pitch: 0.0 }
        };
        return scene.gates.iter().find_map(|g| scene.arrival(g.number)).unwrap_or_else(nowhere);
    };
    let triangles: Vec<_> = scene.solids.iter().map(|solid| solid.corners).collect();
    let yaw = (0..16)
        .map(|i| i as f32 * std::f32::consts::TAU / 16.0)
        .max_by(|&a, &b| {
            let view = |yaw: f32| look(&triangles, position, [yaw.cos(), yaw.sin(), 0.0]);
            view(a).unwrap_or(0.0).total_cmp(&view(b).unwrap_or(0.0))
        })
        .unwrap_or(0.0);
    Camera { position, yaw, pitch: 0.0 }
}

/// Distance to the nearest triangle in a direction of length 1, or nothing if
/// there is none or its back is seen, that is, from outside the level.
fn look(triangles: &[[[f32; 3]; 3]], from: [f32; 3], direction: [f32; 3]) -> Option<f32> {
    let hits = triangles.iter().filter_map(|triangle| hit(triangle, from, direction));
    let (distance, front) = hits.min_by(|a, b| a.0.total_cmp(&b.0))?;
    front.then_some(distance)
}

/// How many times `direction` leads from a point to a triangle, and whether
/// its front is hit.
pub fn hit(&[a, b, c]: &[Point; 3], from: Point, direction: Point) -> Option<(f32, bool)> {
    let (ab, ac, offset) = (subtract(b, a), subtract(c, a), subtract(from, a));
    let across = cross(direction, ac);
    let facing = dot(ab, across);
    let around = cross(offset, ab);
    // How far along two of the sides.
    let sides = [dot(offset, across) / facing, dot(direction, around) / facing];
    let inside = sides[0] >= 0.0 && sides[1] >= 0.0 && sides[0] + sides[1] <= 1.0;
    let distance = dot(ac, around) / facing;
    (facing != 0.0 && inside && distance > 0.0).then_some((distance, facing > 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_repeats_and_uses_mip_levels() {
        let mip = |size: usize, base: u8| Mip {
            width: size,
            height: size,
            pixels: (0..size * size)
                .map(|i| Some([base + u8::try_from(i).unwrap_or(0); 3]))
                .collect(),
        };
        let texture = Texture { levels: vec![mip(2, 0), mip(1, 100)] };
        assert_eq!(texture.sample(0.75, 0.25, 1.0), Some([1; 3]));
        assert_eq!(texture.sample(-0.25, 5.75, 1.0), Some([3; 3]));
        assert_eq!(texture.sample(0.75, 0.25, 2.0), Some([100; 3]));
        assert_eq!(texture.sample(0.75, 0.25, 1e9), Some([100; 3]));
    }

    #[test]
    fn only_front_sides_count_as_seen() {
        // Counterclockwise from above: a floor.
        let floor = [[-10.0, -10.0, 0.0], [10.0, -10.0, 0.0], [0.0, 10.0, 0.0]];
        let (down, up) = ([0.0, 0.0, -1.0], [0.0, 0.0, 1.0]);
        assert_eq!(look(&[floor], [0.0, 0.0, 5.0], down), Some(5.0));
        assert_eq!(look(&[floor], [0.0, 0.0, -5.0], up), None);
        assert_eq!(look(&[floor], [0.0, 0.0, 5.0], up), None);
        assert_eq!(look(&[floor], [50.0, 0.0, 5.0], down), None);
    }

    #[test]
    fn gates_lead_out_and_in() {
        let mut scene = Scene::default();
        let floor = [[0.0, -200.0, 0.0], [900.0, -200.0, 0.0], [0.0, 900.0, 0.0]];
        scene.solids.push(Solid { corners: floor, slide: None });
        // At the first axis' origin, facing along it.
        let gate =
            [[0.0, -100.0, 0.0], [0.0, 100.0, 0.0], [0.0, 100.0, 250.0], [0.0, -100.0, 250.0]];
        scene.gates.push(Gate::new(7, gate));
        let camera = scene.arrival(7).unwrap();
        assert_eq!(camera.position, [ARRIVAL, 0.0, EYE_HEIGHT]);
        assert!(camera.yaw.abs() < 1e-6);
        assert!(scene.arrival(1).is_none());
        assert_eq!(scene.departure(camera.position, 0.0), None);
        assert_eq!(scene.departure([40.0, 50.0, 160.0], 0.0), Some(7));
        assert_eq!(scene.departure([40.0, 150.0, 160.0], 0.0), None);
        assert_eq!(scene.departure([40.0, 50.0, 660.0], 500.0), None);
    }
}
