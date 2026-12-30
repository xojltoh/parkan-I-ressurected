//! The galaxy: `STARSEC0.DBN` at the start of the game, `STARSEC1.DBN` for
//! what lies behind the teleport. They are images of the game's memory.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::ops::Range;

const STARS: usize = 4;
const STAR: usize = 16;
const SYSTEM_COUNT: usize = 0x8114;
const HIDDEN_COUNT: usize = 0x8118;
const SYSTEMS: usize = 0x811c;
const SYSTEM: usize = 64;
const PLANET_COUNT: usize = 0x10630;
const PLANETS: usize = 0x10634;
const PLANET: usize = 68;
const SATELLITE_COUNT: usize = 0x18b04;
const SATELLITES: usize = 0x18b08;
const SATELLITE: usize = 36;
const GROUP_COUNT: usize = 0x1d158;
const GROUPS: usize = 0x1d15c;
const GROUPS_END: usize = 0x1d24c;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct StarMap {
    /// Stars that are only seen from afar: their class and place.
    pub background: Vec<(u8, [i32; 3])>,
    pub systems: Vec<System>,
    /// How many of the systems, the last ones, are in the hidden sector.
    pub hidden: usize,
    pub planets: Vec<Planet>,
    pub satellites: Vec<Satellite>,
    /// Numbers of the names of the groups of systems.
    pub group_names: Vec<usize>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct System {
    pub sector: u8,
    pub group: u8,
    /// The number within the group.
    pub number: u8,
    pub size: f32,
    pub class: u8,
    pub color: u8,
    pub position: [i32; 3],
    /// Always valid.
    pub planets: Range<usize>,
    /// The clan that lives here, and the class of the large ships.
    pub clans: Vec<u8>,
    /// Of a kind of its own: 1 is the planet of the time machine.
    pub special: u8,
    pub pirates: u8,
    pub event: usize,
    /// The satellite with a base of pirates.
    pub pirate_base: Option<usize>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Planet {
    pub radius: f32,
    /// The number within the system.
    pub order: u8,
    pub picture: u8,
    pub temperature: u8,
    pub pressure: u8,
    pub organic: u8,
    pub minerals: u8,
    pub position: [i32; 3],
    pub mined: bool,
    /// Always valid.
    pub system: usize,
    pub satellites: Range<usize>,
    pub guards: f32,
    /// Who gives orders and information.
    pub governor: u8,
    /// Whose it is; 9 if empty.
    pub clan: u8,
    pub mine: u8,
    pub mine_robots: u8,
    pub plant: u8,
    pub plant_robots: u8,
    pub defenders: u8,
    /// Whose robots are inside.
    pub garrison: u8,
    /// The number of the item to be found here.
    pub item: Option<u8>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Satellite {
    pub radius: f32,
    pub order: u8,
    pub picture: u8,
    /// From the planet.
    pub position: [i32; 3],
    /// Always valid.
    pub planet: usize,
    pub pirates: i32,
    pub fuel: f32,
}

impl StarMap {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let stars = count(data, 0, SYSTEM_COUNT - STARS, STAR).context("stars")?;
        let systems = count(data, SYSTEM_COUNT, PLANET_COUNT - SYSTEMS, SYSTEM)?;
        let planets = count(data, PLANET_COUNT, SATELLITE_COUNT - PLANETS, PLANET)?;
        let satellites = count(data, SATELLITE_COUNT, GROUP_COUNT - SATELLITES, SATELLITE)?;
        let groups = count(data, GROUP_COUNT, GROUPS_END - GROUPS, 4)?;
        let hidden = count(data, HIDDEN_COUNT, systems, 1)?;
        ensure!(systems <= stars, "more systems than stars");
        let numbers = [systems, planets, satellites];
        let map = Self {
            // The systems themselves come first.
            background: (systems..stars)
                .map(|i| {
                    let at = STARS + STAR * i;
                    Ok((byte(data, at)?, place(data, at + 4)?))
                })
                .collect::<Result<_>>()?,
            systems: (0..systems)
                .map(|i| {
                    system(data, SYSTEMS + SYSTEM * i, numbers)
                        .with_context(|| format!("system {i}"))
                })
                .collect::<Result<_>>()?,
            hidden,
            planets: (0..planets)
                .map(|i| {
                    planet(data, PLANETS + PLANET * i, numbers)
                        .with_context(|| format!("planet {i}"))
                })
                .collect::<Result<_>>()?,
            satellites: (0..satellites)
                .map(|i| {
                    satellite(data, SATELLITES + SATELLITE * i, planets)
                        .with_context(|| format!("satellite {i}"))
                })
                .collect::<Result<_>>()?,
            group_names: (0..groups)
                .map(|i| Ok(usize::try_from(long(data, GROUPS + 4 * i)?)?))
                .collect::<Result<_>>()?,
        };
        Ok(map)
    }
}

fn system(data: &[u8], at: usize, [_, planets, satellites]: [usize; 3]) -> Result<System> {
    let clans = usize::try_from(long(data, at + 0x20)?)?;
    ensure!(clans <= 2, "{clans} clans");
    Ok(System {
        sector: byte(data, at)?,
        group: byte(data, at + 1)?,
        number: byte(data, at + 2)?,
        size: float(data, at + 4)?,
        class: byte(data, at + 8)?,
        color: byte(data, at + 9)?,
        position: place(data, at + 12)?,
        planets: range(data, at + 0x18, planets).context("planets")?,
        special: byte(data, at + 0x2c)?,
        pirates: byte(data, at + 0x2e)?,
        clans: (0..clans).map(|i| byte(data, at + 0x24 + 4 * i)).collect::<Result<_>>()?,
        event: usize::try_from(long(data, at + 0x38)?).context("event")?,
        pirate_base: optional(data, at + 0x3c, satellites).context("base of pirates")?,
    })
}

fn planet(data: &[u8], at: usize, [systems, _, satellites]: [usize; 3]) -> Result<Planet> {
    Ok(Planet {
        radius: float(data, at)?,
        order: byte(data, at + 4)?,
        picture: byte(data, at + 8)?,
        temperature: byte(data, at + 12)?,
        pressure: byte(data, at + 13)?,
        organic: byte(data, at + 14)?,
        minerals: byte(data, at + 15)?,
        position: place(data, at + 0x10)?,
        mined: long(data, at + 0x1c)? != 0,
        system: optional(data, at + 0x20, systems)?.context("no system")?,
        satellites: range(data, at + 0x24, satellites).context("satellites")?,
        guards: float(data, at + 0x2c)?,
        governor: byte(data, at + 0x30)?,
        clan: byte(data, at + 0x32)?,
        mine: byte(data, at + 0x33)?,
        mine_robots: byte(data, at + 0x34)?,
        plant: byte(data, at + 0x35)?,
        plant_robots: byte(data, at + 0x36)?,
        defenders: byte(data, at + 0x37)?,
        garrison: byte(data, at + 0x38)?,
        // Negative once somebody has taken it.
        item: u8::try_from(long(data, at + 0x3c)?).ok(),
    })
}

fn satellite(data: &[u8], at: usize, planets: usize) -> Result<Satellite> {
    Ok(Satellite {
        radius: float(data, at)?,
        order: byte(data, at + 4)?,
        picture: byte(data, at + 8)?,
        position: place(data, at + 12)?,
        planet: optional(data, at + 0x18, planets)?.context("no planet")?,
        pirates: long(data, at + 0x1c)?,
        fuel: float(data, at + 0x20)?,
    })
}

fn bytes<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N]> {
    let bytes = data.get(at..).and_then(<[u8]>::first_chunk);
    bytes.copied().with_context(|| format!("file ends before {at:#x}"))
}

fn byte(data: &[u8], at: usize) -> Result<u8> {
    bytes::<1>(data, at).map(|[byte]| byte)
}

fn long(data: &[u8], at: usize) -> Result<i32> {
    bytes(data, at).map(i32::from_le_bytes)
}

fn float(data: &[u8], at: usize) -> Result<f32> {
    let value = bytes(data, at).map(f32::from_le_bytes)?;
    ensure!(value.is_finite(), "invalid number at {at:#x}");
    Ok(value)
}

fn place(data: &[u8], at: usize) -> Result<[i32; 3]> {
    Ok([long(data, at)?, long(data, at + 4)?, long(data, at + 8)?])
}

/// The number of records, which have to fit into their table.
fn count(data: &[u8], at: usize, room: usize, size: usize) -> Result<usize> {
    let count = usize::try_from(long(data, at)?).context("negative number of records")?;
    ensure!(count <= room / size, "too many records: {count}");
    Ok(count)
}

/// The number of a record, or -1.
fn optional(data: &[u8], at: usize, count: usize) -> Result<Option<usize>> {
    let Ok(number) = usize::try_from(long(data, at)?) else { return Ok(None) };
    ensure!(number < count, "no record {number}");
    Ok(Some(number))
}

/// How many records, and the first.
fn range(data: &[u8], at: usize, count: usize) -> Result<Range<usize>> {
    let length = usize::try_from(long(data, at)?).context("negative number of records")?;
    if length == 0 {
        return Ok(0..0);
    }
    let first = optional(data, at + 4, count)?.context("no first record")?;
    ensure!(length <= count - first, "no records {first} + {length}");
    Ok(first..first + length)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(data: &mut [u8], at: usize, value: i32) {
        data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// Two stars, the first a system with one planet and its satellite.
    fn small() -> Vec<u8> {
        let mut data = vec![0; GROUPS_END];
        for (at, value) in [
            (0, 2),
            (STARS + STAR, 5),
            (STARS + STAR + 4, -7),
            (SYSTEM_COUNT, 1),
            (SYSTEMS + 0x18, 1),
            (SYSTEMS + 0x20, 1),
            (SYSTEMS + 0x24, 3),
            (SYSTEMS + 0x3c, -1),
            (PLANET_COUNT, 1),
            (PLANETS + 0x24, 1),
            (PLANETS + 0x3c, 13),
            (SATELLITE_COUNT, 1),
            (GROUP_COUNT, 1),
            (GROUPS, 43),
        ] {
            put(&mut data, at, value);
        }
        data
    }

    #[test]
    fn reads_the_tables() -> Result<()> {
        let map = StarMap::parse(&small())?;
        assert_eq!(map.background, [(5, [-7, 0, 0])]);
        assert_eq!(map.systems[0].planets, 0..1);
        assert_eq!(map.systems[0].clans, [3]);
        assert_eq!(map.systems[0].pirate_base, None);
        assert_eq!(map.planets[0].satellites, 0..1);
        assert_eq!(map.planets[0].item, Some(13));
        assert_eq!(map.group_names, [43]);
        Ok(())
    }

    #[test]
    fn rejects_damaged_maps() {
        for (at, value) in [
            (0, -1),
            (0, 1 << 20),
            (SYSTEM_COUNT, 3),
            (SYSTEMS + 0x18, 2),
            (SYSTEMS + 0x1c, 1),
            (SYSTEMS + 0x20, 3),
            (PLANETS + 0x20, 1),
            (PLANETS, f32::NAN.to_bits().cast_signed()),
            (SATELLITES + 0x18, -1),
        ] {
            let mut data = small();
            put(&mut data, at, value);
            assert!(StarMap::parse(&data).is_err(), "{at:#x} {value}");
        }
        assert!(StarMap::parse(&small()[..PLANETS]).is_err());
    }
}
