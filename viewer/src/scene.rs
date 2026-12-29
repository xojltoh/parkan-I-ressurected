//! A level prepared for rendering.

use crate::render::{Camera, cross, dot, subtract};
use anyhow::{Context, Result};
use parkan_formats::archive::Archive;
use parkan_formats::image::{self, Palette};
use parkan_formats::level::Level;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

const EYE_HEIGHT: f32 = 110.0;

pub struct Scene {
    pub surfaces: Vec<Surface>,
    pub textures: Vec<Texture>,
}

pub struct Surface {
    pub corners: Vec<Vertex>,
    pub texture: usize,
    /// Texels per unit of length.
    pub texel_density: f32,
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
    pixels: Vec<[u8; 3]>,
}

impl Texture {
    fn parse(data: &[u8], palette: &Palette) -> Result<Self> {
        let levels = image::parse_texture(data)?
            .into_iter()
            .map(|level| Mip {
                width: level.width,
                height: level.height,
                pixels: level.pixels.iter().map(|&index| palette.color(index)).collect(),
            })
            .collect();
        Ok(Self { levels })
    }

    #[cfg(test)]
    pub fn solid(color: [u8; 3]) -> Self {
        Self { levels: vec![Mip { width: 1, height: 1, pixels: vec![color] }] }
    }

    /// The nearest texel at repeating coordinates.
    pub fn sample(&self, u: f32, v: f32, texels_per_pixel: f32) -> [u8; 3] {
        let level = (texels_per_pixel as usize).max(1).ilog2() as usize;
        let mip = &self.levels[level.min(self.levels.len() - 1)];
        let at = |value: f32, size: usize| {
            ((value.rem_euclid(1.0) * size as f32) as usize).min(size - 1)
        };
        mip.pixels[at(v, mip.height) * mip.width + at(u, mip.width)]
    }
}

/// The game's archives needed to show levels.
pub struct Library {
    levels: Archive,
    textures: Archive,
    palette: Palette,
}

impl Library {
    pub fn open(game: &Path) -> Result<Self> {
        let system = open_archive(game, "SYS.LIB")?;
        let entry = system.find("PAL1.PAL").context("no PAL1.PAL in SYS.LIB")?;
        Ok(Self {
            levels: open_archive(game, "BIN.LIB")?,
            textures: open_archive(game, "TEXTURES.LIB")?,
            palette: Palette::parse(&system.read(entry)?)?,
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
        Ok((self.build(&level)?, start(&level)))
    }

    fn build(&self, level: &Level) -> Result<Scene> {
        let mut scene = Scene { surfaces: Vec::new(), textures: Vec::new() };
        let mut known = HashMap::new();
        for polygon in level.polygons() {
            let texture = if let Some(&index) = known.get(&polygon.texture) {
                index
            } else {
                let name = &polygon.texture;
                let entry =
                    self.textures.find(name).with_context(|| format!("no texture {name}"))?;
                let texture = Texture::parse(&self.textures.read(entry)?, &self.palette)
                    .with_context(|| format!("texture {name}"))?;
                scene.textures.push(texture);
                known.insert(name.clone(), scene.textures.len() - 1);
                scene.textures.len() - 1
            };
            let corners: Vec<_> = polygon
                .corners
                .iter()
                .map(|c| Vertex { position: level.vertices[c.vertex], uv: c.uv, light: c.light })
                .collect();
            let texel_density = texel_density(&corners, &scene.textures[texture]);
            scene.surfaces.push(Surface { corners, texture, texel_density });
        }
        Ok(scene)
    }
}

/// Opens an archive; its name may have any case on disk.
fn open_archive(game: &Path, name: &str) -> Result<Archive> {
    let folder = || format!("open {}", game.display());
    let mut found = None;
    for entry in fs::read_dir(game).with_context(folder)? {
        let entry = entry.with_context(folder)?;
        if entry.file_name().eq_ignore_ascii_case(name) {
            found = Some(entry.path());
        }
    }
    let path = found.with_context(|| format!("no {name} in {}", game.display()))?;
    let data = fs::read(&path).with_context(|| format!("read {}", path.display()))?;
    Archive::parse(data).with_context(|| format!("open {}", path.display()))
}

fn texel_density(corners: &[Vertex], texture: &Texture) -> f32 {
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

/// A place to stand: on the largest floor with enough room above, looking
/// where the view is longest. The game's own starting points are
/// not known yet.
fn start(level: &Level) -> Camera {
    let triangles: Vec<_> = level
        .polygons()
        .flat_map(|polygon| {
            let [a, b, c, d] = polygon.corners.map(|corner| level.vertices[corner.vertex]);
            [[a, b, c], [a, c, d]]
        })
        .collect();
    let floor = triangles
        .iter()
        .filter_map(|&[a, b, c]| {
            let normal = cross(subtract(b, a), subtract(c, a));
            let area = dot(normal, normal).sqrt();
            let mut eye: [f32; 3] = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0);
            eye[2] += EYE_HEIGHT;
            let has_room = || {
                look(&triangles, eye, [0.0, 0.0, 1.0]).is_some_and(|distance| distance > 20.0)
                    && look(&triangles, eye, [0.0, 0.0, -1.0])
                        .is_some_and(|distance| distance > EYE_HEIGHT - 1.0)
            };
            // Floors may slope; most are flat.
            (area > 0.0 && normal[2] > area * 0.7 && has_room()).then_some((area, eye))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, position)) = floor else {
        let position = level.vertices.first().copied().unwrap_or_default();
        return Camera { position, yaw: 0.0, pitch: 0.0 };
    };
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
    let hits = triangles.iter().filter_map(|&[a, b, c]| {
        let (ab, ac, offset) = (subtract(b, a), subtract(c, a), subtract(from, a));
        let across = cross(direction, ac);
        let facing = dot(ab, across);
        let u = dot(offset, across) / facing;
        let around = cross(offset, ab);
        let v = dot(direction, around) / facing;
        let distance = dot(ac, around) / facing;
        (facing != 0.0 && u >= 0.0 && v >= 0.0 && u + v <= 1.0 && distance > 0.0)
            .then_some((distance, facing > 0.0))
    });
    let (distance, front) = hits.min_by(|a, b| a.0.total_cmp(&b.0))?;
    front.then_some(distance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_repeats_and_uses_mip_levels() {
        let mip = |size: usize, base: u8| Mip {
            width: size,
            height: size,
            pixels: (0..size * size).map(|i| [base + u8::try_from(i).unwrap_or(0); 3]).collect(),
        };
        let texture = Texture { levels: vec![mip(2, 0), mip(1, 100)] };
        assert_eq!(texture.sample(0.75, 0.25, 1.0), [1; 3]);
        assert_eq!(texture.sample(-0.25, 5.75, 1.0), [3; 3]);
        assert_eq!(texture.sample(0.75, 0.25, 2.0), [100; 3]);
        assert_eq!(texture.sample(0.75, 0.25, 1e9), [100; 3]);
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
}
