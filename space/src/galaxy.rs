//! Makes up the galaxy a game starts in, as `401000` in `PARKAN.EXE` does.

use crate::random::Random;
use parkan_formats::starmap::{Planet, Satellite, StarMap, System};

pub const EMPTY: u8 = 9;
pub const UNKNOWN: u8 = 8;
pub const PARKAN: u8 = 7;
/// Clans below this own planets; the others govern or pass through.
const OWNERS: u8 = 7;
/// Those that come from somewhere.
const NATIVES: u8 = 6;

const SECTORS: u8 = 6;
/// Systems lie within a few times this from the middle.
const EXTENT: i32 = 639;
const STARS: usize = 2065;
const MAX_PLANETS: usize = 500;
const MAX_SATELLITES: usize = 500;
const NAMES: usize = 60;
/// Who lives everywhere in a sector.
const SECTOR_CLANS: [u8; SECTORS as usize] = [3, 1, 0, 5, 4, 2];

/// Classes of stars, and up to which number of 100 each is chosen. The last
/// digit is the size; 33 to 72 are giants, those from 81 come in pairs.
const CLASSES: [(u8, u8); 21] = [
    (1, 61),
    (2, 71),
    (3, 62),
    (4, 72),
    (5, 33),
    (6, 44),
    (7, 55),
    (8, 81),
    (9, 82),
    (10, 83),
    (11, 84),
    (12, 85),
    (13, 86),
    (14, 87),
    (22, 1),
    (31, 2),
    (43, 6),
    (60, 7),
    (78, 3),
    (88, 4),
    (100, 5),
];
const SIZES: [u16; 7] = [50_000, 42_000, 40_000, 38_000, 36_000, 34_000, 32_000];
const COLORS: [u8; 7] = [60, 58, 56, 55, 52, 50, 48];
const GIANT_COLOR: u8 = 3;

/// The planet of the time machine, and its number among special ones.
const TIME_PLANET: u8 = 1;
const FIRST_SPECIAL_PICTURE: u8 = 51;
const PLANET_SIZES: [f32; 4] = [1200.0, 1700.0, 2700.0, 2000.0];
const LARGEST_ORBIT: f32 = 520.0;

pub fn create(random: &mut Random) -> StarMap {
    loop {
        // Almost always the first will do.
        if let Some(map) = attempt(random) {
            return map;
        }
    }
}

/// Fails if there is no place for the time machine.
fn attempt(random: &mut Random) -> Option<StarMap> {
    let mut map = StarMap {
        background: Vec::new(),
        systems: Vec::new(),
        hidden: 0,
        planets: Vec::new(),
        satellites: Vec::new(),
        group_names: Vec::new(),
    };
    for sector in 0..SECTORS {
        let hidden = sector == SECTORS - 1;
        let groups = if hidden { 9 } else { random.below_u8(5) + 5 };
        let middle = [(); 3].map(|()| spread(random, 2 * EXTENT));
        for group in 0..groups {
            name_group(&mut map, random);
            let place = middle.map(|v| 2 * v + spread(random, EXTENT));
            for number in 0..random.below_u8(6) + 4 {
                let position = place.map(|v| v + spread(random, EXTENT / 2));
                let system = star(random, [sector, group, number], position);
                map.systems.push(system);
                settle(&mut map, random);
                map.hidden += usize::from(hidden);
            }
        }
    }
    // Nobody knows about it at first.
    let secret = map.systems.iter_mut().find(|system| system.special == TIME_PLANET)?;
    secret.planets = 0..0;
    map.background = (map.systems.len()..STARS)
        .map(|_| {
            let class = COLORS[random.below(COLORS.len())];
            (class, [(); 3].map(|()| spread(random, 3 * EXTENT)))
        })
        .collect();
    Some(map)
}

/// A number from `-limit` to just below `limit`.
fn spread(random: &mut Random, limit: i32) -> i32 {
    let limit = u16::try_from(limit).unwrap_or(u16::MAX / 2);
    random.below_i32(2 * limit) - i32::from(limit)
}

fn name_group(map: &mut StarMap, random: &mut Random) {
    let mut name = random.below(NAMES);
    // There are fewer groups than names.
    while map.group_names.contains(&name) {
        name = (name + 1) % NAMES;
    }
    map.group_names.push(name);
}

fn star(random: &mut Random, [sector, group, number]: [u8; 3], position: [i32; 3]) -> System {
    let chance = random.below_u8(100);
    let class = CLASSES.iter().find(|&&(limit, _)| chance < limit).map_or(5, |&(_, class)| class);
    let kind = usize::from(class % 10) - 1;
    let giant = (11..80).contains(&class);
    System {
        sector,
        group,
        number,
        size: f32::from(SIZES[kind]) + random.below_f32(SIZES[kind]),
        class,
        color: COLORS[kind] + if giant { GIANT_COLOR } else { 0 },
        position,
        planets: 0..0,
        clans: Vec::new(),
        special: 0,
        pirates: 0,
        event: 0,
        pirate_base: None,
    }
}

/// May give the last system planets and clans. The first one always gets some.
fn settle(map: &mut StarMap, random: &mut Random) {
    let index = map.systems.len() - 1;
    let start = index == 0;
    let system = &map.systems[index];
    let kind = system.class % 10;
    let chance = random.below(100);
    let habitable = kind >= 2 && chance < if kind <= 4 { 15 } else { 40 };
    if !habitable && !start {
        return;
    }
    let mut count = random.below(10) + 1;
    if map.planets.len() + count >= MAX_PLANETS {
        return;
    }
    if start {
        count = 4;
    }
    let time_machine = count == 1 && map.systems.iter().all(|system| system.special != TIME_PLANET);
    let first = SECTOR_CLANS[usize::from(system.sector)];
    let second = loop {
        let clan = random.below_u8(NATIVES);
        if clan != first {
            break clan;
        }
    };
    let governor = PARKAN + random.below_u8(if start { 2 } else { 3 });

    let system = &mut map.systems[index];
    system.planets = map.planets.len()..map.planets.len() + count;
    // The clan next to it is the one of the pirates here.
    system.clans = if time_machine { vec![2, second] } else { vec![first, second] };
    system.special = u8::from(time_machine);
    let many = u8::try_from(count).unwrap_or(u8::MAX);
    system.pirates = if start { 16 } else { random.below_u8(many) + 2 * many };
    for order in 0..many {
        let special = time_machine && order == 0;
        let planet = planet(map, random, index, order, governor, special);
        map.planets.push(planet);
        if !special && random.below(100) < 75 {
            add_satellites(map, random);
        }
    }
}

/// The first four planets are where a game starts, and rich.
fn planet(
    map: &StarMap,
    random: &mut Random,
    index: usize,
    order: u8,
    governor: u8,
    special: bool,
) -> Planet {
    let number = map.planets.len();
    let system = &map.systems[index];
    let temperature = 18_u8.saturating_sub(2 * order);
    let pressure = 18_u8.saturating_sub(3 * order.abs_diff(5));
    let mut organic =
        if pressure > 9 && (10..13).contains(&temperature) { random.below_u8(18) } else { 0 };
    let mut minerals = random.below_u8(18) + 1;
    if organic > 0 && minerals < 9 {
        minerals += 6;
    }
    match number {
        2 => minerals = 18,
        0..=3 => minerals = 18 - random.below_u8(9),
        _ => {}
    }
    let orbit = system.size / f32::from(SIZES[0]) * LARGEST_ORBIT;
    let position = orbit_place(random, i32::from(order) + 1, orbit, 50);
    if special {
        return Planet {
            radius: PLANET_SIZES[0],
            order,
            picture: FIRST_SPECIAL_PICTURE + TIME_PLANET,
            temperature,
            pressure: 0,
            organic: 0,
            minerals: 18,
            position,
            mined: false,
            system: index,
            satellites: 0..0,
            guards: 0.0,
            governor,
            clan: UNKNOWN,
            mine: 0,
            mine_robots: 0,
            plant: 0,
            plant_robots: 0,
            defenders: 25,
            garrison: 2,
            item: None,
        };
    }
    let (size, picture) = match order {
        0 => (0, random.below_u8(8)),
        1..4 => (1, 8 + random.below_u8(16)),
        4..6 => (2, 24 + random.below_u8(8)),
        _ => (3, 32 + random.below_u8(20)),
    };
    let mine = match number {
        2 => 0,
        0..=3 => random.below_u8(4) + 2,
        _ => random.below_u8(minerals * 5 / 18 + 1),
    };
    let plant = match (number, organic * 6 / 18) {
        (3, _) => {
            organic = 10;
            2
        }
        (_, 0) => 0,
        (_, limit) => random.below_u8(limit),
    };
    let natives = system.clans[random.below(system.clans.len())];
    debug_assert!(natives < OWNERS, "natives own planets");
    let guards = (2 * (mine + plant)).min(11);
    let settled = guards > 0;
    Planet {
        radius: PLANET_SIZES[size] + random.below_f32(1000),
        order,
        picture,
        temperature,
        pressure,
        organic,
        minerals,
        position,
        mined: settled && random.once_in(2),
        system: index,
        satellites: 0..0,
        guards: f32::from(guards),
        governor,
        clan: if settled { natives } else { EMPTY },
        mine,
        mine_robots: 2 * mine,
        plant,
        plant_robots: 2 * plant,
        defenders: random.below_u8(15) + 10,
        garrison: if settled { natives } else { 2 },
        item: None,
    }
}

/// A place in the plane of the orbits, some steps away from the middle.
fn orbit_place(random: &mut Random, steps: i32, step: f32, blur: u16) -> [i32; 3] {
    let radius = (f64::from(steps) * f64::from(step)).floor() + f64::from(random.below_i32(blur));
    // As in the original, more often in one direction than all around.
    let x = f64::from(random.below_f32(60_000)) / 60_000.0 * radius;
    let y = (radius * radius - x * x).max(0.0).sqrt();
    let sign = |random: &mut Random| if random.once_in(2) { -1.0 } else { 1.0 };
    let (x, y) = (x * sign(random), y * sign(random));
    [whole(x), 0, whole(y)]
}

#[allow(clippy::cast_possible_truncation, reason = "far below the limit of whole numbers")]
fn whole(value: f64) -> i32 {
    value as i32
}

/// Up to two around the last planet.
fn add_satellites(map: &mut StarMap, random: &mut Random) {
    let count = random.below_u8(3);
    let first = map.satellites.len();
    let last = first + usize::from(count);
    if count == 0 || last >= MAX_SATELLITES {
        return;
    }
    let number = map.planets.len() - 1;
    let planet = &mut map.planets[number];
    planet.satellites = first..last;
    let picture = loop {
        let picture = random.below_u8(20) + 32;
        if picture != planet.picture {
            break picture;
        }
    };
    let radius = (planet.radius / 4.0 / f32::from(count)).floor();
    let system = &mut map.systems[planet.system];
    for order in 0..count {
        // Not where only few come by.
        let pirates = random.once_in(4) && system.planets.len() >= 3;
        if pirates {
            system.pirate_base = Some(map.satellites.len());
        }
        let [x, _, y] = orbit_place(random, i32::from(order) + 1, 15.0, 1);
        map.satellites.push(Satellite {
            radius,
            order,
            picture,
            position: [x, y, 0],
            planet: number,
            pirates: if pirates { random.below_i32(6) + 10 } else { 0 },
            fuel: if pirates { 50.0 } else { 0.0 },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn galaxies_hold_together() {
        let mut random = Random::new(1);
        for _ in 0..50 {
            let map = create(&mut random);
            assert_eq!(map.systems.len() + map.background.len(), STARS);
            assert_eq!(map.systems[0].planets, 0..4);
            assert!(map.hidden > 0 && map.hidden < map.systems.len());
            assert!(map.planets.len() < MAX_PLANETS && map.satellites.len() < MAX_SATELLITES);
            let mut names = map.group_names.clone();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), map.group_names.len(), "two groups have one name");
            for (i, system) in map.systems.iter().enumerate() {
                assert!(system.planets.clone().all(|planet| map.planets[planet].system == i));
                assert!(
                    system.clans.windows(2).all(|pair| pair[0] != pair[1] || system.special > 0)
                );
            }
            for (i, planet) in map.planets.iter().enumerate() {
                assert!(planet.satellites.clone().all(|moon| map.satellites[moon].planet == i));
                assert_eq!(planet.guards > 0.0, planet.clan < OWNERS);
            }
        }
    }

    #[test]
    fn the_time_machine_is_hidden() {
        let map = create(&mut Random::new(5));
        let secret: Vec<_> = map.systems.iter().filter(|system| system.special > 0).collect();
        assert_eq!(secret.len(), 1);
        assert!(secret[0].planets.is_empty());
        let there = map.planets.iter().find(|planet| planet.clan == UNKNOWN).unwrap();
        assert_eq!(map.systems[there.system].special, TIME_PLANET);
        assert_eq!(there.picture, 52);
    }

    #[test]
    fn the_start_is_rich() {
        let map = create(&mut Random::new(9));
        assert_eq!(map.planets[2].minerals, 18);
        assert!(map.planets[..4].iter().all(|planet| planet.minerals > 9));
        assert_eq!((map.planets[3].organic, map.planets[3].plant), (10, 2));
        assert_eq!(map.systems[0].pirates, 16);
    }
}
