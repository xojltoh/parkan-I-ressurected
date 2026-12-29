//! A small software renderer: textured, lit polygons with a depth buffer.

use crate::scene::{Scene, Surface, Texture};

const NEAR: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub position: [f32; 3],
    /// Radians, counterclockwise from the first axis when seen from above.
    pub yaw: f32,
    /// Radians, positive looks up.
    pub pitch: f32,
}

impl Camera {
    pub fn forward(&self) -> [f32; 3] {
        let (sin, cos) = self.pitch.sin_cos();
        [self.yaw.cos() * cos, self.yaw.sin() * cos, sin]
    }

    pub fn right(&self) -> [f32; 3] {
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
struct Point {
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

    /// Nothing is drawn darker than `min_light`, from 0 to 1.
    pub fn draw(&mut self, scene: &Scene, camera: &Camera, min_light: f32) {
        self.pixels.fill(0);
        self.depth.fill(0.0);
        let (forward, right) = (camera.forward(), camera.right());
        let down = cross(forward, right);
        // A vertical field of view of 74 degrees, like 90 across at 4:3.
        let focal = self.height as f32 * 0.5 / 0.75;
        for surface in &scene.surfaces {
            let points = surface.corners.iter().map(|corner| {
                let offset = subtract(corner.position, camera.position);
                Point {
                    position: [right, down, forward].map(|axis| dot(axis, offset)),
                    uv: corner.uv,
                    light: corner.light.max(min_light),
                }
            });
            let polygon = clip(&points.collect::<Vec<_>>());
            let projected: Vec<_> = polygon.iter().map(|p| self.project(p, focal)).collect();
            let texture = &scene.textures[surface.texture];
            if let Some((first, rest)) = projected.split_first() {
                for pair in rest.windows(2) {
                    self.triangle([*first, pair[0], pair[1]], surface, texture, focal);
                }
            }
        }
    }

    fn project(&self, point: &Point, focal: f32) -> Projected {
        let [right, down, ahead] = point.position;
        let inverse = 1.0 / ahead;
        Projected {
            x: self.width as f32 * 0.5 + right * inverse * focal,
            y: self.height as f32 * 0.5 + down * inverse * focal,
            values: [1.0, point.uv[0], point.uv[1], point.light].map(|v| v * inverse),
        }
    }

    fn triangle(&mut self, p: [Projected; 3], surface: &Surface, texture: &Texture, focal: f32) {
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
                if weights.iter().any(|&w| w < 0.0) {
                    continue;
                }
                let value = |i: usize| (0..3).map(|c| weights[c] * p[c].values[i]).sum::<f32>();
                let inverse = value(0);
                let at = y * self.width + x;
                if inverse <= self.depth[at] {
                    continue;
                }
                let distance = 1.0 / inverse;
                let texels_per_pixel = surface.texel_density * distance / focal;
                let color =
                    texture.sample(value(1) * distance, value(2) * distance, texels_per_pixel);
                self.depth[at] = inverse;
                self.pixels[at] = shade(color, value(3) * distance);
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

/// Cuts off what is behind the camera or too close to it.
fn clip(points: &[Point]) -> Vec<Point> {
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
            out.push(Point {
                position: std::array::from_fn(|i| mix(a.position[i], b.position[i])),
                uv: std::array::from_fn(|i| mix(a.uv[i], b.uv[i])),
                light: mix(a.light, b.light),
            });
        }
    }
    out
}

pub fn subtract(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Vertex;

    /// A square ahead of the camera at `x`, 200 wide, in one color.
    fn wall(x: f32, texture: usize, light: f32) -> Surface {
        let corners = [(100.0, 100.0), (-100.0, 100.0), (-100.0, -100.0), (100.0, -100.0)];
        Surface {
            corners: corners
                .map(|(y, z)| Vertex { position: [x, y, z], uv: [0.0, 0.0], light })
                .to_vec(),
            texture,
            texel_density: 1.0,
        }
    }

    fn center(surfaces: Vec<Surface>, camera: &Camera) -> u32 {
        center_lit(surfaces, camera, 0.0)
    }

    fn center_lit(surfaces: Vec<Surface>, camera: &Camera, min_light: f32) -> u32 {
        let textures = vec![Texture::solid([200, 0, 0]), Texture::solid([0, 200, 0])];
        let mut frame = Frame::new(9, 9);
        frame.draw(&Scene { surfaces, textures }, camera, min_light);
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
}
