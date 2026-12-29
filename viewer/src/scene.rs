//! A level prepared for rendering.

use crate::game::Body;
use crate::movers::{self, Mover, Slide};
use crate::render::{Camera, Point, cross, dot, subtract};
use crate::walk::{EYE_HEIGHT, Solid, floor_below};
use anyhow::Result;
use parkan_formats::image::{self, Palette};
use parkan_formats::level::Level;

/// The object that marks where the player starts.
const START: i16 = 0;
/// Robots walk between these; they are always on the floor.
pub const WAYPOINTS: std::ops::RangeInclusive<i16> = 1001..=1003;
/// How far from a gate players arrive, and how near they come to leave.
const ARRIVAL: f32 = 110.0;
/// A door's front may be 16 before the gate, and players are 36 wide.
const DEPARTURE: f32 = 60.0;
/// The floor goes on for a bit behind a gate, where players may be before it
/// is fully open.
const AIRLOCK: f32 = 110.0;

#[derive(Default)]
pub struct Scene {
    pub surfaces: Vec<Surface>,
    pub textures: Vec<Texture>,
    pub sprites: Vec<Sprite>,
    pub lamps: Vec<Lamp>,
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

/// A floating light. It goes out when it is shot.
pub struct Lamp {
    pub sprite: Sprite,
    pub broken: bool,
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
    /// Which part of the light of a corner is from which lamp.
    pub lamplight: Vec<Lamplight>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamplight {
    pub corner: usize,
    pub lamp: usize,
    pub light: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    /// 1 is full light; more is possible.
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

impl Lamp {
    pub fn body(&self) -> Body {
        let Sprite { center: [x, y, z], size, .. } = self.sprite;
        Body { feet: [x, y, z - size / 2.0], radius: size * 0.4, height: size }
    }
}

impl Scene {
    /// Puts out lamps, and the light they gave.
    pub fn break_lamps(&mut self, lamps: &[usize]) {
        for &number in lamps {
            let Some(lamp) = self.lamps.get_mut(number).filter(|lamp| !lamp.broken) else {
                continue;
            };
            lamp.broken = true;
            for surface in &mut self.surfaces {
                for part in surface.lamplight.iter().filter(|part| part.lamp == number) {
                    surface.corners[part.corner].light -= part.light;
                }
            }
        }
    }

    /// How far something is now from its place in the level file.
    pub fn offset(&self, slide: Option<Slide>) -> Point {
        slide.map_or([0.0; 3], |slide| {
            let open = self.movers[slide.mover].open;
            std::array::from_fn(|i| slide.start[i] + slide.distance[i] * open)
        })
    }

    /// The view of a player who comes through a gate, straight ahead.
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

    /// The open gate a player walks into.
    pub fn departure(&self, position: Point, feet: f32) -> Option<usize> {
        let at = |gate: &&Gate| {
            let away = subtract(position, gate.center);
            let ahead = away[0] * gate.normal[0] + away[1] * gate.normal[1];
            let aside = away[0] * gate.normal[1] - away[1] * gate.normal[0];
            (-AIRLOCK..DEPARTURE).contains(&ahead)
                && aside.abs() < gate.half_width
                && (feet - gate.center[2]).abs() < EYE_HEIGHT
        };
        let gate = self.gates.iter().find(at)?;
        let closed = |mover: &Mover| mover.gate == Some(gate.number) && !mover.is_open();
        (!self.movers.iter().any(closed)).then_some(gate.number)
    }

    /// Puts the eye above the floor below it.
    pub fn stand(&self, [x, y, z]: Point) -> Option<Point> {
        floor_below(self, [x, y, z]).map(|floor| [x, y, floor + EYE_HEIGHT])
    }
}

impl Gate {
    pub fn new(number: usize, corners: [Point; 4]) -> Self {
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
pub fn start(level: &Level, scene: &Scene) -> Camera {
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
        scene.solids.push(Solid::new(floor, None));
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
