//! Walking through a level: walls, floors and gravity.

use crate::movers::Slide;
use crate::render::{Camera, Point, cross, dot, subtract};
use crate::scene::{Scene, hit};
use serde::{Deserialize, Serialize};

/// From the game: 11200 of its units, 70 to one of the level files.
pub const EYE_HEIGHT: f32 = 160.0;

/// The same for someone who lies on the floor (`10019ced` in `WALK3D.DLL`).
pub const LYING: f32 = 48.0;
/// How fast one lies down or stands up.
const POSTURE_SPEED: f32 = 500.0;
/// How fast one gets up a wall: 5 for each picture (`1001f9a0`).
const CLIMB_SPEED: f32 = 150.0;

// The following are guesses that feel right.
const HEAD_ROOM: f32 = 12.0;
/// The highest step climbed without jumping.
const STEP: f32 = 48.0;
const RADIUS: f32 = 36.0;
/// The middle of somebody who lies.
const LOWEST: f32 = 28.0;
const GRAVITY: f32 = 1200.0;
const JUMP: f32 = 420.0;
const SWIM: f32 = 250.0;
const SINK: f32 = 120.0;
/// Out of the water, high enough for the edges of all pools: 300 above it.
const LEAP: f32 = 1000.0;
/// The eye follows steps smoothly, this part of the way per second.
const EYE_SPEED: f32 = 14.0;

/// A triangle that cannot be walked through.
#[cfg_attr(test, derive(Clone))]
pub struct Solid {
    pub corners: [Point; 3],
    slide: Option<Slide>,
    /// The rooms it belongs to.
    pub rooms: [Option<u8>; 2],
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
        Self { corners, slide, rooms: [None; 2], bounds: Bounds::around(&corners) }
    }

    pub fn of(self, rooms: [Option<u8>; 2]) -> Self {
        Self { rooms, ..self }
    }

    /// Whether it never moves and may be in the box around some corners.
    #[cfg(test)]
    pub fn is_near(&self, place: Point, reach: f32) -> bool {
        let [x, y, _] = place;
        let area = Bounds::around(&[
            [x - reach, y - reach, f32::NEG_INFINITY],
            [x + reach, y + reach, f32::INFINITY],
        ]);
        self.slide.is_some() || self.bounds.touches(&area)
    }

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
    /// Whether to lie, or to stand up as soon as there is room.
    #[serde(default)]
    pub lies: bool,
    /// Of the eye above the feet.
    #[serde(default = "standing")]
    pub height: f32,
}

fn standing() -> f32 {
    EYE_HEIGHT
}

/// How to get higher.
#[derive(Clone, Copy, PartialEq)]
pub enum Up {
    No,
    Jump,
    /// Up any wall that is in the way.
    Climb,
}

impl Walker {
    pub fn new(camera: &Camera) -> Self {
        Self { feet: camera.position[2] - EYE_HEIGHT, rise: 0.0, lies: false, height: EYE_HEIGHT }
    }

    /// Moves the camera by `step` on the ground plane, and up or down.
    pub fn walk(
        &mut self,
        camera: &mut Camera,
        scene: &Scene,
        step: [f32; 2],
        up: Up,
        seconds: f32,
    ) {
        let was = self.height;
        self.change_posture([camera.position[0], camera.position[1]], scene, seconds);
        camera.position[2] += self.height - was;
        let start = [camera.position[0], camera.position[1]];
        // Short steps, so that thin walls are not jumped over.
        let parts = (step[0].hypot(step[1]) / (RADIUS / 2.0)).ceil().max(1.0);
        for _ in 0..parts as usize {
            let old = [camera.position[0], camera.position[1]];
            let moved = [old[0] + step[0] / parts, old[1] + step[1] / parts];
            let (mut place, mut is_free) = self.push_out(scene, moved);
            if self.crosses(scene, old, place) {
                // Too close to a wall to stop before it.
                (place, is_free) = self.push_out(scene, old);
                if self.crosses(scene, old, place) {
                    (place, is_free) = (old, false);
                }
            }
            // Do not get squeezed through walls in tight places.
            let is_near = (place[0] - old[0]).hypot(place[1] - old[1]) < RADIUS;
            let [x, y] = match (is_free, is_near) {
                (true, true) => place,
                _ if self.is_wider(scene, old, moved) => moved,
                (_, true) => place,
                (_, false) => old,
            };
            // Along the edge of a low ceiling, or not at all.
            let places = [[x, y], [x, old[1]], [old[0], y]];
            if let Some([x, y]) = places.into_iter().find(|&to| self.fits(scene, old, to)) {
                (camera.position[0], camera.position[1]) = (x, y);
                self.climb([x, y], scene);
            }
        }
        let [x, y] = [camera.position[0], camera.position[1]];
        let is_stopped = (x - start[0]).hypot(y - start[1]) < step[0].hypot(step[1]) / 2.0;
        if up == Up::Climb && (is_stopped || self.holds_on([x, y], scene)) {
            self.climb_wall([x, y], scene, seconds);
        } else {
            self.fall([x, y], scene, up == Up::Jump, seconds);
        }
        let eye = self.feet + self.height;
        let follow = if self.rise == 0.0 { (EYE_SPEED * seconds).min(1.0) } else { 1.0 };
        camera.position[2] += (eye - camera.position[2]) * follow;
    }

    fn change_posture(&mut self, [x, y]: [f32; 2], scene: &Scene, seconds: f32) {
        let step = POSTURE_SPEED * seconds;
        if self.lies {
            self.height = (self.height - step).max(LYING);
        } else if self.height < EYE_HEIGHT {
            let next = (self.height + step).min(EYE_HEIGHT);
            let ceiling = ceiling_above(scene, [x, y, self.feet + LYING / 2.0]);
            if ceiling.is_none_or(|ceiling| self.feet + next + HEAD_ROOM < ceiling) {
                self.height = next;
            }
        }
    }

    fn climb_wall(&mut self, [x, y]: [f32; 2], scene: &Scene, seconds: f32) {
        self.rise = 0.0;
        let next = self.feet + CLIMB_SPEED * seconds;
        let middle = [x, y, self.feet + self.height / 2.0];
        let ceiling = ceiling_above(scene, middle);
        if ceiling.is_none_or(|ceiling| next + self.height + HEAD_ROOM < ceiling) {
            self.feet = next;
        }
    }

    /// Whether the edge of a wall is under somebody, but no floor yet.
    fn holds_on(&self, [x, y]: [f32; 2], scene: &Scene) -> bool {
        let edge = Bounds::around(&[
            [x - RADIUS, y - RADIUS, self.feet - STEP],
            [x + RADIUS, y + RADIUS, self.feet + STEP],
        ]);
        ground_below(scene, [x, y, self.feet + STEP]).is_some_and(|floor| self.feet - floor > STEP)
            && solids_on_the_way(scene, edge).any(|solid| is_wall(&solid))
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
        let head = self.height + HEAD_ROOM;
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

    /// Whether a triangle is a wall, higher than what is stepped over.
    fn stops(&self, solid: &[Point; 3]) -> bool {
        is_wall(solid) && solid.iter().any(|corner| corner[2] > self.feet + STEP)
    }

    /// Whether there is a floor and room for the head, or no less than before.
    fn fits(&self, scene: &Scene, from: [f32; 2], to: [f32; 2]) -> bool {
        // Nothing without a floor: never leave the level, even where it has holes.
        let room = |[x, y]: [f32; 2]| {
            let from = [x, y, self.feet + STEP];
            let ground = ground_below(scene, from)?;
            // Nobody falls into a box through its top.
            if lid_below(scene, from).is_some_and(|lid| lid > ground + 1.0) {
                return None;
            }
            let feet = self.feet.max(ground);
            let ceiling = ceiling_above(scene, [x, y, feet + 1.0]);
            Some(ceiling.map_or(self.height, |ceiling| (ceiling - feet).min(self.height)))
        };
        room(to).is_some_and(|there| {
            there >= self.height || room(from).is_none_or(|here| there > here - 0.1)
        })
    }

    /// The body is as thick as `RADIUS` around these heights above the feet.
    fn middles(&self) -> [f32; 3] {
        let top = (self.height + HEAD_ROOM - RADIUS).max(LOWEST);
        let knee = (STEP + RADIUS).min(top);
        [knee, f32::midpoint(knee, top), top]
    }

    /// Whether a step leads to a place with as much room, in a gap that is too
    /// narrow: whoever fell into one can get out again.
    fn is_wider(&self, scene: &Scene, from: [f32; 2], to: [f32; 2]) -> bool {
        let at = |[x, y]: [f32; 2], height: f32| [x, y, self.feet + height];
        let room = |place: [f32; 2]| {
            let [x, y, low] = at(place, self.middles()[0] - RADIUS);
            let high = self.feet + self.middles()[2] + RADIUS;
            let reach =
                Bounds::around(&[[x - RADIUS, y - RADIUS, low], [x + RADIUS, y + RADIUS, high]]);
            let walls = solids_on_the_way(scene, reach).filter(|solid| self.stops(solid));
            let distances = walls.flat_map(|solid| {
                self.middles().map(|height| {
                    let away = subtract(at(place, height), nearest(at(place, height), &solid));
                    dot(away, away).sqrt()
                })
            });
            distances.fold(RADIUS, f32::min)
        };
        room(to) > room(from) - 0.1 && !self.crosses(scene, from, to)
    }

    fn crosses(&self, scene: &Scene, from: [f32; 2], to: [f32; 2]) -> bool {
        let at = |[x, y]: [f32; 2], height: f32| [x, y, self.feet + height];
        let way = [to[0] - from[0], to[1] - from[1], 0.0];
        let [low, _, high] = self.middles();
        solids_on_the_way(scene, Bounds::around(&[at(from, low), at(to, high)])).any(|solid| {
            let mut hits = self.middles().into_iter().filter_map(|z| hit(&solid, at(from, z), way));
            hits.any(|(part, _)| part <= 1.0)
        })
    }

    /// Moves a place on the ground out of the walls around it; also returns
    /// whether that is possible.
    fn push_out(&self, scene: &Scene, mut place: [f32; 2]) -> ([f32; 2], bool) {
        let heights = self.middles();
        // Several rounds, as leaving one wall of a corner may enter the other.
        for _ in 0..4 {
            let mut touched = false;
            let [x, y] = place;
            let [low, high] = [heights[0], heights[2]].map(|height| self.feet + height);
            let reach = Bounds::around(&[
                [x - RADIUS, y - RADIUS, low - RADIUS],
                [x + RADIUS, y + RADIUS, high + RADIUS],
            ]);
            for solid in solids_on_the_way(scene, reach).filter(|solid| self.stops(solid)) {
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
                return (place, true);
            }
        }
        (place, false)
    }
}

fn is_wall([a, b, c]: &[Point; 3]) -> bool {
    let normal = cross(subtract(*b, *a), subtract(*c, *a));
    normal[2].abs() < normal[0].hypot(normal[1])
}

/// The triangles that may be in a box, where they are now.
fn solids(scene: &Scene, reach: Bounds) -> impl Iterator<Item = [Point; 3]> {
    let solids = scene.solids.iter().filter(|solid| scene.rivals.has(solid.rooms));
    solids.filter_map(move |solid| {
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
    highest(solids(scene, column_below(from)), from, 1.0)
}

/// The number of the room at a place.
pub fn room_at(scene: &Scene, from: Point) -> Option<u8> {
    let grounds = scene.grounds.iter().filter(|(_, room)| scene.rivals.has([Some(*room), None]));
    let floors = grounds.filter_map(|(corners, room)| {
        let height = height_at(corners, from, 1.0).filter(|&height| height <= from[2])?;
        Some((height, *room))
    });
    floors.max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, room)| room)
}

/// The floor for someone who may be leaving the level.
fn ground_below(scene: &Scene, from: Point) -> Option<f32> {
    highest(solids_on_the_way(scene, column_below(from)), from, 1.0)
}

/// The top of something that has no upper side, as nobody sees it.
fn lid_below(scene: &Scene, from: Point) -> Option<f32> {
    highest(solids_on_the_way(scene, column_below(from)), from, -1.0)
}

fn column_below(from: Point) -> Bounds {
    Bounds::around(&[from, [from[0], from[1], f32::NEG_INFINITY]])
}

fn highest(solids: impl Iterator<Item = [Point; 3]>, from: Point, side: f32) -> Option<f32> {
    let heights = solids.filter_map(|solid| height_at(&solid, from, side));
    heights.filter(|&height| height <= from[2]).max_by(f32::total_cmp)
}

fn ceiling_above(scene: &Scene, from: Point) -> Option<f32> {
    let above = Bounds::around(&[from, [from[0], from[1], f32::INFINITY]]);
    let heights = solids(scene, above).filter_map(|solid| height_of(&solid, from));
    heights.filter(|&height| height >= from[2]).min_by(f32::total_cmp)
}

/// Height of a triangle at a place. Slabs may lack the side that nobody sees,
/// but nobody gets through them either.
fn height_of(corners: &[Point; 3], at: Point) -> Option<f32> {
    height_at(corners, at, 1.0).or_else(|| height_at(corners, at, -1.0))
}

/// Height of a triangle at a place, if it faces up (`side` 1) or down (-1).
pub fn height_at([a, b, c]: &[Point; 3], at: Point, side: f32) -> Option<f32> {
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
            walker.walk(camera, scene, [x, 0.0], Up::No, 0.02);
        }
    }

    #[test]
    fn a_low_way_is_for_those_who_lie() {
        let mut scene = Scene::default();
        scene.solids.extend(floor(-1000.0, 1000.0, 0.0));
        // A block hangs from 100 up, from 200 to 500.
        let y = 500.0;
        let front = [[200.0, -y, 100.0], [200.0, -y, 400.0], [200.0, y, 400.0], [200.0, y, 100.0]];
        let below = [[200.0, -y, 100.0], [200.0, y, 100.0], [500.0, y, 100.0], [500.0, -y, 100.0]];
        scene.solids.extend([front, below].into_iter().flat_map(|corners| quad(corners, None)));
        let (mut walker, mut camera) = standing();
        walk(&scene, &mut walker, &mut camera, 10.0, 40);
        assert!(camera.position[0] < 200.0, "stands: {:?}", camera.position);
        walker.lies = true;
        walk(&scene, &mut walker, &mut camera, 0.0, 30);
        assert!((camera.position[2] - LYING).abs() < 1.0, "lies: {:?}", camera.position);
        walk(&scene, &mut walker, &mut camera, 10.0, 15);
        assert!((250.0..450.0).contains(&camera.position[0]), "{:?}", camera.position);
        walker.lies = false;
        walk(&scene, &mut walker, &mut camera, 0.0, 30);
        assert!(camera.position[2] < 100.0, "no room to stand: {:?}", camera.position);
        walk(&scene, &mut walker, &mut camera, 10.0, 40);
        assert!((camera.position[2] - EYE_HEIGHT).abs() < 1.0, "stands up: {:?}", camera.position);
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
    fn climbs_through_no_floor_from_below() {
        // A ledge that has no lower side, above the foot of a wall.
        let mut scene = Scene::default();
        scene.solids.extend(floor(-600.0, 600.0, 0.0));
        scene.solids.extend(floor(0.0, 400.0, 300.0));
        let (x, y) = (400.0, 500.0);
        let wall = [[x, -y, 0.0], [x, -y, 900.0], [x, y, 900.0], [x, y, 0.0]];
        scene.solids.extend(quad(wall, None));
        let mut camera = Camera { position: [350.0, 0.0, EYE_HEIGHT], yaw: 0.0, pitch: 0.0 };
        let mut walker = Walker::new(&camera);
        for _ in 0..300 {
            walker.walk(&mut camera, &scene, [6.0, 0.0], Up::Climb, 0.02);
        }
        assert!(walker.feet > 50.0 && walker.feet + EYE_HEIGHT < 300.0, "{}", walker.feet);
    }

    #[test]
    fn corners_do_not_push_through_walls() {
        // The end of a passage that is narrower than somebody.
        for half in [16.0, 20.0, 24.0, 28.0, 32.0_f32] {
            let mut scene = Scene::default();
            scene.solids.extend(floor(-600.0, 600.0, 0.0));
            for [x, y, to_x, to_y] in
                [[-half, -500.0, -half, 0.0], [half, -500.0, half, 0.0], [-half, 0.0, half, 0.0]]
            {
                let wall = [[x, y, 0.0], [x, y, 900.0], [to_x, to_y, 900.0], [to_x, to_y, 0.0]];
                scene.solids.extend(quad(wall, None));
            }
            for (start, turn) in (1..40_u8).flat_map(|start| (0..16_u8).map(move |i| (start, i))) {
                let position = [0.0, -f32::from(start), EYE_HEIGHT];
                let mut camera = Camera { position, yaw: 0.0, pitch: 0.0 };
                let mut walker = Walker::new(&camera);
                let (y, x) = (f32::from(turn) / 8.0 * std::f32::consts::PI).sin_cos();
                for _ in 0..20 {
                    walker.walk(&mut camera, &scene, [x * 15.0, y * 15.0], Up::Climb, 0.02);
                }
                let [x, y, _] = camera.position;
                assert!(x.abs() < half && y < 0.0, "{half} {start} {turn}: {x} {y}");
            }
        }
    }

    #[test]
    fn jumps_and_lands() {
        let (scene, (mut walker, mut camera)) = (scene(), standing());
        walker.walk(&mut camera, &scene, [0.0; 2], Up::Jump, 0.02);
        walk(&scene, &mut walker, &mut camera, 0.0, 10);
        assert!(walker.feet > 40.0);
        walk(&scene, &mut walker, &mut camera, 0.0, 60);
        assert!(walker.feet.abs() < 0.01 && walker.rise == 0.0);
    }

    #[test]
    fn climbs_walls_up_to_the_ceiling() {
        // A block, 300 high, with a wide top.
        let block = |ceiling: Option<f32>| {
            let mut scene = Scene::default();
            scene.solids.extend(floor(-1000.0, 1000.0, 0.0));
            let y = 500.0;
            let top =
                [[200.0, -y, 300.0], [900.0, -y, 300.0], [900.0, y, 300.0], [200.0, y, 300.0]];
            let front = [[200.0, -y, 0.0], [200.0, -y, 300.0], [200.0, y, 300.0], [200.0, y, 0.0]];
            scene.solids.extend([top, front].into_iter().flat_map(|corners| quad(corners, None)));
            if let Some(z) = ceiling {
                let low = [[-900.0, -y, z], [-900.0, y, z], [900.0, y, z], [900.0, -y, z]];
                scene.solids.extend(quad(low, None));
            }
            scene
        };
        let climb = |scene: &Scene| {
            let (mut walker, mut camera) = standing();
            for _ in 0..200 {
                walker.walk(&mut camera, scene, [6.0, 0.0], Up::Climb, 0.02);
            }
            (walker.feet, camera.position[0])
        };
        let (feet, x) = climb(&block(None));
        assert!((feet - 300.0).abs() < 1.0 && x > 300.0, "on top: {feet} {x}");
        let (feet, x) = climb(&block(Some(350.0)));
        assert!(feet < 350.0 - EYE_HEIGHT && x < 200.0, "no room: {feet} {x}");
    }

    #[test]
    fn nobody_slips_under_a_slab_while_falling() {
        // Its side is open, and a wall below it reaches up to it.
        let mut scene = Scene::default();
        scene.solids.extend(floor(-1000.0, 1000.0, 0.0));
        let y = 500.0;
        let slab = [[100.0, -y, 480.0], [100.0, y, 480.0], [900.0, y, 480.0], [900.0, -y, 480.0]];
        let wall = [[100.0, -y, 0.0], [100.0, y, 0.0], [100.0, y, 480.0], [100.0, -y, 480.0]];
        scene.solids.extend([slab, wall].into_iter().flat_map(|corners| quad(corners, None)));
        let mut camera = Camera { position: [30.0, 0.0, 600.0], yaw: 0.0, pitch: 0.0 };
        let mut walker = Walker::new(&camera);
        walk(&scene, &mut walker, &mut camera, 10.0, 100);
        assert!(camera.position[0] < 100.0 && walker.feet == 0.0, "{:?}", camera.position);
    }

    #[test]
    fn whoever_fell_into_a_narrow_gap_gets_out() {
        let mut scene = Scene::default();
        scene.solids.extend(floor(-1000.0, 1000.0, 0.0));
        // Two walls 40 apart, closed at one end.
        let wall = |x0: f32, y0: f32, x1: f32, y1: f32| {
            quad([[x0, y0, 0.0], [x1, y1, 0.0], [x1, y1, 300.0], [x0, y0, 300.0]], None)
        };
        scene.solids.extend(wall(-200.0, -20.0, 200.0, -20.0));
        scene.solids.extend(wall(-200.0, 20.0, 200.0, 20.0));
        scene.solids.extend(wall(-200.0, -20.0, -200.0, 20.0));
        let (mut walker, mut camera) = standing();
        walk(&scene, &mut walker, &mut camera, -6.0, 100);
        assert!(camera.position[0] > -200.0, "through the end: {:?}", camera.position);
        walk(&scene, &mut walker, &mut camera, 6.0, 100);
        assert!(camera.position[0] > 250.0, "not out: {:?}", camera.position);
        walk(&scene, &mut walker, &mut camera, -6.0, 100);
        assert!(camera.position[0] > 200.0, "in again: {:?}", camera.position);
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
