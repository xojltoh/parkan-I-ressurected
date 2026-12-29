//! A small software renderer: textured, lit polygons with a depth buffer.

use crate::scene::{Scene, Texture, Vertex};

const NEAR: f32 = 4.0;
const FRAMES_PER_SECOND: f32 = 8.0;

pub type Point = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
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
    pub fn draw(&mut self, scene: &Scene, camera: &Camera, min_light: f32, seconds: f32) {
        self.pixels.fill(0);
        self.depth.fill(0.0);
        for surface in &scene.surfaces {
            let offset = scene.offset(surface.slide);
            let corners = surface.corners.iter().map(|corner| Vertex {
                position: std::array::from_fn(|i| corner.position[i] + offset[i]),
                light: corner.light.max(min_light),
                ..*corner
            });
            let texture = &scene.textures[surface.texture];
            self.polygon(corners, texture, surface.texel_density, camera, false);
        }
        let right = camera.right();
        // Glowing ones last, as they do not hide what is behind them.
        let (glowing, solid): (Vec<_>, Vec<_>) = scene.sprites.iter().partition(|s| s.glow);
        for sprite in solid.into_iter().chain(glowing) {
            let frame = (seconds * FRAMES_PER_SECOND) as usize % sprite.frames.len();
            let texture = &scene.textures[sprite.frames[frame]];
            let half = sprite.size / 2.0;
            let corners = [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)].map(|(x, z)| {
                let [cx, cy, cz] = sprite.center;
                // Not quite to the edge, where the texture starts over.
                let uv = [x, -z].map(|side: f32| 0.5 + side * 0.499);
                let position = [cx + right[0] * x * half, cy + right[1] * x * half, cz + z * half];
                Vertex { position, uv, light: 1.0 }
            });
            self.polygon(
                corners.into_iter(),
                texture,
                texture.width() / sprite.size,
                camera,
                sprite.glow,
            );
        }
    }

    fn polygon(
        &mut self,
        corners: impl Iterator<Item = Vertex>,
        texture: &Texture,
        texel_density: f32,
        camera: &Camera,
        glow: bool,
    ) {
        let (forward, right) = (camera.forward(), camera.right());
        let down = cross(forward, right);
        // A vertical field of view of 74 degrees, like 90 across at 4:3.
        let focal = self.height as f32 * 0.5 / 0.75;
        let points = corners.map(|corner| {
            let offset = subtract(corner.position, camera.position);
            Seen {
                position: [right, down, forward].map(|axis| dot(axis, offset)),
                uv: corner.uv,
                light: corner.light,
            }
        });
        let polygon = clip(&points.collect::<Vec<_>>());
        let projected: Vec<_> = polygon.iter().map(|p| self.project(p, focal)).collect();
        if let Some((first, rest)) = projected.split_first() {
            for pair in rest.windows(2) {
                self.triangle([*first, pair[0], pair[1]], texture, texel_density / focal, glow);
            }
        }
    }

    fn project(&self, point: &Seen, focal: f32) -> Projected {
        let [right, down, ahead] = point.position;
        let inverse = 1.0 / ahead;
        Projected {
            x: self.width as f32 * 0.5 + right * inverse * focal,
            y: self.height as f32 * 0.5 + down * inverse * focal,
            values: [1.0, point.uv[0], point.uv[1], point.light].map(|v| v * inverse),
        }
    }

    fn triangle(&mut self, p: [Projected; 3], texture: &Texture, density: f32, glow: bool) {
        let area = edge(&p[0], &p[1], p[2].x, p[2].y);
        if area.abs() < 1e-6 {
            return;
        }
        let xs = span(p.map(|p| p.x), self.width);
        let ys = span(p.map(|p| p.y), self.height);
        for y in ys {
            for x in xs.clone() {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let weights = [
                    edge(&p[1], &p[2], px, py) / area,
                    edge(&p[2], &p[0], px, py) / area,
                    edge(&p[0], &p[1], px, py) / area,
                ];
                // Triangles of a polygon share this edge; light must not be added twice.
                let shared = glow && weights[2] <= 0.0;
                if shared || weights.iter().any(|&w| w < 0.0) {
                    continue;
                }
                let value = |i: usize| (0..3).map(|c| weights[c] * p[c].values[i]).sum::<f32>();
                let inverse = value(0);
                let at = y * self.width + x;
                if inverse <= self.depth[at] {
                    continue;
                }
                let distance = 1.0 / inverse;
                let (u, v) = (value(1) * distance, value(2) * distance);
                let Some(color) = texture.sample(u, v, density * distance) else { continue };
                let color = shade(color, value(3) * distance);
                if glow {
                    self.pixels[at] = add(self.pixels[at], color);
                } else {
                    self.depth[at] = inverse;
                    self.pixels[at] = color;
                }
            }
        }
    }
}

/// Pixels whose centres may lie between the smallest and largest value.
fn span(values: [f32; 3], size: usize) -> std::ops::Range<usize> {
    let low = values.into_iter().fold(f32::INFINITY, f32::min).max(0.0);
    let high = values.into_iter().fold(0.0, f32::max).min(size as f32);
    low as usize..high.ceil() as usize
}

/// Twice the signed area of the triangle `a`, `b`, (`x`, `y`).
fn edge(a: &Projected, b: &Projected, x: f32, y: f32) -> f32 {
    (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)
}

fn shade(color: [u8; 3], light: f32) -> u32 {
    color.iter().fold(0, |pixel, &channel| pixel << 8 | (f32::from(channel) * light) as u32)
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
        }
    }

    fn center(surfaces: Vec<Surface>, camera: &Camera) -> u32 {
        center_lit(surfaces, camera, 0.0)
    }

    fn center_lit(surfaces: Vec<Surface>, camera: &Camera, min_light: f32) -> u32 {
        let textures = vec![Texture::solid([200, 0, 0]), Texture::solid([0, 200, 0])];
        let mut frame = Frame::new(9, 9);
        frame.draw(&Scene { surfaces, textures, ..Scene::default() }, camera, min_light, 0.0);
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
            }],
            ..Scene::default()
        };
        let mut frame = Frame::new(9, 9);
        let mut center = |scene: &Scene, seconds| {
            frame.draw(scene, &CAMERA, 0.0, seconds);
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
