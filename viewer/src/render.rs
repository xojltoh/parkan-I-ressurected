//! A small software renderer: textured, lit polygons with a depth buffer.

use crate::scene::{Scene, Sprite, Surface, Texture, Vertex};
use serde::{Deserialize, Serialize};
use std::num::NonZero;
use std::ops::Range;
use std::thread;

/// More hardly help, and other programs want to run as well.
const MAX_THREADS: usize = 6;
const NEAR: f32 = 4.0;
/// Someone who goes through a gate has it at most this near to the eye, so
/// that it is still before the camera.
const CLOSEST: f32 = 1.0;
const TOUCHING: f32 = 0.05;
/// Levels overlap by this much, so that no gap shows between them.
const SEAM: f32 = 1.0;
const FRAMES_PER_SECOND: f32 = 8.0;
/// What is far away under water looks like this, as in `WATER.FAD`.
const HAZE: u32 = 0x0098_9298;
const HAZE_DISTANCE: f32 = 2000.0;
/// So much of the haze there is at most.
const HAZE_LIMIT: f32 = 0.8;

pub type Point = [f32; 3];

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Camera {
    pub position: Point,
    /// Radians, counterclockwise from the first axis when seen from above.
    pub yaw: f32,
    /// Radians, positive looks up.
    pub pitch: f32,
}

impl Camera {
    pub fn forward(&self) -> Point {
        let (sin, cos) = self.pitch.sin_cos();
        [self.yaw.cos() * cos, self.yaw.sin() * cos, sin]
    }

    pub fn right(&self) -> Point {
        [self.yaw.sin(), -self.yaw.cos(), 0.0]
    }
}

/// Pixels are `0x00RRGGBB`.
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    /// How much larger than usual everything in a level is.
    pub zoom: f32,
    /// Inverse distance of each pixel; 0 is infinitely far.
    depth: Vec<f32>,
}

/// How a ship's window shows space.
pub struct Window {
    /// Right, down, and ahead.
    pub axes: [Point; 3],
    /// Where straight ahead is, from the top, of the height.
    pub middle: f32,
}

/// What is seen from a ship, relative to it.
#[derive(Default)]
pub struct Space {
    /// Directions and colors of what is too far away to be more than a dot.
    pub dots: Vec<(Point, u32)>,
    pub solid: Vec<Surface>,
    pub glowing: Vec<Surface>,
}

/// What moves around in a level and is not part of it.
#[derive(Default)]
pub struct Actors<'a> {
    pub textures: &'a [Texture],
    pub sprites: Vec<Sprite>,
    pub surfaces: Vec<Surface>,
    pub lights: Vec<Light>,
}

/// A light that moves, such as that of a shot.
#[derive(Clone, Copy)]
pub struct Light {
    pub position: Point,
    /// The square of the distance at which it gives full light.
    pub strength: f32,
}

/// A level to be drawn, and what is in it.
pub struct Part<'a> {
    pub scene: &'a Scene,
    pub actors: Actors<'a>,
    /// Where the player's eye is, in the coordinates of this level.
    pub camera: Camera,
    /// The opening this level is seen through, unless the player is there, and
    /// its door, which is not drawn as the other side has the same.
    pub opening: Option<([Point; 4], Option<usize>)>,
}

/// Everything on one side of a plane: its normal, and the distance along it.
type Side = (Point, f32);

/// A corner in camera space: to the right, down, and ahead.
#[derive(Clone, Copy)]
struct Seen {
    position: [f32; 3],
    uv: [f32; 2],
    light: f32,
}

/// A corner on the screen. Values are divided by the distance, which makes
/// them linear across the screen.
#[derive(Clone, Copy)]
struct Projected {
    x: f32,
    y: f32,
    /// Inverse distance, u, v, light.
    values: [f32; 4],
}

impl Frame {
    pub fn new(width: usize, height: usize) -> Self {
        let size = width * height;
        Self { width, height, pixels: vec![0; size], zoom: 1.0, depth: vec![0.0; size] }
    }

    /// Draws the level the player is in, which is the first, and what is seen
    /// of others through its gates. Nothing is drawn darker than `min_light`,
    /// from 0 to 1. Animations show the state after `seconds`.
    pub fn draw(&mut self, parts: &[Part], min_light: f32, seconds: f32) {
        self.pixels.fill(0);
        self.depth.fill(0.0);
        let view = |part: &Part| View::new(&part.camera, [self.width, self.height], self.zoom);
        let mut views: Vec<_> = parts.iter().map(view).collect();
        let mut triangles = Vec::new();
        for (view, part) in views.iter_mut().zip(parts) {
            if let Some((corners, _)) = part.opening
                && !view.look_through(corners)
            {
                continue;
            }
            view.level(part, min_light, seconds);
            view.sprites(part, false, seconds);
            triangles.append(&mut view.triangles);
        }
        // Last, as they do not hide what is behind them.
        let holes: Vec<_> = views.iter().skip(1).map(|view| view.sides.clone()).collect();
        for (i, (view, part)) in views.iter_mut().zip(parts).enumerate() {
            if part.opening.is_some() && view.sides.is_empty() {
                continue;
            }
            view.hidden = if i == 0 { holes.clone() } else { Vec::new() };
            // It is as white in the dark.
            view.surfaces(part, &part.scene.water, Blend::Whiten, 1.0, seconds);
            view.sprites(part, true, seconds);
            triangles.append(&mut view.triangles);
        }
        self.paint(&triangles);
        if parts.first().is_some_and(|part| part.scene.is_under_water(part.camera.position)) {
            self.haze();
        }
    }

    fn haze(&mut self) {
        for (pixel, inverse) in self.pixels.iter_mut().zip(&self.depth) {
            // Nothing drawn is as far away as it gets.
            let away = (1.0 / (inverse * HAZE_DISTANCE)).min(1.0);
            *pixel = mix(*pixel, HAZE, away * HAZE_LIMIT);
        }
    }

    pub fn draw_space(&mut self, space: &Space, textures: &[Texture], window: &Window) {
        self.pixels.fill(0);
        self.depth.fill(0.0);
        let mut view = View::through(window, self.width, self.height);
        for &(direction, color) in &space.dots {
            let position = view.axes.map(|axis| dot(axis, direction));
            if position[2] > 0.01 {
                let at = view.project(&Seen { position, uv: [0.0; 2], light: 1.0 });
                // Outside if negative.
                if at.x < 0.0 || at.y < 0.0 {
                    continue;
                }
                let size = self.height.div_ceil(480);
                for i in 0..size * size {
                    let (x, y) = (at.x as usize + i % size, at.y as usize + i / size);
                    if x < self.width && y < self.height {
                        self.pixels[y * self.width + x] = color;
                    }
                }
            }
        }
        for (surfaces, blend) in [(&space.solid, Blend::Hide), (&space.glowing, Blend::Add)] {
            for surface in surfaces {
                let texture = &textures[surface.texture];
                let corners = surface.corners.iter().copied();
                view.polygon(corners, texture, surface.texel_density, blend);
            }
        }
        self.paint(&view.triangles);
    }

    /// Each thread paints its own rows.
    fn paint(&mut self, triangles: &[Triangle]) {
        let threads = thread::available_parallelism().map_or(1, NonZero::get).min(MAX_THREADS);
        let rows = self.height.div_ceil(threads).max(1);
        let size = (rows * self.width).max(1);
        let bands = self.pixels.chunks_mut(size).zip(self.depth.chunks_mut(size)).enumerate();
        thread::scope(|scope| {
            for (i, (pixels, depth)) in bands {
                let mut band = Band { top: i * rows, width: self.width, pixels, depth };
                scope.spawn(move || triangles.iter().for_each(|triangle| band.paint(triangle)));
            }
        });
    }
}

impl Light {
    fn at(&self, place: Point) -> f32 {
        let away = subtract(place, self.position);
        self.strength / dot(away, away).max(1.0)
    }
}

/// Turns polygons into triangles on the screen.
struct View<'a> {
    position: Point,
    /// Right, down, and ahead.
    axes: [Point; 3],
    width: f32,
    /// The row that shows what is straight ahead.
    middle: f32,
    height: f32,
    focal: f32,
    triangles: Vec<Triangle<'a>>,
    /// The corners of the current polygon, to use the memory again.
    seen: Vec<Seen>,
    /// What is seen through a hole is inside of all these.
    sides: Vec<Side>,
    /// The same of holes that hide what is behind them, without the levels
    /// that are seen through them.
    hidden: Vec<Vec<Side>>,
}

/// How a surface changes what is behind it.
#[derive(Clone, Copy, PartialEq)]
enum Blend {
    Hide,
    Add,
    /// Its color tells how much white there is instead, as in water.
    Whiten,
}

struct Triangle<'a> {
    corners: [Projected; 3],
    /// Without one it is a hole in what is behind it.
    texture: Option<&'a Texture>,
    /// Texels per pixel at a distance of 1.
    density: f32,
    blend: Blend,
}

impl<'a> View<'a> {
    fn new(camera: &Camera, [width, height]: [usize; 2], zoom: f32) -> Self {
        let (forward, right) = (camera.forward(), camera.right());
        Self {
            position: camera.position,
            axes: [right, cross(forward, right), forward],
            width: width as f32,
            height: height as f32,
            middle: height as f32 * 0.5,
            // A vertical field of view of 74 degrees, like 90 across at 4:3.
            focal: height as f32 * 0.5 / 0.75 * zoom,
            triangles: Vec::new(),
            seen: Vec::new(),
            sides: Vec::new(),
            hidden: Vec::new(),
        }
    }

    fn through(window: &Window, width: usize, height: usize) -> Self {
        Self {
            position: [0.0; 3],
            axes: window.axes,
            width: width as f32,
            height: height as f32,
            middle: height as f32 * window.middle,
            focal: height as f32 * 0.5 / 0.75,
            triangles: Vec::new(),
            seen: Vec::new(),
            sides: Vec::new(),
            hidden: Vec::new(),
        }
    }

    fn level(&mut self, part: &Part<'a>, min_light: f32, seconds: f32) {
        self.surfaces(part, &part.scene.surfaces, Blend::Hide, min_light, seconds);
        let actors = &part.actors;
        for surface in &actors.surfaces {
            let texture = &actors.textures[surface.texture];
            let corners = surface.corners.iter().copied();
            self.polygon(corners, texture, surface.texel_density, Blend::Hide);
        }
    }

    fn surfaces(
        &mut self,
        part: &Part<'a>,
        surfaces: &[Surface],
        blend: Blend,
        min_light: f32,
        seconds: f32,
    ) {
        let turn = (seconds * FRAMES_PER_SECOND) as usize;
        let Part { scene, actors, .. } = part;
        let door = part.opening.and_then(|(_, door)| door);
        for surface in surfaces.iter().filter(|surface| scene.rivals.has(surface.rooms)) {
            if door.is_some() && surface.slide.map(|slide| slide.mover) == door {
                continue;
            }
            let offset = scene.offset(surface.slide);
            let corners = surface.corners.iter().map(|corner| {
                let position = std::array::from_fn(|i| corner.position[i] + offset[i]);
                let near = actors.lights.iter().map(|light| light.at(position)).sum::<f32>();
                let light = soften(corner.light + near).max(min_light);
                Vertex { position, light, ..*corner }
            });
            let first = surface.texture;
            let texture = &scene.textures[first + turn % scene.textures[first].frames];
            self.polygon(corners, texture, surface.texel_density, blend);
        }
    }

    /// Those that glow, or the others.
    fn sprites(&mut self, part: &Part<'a>, glow: bool, seconds: f32) {
        let scene: &'a Scene = part.scene;
        let lamps = scene.lamps.iter().filter(|lamp| !lamp.broken).map(|lamp| &lamp.sprite);
        let sprites = scene.sprites.iter().chain(lamps).map(|sprite| (sprite, &scene.textures[..]));
        let actors = part.actors.sprites.iter().map(|sprite| (sprite, part.actors.textures));
        for (sprite, textures) in sprites.chain(actors).filter(|(sprite, _)| sprite.glow == glow) {
            let place = self.see(sprite.center);
            let inside = |sides: &Vec<Side>| {
                !sides.is_empty()
                    && sides.iter().all(|(normal, least)| dot(place, *normal) > *least)
            };
            if self.hidden.iter().any(inside) {
                continue;
            }
            let frame = (seconds * FRAMES_PER_SECOND) as usize % sprite.frames.len();
            self.sprite(sprite, &textures[sprite.frames[frame]]);
        }
    }

    /// Makes a hole and shows only what is behind it from now on. Returns
    /// whether it is in sight. The corners go from left to right, then up,
    /// when seen from the side that is shown.
    fn look_through(&mut self, corners: [Point; 4]) -> bool {
        let [a, b, _, d] = corners.map(|corner| self.see(corner));
        let normal = cross(subtract(b, a), subtract(d, a));
        let size = dot(normal, normal).sqrt().max(f32::MIN_POSITIVE);
        let plane = normal.map(|value| value / size);
        let back = (CLOSEST - dot(plane, a)).max(0.0);
        let corners = corners.map(|corner| {
            let seen = self.see(corner);
            std::array::from_fn(|i| seen[i] + plane[i] * back)
        });
        let seen = corners.map(|position| Seen { position, uv: [0.0; 2], light: 0.0 });
        if self.is_outside(&seen, TOUCHING) {
            return false;
        }
        let polygon = clip(&seen, ([0.0, 0.0, 1.0], TOUCHING));
        self.project_all(&polygon, None, 0.0, Blend::Hide);
        let [a, b, c, d] = corners;
        self.sides = vec![(plane, dot(plane, a) - SEAM)];
        let middle: Point = std::array::from_fn(|i| f32::midpoint(a[i], c[i]));
        for (from, to) in [(a, b), (b, c), (c, d), (d, a)] {
            let edge = cross(from, to);
            let inward = dot(edge, middle).signum();
            self.sides.push((edge.map(|value| value * inward), 0.0));
        }
        true
    }

    /// A place in camera space.
    fn see(&self, place: Point) -> Point {
        let offset = subtract(place, self.position);
        self.axes.map(|axis| dot(axis, offset))
    }

    fn sprite(&mut self, sprite: &Sprite, texture: &'a Texture) {
        let right = self.axes[0];
        let across = if sprite.mirrored { -1.0 } else { 1.0 };
        let half = sprite.size / 2.0;
        let corners = [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)].map(|(x, z)| {
            let [cx, cy, cz] = sprite.center;
            // Not quite to the edge, where the texture starts over.
            let uv = [x * across, -z].map(|side: f32| 0.5 + side * 0.499);
            let position = [cx + right[0] * x * half, cy + right[1] * x * half, cz + z * half];
            Vertex { position, uv, light: 1.0 }
        });
        let density = texture.width() / sprite.size;
        let blend = if sprite.glow { Blend::Add } else { Blend::Hide };
        self.polygon(corners.into_iter(), texture, density, blend);
    }

    fn polygon(
        &mut self,
        corners: impl Iterator<Item = Vertex>,
        texture: &'a Texture,
        texel_density: f32,
        blend: Blend,
    ) {
        let mut seen = std::mem::take(&mut self.seen);
        seen.clear();
        seen.extend(corners.map(|corner| Seen {
            position: self.see(corner.position),
            uv: corner.uv,
            light: corner.light,
        }));
        self.seen = seen;
        if self.is_outside(&self.seen, NEAR) {
            return;
        }
        let mut polygon = clip(&self.seen, ([0.0, 0.0, 1.0], NEAR));
        for &side in &self.sides {
            if polygon.iter().any(|corner| dot(corner.position, side.0) < side.1) {
                polygon = clip(&polygon, side);
            }
        }
        self.project_all(&polygon, Some(texture), texel_density, blend);
    }

    fn project_all(
        &mut self,
        polygon: &[Seen],
        texture: Option<&'a Texture>,
        texel_density: f32,
        blend: Blend,
    ) {
        let projected: Vec<_> = polygon.iter().map(|point| self.project(point)).collect();
        let Some((first, rest)) = projected.split_first() else { return };
        let density = texel_density / self.focal;
        self.triangles.extend(rest.windows(2).map(|pair| Triangle {
            corners: [*first, pair[0], pair[1]],
            texture,
            density,
            blend,
        }));
    }

    /// Whether all corners are behind the camera or beyond the same edge of
    /// the screen.
    fn is_outside(&self, corners: &[Seen], near: f32) -> bool {
        let across = self.width * 0.5 / self.focal;
        let along = self.middle.max(self.height - self.middle) / self.focal;
        let beyond = |test: fn([f32; 3], [f32; 2]) -> bool| {
            corners.iter().all(|corner| test(corner.position, [across, along]))
        };
        corners.iter().all(|corner| corner.position[2] < near)
            || beyond(|[right, _, ahead], [across, _]| right > ahead * across)
            || beyond(|[right, _, ahead], [across, _]| -right > ahead * across)
            || beyond(|[_, down, ahead], [_, along]| down > ahead * along)
            || beyond(|[_, down, ahead], [_, along]| -down > ahead * along)
    }

    fn project(&self, point: &Seen) -> Projected {
        let [right, down, ahead] = point.position;
        let inverse = 1.0 / ahead;
        Projected {
            x: self.width * 0.5 + right * inverse * self.focal,
            y: self.middle + down * inverse * self.focal,
            values: [1.0, point.uv[0], point.uv[1], point.light].map(|v| v * inverse),
        }
    }
}

/// Some rows of a frame.
struct Band<'a> {
    top: usize,
    width: usize,
    pixels: &'a mut [u32],
    depth: &'a mut [f32],
}

impl Band<'_> {
    fn paint(&mut self, triangle: &Triangle) {
        let p = &triangle.corners;
        let area = edge(&p[0], &p[1], p[2].x, p[2].y);
        if area.abs() < 1e-6 {
            return;
        }
        let bottom = self.top + self.pixels.len() / self.width;
        let ys = span(p.map(|p| p.y), bottom);
        let xs = span(p.map(|p| p.x), self.width);
        let slopes = [(1, 2), (2, 0), (0, 1)].map(|(a, b)| (p[a].y - p[b].y) / area);
        for y in ys.start.max(self.top)..ys.end {
            let py = y as f32 + 0.5;
            let weights = |x: usize| {
                let px = x as f32 + 0.5;
                [
                    edge(&p[1], &p[2], px, py) / area,
                    edge(&p[2], &p[0], px, py) / area,
                    edge(&p[0], &p[1], px, py) / area,
                ]
            };
            let row = (y - self.top) * self.width;
            for x in covered(&xs, weights(xs.start), slopes) {
                let weights = weights(x);
                // Triangles of a polygon share this edge; colors must not be mixed twice.
                let shared = triangle.blend != Blend::Hide && weights[2] <= 0.0;
                if shared || weights.iter().any(|&w| w < 0.0) {
                    continue;
                }
                let value = |i: usize| (0..3).map(|c| weights[c] * p[c].values[i]).sum::<f32>();
                let inverse = value(0);
                let at = row + x;
                if inverse <= self.depth[at] {
                    continue;
                }
                let Some(texture) = triangle.texture else {
                    (self.depth[at], self.pixels[at]) = (0.0, 0);
                    continue;
                };
                let distance = 1.0 / inverse;
                let (u, v) = (value(1) * distance, value(2) * distance);
                let texel = texture.sample(u, v, triangle.density * distance);
                let Some(color) = texel else { continue };
                let color = shade(color, value(3) * distance);
                match triangle.blend {
                    Blend::Hide => (self.depth[at], self.pixels[at]) = (inverse, color),
                    Blend::Add => self.pixels[at] = add(self.pixels[at], color),
                    Blend::Whiten => {
                        let part = (color & 0xff) as f32 / 255.0;
                        self.pixels[at] = mix(self.pixels[at], 0x00ff_ffff, part);
                    }
                }
            }
        }
    }
}

/// The part of a row where no weight is negative, given the weights at its
/// start and how they grow; up to a few pixels more on each side.
fn covered(xs: &Range<usize>, start: [f32; 3], slopes: [f32; 3]) -> Range<usize> {
    let (mut low, mut high) = (0.0_f32, xs.len() as f32);
    for (weight, slope) in start.into_iter().zip(slopes) {
        if slope > 0.0 {
            low = low.max(-weight / slope - 2.0);
        } else if slope < 0.0 {
            high = high.min(-weight / slope + 3.0);
        } else if weight < 0.0 {
            return 0..0;
        }
    }
    xs.start + low as usize..xs.start + high.max(0.0) as usize
}

/// Pixels whose centres may lie between the smallest and largest value.
fn span(values: [f32; 3], size: usize) -> Range<usize> {
    let low = values.into_iter().fold(f32::INFINITY, f32::min).max(0.0);
    let high = values.into_iter().fold(0.0, f32::max).min(size as f32);
    low as usize..high.ceil() as usize
}

/// Twice the signed area of the triangle `a`, `b`, (`x`, `y`).
fn edge(a: &Projected, b: &Projected, x: f32, y: f32) -> f32 {
    (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)
}

fn shade(color: [u8; 3], light: f32) -> u32 {
    let channel = |channel: u8| (f32::from(channel) * light).min(255.0) as u32;
    color.iter().fold(0, |pixel, &color| pixel << 8 | channel(color))
}

/// More than full light grows ever slower, up to twice as much, as in
/// `LIGHT32.DLL`.
fn soften(light: f32) -> f32 {
    if light > 1.0 { 2.0 - (1.0 - light).exp() } else { light }
}

/// Adds two colors, each channel up to its limit.
fn add(a: u32, b: u32) -> u32 {
    let [a, b] = [a, b].map(u32::to_be_bytes);
    u32::from_be_bytes(std::array::from_fn(|i| a[i].saturating_add(b[i])))
}

/// The second color takes the place of a part of the first one.
fn mix(a: u32, b: u32, part: f32) -> u32 {
    let [a, b] = [a, b].map(u32::to_be_bytes);
    let channel = |i: usize| f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * part;
    u32::from_be_bytes(std::array::from_fn(|i| channel(i) as u8))
}

/// Cuts off what is on the wrong side of a plane.
fn clip(points: &[Seen], (normal, distance): Side) -> Vec<Seen> {
    let mut out = Vec::with_capacity(points.len() + 1);
    for (i, a) in points.iter().enumerate() {
        let b = &points[(i + 1) % points.len()];
        let [da, db] = [a, b].map(|point| dot(point.position, normal) - distance);
        if da >= 0.0 {
            out.push(*a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            let t = da / (da - db);
            let mix = |a: f32, b: f32| a + (b - a) * t;
            out.push(Seen {
                position: std::array::from_fn(|i| mix(a.position[i], b.position[i])),
                uv: std::array::from_fn(|i| mix(a.uv[i], b.uv[i])),
                light: mix(a.light, b.light),
            });
        }
    }
    out
}

pub fn subtract(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

pub fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Point, b: Point) -> Point {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movers::{Mover, Slide};
    use crate::scene::{Sprite, Surface};

    /// A square ahead of the camera at `x`, 200 wide, in one color.
    fn wall(x: f32, texture: usize, light: f32) -> Surface {
        let corners = [(100.0, 100.0), (-100.0, 100.0), (-100.0, -100.0), (100.0, -100.0)];
        Surface {
            corners: corners
                .map(|(y, z)| Vertex { position: [x, y, z], uv: [0.0, 0.0], light })
                .to_vec(),
            texture,
            texel_density: 1.0,
            slide: None,
            lamplight: Vec::new(),
            rooms: [None; 2],
        }
    }

    fn center(surfaces: Vec<Surface>, camera: &Camera) -> u32 {
        center_lit(surfaces, camera, 0.0)
    }

    fn center_lit(surfaces: Vec<Surface>, camera: &Camera, min_light: f32) -> u32 {
        let textures = vec![Texture::solid([200, 0, 0]), Texture::solid([0, 200, 0])];
        let mut frame = Frame::new(9, 9);
        let scene = Scene { surfaces, textures, ..Scene::default() };
        let part =
            Part { scene: &scene, actors: Actors::default(), camera: *camera, opening: None };
        frame.draw(&[part], min_light, 0.0);
        frame.pixels[4 * 9 + 4]
    }

    const CAMERA: Camera = Camera { position: [0.0; 3], yaw: 0.0, pitch: 0.0 };

    #[test]
    fn nearer_surface_wins_in_any_order() {
        let (near, far) = (|| wall(50.0, 0, 1.0), || wall(90.0, 1, 1.0));
        assert_eq!(center(vec![near(), far()], &CAMERA), 0x00c8_0000);
        assert_eq!(center(vec![far(), near()], &CAMERA), 0x00c8_0000);
        assert_eq!(center(vec![wall(50.0, 0, 0.5)], &CAMERA), 0x0064_0000);
        assert_eq!(center_lit(vec![wall(50.0, 0, 0.5)], &CAMERA, 1.0), 0x00c8_0000);
    }

    #[test]
    fn rows_are_limited_to_the_triangle() {
        // Zero at 10, at 20, and nowhere.
        let weights = |x: f32| [(x - 10.0) / 10.0, (20.0 - x) / 10.0, 1.0];
        let slopes = [0.1, -0.1, 0.0];
        let row = covered(&(5..100), weights(5.0), slopes);
        assert!((7..=10).contains(&row.start) && (21..=24).contains(&row.end), "{row:?}");
        assert_eq!(covered(&(12..15), weights(12.0), slopes), 12..15);
        assert!(covered(&(0..100), [-1.0; 3], [0.0; 3]).is_empty());
    }

    #[test]
    fn levels_are_seen_through_openings() {
        let textures = || vec![Texture::solid([200, 0, 0]), Texture::solid([0, 200, 0])];
        let level = |walls| Scene { surfaces: walls, textures: textures(), ..Scene::default() };
        // Something of the level itself is behind the opening, and something
        // of the other one before it.
        let here = level(vec![wall(90.0, 0, 1.0)]);
        let there = level(vec![wall(-20.0, 0, 0.5), wall(300.0, 1, 1.0)]);
        let near = level(vec![wall(20.0, 0, 0.5), wall(300.0, 1, 1.0)]);
        let look = |there: &Scene, distance: f32, y: f32| {
            let corners = [(y - 9.0, -9.0), (y + 9.0, -9.0), (y + 9.0, 9.0), (y - 9.0, 9.0)];
            let opening = corners.map(|(y, z)| [distance, y, z]);
            let part =
                |scene, opening| Part { scene, actors: Actors::default(), camera: CAMERA, opening };
            let mut frame = Frame::new(9, 9);
            frame.draw(&[part(&here, None), part(there, Some((opening, None)))], 0.0, 0.0);
            frame.pixels[4 * 9 + 4]
        };
        for distance in [50.0, 4.0, 0.2, 0.001, 0.0] {
            assert_eq!(look(&there, distance, 0.0), 0x0000_c800, "at {distance}");
        }
        assert_eq!(look(&near, 50.0, 0.0), 0x0000_c800, "without what is before it");
        assert_eq!(look(&there, 50.0, 30.0), 0x00c8_0000, "beside it");
        assert_eq!(look(&there, 95.0, 0.0), 0x00c8_0000, "behind a wall");
    }

    #[test]
    fn water_is_transparent() {
        let mut frame = Frame::new(9, 9);
        for (distance, expected) in [(50.0, 0x00e3_8080), (95.0, 0x00c8_0000)] {
            let scene = Scene {
                surfaces: vec![wall(90.0, 0, 1.0)],
                water: vec![wall(distance, 1, 0.0)],
                textures: vec![Texture::solid([200, 0, 0]), Texture::solid([128; 3])],
                ..Scene::default()
            };
            let actors = Actors::default();
            frame.draw(&[Part { scene: &scene, actors, camera: CAMERA, opening: None }], 0.0, 0.0);
            assert_eq!(frame.pixels[40], expected);
        }
        assert_eq!(mix(0x0000_ff00, 0x00ff_0000, 0.0), 0x0000_ff00);
    }

    #[test]
    fn nothing_is_drawn_behind() {
        assert_eq!(center(vec![wall(-50.0, 0, 1.0)], &CAMERA), 0);
        let turned = Camera { yaw: std::f32::consts::PI, ..CAMERA };
        assert_eq!(center(vec![wall(-50.0, 0, 1.0)], &turned), 0x00c8_0000);
    }

    #[test]
    fn surfaces_crossing_the_camera_are_clipped() {
        let mut floor = wall(0.0, 1, 1.0);
        let corners = [(-100.0, -100.0), (100.0, -100.0), (100.0, 100.0), (-100.0, 100.0)];
        for (vertex, (x, y)) in floor.corners.iter_mut().zip(corners) {
            vertex.position = [x, y, -20.0];
        }
        let down = Camera { pitch: -0.7, ..CAMERA };
        assert_eq!(center(vec![floor], &down), 0x0000_c800);
    }

    #[test]
    fn camera_axes() {
        let left = Camera { yaw: std::f32::consts::FRAC_PI_2, ..CAMERA };
        assert!((left.forward()[1] - 1.0).abs() < 1e-6);
        assert!((left.right()[0] - 1.0).abs() < 1e-6);
        assert!(cross(CAMERA.forward(), CAMERA.right())[2] < 0.0);
    }

    #[test]
    fn sprites_face_the_camera_and_doors_slide() {
        let mut door = wall(50.0, 0, 1.0);
        door.slide = Some(Slide { mover: 0, start: [0.0; 3], distance: [0.0, 0.0, 300.0] });
        let mut scene = Scene {
            surfaces: vec![door],
            textures: vec![Texture::solid([200, 0, 0]), Texture::solid([0, 0, 200])],
            movers: vec![Mover::door([50.0, 0.0, 0.0])],
            sprites: vec![Sprite {
                center: [90.0, 0.0, 0.0],
                size: 40.0,
                frames: vec![0, 1],
                glow: false,
                mirrored: false,
            }],
            ..Scene::default()
        };
        let mut frame = Frame::new(9, 9);
        let mut center = |scene: &Scene, seconds| {
            let part = Part { scene, actors: Actors::default(), camera: CAMERA, opening: None };
            frame.draw(&[part], 0.0, seconds);
            frame.pixels[4 * 9 + 4]
        };
        assert_eq!(center(&scene, 1.0 / FRAMES_PER_SECOND), 0x00c8_0000);
        scene.movers[0].open = 1.0;
        assert_eq!(center(&scene, 1.0 / FRAMES_PER_SECOND), 0x0000_00c8);
        assert_eq!(center(&scene, 0.0), 0x00c8_0000);
        scene.movers[0].open = 0.0;
        scene.sprites[0].center[0] = 20.0;
        scene.sprites[0].glow = true;
        assert_eq!(center(&scene, 1.0 / FRAMES_PER_SECOND), 0x00c8_00c8);
    }
}
