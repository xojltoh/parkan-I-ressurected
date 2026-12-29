//! Indoor level geometry: `*.BIN` entries of `BIN.LIB`.

use anyhow::{Context, Result, bail, ensure};

/// Units are centimetres or close to it; the third axis points up.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub vertices: Vec<[f32; 3]>,
    pub walls: Vec<Polygon>,
    /// Floors and ceilings.
    pub floors: Vec<Polygon>,
    pub objects: Vec<Object>,
    pub zones: usize,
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
#[derive(Clone, Debug, PartialEq)]
pub struct Polygon {
    pub corners: [Corner; 4],
    /// Entry of `TEXTURES.LIB`.
    pub texture: String,
    /// What the polygon does: 0 is plain, others are doors, screens, lifts...
    /// Walls and floors number them differently.
    pub kind: i16,
    /// Rooms it belongs to; two if it separates them.
    pub zones: [Option<u8>; 2],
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
        let walls = input.list("wall", |input| Polygon::parse::<6>(input, vertices.len()))?;
        let floors = input.list("floor", |input| Polygon::parse::<20>(input, vertices.len()))?;
        let objects = input.list("object", Object::parse)?;
        // Room records hold nothing but leftovers of the editor's memory.
        let zones = input.list("room", Reader::bytes::<20>)?.len();
        ensure!(input.0.is_empty(), "{} bytes too many", input.0.len());

        let used = walls.iter().chain(&floors).flat_map(|polygon| polygon.zones).flatten();
        for zone in used.chain(objects.iter().map(|object| object.zone)) {
            ensure!(usize::from(zone) < zones, "no room {zone}");
        }
        Ok(Self { vertices, walls, floors, objects, zones })
    }

    pub fn polygons(&self) -> impl Iterator<Item = &Polygon> {
        self.walls.iter().chain(&self.floors)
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

impl Polygon {
    /// Walls and floors differ in the number of bytes with their behavior.
    fn parse<const EXTRA: usize>(input: &mut Reader, vertices: usize) -> Result<Self> {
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
        input.bytes::<EXTRA>()?;
        for corner in &mut corners {
            // The game ignores the two values after it.
            corner.light = input.float()?.clamp(0.0, 1.0);
            input.bytes::<8>()?;
        }
        Ok(Self { corners, texture, kind, zones })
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
            data.extend(5_i16.to_le_bytes());
            data.extend([3, 0xff]);
            data.extend(vec![0; extra]);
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
        assert_eq!(level.floors, level.walls);
        assert_eq!(level.objects, [Object { position: [1.0, 2.0, 3.0], kind: 504, zone: 2 }]);
        assert_eq!(level.zones, 4);
        assert_eq!(polygon.texture, "WALL.A");
        assert_eq!((polygon.kind, polygon.zones), (5, [Some(3), None]));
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
