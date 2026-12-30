//! What things and places are called, and what things cost.

use crate::flight::{Body, BodyKind, CLANS, ITEMS};
use parkan_formats::starmap::StarMap;

pub const SECTORS: [&str; 6] = ["BROWN", "PURPLE", "GREEN", "BLUE", "GREY", "RED"];

const GROUPS: [&str; 60] = [
    "LOCKIE",
    "BALORE",
    "ARAPHA",
    "ALCONOST",
    "BARDO",
    "SHEOLE",
    "TENOCHE",
    "BEPHIND",
    "BEELKIS",
    "VELLES",
    "GESEER",
    "ASEER",
    "LOWEY",
    "KLURACKAN",
    "VABOUR",
    "SVENTOWIT",
    "DARKSHED",
    "LELLIT",
    "KHELL",
    "MILL",
    "YAOUK",
    "WYRIY",
    "LKHAMO",
    "METATRONE",
    "FENREER",
    "MAKHA",
    "TAVISCARON",
    "DABOUG",
    "SUBDANG",
    "ANGLIBOUL",
    "FREIYA",
    "MORRIGAN",
    "DGZALOOT",
    "DODOULA",
    "AMIDE",
    "DKHATOR",
    "NERTIS",
    "AREOU",
    "HADEER",
    "CRACK",
    "ESIGAME",
    "KHUNTIE",
    "RUIBETSAL",
    "QUEESIN",
    "IRAME",
    "LIKHOU",
    "SASIE",
    "SAVITEER",
    "AGEAR",
    "BANSHIE",
    "HAYDOGONE",
    "HEYLA",
    "PHUTODAMA",
    "USHASE",
    "ATLE",
    "PHOMORE",
    "INTIE",
    "YARILLA",
    "KHOTEY",
    "YAMA",
];

pub const CLAN_NAMES: [&str; CLANS] = [
    "OBERON", "DAGGER", "ASTRON", "HAMMER", "MATUBO", "XENORD", "ARGUS", "PARKAN", "UNKNOWN",
    "NOBODY",
];

pub struct Item {
    pub name: &'static str,
    pub price: u32,
}

const fn item(name: &'static str, price: u32) -> Item {
    Item { name, price }
}

pub const ITEM_LIST: [Item; ITEMS] = [
    item("MISSILE RM1004", 30),
    item("MISSILE RM1606", 60),
    item("DRONE SKAT", 500),
    item("DRONE FLEA", 580),
    item("DRONE LEAF", 650),
    item("DRONE CAKE", 900),
    item("ROBOT EMBRYO", 100),
    item("BROKEN ROBOT", 50),
    item("FUEL", 1),
    item("GEOLOGIST", 200),
    item("TECHNOLOGIST", 250),
    item("ENGINEER", 350),
    item("SCIENTIST", 500),
    item("SMALL JUMPER", 2120),
    item("RECOVERY UNIT", 2240),
    item("WANDERER PART 1", 2540),
    item("POWER GENERATOR", 2760),
    item("NUCLEAR GUN", 2880),
    item("WANDERER PART 2", 2980),
    item("PROTON GUN", 3000),
    item("WANDERER PART 3", 2430),
    item("LARGE JUMPER", 2860),
    item("LASER GUN", 3220),
    item("SUPER RADAR", 3100),
    item("TIME MACHINE KEY", 3200),
    item("SHIELD PENETRATOR", 3000),
];

/// The group of a system and its number there.
pub fn system(map: &StarMap, number: usize) -> String {
    format!("{} {}", group(map, number), map.systems[number].number + 1)
}

/// The group of a system and its sector, as the original names stars.
pub fn star(map: &StarMap, number: usize) -> String {
    let sector = SECTORS.get(usize::from(map.systems[number].sector)).unwrap_or(&"UNKNOWN");
    format!("{} {sector}", group(map, number))
}

/// The group of a system.
pub fn group(map: &StarMap, number: usize) -> &'static str {
    // Names are in the order of the groups in the map.
    let groups = map.systems[..=number].windows(2);
    let index =
        groups.filter(|pair| pair[0].group != pair[1].group || pair[0].sector != pair[1].sector);
    let group = map.group_names.get(index.count()).copied();
    group.and_then(|name| GROUPS.get(name)).copied().unwrap_or("UNKNOWN")
}

pub fn body(map: &StarMap, body: &Body) -> String {
    match body.kind {
        BodyKind::Star => "STAR".to_owned(),
        BodyKind::Planet(planet) => format!("PLANET {}", map.planets[planet].order + 1),
        BodyKind::Satellite(moon) => {
            let moon = &map.satellites[moon];
            format!("MOON {} OF PLANET {}", moon.order + 1, map.planets[moon.planet].order + 1)
        }
    }
}
