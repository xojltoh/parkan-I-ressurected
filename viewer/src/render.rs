//! A small software renderer: textured, lit polygons with a depth buffer.

use crate::scene::{Scene, Sprite, Surface, Texture, Vertex};
use serde::{Deserialize, Serialize};
use std::num::NonZero;
use std::ops::Range;
use std::thread;

/// More hardly help, and other programs want to run as well.
const MAX_THREADS: usize = 6;
const NEAR: f32 = 4.0;
const FRAMES_PER_SECOND: f32 = 8.0;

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
    /// Inverse distance of each pixel; 0 is infinitely far.
    depth: Vec<f32>,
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
        Self { width, height, pixels: vec![0; size], depth: vec![0.0; size] }
    }

    /// Nothing is drawn darker than `min_light`, from 0 to 1. Animations show
    /// the state after `seconds`.
    pub fn draw(
        &mut self,
        scene: &Scene,
        actors: &Actors,
        camera: &Camera,
        min_light: f32,
        seconds: f32,
    ) {
        self.pixels.fill(0);
        self.depth.fill(0.0);
        let mut view = View::new(camera, self.width, self.height);
        for surface in &scene.surfaces {
            let offset = scene.offset(surface.slide);
            let corners = surface.corners.iter().map(|corner| {
                let position = std::array::from_fn(|i| corner.position[i] + offset[i]);
                let near = actors.lights.iter().map(|light| light.at(position)).sum::<f32>();
                let light = soften(corner.light + near).max(min_light);
                Vertex { position, light, ..*corner }
            });
            let texture = &scene.textures[surface.texture];
            view.polygon(corners, texture, surface.texel_density, false);
        }
        for surface in &actors.surfaces {
            let texture = &actors.textures[surface.texture];
            let corners = surface.corners.iter().copied();
            view.polygon(corners, texture, surface.texel_density, false);
        }
        let lamps = scene.lamps.iter().filter(|lamp| !lamp.broken).map(|lamp| &lamp.sprite);
        let sprites =
            scene.sprites.iter().chain(lamps).map(|sprite| (sprite, scene.textures.as_slice()));
        let sprites = sprites.chain(actors.sprites.iter().map(|sprite| (sprite, actors.textures)));
        // Glowing ones last, as they do not hide what is behind them.
        let (glowing, solid): (Vec<_>, Vec<_>) = sprites.partition(|(sprite, _)| sprite.glow);
        for (sprite, textures) in solid.into_iter().chain(glowing) {
            let frame = (seconds * FRAMES_PER_SECOND) as usize % sprite.frames.len();
            view.sprite(sprite, &textures[sprite.frames[frame]]);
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
    height: f32,
    focal: f32,
    triangles: Vec<Triangle<'a>>,
    /// The corners of the current polygon, to use the memory again.
    seen: Vec<Seen>,
}

struct Triangle<'a> {
    corners: [Projected; 3],
    texture: &'a Texture,
    /// Texels per pixel at a distance of 1.
    density: f32,
    glow: bool,
}

impl<'a> View<'a> {
    fn new(camera: &Camera, width: usize, height: usize) -> Self {
        let (forward, right) = (camera.forward(), camera.right());
        Self {
            position: camera.position,
            axes: [right, cross(forward, right), forward],
            width: width as f32,
            height: height as f32,
            // A vertical field of view of 74 degrees, like 90 across at 4:3.
            focal: height as f32 * 0.5 / 0.75,
            triangles: Vec::new(),
            seen: Vec::new(),
        }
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
        self.polygon(corners.into_iter(), texture, density, sprite.glow);
    }

    fn polygon(
        &mut self,
        corners: impl Iterator<Item = Vertex>,
        texture: &'a Texture,
        texel_density: f32,
        glow: bool,
    ) {
        let points = corners.map(|corner| {
            let offset = subtract(corner.position, self.position);
            Seen {
                position: self.axes.map(|axis| dot(axis, offset)),
                uv: corner.uv,
                light: corner.light,
            }
        });
        self.seen.clear();
        self.seen.extend(points);
        if self.is_outside(&self.seen) {
            return;
        }
        let polygon = clip(&self.seen);
        let projected: Vec<_> = polygon.iter().map(|point| self.project(point)).collect();
        let Some((first, rest)) = projected.split_first() else { return };
        let density = texel_density / self.focal;
        self.triangles.extend(rest.windows(2).map(|pair| Triangle {
            corners: [*first, pair[0], pair[1]],
            texture,
            density,
            glow,
        }));
    }

    /// Whether all corners are behind the camera or beyond the same edge of
    /// the screen.
    fn is_outside(&self, corners: &[Seen]) -> bool {
        let [across, along] = [self.width, self.height].map(|size| size * 0.5 / self.focal);
        let beyond = |test: fn([f32; 3], [f32; 2]) -> bool| {
            corners.iter().all(|corner| test(corner.position, [across, along]))
        };
        beyond(|[_, _, ahead], _| ahead < NEAR)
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
            y: self.height * 0.5 + down * inverse * self.focal,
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
                // Triangles of a polygon share this edge; light must not be added twice.
                let shared = triangle.glow && weights[2] <= 0.0;
                if shared || weights.iter().any(|&w| w < 0.0) {
                    continue;
                }
                let value = |i: usize| (0..3).map(|c| weights[c] * p[c].values[i]).sum::<f32>();
                let inverse = value(0);
                let at = row + x;
                if inverse <= self.depth[at] {
                    continue;
                }
                let distance = 1.0 / inverse;
                let (u, v) = (value(1) * distance, value(2) * distance);
                let texel = triangle.texture.sample(u, v, triangle.density * distance);
                let Some(color) = texel else { continue };
                let color = shade(color, value(3) * distance);
                if triangle.glow {
                    self.pixels[at] = add(self.pixels[at], color);
                } else {
                    self.depth[at] = inverse;
                    self.pixels[at] = color;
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

/// Cuts off what is behind the camera or too close to it.
fn clip(points: &[Seen]) -> Vec<Seen> {
    let mut out = Vec::with_capacity(points.len() + 1);
    for (i, a) in points.iter().enumerate() {
        let b = &points[(i + 1) % points.len()];
        let (da, db) = (a.position[2] - NEAR, b.position[2] - NEAR);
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
        }
    }

    fn center(surfaces: Vec<Surface>, camera: &Camera) -> u32 {
        center_lit(surfaces, camera, 0.0)
    }

    fn center_lit(surfaces: Vec<Surface>, camera: &Camera, min_light: f32) -> u32 {
        let textures = vec![Texture::solid([200, 0, 0]), Texture::solid([0, 200, 0])];
        let mut frame = Frame::new(9, 9);
        let scene = Scene { surfaces, textures, ..Scene::default() };
        frame.draw(&scene, &Actors::default(), camera, min_light, 0.0);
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
            frame.draw(scene, &Actors::default(), &CAMERA, 0.0, seconds);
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
