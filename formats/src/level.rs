//! Indoor level geometry: `*.BIN` entries of `BIN.LIB`.

use anyhow::{Context, Result, bail, ensure};
use std::ops::RangeInclusive;

/// Kinds of walls that lead to another level.
const GATES: RangeInclusive<i16> = 50..=59;
const LIFT_SIDE: i16 = 4;
/// Kinds of floors that are the top of a lift.
const LIFTS: RangeInclusive<i16> = 10..=29;
const LIFT_BOTTOM: i16 = 35;
/// Kind of floors that are the surface of water, or glass like it.
const WATER: i16 = 200;
/// Kinds of walls that are the screen of a computer, and the one of those in
/// the player's ship.
const SCREENS: [i16; 4] = [7, SHIP_SCREEN, 9, 70];
const SHIP_SCREEN: i16 = 8;
/// Walls that heal who comes near. The original goes by the picture, not by
/// the kind, which is an ordinary one aboard the player's ship.
const HEALER: &str = "GDEV_A.A4";
/// The game's own units in one unit of the vertices.
const FINE_UNITS: f32 = 70.0;

/// Units are centimetres or close to it; the third axis points up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Level {
    pub vertices: Vec<[f32; 3]>,
    pub walls: Vec<Polygon>,
    /// Floors and ceilings.
    pub floors: Vec<Polygon>,
    pub objects: Vec<Object>,
    pub rooms: Vec<Room>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Room {
    /// What it is used for: up to 10 a shop of the plant, from 21 to 30 a shaft
    /// of the mine, from 31 to 40 a store of fuel.
    pub kind: i16,
    pub danger: Option<Danger>,
}

/// What hurts everybody who stays in a room.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Danger {
    Chemicals,
    Radiation,
    Heat,
    Virus,
}

/// Something placed in the level: a robot, a machine, an item...
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Object {
    pub position: [f32; 3],
    pub kind: i16,
    /// The room it is in.
    pub zone: u8,
}

/// A flat quadrilateral, or a triangle if the last two corners coincide.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Polygon {
    pub corners: [Corner; 4],
    /// Entry of `TEXTURES.LIB`.
    pub texture: String,
    /// What the polygon does: 0 is plain, others are doors, screens, lifts...
    /// Walls and floors number them differently.
    pub kind: i16,
    /// Rooms it belongs to; two if it separates them.
    pub zones: [Option<u8>; 2],
    /// The door it is part of, if it is a wall.
    pub door: Option<usize>,
    /// The number of the gate to another level that this wall is.
    pub gate: Option<usize>,
    /// Lowest and highest position, if it is the platform of a lift.
    pub lift: Option<[f32; 2]>,
    /// The surface of water, which stops nobody.
    pub water: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corner {
    /// Always a valid index into the level's vertices.
    pub vertex: usize,
    /// Texture coordinates; 1 is the full width or height.
    pub uv: [f32; 2],
    /// Brightness, 0 to 1.
    pub light: f32,
}

impl Level {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut input = Reader(data);
        let vertices: Vec<_> = input.list("vertex", Reader::point)?;
        let walls = input.list("wall", |input| {
            let (mut wall, [door, ..]) = Polygon::parse::<3>(input, vertices.len())?;
            wall.door = usize::try_from(door).ok();
            if GATES.contains(&wall.kind) {
                wall.gate = usize::try_from(wall.kind - GATES.start()).ok();
            }
            Ok(wall)
        })?;
        let floors = input.list("floor", |input| {
            let (mut floor, extra) = Polygon::parse::<10>(input, vertices.len())?;
            floor.water = floor.kind == WATER;
            if LIFTS.contains(&floor.kind) {
                let [_, _, a, b, c, d, ..] = extra.map(i16::to_le_bytes);
                let range =
                    [[a, b], [c, d]].map(|half| f32::from_le_bytes(join(half)) / FINE_UNITS);
                ensure!(range[0] <= range[1], "invalid lift from {} to {}", range[0], range[1]);
                floor.lift = Some(range);
            }
            Ok(floor)
        })?;
        let objects = input.list("object", Object::parse)?;
        let rooms = input.list("room", Room::parse)?;
        ensure!(input.0.is_empty(), "{} bytes too many", input.0.len());

        let used = walls.iter().chain(&floors).flat_map(|polygon| polygon.zones).flatten();
        for zone in used.chain(objects.iter().map(|object| object.zone)) {
            ensure!(usize::from(zone) < rooms.len(), "no room {zone}");
        }
        Ok(Self { vertices, walls, floors, objects, rooms })
    }

    pub fn polygons(&self) -> impl Iterator<Item = &Polygon> {
        self.walls.iter().chain(&self.floors)
    }

    /// The walls that are computers, and whether they are the player's.
    pub fn screens(&self) -> impl Iterator<Item = (&Polygon, bool)> {
        let screens = self.walls.iter().filter(|wall| SCREENS.contains(&wall.kind));
        screens.map(|wall| (wall, wall.kind == SHIP_SCREEN))
    }

    pub fn healers(&self) -> impl Iterator<Item = &Polygon> {
        self.walls.iter().filter(|wall| wall.texture.eq_ignore_ascii_case(HEALER))
    }

    pub fn positions(&self, polygon: &Polygon) -> [[f32; 3]; 4] {
        polygon.corners.map(|corner| self.vertices[corner.vertex])
    }
}

impl Room {
    /// What follows its kind is not understood; most of it looks like leftovers
    /// of the editor's memory.
    fn parse(input: &mut Reader) -> Result<Self> {
        let kind = input.short()?;
        input.bytes::<18>()?;
        let danger = match kind {
            41..=50 => Some(Danger::Chemicals),
            51..=60 => Some(Danger::Radiation),
            61..=70 => Some(Danger::Heat),
            71..=80 => Some(Danger::Virus),
            _ => None,
        };
        Ok(Self { kind, danger })
    }
}

impl Object {
    fn parse(input: &mut Reader) -> Result<Self> {
        let (position, kind) = (input.point()?, input.short()?);
        let zone = input.short()?;
        let zone = u8::try_from(zone).with_context(|| format!("no room {zone}"))?;
        Ok(Self { position, kind, zone })
    }
}

fn join([[a, b], [c, d]]: [[u8; 2]; 2]) -> [u8; 4] {
    [a, b, c, d]
}

impl Polygon {
    pub fn is_lift_side(&self) -> bool {
        self.kind == LIFT_SIDE
    }

    /// Also true for the floor of the pit under the lift.
    pub fn is_lift_bottom(&self) -> bool {
        self.kind == LIFT_BOTTOM
    }

    /// Walls and floors differ in the fields that describe their behavior.
    fn parse<const EXTRA: usize>(
        input: &mut Reader,
        vertices: usize,
    ) -> Result<(Self, [i16; EXTRA])> {
        let mut corners = [Corner::default(); 4];
        for corner in &mut corners {
            corner.vertex = input.count()?;
            ensure!(corner.vertex < vertices, "no vertex {}", corner.vertex);
            corner.uv = [input.float()?, input.float()?];
        }
        let name = input.bytes::<16>()?;
        let name = name.split(|&b| b == 0).next().unwrap_or_default();
        ensure!(name.is_ascii(), "invalid texture name {name:x?}");
        let texture = String::from_utf8_lossy(name).into_owned();
        let kind = input.short()?;
        let zones = input.bytes::<2>()?.map(|zone| (zone < 0x80).then_some(zone));
        let mut extra = [0; EXTRA];
        for value in &mut extra {
            *value = input.short()?;
        }
        for corner in &mut corners {
            // The game ignores the two values after it.
            corner.light = input.float()?.clamp(0.0, 1.0);
            input.bytes::<8>()?;
        }
        Ok((Self { corners, texture, kind, zones, ..Self::default() }, extra))
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        let Some((bytes, rest)) = self.0.split_first_chunk() else { bail!("unexpected end") };
        self.0 = rest;
        Ok(*bytes)
    }

    /// A count, then that many items.
    fn list<T>(
        &mut self,
        what: &str,
        mut item: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        let count = self.count()?;
        (0..count).map(|i| item(self).with_context(|| format!("{what} {i} of {count}"))).collect()
    }

    fn point(&mut self) -> Result<[f32; 3]> {
        Ok([self.float()?, self.float()?, self.float()?])
    }

    fn short(&mut self) -> Result<i16> {
        self.bytes().map(i16::from_le_bytes)
    }

    fn count(&mut self) -> Result<usize> {
        let count = self.short()?;
        usize::try_from(count).with_context(|| format!("negative count {count}"))
    }

    fn float(&mut self) -> Result<f32> {
        let value = self.bytes().map(f32::from_le_bytes)?;
        ensure!(value.is_finite(), "invalid number");
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(last_vertex: i16) -> Vec<u8> {
        let mut data = 3_i16.to_le_bytes().to_vec();
        for value in [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            data.extend(value.to_le_bytes());
        }
        for extra in [6, 20] {
            data.extend(1_i16.to_le_bytes());
            for vertex in [0, 1, 2, last_vertex] {
                data.extend(vertex.to_le_bytes());
                data.extend([0.5_f32, 2.0].map(f32::to_le_bytes).concat());
            }
            data.extend(*b"WALL.A\0\0\0\0\0\0\0\0\0\0");
            data.extend(if extra == 20 { 11_i16 } else { 52 }.to_le_bytes());
            data.extend([3, 0xff]);
            data.extend([7, 0]);
            let mut behavior = vec![0; extra - 2];
            if extra == 20 {
                behavior[2..10].copy_from_slice(&[-70.0_f32, 140.0].map(f32::to_le_bytes).concat());
            }
            data.extend(behavior);
            for _ in 0..4 {
                data.extend([1.5_f32, 9.0, 9.0].map(f32::to_le_bytes).concat());
            }
        }
        data.extend(1_i16.to_le_bytes());
        data.extend([1.0_f32, 2.0, 3.0].map(f32::to_le_bytes).concat());
        data.extend([504_i16, 2, 4].map(i16::to_le_bytes).concat());
        data.extend([0; 4 * 20]);
        data
    }

    #[test]
    fn reads_everything() -> Result<()> {
        let level = Level::parse(&sample(2))?;
        assert_eq!(level.vertices[1], [1.0, 0.0, 0.0]);
        let polygon = &level.walls[0];
        assert_eq!(polygon.door, Some(7));
        assert_eq!(polygon.gate, Some(2));
        assert_eq!(level.floors[0].lift, Some([-1.0, 2.0]));
        assert_eq!((level.floors[0].door, level.floors[0].gate), (None, None));
        assert_eq!(level.objects, [Object { position: [1.0, 2.0, 3.0], kind: 504, zone: 2 }]);
        assert_eq!(level.rooms.len(), 4);
        assert_eq!(polygon.texture, "WALL.A");
        assert_eq!((polygon.kind, polygon.zones), (52, [Some(3), None]));
        assert_eq!(polygon.corners[3], Corner { vertex: 2, uv: [0.5, 2.0], light: 1.0 });
        Ok(())
    }

    #[test]
    fn rejects_damage() {
        assert!(Level::parse(&sample(3)).is_err());
        assert!(Level::parse(&sample(-1)).is_err());
        let data = sample(2);
        for end in 0..data.len() {
            assert!(Level::parse(&data[..end]).is_err(), "{end}");
        }
        assert!(Level::parse(&[&data[..], &[0]].concat()).is_err());
    }
}
