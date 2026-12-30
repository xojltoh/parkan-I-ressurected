//! A level prepared for rendering.

use crate::game::Body;
use crate::movers::{self, Mover, Slide};
use crate::render::{Camera, Point, cross, dot, subtract};
use crate::rooms::Rivals;
use crate::walk::{EYE_HEIGHT, Solid, floor_below};
use anyhow::Result;
use parkan_formats::image::{self, Palette};
use parkan_formats::level::{Level, Room};

/// The object that marks where the player starts.
const START: i16 = 0;
/// Robots walk between these; they are always on the floor.
pub const WAYPOINTS: std::ops::RangeInclusive<i16> = 1001..=1003;
/// How far from a gate a level starts that has no other place for it.
const ARRIVAL: f32 = 110.0;
/// How near to a gate players need to know what is behind it.
const APPROACH: f32 = 150.0;

#[derive(Default)]
pub struct Scene {
    pub surfaces: Vec<Surface>,
    /// Surfaces of water, which are transparent.
    pub water: Vec<Surface>,
    pub textures: Vec<Texture>,
    pub sprites: Vec<Sprite>,
    pub lamps: Vec<Lamp>,
    pub movers: Vec<Mover>,
    pub solids: Vec<Solid>,
    pub threshold: Option<Threshold>,
    pub gates: Vec<Gate>,
    pub places: Places,
    pub screens: Vec<Screen>,
    /// The middle of the walls that heal.
    pub healers: Vec<Point>,
    /// Triangles of floors, and the number of the room above each.
    pub grounds: Vec<([Point; 3], u8)>,
    pub rooms: Vec<Room>,
    pub rivals: Rivals,
}

/// A computer in a wall.
pub struct Screen {
    pub center: Point,
    /// It is the one of the player's ship.
    pub is_ours: bool,
}

/// The way out for a player who stands before an open gate.
pub struct Threshold {
    /// The number of the gate.
    pub gate: usize,
    /// What is behind it, instead of what this level may have there.
    pub solids: Vec<Solid>,
}

/// Places on the floor that the level marks for a purpose.
#[derive(Default)]
pub struct Places {
    /// Where robots appear and walk to.
    pub robots: Vec<Point>,
    pub items: Vec<Point>,
    /// For what is hidden.
    pub secrets: Vec<Point>,
    /// Sources of a noise, by its number.
    pub noises: Vec<(usize, Point)>,
}

/// A closed door that leads to another level.
pub struct Gate {
    pub number: usize,
    /// The room it leads into.
    pub room: Option<u8>,
    /// The middle of its lower edge.
    pub center: Point,
    /// Direction into the level.
    pub normal: Point,
    half_width: f32,
    height: f32,
    /// Its door is two leaves before it, and does not rise.
    pub double: bool,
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
    /// The rooms it belongs to.
    pub rooms: [Option<u8>; 2],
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
    /// How many textures are shown in turns, this one and those after it.
    pub frames: usize,
}

struct Mip {
    width: usize,
    height: usize,
    /// `None` is transparent.
    pixels: Vec<Option<[u8; 3]>>,
}

impl Mip {
    /// Of four pixels; transparent if most of them are.
    fn average(&self, x: usize, y: usize) -> Option<[u8; 3]> {
        let all = [(0, 0), (1, 0), (0, 1), (1, 1)]
            .map(|(right, down)| self.pixels[(y + down) * self.width + x + right]);
        let count = all.iter().flatten().count();
        let sum = |i: usize| all.iter().flatten().map(|color| usize::from(color[i])).sum::<usize>();
        (count >= 2).then(|| [0, 1, 2].map(|i| (sum(i) / count) as u8))
    }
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
        Ok(Self { levels, frames: 1 })
    }

    /// With smaller copies to be seen from afar.
    pub fn new(width: usize, height: usize, pixels: Vec<Option<[u8; 3]>>) -> Self {
        let mut levels = vec![Mip { width, height, pixels }];
        while let Some(last) = levels.last().filter(|mip| mip.width.min(mip.height) > 1) {
            let (width, height) = (last.width / 2, last.height / 2);
            let pixels = (0..width * height).map(|i| last.average(i % width * 2, i / width * 2));
            let pixels = pixels.collect();
            levels.push(Mip { width, height, pixels });
        }
        Self { levels, frames: 1 }
    }

    #[cfg(test)]
    pub fn solid(color: [u8; 3]) -> Self {
        Self { levels: vec![Mip { width: 1, height: 1, pixels: vec![Some(color)] }], frames: 1 }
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
            for surface in self.surfaces.iter_mut().chain(&mut self.water) {
                for part in surface.lamplight.iter().filter(|part| part.lamp == number) {
                    surface.corners[part.corner].light -= part.light;
                }
            }
        }
    }

    /// Whether there is water right above a place, without a ceiling between.
    pub fn is_under_water(&self, place: Point) -> bool {
        let up = [0.0, 0.0, 1.0];
        let triangles = self.water.iter().flat_map(|surface| {
            let corners = &surface.corners;
            corners[1..].windows(2).map(|pair| [corners[0], pair[0], pair[1]].map(|c| c.position))
        });
        let water = triangles.filter_map(|triangle| hit(&triangle, place, up));
        let Some((height, _)) = water.min_by(|a, b| a.0.total_cmp(&b.0)) else { return false };
        let solids = self.solids.iter().filter(|solid| self.rivals.has(solid.rooms));
        let mut solids = solids.filter_map(|solid| hit(&solid.corners, place, up));
        solids.all(|(ceiling, _)| ceiling > height)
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
        let gate = self.gate(gate)?;
        let eye = [
            gate.center[0] + gate.normal[0] * ARRIVAL,
            gate.center[1] + gate.normal[1] * ARRIVAL,
            gate.center[2] + EYE_HEIGHT,
        ];
        let position = self.stand(eye)?;
        Some(Camera { position, yaw: gate.yaw(), pitch: 0.0 })
    }

    pub fn gate(&self, number: usize) -> Option<&Gate> {
        self.gates.iter().find(|gate| gate.number == number)
    }

    /// The door that closes a gate: its number, and how far it is open.
    pub fn door(&self, gate: usize) -> Option<(usize, f32)> {
        let door = self.movers.iter().position(|mover| mover.gate == Some(gate))?;
        Some((door, self.movers[door].open))
    }

    /// Puts the eye above the floor below it.
    pub fn stand(&self, [x, y, z]: Point) -> Option<Point> {
        floor_below(self, [x, y, z]).map(|floor| [x, y, floor + EYE_HEIGHT])
    }
}

impl Gate {
    /// With one leaf of its door, if that is not the wall itself.
    pub fn new(number: usize, corners: [Point; 4], leaf: Option<[Point; 4]>) -> Self {
        let bound = |axis: usize, pick: fn(f32, f32) -> f32| {
            corners.iter().map(|c| c[axis]).reduce(pick).unwrap_or(0.0)
        };
        let [x, y] = [0, 1].map(|axis| [bound(axis, f32::min), bound(axis, f32::max)]);
        Self {
            number,
            room: None,
            center: [f32::midpoint(x[0], x[1]), f32::midpoint(y[0], y[1]), bound(2, f32::min)],
            normal: movers::normal(corners),
            half_width: (x[1] - x[0]).hypot(y[1] - y[0]) / 2.0,
            height: leaf.unwrap_or(corners).iter().map(|c| c[2]).fold(f32::MIN, f32::max)
                - bound(2, f32::min),
            double: leaf.is_some(),
        }
    }

    pub fn yaw(&self) -> f32 {
        self.normal[1].atan2(self.normal[0])
    }

    fn at(&self, aside: f32, ahead: f32, up: f32) -> Point {
        let ([x, y, z], [nx, ny, _]) = (self.center, self.normal);
        [x + nx * ahead - ny * aside, y + ny * ahead + nx * aside, z + up]
    }

    /// How far a place is before the gate.
    pub fn ahead(&self, place: Point) -> f32 {
        dot(subtract(place, self.center), self.normal)
    }

    /// How far someone right before the gate is from it.
    pub fn approach(&self, place: Point) -> Option<f32> {
        let [x, y, _] = subtract(place, self.center);
        let aside = y * self.normal[0] - x * self.normal[1];
        let ahead = self.ahead(place);
        (aside.abs() < self.half_width && (0.0..APPROACH).contains(&ahead)).then_some(ahead)
    }

    /// A place right before it.
    pub fn middle(&self) -> Point {
        self.at(0.0, 1.0, self.height / 2.0)
    }

    /// The part of the gate that is free if its door is as far open. Leaves
    /// stand before it and hide the rest themselves.
    pub fn opening(&self, open: f32) -> [Point; 4] {
        let free = if self.double { 1.0 } else { open };
        let (side, top) = (self.half_width, self.height * free);
        [(-side, 0.0), (side, 0.0), (side, top), (-side, top)].map(|(x, z)| self.at(x, 0.0, z))
    }

    /// The corners of a box in front of the gate.
    pub fn space(&self, ahead: f32, aside: f32) -> [Point; 4] {
        let side = self.half_width + aside;
        [
            self.at(-side, 0.0, -aside),
            self.at(side, 0.0, self.height + aside),
            self.at(-side, ahead, -aside),
            self.at(side, ahead, self.height + aside),
        ]
    }

    /// How much of the way from one place to another is before the gate, if
    /// it leads out through it.
    pub fn crossing(&self, from: Point, to: Point) -> Option<f32> {
        let (start, end) = (self.ahead(from), self.ahead(to));
        if start < 0.0 || end >= 0.0 {
            return None;
        }
        let part = start / (start - end);
        let place: Point = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * part);
        let [x, y, z] = subtract(place, self.center);
        let aside = y * self.normal[0] - x * self.normal[1];
        (aside.abs() < self.half_width && (0.0..self.height).contains(&z)).then_some(part)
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

/// The start of the level, looking away from the cockpit of the player's ship,
/// or else where the view is longest. Levels that are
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
    if scene.screens.iter().any(|screen| screen.is_ours) {
        // All these ships are the same one.
        return Camera { position, yaw: 0.0, pitch: 0.0 };
    }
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
        let texture = Texture { levels: vec![mip(2, 0), mip(1, 100)], frames: 1 };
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
    fn water_is_below_its_surface() {
        let corner = |x, y| Vertex { position: [x, y, 0.0], uv: [0.0; 2], light: 1.0 };
        let corners = vec![corner(0.0, 0.0), corner(9.0, 0.0), corner(9.0, 9.0), corner(0.0, 9.0)];
        let surface = Surface {
            corners,
            texture: 0,
            texel_density: 1.0,
            slide: None,
            lamplight: Vec::new(),
            rooms: [None; 2],
        };
        let mut scene = Scene { water: vec![surface], ..Scene::default() };
        assert!(scene.is_under_water([7.0, 2.0, -5.0]) && scene.is_under_water([2.0, 7.0, -5.0]));
        assert!(!scene.is_under_water([7.0, 2.0, 5.0]), "above");
        assert!(!scene.is_under_water([20.0, 2.0, -5.0]), "beside");
        let ceiling = [[-90.0, -90.0, -2.0], [90.0, -90.0, -2.0], [0.0, 90.0, -2.0]];
        scene.solids.push(Solid::new(ceiling, None));
        assert!(!scene.is_under_water([7.0, 2.0, -5.0]), "in a room below");
    }

    #[test]
    fn gates_are_crossed_outward() {
        let mut scene = Scene::default();
        let floor = [[0.0, -200.0, 0.0], [900.0, -200.0, 0.0], [0.0, 900.0, 0.0]];
        scene.solids.push(Solid::new(floor, None));
        // At the first axis' origin, facing along it.
        let gate =
            [[0.0, -100.0, 0.0], [0.0, 100.0, 0.0], [0.0, 100.0, 250.0], [0.0, -100.0, 250.0]];
        scene.gates.push(Gate::new(7, gate, None));
        let camera = scene.arrival(7).unwrap();
        assert_eq!(camera.position, [ARRIVAL, 0.0, EYE_HEIGHT]);
        assert!(camera.yaw.abs() < 1e-6);
        assert!(scene.arrival(1).is_none());
        let gate = scene.gate(7).unwrap();
        let crossing = |x: f32, y: f32, z: f32| gate.crossing([30.0, y, z], [x, y, z]);
        assert_eq!(crossing(-10.0, 50.0, 160.0), Some(0.75));
        assert_eq!(crossing(10.0, 50.0, 160.0), None);
        assert_eq!(crossing(-10.0, 150.0, 160.0), None);
        assert_eq!(crossing(-10.0, 50.0, 300.0), None);
        assert_eq!(gate.crossing([-10.0, 0.0, 9.0], [30.0, 0.0, 9.0]), None, "inward");
        let [low, _, high, _] = gate.opening(0.5);
        assert_eq!((low[2], high[2], low[1].abs()), (0.0, 125.0, 100.0));
    }
}
