//! Walking through a level: walls, floors and gravity.

use crate::movers::Slide;
use crate::render::{Camera, Point, cross, dot, subtract};
use crate::scene::{Scene, hit};
use serde::{Deserialize, Serialize};

/// From the game: 11200 of its units, 70 to one of the level files.
pub const EYE_HEIGHT: f32 = 160.0;

// The following are guesses that feel right.
const HEAD_ROOM: f32 = 12.0;
/// The highest step climbed without jumping.
const STEP: f32 = 48.0;
const RADIUS: f32 = 36.0;
const GRAVITY: f32 = 1200.0;
const JUMP: f32 = 420.0;
const SWIM: f32 = 250.0;
const SINK: f32 = 120.0;
/// Out of the water, high enough for the edges of all pools: 300 above it.
const LEAP: f32 = 1000.0;
/// The eye follows steps smoothly, this part of the way per second.
const EYE_SPEED: f32 = 14.0;

/// A triangle that cannot be walked through.
pub struct Solid {
    pub corners: [Point; 3],
    slide: Option<Slide>,
    bounds: Bounds,
}

/// The lowest and the highest corner of a box.
#[derive(Clone, Copy)]
struct Bounds([Point; 2]);

impl Bounds {
    /// Around some points, and a little larger, as neighbors may have gaps.
    fn around(points: &[Point]) -> Self {
        let bound = |pick: fn(f32, f32) -> f32, margin: f32| {
            std::array::from_fn(|i| {
                points.iter().map(|point| point[i]).reduce(pick).unwrap_or(0.0) + margin
            })
        };
        Self([bound(f32::min, -1.0), bound(f32::max, 1.0)])
    }

    fn moved(self, offset: Point) -> Self {
        Self(self.0.map(|corner| std::array::from_fn(|i| corner[i] + offset[i])))
    }

    fn touches(&self, Self([low, high]): &Self) -> bool {
        let Self([own_low, own_high]) = self;
        (0..3).all(|i| own_low[i] <= high[i] && low[i] <= own_high[i])
    }
}

impl Solid {
    pub fn new(corners: [Point; 3], slide: Option<Slide>) -> Self {
        Self { corners, slide, bounds: Bounds::around(&corners) }
    }

    /// Whether it never moves and may be in the box around some corners.
    pub fn is_fixed_near(&self, corners: &[Point]) -> bool {
        self.slide.is_none() && self.bounds.touches(&Bounds::around(corners))
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Walker {
    /// Height of the feet.
    pub feet: f32,
    /// Upward speed.
    rise: f32,
}

impl Walker {
    pub fn new(camera: &Camera) -> Self {
        Self { feet: camera.position[2] - EYE_HEIGHT, rise: 0.0 }
    }

    /// Moves the camera by `step` on the ground plane, and up or down.
    pub fn walk(
        &mut self,
        camera: &mut Camera,
        scene: &Scene,
        step: [f32; 2],
        jump: bool,
        seconds: f32,
    ) {
        // Short steps, so that thin walls are not jumped over.
        let parts = (step[0].hypot(step[1]) / (RADIUS / 2.0)).ceil().max(1.0);
        for _ in 0..parts as usize {
            let old = [camera.position[0], camera.position[1]];
            let moved = [old[0] + step[0] / parts, old[1] + step[1] / parts];
            let [x, y] = self.push_out(scene, moved);
            // Never leave the level, even where it has holes, and do not get
            // squeezed through walls in tight places.
            let shift = (x - old[0]).hypot(y - old[1]);
            if shift < RADIUS && ground_below(scene, [x, y, self.feet + STEP]).is_some() {
                (camera.position[0], camera.position[1]) = (x, y);
                self.climb([x, y], scene);
            }
        }
        self.fall([camera.position[0], camera.position[1]], scene, jump, seconds);
        let eye = self.feet + EYE_HEIGHT;
        let follow = if self.rise == 0.0 { (EYE_SPEED * seconds).min(1.0) } else { 1.0 };
        camera.position[2] += (eye - camera.position[2]) * follow;
    }

    fn climb(&mut self, [x, y]: [f32; 2], scene: &Scene) {
        if let Some(floor) = ground_below(scene, [x, y, self.feet + STEP]) {
            self.feet = self.feet.max(floor);
        }
    }

    fn fall(&mut self, [x, y]: [f32; 2], scene: &Scene, jump: bool, seconds: f32) {
        let Some(floor) = ground_below(scene, [x, y, self.feet + STEP]) else {
            self.rise = 0.0;
            return;
        };
        let standing = self.rise == 0.0 && self.feet - floor <= STEP;
        if standing && !jump {
            self.feet = floor;
            return;
        }
        let wet = |height: f32| scene.is_under_water([x, y, self.feet + height]);
        self.rise = match (jump, standing) {
            _ if wet(EYE_HEIGHT / 2.0) => match jump {
                true if wet(EYE_HEIGHT) => SWIM,
                true => LEAP,
                false => -SINK,
            },
            (true, true) => JUMP - GRAVITY * seconds,
            _ => self.rise - GRAVITY * seconds,
        };
        self.feet += self.rise * seconds;
        let head = EYE_HEIGHT + HEAD_ROOM;
        // The ceiling is searched from the knees: the head may be in it already.
        if let Some(ceiling) = ceiling_above(scene, [x, y, self.feet + STEP])
            && self.feet + head > ceiling
            && self.rise > 0.0
        {
            self.feet = (ceiling - head).max(floor);
            self.rise = -f32::MIN_POSITIVE;
        }
        if self.feet <= floor {
            (self.feet, self.rise) = (floor, 0.0);
        }
    }

    /// Moves a place on the ground out of the walls around it.
    fn push_out(&self, scene: &Scene, mut place: [f32; 2]) -> [f32; 2] {
        let heights = [STEP + RADIUS, (STEP + RADIUS + EYE_HEIGHT) / 2.0, EYE_HEIGHT];
        // Several rounds, as leaving one wall of a corner may enter the other.
        for _ in 0..4 {
            let mut touched = false;
            let [x, y] = place;
            let [low, high] = [heights[0], heights[2]].map(|height| self.feet + height);
            let reach = Bounds::around(&[
                [x - RADIUS, y - RADIUS, low - RADIUS],
                [x + RADIUS, y + RADIUS, high + RADIUS],
            ]);
            for solid in solids_on_the_way(scene, reach) {
                for height in heights {
                    let center = [place[0], place[1], self.feet + height];
                    let away = subtract(center, nearest(center, &solid));
                    let (distance, flat) = (dot(away, away).sqrt(), away[0].hypot(away[1]));
                    // Mostly above or below: a floor or ceiling.
                    if distance < RADIUS - 0.01 && flat > distance * 0.5 {
                        let push = (RADIUS - distance) / flat;
                        place = [place[0] + away[0] * push, place[1] + away[1] * push];
                        touched = true;
                    }
                }
            }
            if !touched {
                break;
            }
        }
        place
    }
}

/// The triangles that may be in a box, where they are now.
fn solids(scene: &Scene, reach: Bounds) -> impl Iterator<Item = [Point; 3]> {
    scene.solids.iter().filter_map(move |solid| {
        if solid.slide.is_none() {
            return reach.touches(&solid.bounds).then_some(solid.corners);
        }
        let offset = scene.offset(solid.slide);
        reach
            .touches(&solid.bounds.moved(offset))
            .then(|| solid.corners.map(|corner| std::array::from_fn(|i| corner[i] + offset[i])))
    })
}

/// How much of the way from one point to another is free, if not all of it.
pub fn obstacle(scene: &Scene, from: Point, to: Point) -> Option<f32> {
    let way = subtract(to, from);
    let hits =
        solids(scene, Bounds::around(&[from, to])).filter_map(|solid| hit(&solid, from, way));
    hits.map(|(part, _)| part).filter(|&part| part <= 1.0).min_by(f32::total_cmp)
}

/// For someone who may be leaving through an open gate: behind it, those of
/// the next level.
fn solids_on_the_way(scene: &Scene, reach: Bounds) -> impl Iterator<Item = [Point; 3]> {
    let threshold = scene.threshold.as_ref();
    let gate = threshold.and_then(|threshold| scene.gate(threshold.gate));
    let is_here = move |corners: &[Point; 3]| {
        gate.is_none_or(|gate| corners.iter().any(|&corner| gate.ahead(corner) > -1.0))
    };
    let next = threshold.map_or(&[][..], |threshold| &threshold.solids);
    let next = next.iter().filter(move |solid| reach.touches(&solid.bounds));
    solids(scene, reach).filter(is_here).chain(next.map(|solid| solid.corners))
}

pub fn floor_below(scene: &Scene, from: Point) -> Option<f32> {
    highest(solids(scene, column_below(from)), from)
}

/// The number of the room at a place.
pub fn room_at(scene: &Scene, from: Point) -> Option<u8> {
    let floors = scene.grounds.iter().filter_map(|(corners, room)| {
        let height = height_at(corners, from, 1.0).filter(|&height| height <= from[2])?;
        Some((height, *room))
    });
    floors.max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, room)| room)
}

/// The floor for someone who may be leaving the level.
fn ground_below(scene: &Scene, from: Point) -> Option<f32> {
    highest(solids_on_the_way(scene, column_below(from)), from)
}

fn column_below(from: Point) -> Bounds {
    Bounds::around(&[from, [from[0], from[1], f32::NEG_INFINITY]])
}

fn highest(solids: impl Iterator<Item = [Point; 3]>, from: Point) -> Option<f32> {
    let heights = solids.filter_map(|solid| height_at(&solid, from, 1.0));
    heights.filter(|&height| height <= from[2]).max_by(f32::total_cmp)
}

fn ceiling_above(scene: &Scene, from: Point) -> Option<f32> {
    let above = Bounds::around(&[from, [from[0], from[1], f32::INFINITY]]);
    let heights = solids(scene, above).filter_map(|solid| height_at(&solid, from, -1.0));
    heights.filter(|&height| height >= from[2]).min_by(f32::total_cmp)
}

/// Height of a triangle at a place, if it faces up (`side` 1) or down (-1).
fn height_at([a, b, c]: &[Point; 3], at: Point, side: f32) -> Option<f32> {
    let area = |p: Point, q: Point, r: Point| {
        ((q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])) * side
    };
    let whole = area(*a, *b, *c);
    let parts = [area(*b, *c, at), area(*c, *a, at), area(*a, *b, at)];
    // Slightly larger, to leave no gaps between neighbors.
    (whole > 1.0 && parts.iter().all(|&part| part >= -0.5))
        .then(|| (a[2] * parts[0] + b[2] * parts[1] + c[2] * parts[2]) / whole)
}

/// The point of a triangle nearest to `p`.
fn nearest(p: Point, &[a, b, c]: &[Point; 3]) -> Point {
    let normal = cross(subtract(b, a), subtract(c, a));
    let size = dot(normal, normal);
    let edges = [(a, b), (b, c), (c, a)];
    let inside = |&(from, to): &(Point, Point)| {
        dot(cross(subtract(to, from), subtract(p, from)), normal) >= 0.0
    };
    if size > 0.0 && edges.iter().all(inside) {
        let distance = dot(subtract(p, a), normal) / size;
        return std::array::from_fn(|i| p[i] - normal[i] * distance);
    }
    let on_edges = edges.map(|(from, to)| {
        let along = subtract(to, from);
        let length = dot(along, along);
        let part = if length > 0.0 { dot(subtract(p, from), along) / length } else { 0.0 };
        std::array::from_fn(|i| from[i] + along[i] * part.clamp(0.0, 1.0))
    });
    let distance = |to: &Point| dot(subtract(p, *to), subtract(p, *to));
    on_edges.into_iter().min_by(|one, two| distance(one).total_cmp(&distance(two))).unwrap_or(a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movers::Mover;

    fn quad([a, b, c, d]: [Point; 4], slide: Option<Slide>) -> [Solid; 2] {
        [[a, b, c], [a, c, d]].map(|corners| Solid::new(corners, slide))
    }

    fn floor(x0: f32, x1: f32, z: f32) -> [Solid; 2] {
        let y = 500.0;
        quad([[x0, -y, z], [x1, -y, z], [x1, y, z], [x0, y, z]], None)
    }

    /// A floor, a step up at 200, a high ledge at 400, a door at -200.
    fn scene() -> Scene {
        let mut scene = Scene::default();
        scene.solids.extend(floor(-600.0, 200.0, 0.0));
        scene.solids.extend(floor(200.0, 400.0, 40.0));
        scene.solids.extend(floor(400.0, 600.0, 200.0));
        for (x, low, high) in [(200.0, 0.0, 40.0), (400.0, 40.0, 200.0)] {
            let y = 500.0;
            let wall = [[x, -y, low], [x, -y, high], [x, y, high], [x, y, low]];
            scene.solids.extend(quad(wall, None));
        }
        let x = -200.0;
        let door = [[x, -500.0, 0.0], [x, 500.0, 0.0], [x, 500.0, 300.0], [x, -500.0, 300.0]];
        let slide = Slide { mover: 0, start: [0.0; 3], distance: [0.0, 0.0, 300.0] };
        scene.solids.extend(quad(door, Some(slide)));
        scene.movers.push(Mover::door([x, 0.0, 150.0]));
        scene
    }

    fn walk(scene: &Scene, walker: &mut Walker, camera: &mut Camera, x: f32, times: usize) {
        for _ in 0..times {
            walker.walk(camera, scene, [x, 0.0], false, 0.02);
        }
    }

    fn standing() -> (Walker, Camera) {
        let camera = Camera { position: [0.0, 0.0, EYE_HEIGHT], yaw: 0.0, pitch: 0.0 };
        (Walker::new(&camera), camera)
    }

    #[test]
    fn climbs_steps_but_not_walls() {
        let (scene, (mut walker, mut camera)) = (scene(), standing());
        walk(&scene, &mut walker, &mut camera, 10.0, 100);
        assert!((camera.position[0] - (400.0 - RADIUS)).abs() < 1.0, "{:?}", camera.position);
        assert!((walker.feet - 40.0).abs() < 0.1);
        assert!((camera.position[2] - 40.0 - EYE_HEIGHT).abs() < 1.0);
        // One long step is as good as many short ones.
        walk(&scene, &mut walker, &mut camera, 900.0, 1);
        assert!(camera.position[0] < 400.0);
    }

    #[test]
    fn doors_block_until_open() {
        let (mut scene, (mut walker, mut camera)) = (scene(), standing());
        walk(&scene, &mut walker, &mut camera, -10.0, 50);
        assert!((camera.position[0] + 200.0 - RADIUS).abs() < 1.0);
        scene.movers[0].open = 1.0;
        walk(&scene, &mut walker, &mut camera, -10.0, 100);
        // The end of the floor.
        assert!((-600.0..-580.0).contains(&camera.position[0]), "{:?}", camera.position);
    }

    #[test]
    fn walls_and_closed_doors_are_obstacles() {
        let mut scene = scene();
        let (from, behind) = ([0.0, 0.0, 100.0], [-400.0, 0.0, 100.0]);
        assert_eq!(obstacle(&scene, from, behind), Some(0.5));
        assert_eq!(obstacle(&scene, behind, from), Some(0.5), "from behind as well");
        assert_eq!(obstacle(&scene, from, [-100.0, 0.0, 100.0]), None);
        scene.movers[0].open = 1.0;
        assert_eq!(obstacle(&scene, from, behind), None);
    }

    #[test]
    fn jumps_and_lands() {
        let (scene, (mut walker, mut camera)) = (scene(), standing());
        walker.walk(&mut camera, &scene, [0.0; 2], true, 0.02);
        walk(&scene, &mut walker, &mut camera, 0.0, 10);
        assert!(walker.feet > 40.0);
        walk(&scene, &mut walker, &mut camera, 0.0, 60);
        assert!(walker.feet.abs() < 0.01 && walker.rise == 0.0);
    }

    #[test]
    fn lifts_carry_the_player() {
        let mut scene = Scene::default();
        let slide = Slide { mover: 0, start: [0.0; 3], distance: [0.0, 0.0, 400.0] };
        scene.solids = floor(-100.0, 100.0, 0.0).map(|s| Solid::new(s.corners, Some(slide))).into();
        scene.movers.push(Mover::door([0.0; 3]));
        let (mut walker, mut camera) = standing();
        for i in 1..=100_u8 {
            scene.movers[0].open = f32::from(i) / 100.0;
            walk(&scene, &mut walker, &mut camera, 0.0, 1);
        }
        assert!((walker.feet - 400.0).abs() < 0.1);
        for i in (0..100_u8).rev() {
            scene.movers[0].open = f32::from(i) / 100.0;
            walk(&scene, &mut walker, &mut camera, 0.0, 1);
        }
        assert!(walker.feet.abs() < 0.1);
    }
}
