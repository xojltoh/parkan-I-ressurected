//! Doors and lifts.

use crate::render::{Point, cross, dot, subtract};
use parkan_formats::level::{Level, Polygon};
use std::collections::{BTreeMap, HashMap, HashSet};

/// `kind` of a wall that is half of a double door.
const HALF_DOOR: i16 = 2;
/// The other side of a door, or a leaf before a gate.
const BACK: i16 = 5;
/// Leaves are as near to their gate.
const LEAF_DISTANCE: f32 = 20.0;

// Doors and lifts work by themselves here; in the game some need a button.
const REACH: f32 = 260.0;
const ROBOT_REACH: f32 = 200.0;
/// Doors opened or closed per second, and trips of a lift.
const DOOR_SPEED: f32 = 1.5;
const LIFT_SPEED: f32 = 0.4;
/// How far the feet may be from a lift to stand on it.
const CONTACT: f32 = 24.0;

// Sounds, by their numbers in `PARKAN.SCT`.
const LIFT_STARTS: usize = 1;
const LIFT_STOPS: usize = 2;
const DOOR_OPENS: usize = 3;
const DOOR_CLOSES: usize = 4;

pub struct Mover {
    pub center: Point,
    /// From 0, a closed door or a raised lift, to 1.
    pub open: f32,
    moving: bool,
    lift: Option<Lift>,
    /// The number of the gate to another level that this door closes.
    pub gate: Option<usize>,
}

struct Lift {
    low: f32,
    high: f32,
    half_size: [f32; 2],
    target: f32,
    /// The player has not left since the lift last departed.
    boarded: bool,
}

/// How a polygon belongs to a mover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slide {
    pub mover: usize,
    /// Where it starts, compared to the level file.
    pub start: Point,
    /// How far it goes from there.
    pub distance: Point,
}

impl Mover {
    #[cfg(test)]
    pub fn door(center: Point) -> Self {
        Self::new(center, None, None)
    }

    fn new(center: Point, lift: Option<Lift>, gate: Option<usize>) -> Self {
        Self { center, open: 0.0, moving: false, lift, gate }
    }

    #[cfg(test)]
    pub fn is_door(&self) -> bool {
        self.lift.is_none()
    }

    /// The upper and lower end of a lift for those in its shaft.
    #[cfg(test)]
    pub fn stops(&self, place: Point) -> Option<[f32; 2]> {
        let lift = self.lift.as_ref()?;
        let inside = (0..2).all(|i| (place[i] - self.center[i]).abs() < lift.half_size[i]);
        inside.then_some([lift.high, lift.low])
    }

    /// Reacts to a player whose feet are at a place, and to robots, who open
    /// doors but do not leave the level or use lifts. Returns the sound it makes.
    pub fn update(&mut self, feet: Point, robots: &[Point], seconds: f32) -> Option<usize> {
        let away = subtract(feet, self.center);
        let near = away[0].hypot(away[1]) < REACH;
        let is_lift = self.lift.is_some();
        let (target, speed) = match &mut self.lift {
            None => {
                let near = near && away[2].abs() < REACH
                    || self.gate.is_none()
                        && robots.iter().any(|robot| {
                            let away = subtract(*robot, self.center);
                            dot(away, away) < ROBOT_REACH * ROBOT_REACH
                        });
                (f32::from(u8::from(near)), DOOR_SPEED)
            }
            Some(lift) => {
                lift.choose_target(feet[2], away, near, self.open);
                (lift.target, LIFT_SPEED)
            }
        };
        let step = speed * seconds;
        let change = (target - self.open).clamp(-step, step);
        self.open += change;
        let was_moving = std::mem::replace(&mut self.moving, change != 0.0);
        match (was_moving, self.moving) {
            (false, true) if is_lift => Some(LIFT_STARTS),
            (true, false) if is_lift => Some(LIFT_STOPS),
            (false, true) if change > 0.0 => Some(DOOR_OPENS),
            (false, true) => Some(DOOR_CLOSES),
            _ => None,
        }
    }
}

impl Lift {
    fn choose_target(&mut self, feet: f32, away: Point, near: bool, open: f32) {
        let inside = (0..2).all(|i| away[i].abs() < self.half_size[i]);
        let floor = self.high + (self.low - self.high) * open;
        if inside && (feet - floor).abs() < CONTACT {
            if !self.boarded {
                self.target = if open < 0.5 { 1.0 } else { 0.0 };
            }
            self.boarded = true;
            return;
        }
        // Not when contact is lost for a moment.
        self.boarded &= inside;
        if inside {
            // Do not crush who is below.
            self.target = if feet < floor { 0.0 } else { self.target };
        } else if near && feet > self.low - REACH && feet < self.high + REACH {
            let lower = (feet - self.low).abs() < (feet - self.high).abs();
            self.target = f32::from(u8::from(lower));
        }
    }
}

/// Finds doors and lifts, and which polygons, by their number in the level,
/// move with them.
pub fn find(level: &Level) -> (Vec<Mover>, HashMap<usize, Slide>) {
    let mut movers = Vec::new();
    let mut slides = HashMap::new();
    let mut doors: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, wall) in level.walls.iter().enumerate() {
        if let Some(door) = wall.door {
            doors.entry(door).or_default().push(i);
        }
    }
    for walls in doors.values() {
        add_door(level, walls, movers.len(), &mut slides);
        movers.push(Mover::new(middle(level, walls), None, None));
    }
    for (i, floor) in level.floors.iter().enumerate() {
        if let Some([low, high]) = floor.lift {
            let platform = level.walls.len() + i;
            let (corner, size) = bounds(level, &[platform]);
            let slide = Slide {
                mover: movers.len(),
                start: [0.0, 0.0, high - corner[2]],
                distance: [0.0, 0.0, low - high],
            };
            slides.extend(lift_parts(level, platform).into_iter().map(|part| (part, slide)));
            let half_size = [size[0] / 2.0, size[1] / 2.0];
            let center = [corner[0] + half_size[0], corner[1] + half_size[1], high];
            let lift = Lift { low, high, half_size, target: 0.0, boarded: false };
            movers.push(Mover::new(center, Some(lift), None));
        }
    }
    // Last, as saved games tell movers apart by their order.
    let mut gates: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, wall) in level.walls.iter().enumerate() {
        if let Some(gate) = wall.gate {
            gates.entry(gate).or_default().push(i);
        }
    }
    for (gate, walls) in gates {
        let leaves: Vec<_> = walls.iter().flat_map(|&i| leaves(level, &level.walls[i])).collect();
        let height = bounds(level, &walls).1[2];
        // What is left of a gate behind leaves is a sill, which gets out of the
        // way downward.
        let distance = [0.0, 0.0, if leaves.is_empty() { height } else { -height }];
        let slide = Slide { mover: movers.len(), start: [0.0; 3], distance };
        slides.extend(walls.iter().map(|&wall| (wall, slide)));
        let center = middle(level, &walls);
        for leaf in leaves {
            let (low, size) = bounds(level, &[leaf]);
            let across = usize::from(size[1] > size[0]);
            let outward = (low[across] + size[across] / 2.0 - center[across]).signum();
            let mut distance = [0.0; 3];
            distance[across] = size[across] * outward;
            slides.insert(leaf, Slide { distance, ..slide });
        }
        movers.push(Mover::new(center, None, Some(gate)));
    }
    (movers, slides)
}

/// The walls right before a gate that close it, if it is not closed by itself.
pub fn leaves(level: &Level, gate: &Polygon) -> Vec<usize> {
    let corners = level.positions(gate);
    let front = normal(corners);
    let across = [-front[1], front[0], 0.0];
    let side = |axis: Point, place: Point| dot(subtract(place, corners[0]), axis);
    let sides = corners.map(|corner| side(across, corner));
    let low = sides.into_iter().fold(f32::INFINITY, f32::min) - 1.0;
    let high = sides.into_iter().fold(f32::NEG_INFINITY, f32::max) + 1.0;
    let is_leaf = |wall: &Polygon| {
        wall.kind == BACK
            && wall.door.is_none()
            && level.positions(wall).iter().all(|&corner| {
                (1.0..LEAF_DISTANCE).contains(&side(front, corner))
                    && (low..high).contains(&side(across, corner))
                    && (corner[2] - corners[0][2]).abs() < REACH
            })
    };
    (0..level.walls.len()).filter(|&i| is_leaf(&level.walls[i])).collect()
}

fn add_door(level: &Level, walls: &[usize], mover: usize, slides: &mut HashMap<usize, Slide>) {
    let (low, size) = bounds(level, walls);
    // The door's front spans this axis and the height.
    let across = usize::from(size[1] > size[0]);
    let middle = low[across] + size[across] / 2.0;
    let double = walls.iter().any(|&i| level.walls[i].kind == HALF_DOOR);
    // Only the edge that shows when a door opens is modelled. Doors move
    // away from it, or up if there is none.
    let edge = walls.iter().find_map(|&i| {
        let normal = normal(level.positions(&level.walls[i]));
        let axis = (0..3).find(|&axis| axis != 1 - across && normal[axis].abs() > 0.9)?;
        let mut distance = [0.0; 3];
        distance[axis] = -size[axis] * normal[axis].signum();
        Some(distance)
    });
    for &i in walls {
        let distance = if double {
            let corners = level.positions(&level.walls[i]);
            let place = corners.iter().map(|c| c[across]).sum::<f32>() / 4.0 - middle;
            // The edges in the middle face the other half.
            let toward = if place.abs() < 1.0 { -normal(corners)[across] } else { place };
            let mut distance = [0.0; 3];
            distance[across] = size[across] / 2.0 * toward.signum();
            distance
        } else {
            edge.unwrap_or([0.0, 0.0, size[2]])
        };
        slides.insert(i, Slide { mover, start: [0.0; 3], distance });
    }
}

/// The platform, its sides and its bottom, which share corners.
fn lift_parts(level: &Level, platform: usize) -> Vec<usize> {
    let polygons: Vec<_> = level.polygons().collect();
    let vertices = |polygon: &Polygon| polygon.corners.map(|corner| corner.vertex);
    let mut known: HashSet<_> = vertices(polygons[platform]).into();
    let mut parts = vec![platform];
    for sides in [true, false] {
        let found: Vec<_> = (0..polygons.len())
            .filter(|i| {
                let part =
                    if sides { polygons[*i].is_lift_side() } else { polygons[*i].is_lift_bottom() };
                part && (*i < level.walls.len()) == sides
                    && vertices(polygons[*i]).iter().any(|vertex| known.contains(vertex))
            })
            .collect();
        known.extend(found.iter().flat_map(|&i| vertices(polygons[i])));
        parts.extend(found);
    }
    parts
}

fn middle(level: &Level, polygons: &[usize]) -> Point {
    let (low, size) = bounds(level, polygons);
    std::array::from_fn(|i| low[i] + size[i] / 2.0)
}

/// Lowest corner and size of the box around polygons.
fn bounds(level: &Level, polygons: &[usize]) -> (Point, Point) {
    let all: Vec<_> = level.polygons().collect();
    let corners: Vec<_> = polygons.iter().flat_map(|&i| level.positions(all[i])).collect();
    let bound = |pick: fn(f32, f32) -> f32| -> Point {
        std::array::from_fn(|i| corners.iter().map(|c| c[i]).reduce(pick).unwrap_or(0.0))
    };
    let low = bound(f32::min);
    (low, subtract(bound(f32::max), low))
}

/// Direction the front of a polygon faces, of length 1.
pub fn normal([a, b, c, d]: [Point; 4]) -> Point {
    let normal = cross(subtract(c, a), subtract(d, b));
    let length = dot(normal, normal).sqrt().max(f32::MIN_POSITIVE);
    normal.map(|v| v / length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use parkan_formats::level::Corner;

    fn polygon(vertices: &mut Vec<Point>, corners: [Point; 4], kind: i16) -> Polygon {
        let corners = corners.map(|corner| {
            let known = vertices
                .iter()
                .position(|v| dot(subtract(*v, corner), subtract(*v, corner)) < 0.01);
            let vertex = known.unwrap_or(vertices.len());
            if known.is_none() {
                vertices.push(corner);
            }
            Corner { vertex, ..Corner::default() }
        });
        Polygon { corners, kind, ..Polygon::default() }
    }

    fn slides(kind: i16, walls: &[[Point; 4]]) -> Vec<Point> {
        let mut level = Level::default();
        for &corners in walls {
            let wall = polygon(&mut level.vertices, corners, kind);
            level.walls.push(Polygon { door: Some(3), ..wall });
        }
        let (movers, slides) = find(&level);
        assert_eq!(movers.len(), 1);
        (0..walls.len()).map(|i| slides[&i].distance).collect()
    }

    #[test]
    fn doors_slide_away_from_their_edge() {
        // Seen from the front, its right edge is modelled.
        let front = [[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [100.0, 0.0, 200.0], [0.0, 0.0, 200.0]];
        let edge =
            [[100.0, 0.0, 0.0], [100.0, 10.0, 0.0], [100.0, 10.0, 200.0], [100.0, 0.0, 200.0]];
        assert_eq!(slides(1, &[front, edge]), [[-100.0, 0.0, 0.0]; 2]);
        assert_eq!(slides(60, &[front]), [[0.0, 0.0, 200.0]]);
        let right = front.map(|[x, y, z]| [x + 100.0, y, z]);
        assert_eq!(
            slides(HALF_DOOR, &[front, right, edge]),
            [[-100.0, 0.0, 0.0], [100.0, 0.0, 0.0], [-100.0, 0.0, 0.0]]
        );
    }

    #[test]
    fn gates_rise_for_the_player_only() {
        let mut level = Level::default();
        let front = [[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [100.0, 0.0, 200.0], [0.0, 0.0, 200.0]];
        let wall = polygon(&mut level.vertices, front, 53);
        level.walls.push(Polygon { gate: Some(3), ..wall });
        let (mut movers, slides) = find(&level);
        assert_eq!(slides[&0].distance, [0.0, 0.0, 200.0]);
        let gate = &mut movers[0];
        assert_eq!(gate.gate, Some(3));
        let place = [50.0, 100.0, 0.0];
        gate.update([900.0, 0.0, 0.0], &[place], 1.0);
        assert!(gate.open < 1e-6, "a robot has no business outside");
        gate.update(place, &[], 0.1);
        assert!(gate.open > 0.0 && gate.open < 0.9, "takes its time");
        gate.update(place, &[], 1.0);
        assert!(gate.open > 0.9);
    }

    #[test]
    fn leaves_before_a_gate_slide_apart() {
        let mut level = Level::default();
        // From the side the normal points to, 16 before a low sill.
        let leaf = |left: f32| {
            [[left, 16.0], [left - 100.0, 16.0]].map(|[x, y]| [[x, y, 0.0], [x, y, 200.0]])
        };
        let quad = |[[a, b], [c, d]]: [[Point; 2]; 2]| [a, c, d, b];
        let sill = [[200.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 16.0], [200.0, 0.0, 16.0]];
        let sill = polygon(&mut level.vertices, sill, 51);
        level.walls.push(Polygon { gate: Some(1), ..sill });
        for (corners, kind) in [(leaf(200.0), BACK), (leaf(100.0), BACK), (leaf(100.0), 0)] {
            let wall = polygon(&mut level.vertices, quad(corners), kind);
            level.walls.push(wall);
        }
        let (movers, slides) = find(&level);
        assert_eq!((movers.len(), movers[0].gate), (1, Some(1)));
        let distance = |wall: usize| slides.get(&wall).map(|slide| slide.distance);
        assert_eq!(distance(0), Some([0.0, 0.0, -16.0]));
        assert_eq!(distance(1), Some([100.0, 0.0, 0.0]));
        assert_eq!(distance(2), Some([-100.0, 0.0, 0.0]));
        assert_eq!(distance(3), None, "a plain wall");
    }

    #[test]
    fn doors_open_nearby() {
        let mut door = Mover::door([0.0; 3]);
        let far = [500.0, 0.0, 0.0];
        assert_eq!(door.update(far, &[], 1.0), None);
        assert!(door.open < 1e-6);
        assert_eq!(door.update([100.0, 0.0, 0.0], &[], 1.0), Some(DOOR_OPENS));
        assert!((door.open - 1.0).abs() < 1e-6);
        assert_eq!(door.update([100.0, 0.0, 0.0], &[], 1.0), None);
        assert_eq!(door.update([100.0, 0.0, 900.0], &[], 1.0), Some(DOOR_CLOSES));
        assert!(door.open < 1e-6);
        door.update(far, &[[100.0, 0.0, 0.0]], 1.0);
        assert!((door.open - 1.0).abs() < 1e-6, "a robot opens it");
    }

    /// A platform at 90 that goes from 0 to 100, with a side, a bottom and
    /// the pit below.
    fn lift() -> Level {
        let square = |z| [[0.0, 0.0, z], [50.0, 0.0, z], [50.0, 50.0, z], [0.0, 50.0, z]];
        let side = [[0.0, 0.0, 80.0], [50.0, 0.0, 80.0], [50.0, 0.0, 90.0], [0.0, 0.0, 90.0]];
        let mut level = Level::default();
        let side = polygon(&mut level.vertices, side, 4);
        level.walls.push(side);
        for (z, kind, lift) in [(90.0, 11, Some([0.0, 100.0])), (80.0, 35, None), (-9.0, 35, None)]
        {
            let floor = polygon(&mut level.vertices, square(z), kind);
            level.floors.push(Polygon { lift, ..floor });
        }
        level
    }

    #[test]
    fn lifts_consist_of_connected_parts() {
        let (movers, slides) = find(&lift());
        assert_eq!(movers.len(), 1);
        let mut parts: Vec<_> = slides.keys().copied().collect();
        parts.sort_unstable();
        assert_eq!(parts, [0, 1, 2]);
        assert_eq!(slides[&1].start, [0.0, 0.0, 10.0]);
        assert_eq!(slides[&1].distance, [0.0, 0.0, -100.0]);
    }

    #[test]
    fn lifts_carry_and_come_when_called() {
        let (mut movers, _) = find(&lift());
        let lift = &mut movers[0];
        let mut stay = |place: Point| {
            for _ in 0..40 {
                lift.update(place, &[], 0.1);
            }
            lift.open
        };
        assert!(stay([200.0, 0.0, 0.0]) > 0.99, "called down");
        assert!(stay([25.0, 25.0, 0.0]) < 0.01, "carries up");
        assert!(stay([25.0, 25.0, 100.0]) < 0.01, "stays until left");
        assert!(stay([200.0, 0.0, 100.0]) < 0.01, "waits above");
        assert!(stay([900.0, 0.0, 0.0]) < 0.01, "too far to call");
        assert!(stay([25.0, 25.0, -9.0]) < 0.01, "does not crush");
    }
}
