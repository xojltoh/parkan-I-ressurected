//! Rooms of a level that are in the same place. The original looks only at the
//! room somebody is in, so three of its levels have such rooms. Here one of
//! the two is not there while the player is nearer to the other.

use crate::render::{Point, dot, subtract};
use parkan_formats::level::{Level, Polygon};
use std::collections::{BTreeMap, VecDeque};

/// Rooms are compared at places this far from each other.
const GRID: f32 = 64.0;
/// Rooms with less height or fewer places in common only touch.
const SHARED_HEIGHT: f32 = 100.0;
const SHARED_PLACES: usize = 3;

#[derive(Default)]
pub struct Rivals {
    pairs: Vec<[u8; 2]>,
    /// Rooms with a way between them.
    joined: Vec<[u8; 2]>,
    /// Those that are not there now.
    pub absent: Vec<u8>,
    /// The rooms of places for robots and items.
    pub places: Vec<(Point, u8)>,
}

impl Rivals {
    pub fn find(level: &Level) -> Self {
        let pairs = overlapping(level);
        if pairs.is_empty() {
            return Self::default();
        }
        let joined = level.polygons().filter_map(|polygon| match polygon.zones {
            [Some(a), Some(b)] if a != b => Some([a, b]),
            _ => None,
        });
        Self { pairs, joined: joined.collect(), ..Self::default() }
    }

    /// The room of a place that the level marks.
    pub fn room_of(&self, place: Point) -> Option<u8> {
        let is_here = |known: Point| dot(subtract(known, place), subtract(known, place)) < 1.0;
        self.places.iter().find(|(known, _)| is_here(*known)).map(|&(_, room)| room)
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Whether something that belongs to these rooms is there now.
    pub fn has(&self, rooms: [Option<u8>; 2]) -> bool {
        self.absent.is_empty()
            || rooms == [None; 2]
            || rooms.into_iter().flatten().any(|room| !self.absent.contains(&room))
    }

    /// The rooms that are not there for somebody in a room: of each pair the
    /// one with the longer way.
    pub fn absent_from(&self, room: u8) -> Vec<u8> {
        let mut steps = BTreeMap::from([(room, 0)]);
        let mut queue = VecDeque::from([room]);
        while let Some(here) = queue.pop_front() {
            let next = steps[&here] + 1;
            for &[a, b] in &self.joined {
                let there = if a == here { b } else { a };
                if [a, b].contains(&here) && !steps.contains_key(&there) {
                    steps.insert(there, next);
                    queue.push_back(there);
                }
            }
        }
        let away = |room: &u8| steps.get(room).copied().unwrap_or(usize::MAX);
        self.pairs.iter().map(|[a, b]| if away(a) > away(b) { *a } else { *b }).collect()
    }
}

/// Pairs of rooms that have space in common.
fn overlapping(level: &Level) -> Vec<[u8; 2]> {
    // For each place and room, the heights of floors and ceilings.
    let mut columns: BTreeMap<[i32; 2], BTreeMap<u8, [Vec<f32>; 2]>> = BTreeMap::new();
    for polygon in level.floors.iter().filter(|polygon| !polygon.water) {
        let [Some(room), None] = polygon.zones else { continue };
        for (place, height, side) in heights(level, polygon) {
            columns.entry(place).or_default().entry(room).or_default()[side].push(height);
        }
    }
    let mut shared: BTreeMap<[u8; 2], usize> = BTreeMap::new();
    for rooms in columns.values() {
        let spaces: Vec<_> = rooms
            .iter()
            .flat_map(|(&room, [floors, ceilings])| {
                floors.iter().filter_map(move |&floor| {
                    let above = ceilings.iter().copied().filter(|&ceiling| ceiling > floor);
                    Some((room, floor, above.min_by(f32::total_cmp)?))
                })
            })
            .collect();
        for (i, a) in spaces.iter().enumerate() {
            for b in &spaces[i + 1..] {
                if a.0 != b.0 && a.2.min(b.2) - a.1.max(b.1) > SHARED_HEIGHT {
                    *shared.entry([a.0, b.0]).or_default() += 1;
                }
            }
        }
    }
    shared
        .into_iter()
        .filter(|&(_, places)| places >= SHARED_PLACES)
        .map(|(pair, _)| pair)
        .collect()
}

/// Places of the grid on a floor or ceiling, the height there, and 1 for a
/// ceiling.
fn heights(level: &Level, polygon: &Polygon) -> Vec<([i32; 2], f32, usize)> {
    let [a, b, c, d] = level.positions(polygon);
    let mut found = Vec::new();
    for corners in [[a, b, c], [a, c, d]] {
        let bound = |axis: usize, pick: fn(f32, f32) -> f32| {
            (corners.iter().map(|corner| corner[axis]).reduce(pick).unwrap_or(0.0) / GRID).floor()
                as i32
        };
        for x in bound(0, f32::min)..=bound(0, f32::max) {
            for y in bound(1, f32::min)..=bound(1, f32::max) {
                // Not on edges, which are on round numbers.
                let at = [x as f32 * GRID + 29.0, y as f32 * GRID + 31.0, 0.0];
                for (side, sign) in [1.0, -1.0].into_iter().enumerate() {
                    if let Some(height) = crate::walk::height_at(&corners, at, sign) {
                        found.push(([x, y], height, side));
                    }
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use parkan_formats::level::Corner;

    /// A room of 256 by 256 with a floor and a ceiling.
    fn add_room(level: &mut Level, room: u8, [x, y]: [f32; 2]) {
        for (height, order) in [(0.0, [0, 1, 2, 3]), (256.0, [3, 2, 1, 0])] {
            let first = level.vertices.len();
            let sides = [[0.0, 0.0], [256.0, 0.0], [256.0, 256.0], [0.0, 256.0]];
            level.vertices.extend(sides.map(|[dx, dy]| [x + dx, y + dy, height]));
            let corners = order.map(|i| Corner { vertex: first + i, ..Corner::default() });
            let zones = [Some(room), None];
            level.floors.push(Polygon { corners, zones, ..Polygon::default() });
        }
    }

    fn join(level: &mut Level, a: u8, b: u8) {
        level.walls.push(Polygon { zones: [Some(a), Some(b)], ..Polygon::default() });
    }

    #[test]
    fn of_two_rooms_in_one_place_the_nearer_is_there() {
        let mut level = Level::default();
        for (room, place) in
            [(0, [0.0, 0.0]), (1, [256.0, 0.0]), (2, [0.0, 256.0]), (3, [64.0, 0.0])]
        {
            add_room(&mut level, room, place);
        }
        assert_eq!(overlapping(&level), [[0, 3], [1, 3]]);
        level.floors.drain(2..4);
        join(&mut level, 0, 1);
        join(&mut level, 1, 2);
        join(&mut level, 2, 3);
        let mut rivals = Rivals::find(&level);
        assert_eq!([0, 1, 2, 3].map(|room| rivals.absent_from(room)), [[3], [3], [0], [0]]);
        rivals.absent = vec![0];
        assert!(!rivals.has([Some(0), None]));
        assert!(rivals.has([Some(0), Some(1)]) && rivals.has([None, None]));
    }

    #[test]
    fn most_levels_have_none() {
        let mut level = Level::default();
        add_room(&mut level, 0, [0.0, 0.0]);
        add_room(&mut level, 1, [256.0, 0.0]);
        assert!(Rivals::find(&level).is_empty());
    }
}
