//! Mines and plants of planets. All levels of a station have room for more
//! shafts and shops than most planets have; what is too much is closed.

use parkan_formats::level::{Level, Room};
use parkan_formats::world::World;
use parkan_space::visit::Works;
use serde::{Deserialize, Serialize};

/// Kinds of walls that are doors (`1002aab3`).
const DOORS: [i16; 3] = [1, 2, 60];
/// What closed doors look like.
const CLOSED_WORKS: &str = "Z21.A";
const CLOSED_SHAFT: &str = "Z12.A";
const CLOSED_SHOP: &str = "NEW24.A";
/// The signs before the shops, and the one instead.
const SIGNS: [&str; 8] = ["PG1.A", "PG2.A", "PG4.A", "PG5.A", "PG7.A", "PG8.A", "PG9.A", "PG10.A"];
const NO_SIGN: &str = "NEW29.A";

/// What a robot is there for.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Duty {
    #[default]
    Guard,
    Mine,
    Plant,
}

/// Where such robots are; guards can be there too.
pub fn duty(room: Room) -> Duty {
    match room.kind {
        1..=10 => Duty::Plant,
        21..=30 => Duty::Mine,
        _ => Duty::Guard,
    }
}

/// The picture of the doors of a room, if it is closed.
fn closed(room: Room, works: Works) -> Option<&'static str> {
    let is_beyond = |first: i16, count: u8| room.kind - first >= i16::from(count);
    match room.kind {
        10 if works.shops == 0 => Some(CLOSED_WORKS),
        30 if works.shafts == 0 => Some(CLOSED_WORKS),
        1..=9 if is_beyond(1, works.shops) => Some(CLOSED_SHOP),
        21..=29 if is_beyond(21, works.shafts) => Some(CLOSED_SHAFT),
        _ => None,
    }
}

pub fn is_open(room: Room, works: Option<Works>) -> bool {
    works.is_none_or(|works| closed(room, works).is_none())
}

/// Closes the doors of what the planet does not have.
pub fn close(level: &mut Level, works: Works) {
    let rooms = &level.rooms;
    let mut doors = Vec::new();
    for wall in level.walls.iter().filter(|wall| DOORS.contains(&wall.kind)) {
        let mut rooms =
            wall.zones.iter().flatten().filter_map(|&room| rooms.get(usize::from(room)));
        if let (Some(door), Some(picture)) =
            (wall.door, rooms.find_map(|&room| closed(room, works)))
        {
            doors.push((door, picture));
        }
    }
    for wall in &mut level.walls {
        let door = doors.iter().find(|(door, _)| wall.door == Some(*door));
        if let Some(&(_, picture)) = door {
            (wall.door, wall.kind) = (None, 0);
            picture.clone_into(&mut wall.texture);
        }
        let sign = SIGNS.iter().position(|sign| wall.texture.eq_ignore_ascii_case(sign));
        if sign.is_some_and(|sign| sign >= usize::from(works.shops)) {
            NO_SIGN.clone_into(&mut wall.texture);
        }
    }
}

/// Which levels of a station one can get to from the first.
pub fn reachable(world: &World, levels: &[Level], works: Option<Works>) -> Vec<bool> {
    let mut reachable = vec![false; levels.len()];
    let mut ahead = vec![0];
    while let Some(here) = ahead.pop() {
        let (Some(level), Some(zone)) = (levels.get(here), world.zones.get(here)) else { continue };
        if std::mem::replace(&mut reachable[here], true) {
            continue;
        }
        let is_open = |room: &u8| is_open(level.rooms[usize::from(*room)], works);
        let gates = level.walls.iter().filter(|wall| wall.zones.iter().flatten().all(is_open));
        ahead.extend(gates.filter_map(|wall| Some(zone.gates.get(wall.gate?)?.zone)));
    }
    reachable
}

#[cfg(test)]
mod tests {
    use super::*;
    use parkan_formats::level::Polygon;
    use parkan_formats::world::{Link, Zone};

    const WORKS: Works = Works { shafts: 1, shops: 0 };

    fn door(number: usize, room: u8) -> Polygon {
        let zones = [Some(0), Some(room)];
        Polygon {
            kind: 1,
            door: Some(number),
            zones,
            texture: "DOOR.A".to_owned(),
            ..Polygon::default()
        }
    }

    fn rooms(kinds: &[i16]) -> Vec<Room> {
        kinds.iter().map(|&kind| Room { kind, danger: None }).collect()
    }

    #[test]
    fn what_a_planet_lacks_is_closed() {
        let rooms = rooms(&[0, 21, 22, 30, 10, 31]);
        let walls = (1..6).map(|room| door(room.into(), room)).collect();
        let mut level = Level { rooms, walls, ..Level::default() };
        // The edge of a door goes with it.
        level.walls.push(Polygon { kind: 0, zones: [Some(0), None], ..door(2, 0) });
        level.walls.push(Polygon { texture: "PG1.A".to_owned(), ..Polygon::default() });
        close(&mut level, WORKS);
        let doors: Vec<_> = level.walls.iter().map(|wall| wall.door).collect();
        assert_eq!(doors, [Some(1), None, Some(3), None, Some(5), None, None]);
        let pictures: Vec<_> = level.walls.iter().map(|wall| wall.texture.as_str()).collect();
        let expected =
            ["DOOR.A", CLOSED_SHAFT, "DOOR.A", CLOSED_WORKS, "DOOR.A", CLOSED_SHAFT, NO_SIGN];
        assert_eq!(pictures, expected);
    }

    #[test]
    fn nobody_gets_to_levels_behind_closed_doors() {
        let gate = |gate, room| Polygon {
            gate: Some(gate),
            zones: [Some(room), None],
            ..Polygon::default()
        };
        let hall = Level {
            rooms: rooms(&[21, 22]),
            walls: vec![gate(0, 0), gate(1, 1)],
            ..Level::default()
        };
        let levels = [hall, Level::default(), Level::default()];
        let zone = |zones: &[usize]| Zone {
            level: String::new(),
            gates: zones.iter().map(|&zone| Link { zone, gate: 0 }).collect(),
        };
        let world = World { zones: vec![zone(&[1, 2]), zone(&[]), zone(&[])] };
        assert_eq!(reachable(&world, &levels, Some(WORKS)), [true, true, false]);
        assert_eq!(reachable(&world, &levels, None), [true; 3]);
    }
}
