//! Pictures and models of robots, items and shots.

use crate::library::{Library, open_archive};
use crate::render::{Point, cross, dot, subtract};
use crate::scene::{Surface, Texture, Vertex, texel_density};
use anyhow::{Context, Result, ensure};
use parkan_formats::archive::Archive;
use parkan_formats::image::Palette;
use parkan_formats::model::Model;
use parkan_formats::script::Script;
use std::collections::HashMap;
use std::path::Path;

/// The models of items, by the number the game gives them.
pub const ITEM_KINDS: usize = 30;
const PROJECTILES: [&str; 4] = ["PTURS1.3D", "PTURS2.3D", "PTURS3.3D", "PTURS4.3D"];

pub struct Assets {
    pub textures: Vec<Texture>,
    pub script: Script,
    items: Vec<Shape>,
    projectiles: Vec<Shape>,
    /// By the numbers of their prototypes; filled as they are needed.
    clips: HashMap<usize, Clip>,
    archives: HashMap<String, Archive>,
}

/// The pictures of a prototype.
#[derive(Clone)]
pub struct Clip {
    pub frames: Vec<usize>,
    pub size: f32,
    pub mirrored: bool,
}

/// A model with its third axis up, and the first one ahead.
#[derive(Default)]
struct Shape {
    triangles: Vec<([Vertex; 3], usize, f32)>,
}

impl Assets {
    pub fn open(game: &Path, library: &Library) -> Result<Self> {
        let tools = open_archive(game, "TOOLS.LIB")?;
        let entry = tools.find("PARKAN.SCT").context("no PARKAN.SCT in TOOLS.LIB")?;
        let script = Script::parse(&tools.read(entry)?).context("PARKAN.SCT")?;
        let mut archives = HashMap::new();
        for sequence in script.sequences.iter().filter(|sequence| sequence.length > 0) {
            let name = sequence.library.to_ascii_uppercase();
            if !archives.contains_key(&name) {
                archives.insert(name.clone(), open_archive(game, &name)?);
            }
        }
        let mut assets = Self {
            textures: Vec::new(),
            script,
            items: Vec::new(),
            projectiles: Vec::new(),
            clips: HashMap::new(),
            archives,
        };
        assets.load_models(game, &library.palette)?;
        Ok(assets)
    }

    fn load_models(&mut self, game: &Path, palette: &Palette) -> Result<()> {
        let models = open_archive(game, "OBJ3D.LIB")?;
        let pictures = open_archive(game, "TEXTUR3D.LIB")?;
        let mut known = HashMap::new();
        let mut load = |name: &str| -> Result<Shape> {
            let entry = models.find(name).with_context(|| format!("no model {name}"))?;
            let model = Model::parse(&models.read(entry)?).with_context(|| name.to_owned())?;
            for face in &model.faces {
                if !known.contains_key(&face.texture) {
                    let texture = read_texture(&pictures, &face.texture, palette, None)?;
                    known.insert(face.texture.clone(), self.textures.len());
                    self.textures.push(texture);
                }
            }
            Ok(Shape::new(&model, &known, &self.textures))
        };
        self.items = (0..ITEM_KINDS)
            .map(|item| {
                load(&match item {
                    0..=24 => format!("BOX{:02}.3D", item + 1),
                    25 => "BOX29.3D".to_owned(),
                    26..=28 => format!("WEAP{}.3D", item - 25),
                    _ => "BOX30.3D".to_owned(),
                })
            })
            .collect::<Result<_>>()?;
        self.projectiles = PROJECTILES
            .into_iter()
            .map(|name| load(name).map(Shape::centered))
            .collect::<Result<_>>()?;
        Ok(())
    }

    /// Loads the pictures of a prototype unless they are already.
    pub fn prepare(&mut self, prototype: usize, palette: &Palette) -> Result<()> {
        if self.clips.contains_key(&prototype) {
            return Ok(());
        }
        let missing = || format!("no pictures for prototype {prototype}");
        let object = self.script.prototypes.get(prototype).with_context(missing)?;
        let sequence =
            object.sequence.and_then(|i| self.script.sequences.get(i)).with_context(missing)?;
        ensure!(sequence.length > 0 && object.size > 0.0, missing());
        let archive = &self.archives[&sequence.library.to_ascii_uppercase()];
        // Mirrored prototypes share the pictures of others.
        let shared = self
            .clips
            .iter()
            .find(|(other, _)| self.script.prototypes[**other].sequence == object.sequence);
        let frames = if let Some((_, clip)) = shared {
            clip.frames.clone()
        } else {
            let first = self.textures.len();
            for name in sequence.names()? {
                self.textures.push(read_texture(archive, &name, palette, Some(0))?);
            }
            (first..self.textures.len()).collect()
        };
        let clip = Clip { frames, size: object.size, mirrored: object.mirrored };
        self.clips.insert(prototype, clip);
        Ok(())
    }

    /// Nothing if the prototype was not prepared.
    pub fn clip(&self, prototype: usize) -> Option<&Clip> {
        self.clips.get(&prototype)
    }

    pub fn item(&self, item: usize, position: Point, yaw: f32) -> Vec<Surface> {
        self.items[item].place(position, yaw, 0.0)
    }

    /// A shot of a weapon that flies in a direction.
    pub fn projectile(&self, weapon: usize, position: Point, direction: Point) -> Vec<Surface> {
        let yaw = direction[1].atan2(direction[0]);
        let pitch = direction[2].atan2(direction[0].hypot(direction[1]));
        self.projectiles[weapon].place(position, yaw, pitch)
    }
}

impl Shape {
    fn new(model: &Model, known: &HashMap<String, usize>, textures: &[Texture]) -> Self {
        let triangles = model.faces.iter().map(|face| {
            let texture = known[&face.texture];
            let corners: [_; 3] = std::array::from_fn(|i| {
                let [x, y, z] = model.vertices[face.vertices[i]];
                Vertex { position: [x, z, -y], uv: face.uv[i], light: 0.0 }
            });
            let corners = lit(corners);
            (corners, texture, texel_density(&corners, &textures[texture]))
        });
        Self { triangles: triangles.collect() }
    }

    fn centered(mut self) -> Self {
        for axis in 0..3 {
            let all = || self.triangles.iter().flat_map(|(corners, ..)| corners);
            let values = || all().map(|corner| corner.position[axis]);
            let low = values().fold(f32::INFINITY, f32::min);
            let high = values().fold(f32::NEG_INFINITY, f32::max);
            let middle = f32::midpoint(low, high);
            for (corners, ..) in &mut self.triangles {
                for corner in corners {
                    corner.position[axis] -= middle;
                }
            }
        }
        self
    }

    fn place(&self, position: Point, yaw: f32, pitch: f32) -> Vec<Surface> {
        let ((sin, cos), (rise, run)) = (yaw.sin_cos(), pitch.sin_cos());
        let put = |vertex: &Vertex| {
            let [ahead, left, up] = vertex.position;
            let (ahead, up) = (ahead * run - up * rise, ahead * rise + up * run);
            let turned = [ahead * cos - left * sin, ahead * sin + left * cos, up];
            Vertex { position: std::array::from_fn(|i| position[i] + turned[i]), ..*vertex }
        };
        let surface = |(corners, texture, texel_density): &([Vertex; 3], usize, f32)| Surface {
            corners: corners.iter().map(put).collect(),
            texture: *texture,
            texel_density: *texel_density,
            slide: None,
            lamplight: Vec::new(),
            rooms: [None; 2],
        };
        self.triangles.iter().map(surface).collect()
    }
}

/// Light from above and the side, which makes the edges visible.
fn lit(corners: [Vertex; 3]) -> [Vertex; 3] {
    let [a, b, c] = corners.map(|corner| corner.position);
    let normal = cross(subtract(b, a), subtract(c, a));
    let length = dot(normal, normal).sqrt().max(f32::MIN_POSITIVE);
    // Models are not consistent about which side of a face is its front.
    let light = 0.6 + 0.3 * (normal[2] / length).abs() + 0.1 * (normal[0] / length).abs();
    corners.map(|corner| Vertex { light, ..corner })
}

fn read_texture(
    archive: &Archive,
    name: &str,
    palette: &Palette,
    transparent: Option<u8>,
) -> Result<Texture> {
    let entry = archive.find(name).with_context(|| format!("no picture {name}"))?;
    Texture::parse(&archive.read(entry)?, palette, transparent).with_context(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_turned_and_moved() {
        let corner = |x: f32, z: f32| Vertex { position: [x, 0.0, z], uv: [0.0; 2], light: 1.0 };
        let shape = Shape {
            triangles: vec![([corner(10.0, 0.0), corner(20.0, 0.0), corner(10.0, 4.0)], 0, 1.0)],
        };
        let near = |a: Point, b: Point| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4);
        let quarter = std::f32::consts::FRAC_PI_2;
        let placed = &shape.place([100.0, 0.0, 5.0], quarter, 0.0)[0];
        assert!(near(placed.corners[0].position, [100.0, 10.0, 5.0]));
        assert!(near(placed.corners[2].position, [100.0, 10.0, 9.0]));
        let up = &shape.place([0.0; 3], 0.0, quarter)[0];
        assert!(near(up.corners[1].position, [0.0, 0.0, 20.0]));
        let centered = shape.centered();
        assert!(near(centered.triangles[0].0[0].position, [-5.0, 0.0, -2.0]));
    }
}
