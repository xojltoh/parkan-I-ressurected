//! Light on the walls and floors of a level.

use crate::render::{Point, cross, dot, subtract};
use crate::scene::{Lamplight, Surface, Vertex};
use parkan_formats::lighting::Spot;

/// Points nearer than this are the same.
const NEAR: f32 = 1.0;

/// Lights a polygon. It is divided if light changes between its corners. Only
/// the first `lamps` groups of lights can go out.
pub fn apply(surface: Surface, triangles: &[[Spot; 3]], lamps: usize) -> Vec<Surface> {
    let spots = || triangles.iter().flatten();
    if spots().next().is_none() {
        return vec![surface];
    }
    let at_corner = |spot: &Spot| {
        surface.corners.iter().any(|corner| distance(corner.position, spot.position) < NEAR)
    };
    if !spots().all(at_corner)
        && covers(&surface.corners, triangles)
        && let Some(parts) = divide(&surface, triangles, lamps)
    {
        return parts;
    }
    // Some doors are a little beside the place their light was made for.
    let mut surface = surface;
    for i in 0..surface.corners.len() {
        let place = surface.corners[i].position;
        let away = |spot: &Spot| distance(place, spot.position);
        let nearest = spots().min_by(|a, b| away(a).total_cmp(&away(b)));
        if let Some(spot) = nearest {
            light_corner(&mut surface, i, spot, lamps);
        }
    }
    vec![surface]
}

fn divide(surface: &Surface, triangles: &[[Spot; 3]], lamps: usize) -> Option<Vec<Surface>> {
    let part = |triangle: &[Spot; 3]| {
        let mut corners = Vec::with_capacity(3);
        for spot in triangle {
            let uv = texture_at(&surface.corners, spot.position)?;
            corners.push(Vertex { position: spot.position, uv, light: 0.0 });
        }
        let mut part = Surface { corners, lamplight: Vec::new(), ..*surface };
        for (i, spot) in triangle.iter().enumerate() {
            light_corner(&mut part, i, spot, lamps);
        }
        Some(part)
    };
    triangles.iter().map(part).collect()
}

fn light_corner(surface: &mut Surface, corner: usize, spot: &Spot, lamps: usize) {
    let lights = spot.lights.iter().map(|&(group, level)| (group, f32::from(level) / 255.0));
    surface.corners[corner].light = lights.clone().map(|(_, light)| light).sum();
    let lamplight = lights
        .filter(|&(group, light)| group < lamps && light > 0.0)
        .map(|(lamp, light)| Lamplight { corner, lamp, light });
    surface.lamplight.extend(lamplight);
}

/// Whether triangles are as large as the polygon.
fn covers(corners: &[Vertex], triangles: &[[Spot; 3]]) -> bool {
    let polygon = halves(corners).map(|half| area(half.map(|corner| corner.position)));
    let polygon: f32 = polygon.sum();
    let parts = triangles.iter().map(|[a, b, c]| area([a.position, b.position, c.position]));
    (parts.sum::<f32>() - polygon).abs() < polygon * 0.01
}

fn halves(corners: &[Vertex]) -> impl Iterator<Item = [&Vertex; 3]> {
    let (first, rest) = corners.split_at(1);
    rest.windows(2).map(move |pair| [&first[0], &pair[0], &pair[1]])
}

/// The texture coordinates of a place, if it is in the polygon.
fn texture_at(corners: &[Vertex], place: Point) -> Option<[f32; 2]> {
    halves(corners).find_map(|half| {
        let [a, b, c] = half.map(|corner| corner.position);
        let normal = cross(subtract(b, a), subtract(c, a));
        let size = dot(normal, normal);
        if size < f32::EPSILON || (dot(normal, subtract(place, a)) / size.sqrt()).abs() > NEAR {
            return None;
        }
        // How much of the triangle is opposite of each corner.
        let share = |from: Point, to: Point| {
            dot(cross(subtract(to, from), subtract(place, from)), normal) / size
        };
        let shares = [share(b, c), share(c, a), share(a, b)];
        let inside = shares.iter().all(|&share| share > -0.01);
        inside.then(|| {
            std::array::from_fn(|i| (0..3).map(|corner| shares[corner] * half[corner].uv[i]).sum())
        })
    })
}

fn area([a, b, c]: [Point; 3]) -> f32 {
    let normal = cross(subtract(b, a), subtract(c, a));
    dot(normal, normal).sqrt() / 2.0
}

fn distance(a: Point, b: Point) -> f32 {
    let away = subtract(a, b);
    dot(away, away).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Lamp, Scene, Sprite};

    fn wall() -> Surface {
        let corners = [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]].map(|[x, z]| Vertex {
            position: [x, 0.0, z],
            uv: [x / 100.0, z / 50.0],
            light: 0.7,
        });
        Surface {
            corners: corners.into(),
            texture: 0,
            texel_density: 1.0,
            slide: None,
            lamplight: Vec::new(),
            rooms: [None; 2],
        }
    }

    fn spot(x: f32, z: f32, lights: &[(usize, u8)]) -> Spot {
        Spot { position: [x, 0.0, z], lights: lights.to_vec() }
    }

    /// Four triangles around the middle, which is lit by the lamps 0 and 1.
    fn divided() -> Vec<[Spot; 3]> {
        let corners = [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]];
        (0..4)
            .map(|i| {
                let [a, b] = [corners[i], corners[(i + 1) % 4]];
                let middle = spot(50.0, 25.0, &[(0, 51), (1, 102), (5, 51)]);
                [spot(a[0], a[1], &[(5, 51)]), spot(b[0], b[1], &[(5, 51)]), middle]
            })
            .collect()
    }

    #[test]
    fn divides_only_where_light_changes() {
        assert_eq!(apply(wall(), &[], 2)[0].corners[0].light, 0.7, "nothing is known");
        let [a, b, c, d] = [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]
            .map(|[x, z]| spot(x, z, &[(0, 255)]));
        let whole = apply(wall(), &[[a.clone(), b, c.clone()], [a, c, d]], 2);
        assert_eq!(whole.len(), 1);
        assert!(whole[0].corners.iter().all(|corner| (corner.light - 1.0).abs() < 1e-5));

        let parts = apply(wall(), &divided(), 2);
        assert_eq!(parts.len(), 4);
        let middle = parts[0].corners[2];
        assert!((middle.light - 0.8).abs() < 1e-5);
        assert!((middle.uv[0] - 0.5).abs() < 1e-5 && (middle.uv[1] - 0.5).abs() < 1e-5);

        let mut elsewhere = divided();
        elsewhere.iter_mut().flatten().for_each(|spot| spot.position[1] = 16.0);
        assert_eq!(apply(wall(), &elsewhere, 2).len(), 1, "stays where it is");
    }

    #[test]
    fn broken_lamps_give_no_light() {
        let sprite =
            || Sprite { center: [0.0; 3], size: 64.0, frames: vec![], glow: true, mirrored: false };
        let mut scene = Scene {
            surfaces: apply(wall(), &divided(), 2),
            lamps: (0..2).map(|_| Lamp { sprite: sprite(), broken: false }).collect(),
            ..Scene::default()
        };
        for _ in 0..2 {
            scene.break_lamps(&[1, 7]);
            assert!((scene.surfaces[0].corners[2].light - 0.4).abs() < 1e-5);
            assert!((scene.surfaces[0].corners[0].light - 0.2).abs() < 1e-5);
        }
        assert!(scene.lamps[1].broken && !scene.lamps[0].broken);
    }
}
