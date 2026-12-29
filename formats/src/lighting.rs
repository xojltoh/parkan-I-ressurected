//! Light on the polygons of a level: `*.LGT` entries of `BIN.LIB`.

use anyhow::{Context, Result, ensure};

/// The game's own units in one unit of a level.
const FINE_UNITS: f32 = 70.0;
const TRAILER: usize = 24;
/// Bits of the number that tells which groups light a polygon.
const GROUPS: usize = 32;

/// Triangles that cover each polygon of the level, in the same order: walls,
/// then floors. Empty if nothing is known about a polygon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lighting {
    pub polygons: Vec<Vec<[Spot; 3]>>,
}

/// A corner of a triangle.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub position: [f32; 3],
    /// Groups of lights and what each adds, 255 for full brightness. The first
    /// groups are the lamps of the level.
    pub lights: Vec<(usize, u8)>,
}

/// Where the tables are.
struct Tables {
    colors: usize,
    indices: usize,
    vertices: usize,
    polygons: usize,
}

impl Lighting {
    pub fn parse(data: &[u8]) -> Result<Self> {
        ensure!(data.starts_with(b"LITE") && long(data, 4)? == 2, "not a lighting file");
        let trailer = data.len().checked_sub(TRAILER).context("file is too short")?;
        let field = |i: usize| long(data, trailer + 4 * i);
        let (floors, walls) = (field(4)?, field(5)?);
        let tables = Tables {
            indices: field(0)?,
            polygons: field(1)?,
            colors: field(2)?,
            vertices: field(3)?,
        };
        let end = floors
            .checked_add(walls)
            .and_then(|count| count.checked_mul(4)?.checked_add(tables.polygons));
        ensure!(end == Some(trailer), "{walls} walls and {floors} floors do not fill the table");

        // Records may not be shared, or a small file could fill the memory.
        let mut room = data.len();
        let polygons = (0..floors + walls)
            .map(|i| {
                let record = long(data, tables.polygons + 4 * i)?;
                // The last one may have no record.
                if record == tables.vertices {
                    return Ok(Vec::new());
                }
                polygon(data, &tables, record, &mut room).with_context(|| format!("polygon {i}"))
            })
            .collect::<Result<_>>()?;
        Ok(Self { polygons })
    }
}

fn polygon(
    data: &[u8],
    tables: &Tables,
    record: usize,
    room: &mut usize,
) -> Result<Vec<[Spot; 3]>> {
    let count = long(data, record)?;
    let mask = long(data, offset(record, 24)?)?;
    let groups: Vec<_> = (0..GROUPS).filter(|group| mask >> group & 1 == 1).collect();
    ensure!(long(data, offset(record, 4)?)? == groups.len(), "wrong number of lights");
    let size = count.checked_mul(16).filter(|size| size <= room).context("too many triangles")?;
    *room -= size;
    // Several triangles come after the polygon as a whole.
    let first = offset(record, if count > 1 { 44 } else { 28 })?;
    (0..count)
        .map(|i| {
            let corner = |corner: usize| {
                let at = offset(first, 16 * i + 2 * corner)?;
                let vertex = offset(tables.vertices, 16 * short(data, at)?)?;
                let lights = short(data, at + 8)?;
                spot(data, tables, vertex, lights, &groups)
            };
            Ok([corner(0)?, corner(1)?, corner(2)?])
        })
        .collect()
}

fn spot(
    data: &[u8],
    tables: &Tables,
    vertex: usize,
    lights: usize,
    groups: &[usize],
) -> Result<Spot> {
    let mut position = [0.0; 3];
    for (i, value) in position.iter_mut().enumerate() {
        *value = f32::from_le_bytes(bytes(data, offset(vertex, 4 * i)?)?) / FINE_UNITS;
        ensure!(value.is_finite(), "invalid number");
    }
    let lights = groups.iter().enumerate().map(|(i, &group)| {
        let color = short(data, offset(tables.indices, 2 * (lights + i))?)?;
        // Red, green and blue are always the same.
        let [level] = bytes(data, offset(tables.colors, 4 * color)?)?;
        Ok((group, level))
    });
    Ok(Spot { position, lights: lights.collect::<Result<_>>()? })
}

fn offset(start: usize, distance: usize) -> Result<usize> {
    start.checked_add(distance).context("offset is too large")
}

fn bytes<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N]> {
    let bytes = data.get(at..).and_then(|data| data.first_chunk());
    bytes.copied().with_context(|| format!("nothing at {at}"))
}

fn short(data: &[u8], at: usize) -> Result<usize> {
    bytes(data, at).map(|bytes| usize::from(u16::from_le_bytes(bytes)))
}

fn long(data: &[u8], at: usize) -> Result<usize> {
    Ok(usize::try_from(u32::from_le_bytes(bytes(data, at)?))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quadrilateral wall lit by the groups 0 and 2, and a floor without a
    /// record.
    fn sample() -> Vec<u8> {
        let long = |values: &[u32]| values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
        let short =
            |values: &[u16]| values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
        let mut data = b"LITE".to_vec();
        data.extend(long(&[2]));
        let colors = 8;
        data.extend(long(&[0x00ff_ffff, 0x0040_4040]));
        let indices = 16;
        data.extend(short(&[0, 1, 1, 1]));
        let record = 24;
        data.extend(long(&[2, 2, 0, 0, 0, 0, 0b101]));
        data.extend(short(&[0, 1, 2, 3, 0, 0, 0, 0]));
        data.extend(short(&[0, 1, 2, 0, 0, 2, 2, 0]));
        data.extend(short(&[0, 2, 3, 0, 0, 2, 2, 0]));
        let vertices = 100;
        for [x, y] in [[0.0_f32, 0.0], [70.0, 0.0], [70.0, 140.0], [0.0, 140.0]] {
            data.extend([x, y, 0.0, 0.0].map(f32::to_le_bytes).concat());
        }
        let polygons = 164;
        assert_eq!(data.len(), 164, "tables are where the trailer says");
        data.extend(long(&[record, vertices]));
        data.extend(long(&[indices, polygons, colors, vertices, 1, 1]));
        data
    }

    #[test]
    fn reads_triangles() -> Result<()> {
        let lighting = Lighting::parse(&sample())?;
        assert_eq!(lighting.polygons.len(), 2);
        let [wall, floor] = &lighting.polygons[..] else { panic!("two polygons") };
        assert_eq!(floor.len(), 0);
        assert_eq!(wall.len(), 2);
        assert_eq!(wall[0][0], Spot { position: [0.0; 3], lights: vec![(0, 255), (2, 64)] });
        assert_eq!(wall[1][1], Spot { position: [1.0, 2.0, 0.0], lights: vec![(0, 64), (2, 64)] });
        Ok(())
    }

    #[test]
    fn rejects_damage() {
        let good = sample();
        for length in 0..good.len() {
            assert!(Lighting::parse(&good[..length]).is_err(), "{length}");
        }
        // No value may cause a panic.
        for at in 0..good.len() {
            for value in [0, 0x7f, 0xff] {
                let mut bad = good.clone();
                bad[at] = value;
                let _ = Lighting::parse(&bad);
            }
        }
    }
}
