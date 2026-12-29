//! How colonies grow and trade while nobody looks.

use crate::class::CLASSES;
use crate::flight::{EMBRYO, FUEL, HATE, ITEMS, Role, Ship};
use crate::names::ITEM_LIST;
use crate::random::Random;
use parkan_formats::starmap::{Planet, Satellite};
use serde::{Deserialize, Serialize};

pub const CORPSE: usize = 7;
pub const GEOLOGIST: usize = 9;
pub const TECHNOLOGIST: usize = 10;
pub const ENGINEER: usize = 11;
pub const SCIENTIST: usize = 12;
/// Things from here on are found, not sold.
pub const FIRST_RARE: usize = 13;
const FIRST_DRONE: usize = 2;
const DRONES: u8 = 4;

pub const MOST_SHAFTS: u8 = 5;
pub const MOST_SHOPS: u8 = 8;
const MOST_MISSILES: f32 = 100.0;
const MOST_DRONES: f32 = 25.0;
const MOST_GUARDS: f32 = 11.0;
const MOST_FUEL: f32 = 200_000.0;
/// What a repair costs for each part.
const PART_PRICE: f32 = 10.0;
/// What pirates want from a planet.
const LOOT: f32 = 650.0;
/// Systems with more planets keep what is rare.
const SMALL_SYSTEM: usize = 4;

/// What a colony has.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Store {
    pub stock: [f32; ITEMS],
    /// Until when it has worked.
    pub updated: u64,
    /// How much pirates have done here lately.
    pub raids: u8,
    /// Somebody took the thing that was to be found here.
    pub stolen: bool,
    /// What it cannot grow without.
    pub needs: [bool; ITEMS],
}

impl Store {
    /// Of whole things.
    pub fn count(&self, item: usize) -> u32 {
        whole(self.stock[item])
    }

    fn take(&mut self, item: usize, count: u32) {
        self.stock[item] = (self.stock[item] - small(count)).max(0.0);
    }

    fn give(&mut self, item: usize, count: u32) {
        self.stock[item] += small(count);
    }

    /// Lets time pass, and robots build what they can.
    pub fn grow(&mut self, planet: &mut Planet, now: u64) {
        let minutes =
            small(u32::try_from(now.saturating_sub(self.updated) / 60).unwrap_or(u32::MAX));
        self.updated = now;
        self.needs = [false; ITEMS];
        self.dig(planet, minutes);
        if planet.plant > 0 {
            self.build(planet, minutes);
        }
    }

    fn dig(&mut self, planet: &mut Planet, minutes: f32) {
        while planet.mine < MOST_SHAFTS {
            if planet.mine_robots < planet.mine * 2 + 2 {
                self.needs[EMBRYO] = true;
                break;
            }
            if planet.mine == 1 && !self.use_one(GEOLOGIST) {
                break;
            }
            planet.mine += 1;
        }
        let founds_plant = planet.organic > 0 && planet.plant == 0;
        if planet.mine == MOST_SHAFTS && founds_plant {
            if planet.mine_robots >= MOST_SHAFTS * 2 + 2 {
                planet.plant = 1;
                planet.mine_robots -= 2;
                planet.plant_robots += 2;
            } else {
                self.needs[EMBRYO] = true;
            }
        }
        let workers = f32::from(planet.mine_robots.min(planet.mine * 2));
        let cold = (18.0 - f32::from(planet.temperature)) / 18.0;
        let dug = workers * f32::from(planet.minerals) * minutes * 0.065;
        let burnt = workers * 0.2 * minutes * (1.0 + cold);
        let fuel = &mut self.stock[FUEL];
        *fuel = (*fuel + dug - burnt).min(MOST_FUEL);
        if *fuel < 0.0 {
            let dead = whole(-*fuel / (minutes * 0.2).max(0.2)) + 1;
            *fuel = 0.0;
            let dead = u8::try_from(dead).unwrap_or(u8::MAX).min(planet.mine_robots);
            planet.mine_robots -= dead;
            self.give(CORPSE, dead.into());
        }
    }

    fn build(&mut self, planet: &mut Planet, minutes: f32) {
        while planet.plant < MOST_SHOPS {
            if planet.plant_robots < planet.plant * 2 + 2 {
                self.needs[EMBRYO] = true;
                break;
            }
            let teacher = match planet.plant {
                1 => Some(TECHNOLOGIST),
                3 => Some(ENGINEER),
                7 => Some(SCIENTIST),
                _ => None,
            };
            if teacher.is_some_and(|teacher| !self.use_one(teacher)) {
                break;
            }
            planet.plant += 1;
        }
        // A shop works with two robots.
        let shops = planet.plant.min(planet.plant_robots / 2);
        let work = f32::from(planet.organic) * minutes;
        let mut make = |item: usize, speed: f32, most: f32| {
            self.stock[item] = (self.stock[item] + work * speed).min(most.max(self.stock[item]));
        };
        if shops >= 2 {
            make(0, 0.0025, MOST_MISSILES);
        }
        if shops >= 3 {
            make(1, 0.001, MOST_MISSILES);
        }
        for drone in (0..DRONES).filter(|drone| shops >= drone + 4) {
            make(FIRST_DRONE + usize::from(drone), 0.00025, MOST_DRONES);
        }
        if shops >= MOST_SHOPS {
            planet.guards = (planet.guards + work * 0.0001).min(MOST_GUARDS.max(planet.guards));
        }
    }

    /// Otherwise it is needed.
    fn use_one(&mut self, item: usize) -> bool {
        let there = self.count(item) > 0;
        if there {
            self.take(item, 1);
        } else {
            self.needs[item] = true;
        }
        there
    }

    /// Sold by a ship to the colony, if it can pay.
    fn buy(&mut self, ship: &mut Ship, item: usize, reserve: u32) -> bool {
        let price = ITEM_LIST[item].price;
        let deal = self.needs[item] && ship.cargo[item] > reserve && self.count(FUEL) >= price;
        if deal {
            ship.cargo[item] -= 1;
            ship.cargo[FUEL] += price;
            self.take(FUEL, price);
            self.needs[item] = false;
        }
        deal
    }

    /// What a transport does on a planet.
    pub fn trade(
        &mut self,
        planet: &mut Planet,
        planets: usize,
        ship: &mut Ship,
        random: &mut Random,
    ) {
        if planets > SMALL_SYSTEM {
            let corpses = self.count(CORPSE);
            self.take(CORPSE, corpses);
            ship.cargo[CORPSE] += corpses;
        } else if ship.clan != crate::flight::PIRATES {
            self.lose_rare(planet, ship, random);
        }
        if self.buy(ship, GEOLOGIST, 0) {
            self.give(GEOLOGIST, 1);
        }
        if self.buy(ship, EMBRYO, 1) {
            planet.mine_robots += 1;
        }
        if planet.plant_robots > 0 {
            let price = ship.damage.count_ones() * whole(PART_PRICE);
            if price < ship.cargo[FUEL] {
                ship.cargo[FUEL] -= price;
                self.give(FUEL, price);
                ship.damage = 0;
                ship.hull = CLASSES[ship.class].hull;
            }
            if self.needs[EMBRYO] && ship.cargo[CORPSE] >= 2 {
                ship.cargo[CORPSE] -= 2;
                ship.cargo[EMBRYO] += 1;
                planet.plant_robots += 1;
                self.needs[EMBRYO] = false;
            }
        }
        for item in [TECHNOLOGIST, ENGINEER, SCIENTIST] {
            if self.buy(ship, item, 0) {
                self.give(item, 1);
            }
        }
        if self.buy(ship, EMBRYO, 1) {
            planet.plant_robots += 1;
        }
        for (item, kind) in ITEM_LIST.iter().enumerate().take(EMBRYO) {
            let count = self.count(item).min(ship.cargo[FUEL] / kind.price);
            self.take(item, count);
            self.give(FUEL, count * kind.price);
            ship.cargo[item] += count;
            ship.cargo[FUEL] -= count * kind.price;
        }
    }

    /// What a pirate does on a planet, and for the base of pirates.
    pub fn rob(
        &mut self,
        planet: &mut Planet,
        planets: usize,
        ship: &mut Ship,
        base: Option<&mut Satellite>,
        random: &mut Random,
    ) {
        let guards = whole(planet.guards);
        if guards > 1 && !random.once_in(guards as usize) {
            return;
        }
        let raid = |store: &mut Self, count: u8| store.raids = store.raids.saturating_add(count);
        if self.stock[FUEL] > LOOT {
            raid(self, 1);
            self.stock[FUEL] -= LOOT;
            ship.cargo[FUEL] += whole(LOOT);
            if let Some(base) = base.filter(|base| base.pirates > 0) {
                base.fuel += LOOT * 0.4;
            }
        } else if planet.mine_robots > 0 {
            raid(self, 2);
            planet.mine_robots -= 1;
            self.give(CORPSE, 1);
        }
        if planet.plant_robots == 0 {
            return;
        }
        ship.damage = 0;
        let mut taken = 0;
        for (item, cargo) in ship.cargo.iter_mut().enumerate().take(EMBRYO) {
            let count = self.count(item).min(if item < FIRST_DRONE { 4 } else { 1 });
            self.take(item, count);
            *cargo += count;
            taken += count;
            raid(self, u8::from(count > 0));
        }
        if planet.plant_robots >= 2 && taken == 0 {
            raid(self, 2);
            planet.plant_robots -= 1;
            self.give(CORPSE, 1);
        }
        if planets <= SMALL_SYSTEM {
            self.lose_rare(planet, ship, random);
        }
    }

    /// Visitors take what they find, except the first jumper.
    fn lose_rare(&mut self, planet: &Planet, ship: &mut Ship, random: &mut Random) {
        for item in (0..ITEMS).filter(|&item| item != FIRST_RARE && item != FUEL) {
            if self.count(item) > 0 && random.once_in(3) {
                self.take(item, 1);
                ship.cargo[item] += 1;
                if planet.item.map(usize::from) == Some(item) && self.count(item) == 0 {
                    self.stolen = true;
                }
            }
        }
    }
}

/// What a planet asks for or gives, compared with the usual price.
pub fn anger(relation: i32) -> u32 {
    if relation < HATE { relation.unsigned_abs() } else { 1 }
}

/// Lets a transport or a pirate visit a planet.
pub fn visit(
    store: &mut Store,
    planet: &mut Planet,
    planets: usize,
    ship: &mut Ship,
    base: Option<&mut Satellite>,
    random: &mut Random,
) {
    match ship.role {
        Role::Transport => store.trade(planet, planets, ship, random),
        Role::Pirate => store.rob(planet, planets, ship, base, random),
        _ => {}
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "never below 0")]
pub(crate) fn whole(value: f32) -> u32 {
    value.max(0.0) as u32
}

#[allow(clippy::cast_precision_loss, reason = "a fraction does not matter in large numbers")]
pub(crate) fn small(value: u32) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;

    fn planet() -> Planet {
        let mut random = Random::new(3);
        let mut planet = crate::galaxy::create(&mut random).planets.swap_remove(0);
        (planet.temperature, planet.minerals, planet.organic) = (10, 12, 10);
        (planet.mine, planet.mine_robots, planet.plant, planet.plant_robots) = (0, 0, 0, 0);
        planet.guards = 0.0;
        planet
    }

    #[test]
    fn colonies_grow_with_robots_and_teachers() {
        let (mut planet, mut store) = (planet(), Store::default());
        store.grow(&mut planet, DAY);
        assert_eq!((planet.mine, store.count(FUEL)), (0, 0), "nobody works");
        planet.mine_robots = 12;
        store.grow(&mut planet, 2 * DAY);
        assert_eq!(planet.mine, 1);
        assert!(store.needs[GEOLOGIST] && store.count(FUEL) > 1000);
        store.stock[GEOLOGIST] = 1.0;
        store.grow(&mut planet, 2 * DAY);
        assert_eq!((planet.mine, planet.mine_robots, planet.plant), (5, 10, 1));
        planet.plant_robots = 16;
        assert_eq!(store.count(0), 0);
        for teacher in [TECHNOLOGIST, ENGINEER, SCIENTIST] {
            store.grow(&mut planet, 2 * DAY);
            assert!(store.needs[teacher], "{teacher}");
            store.stock[teacher] = 1.0;
        }
        store.grow(&mut planet, 6 * DAY);
        assert_eq!(planet.plant, 8);
        assert!((0..EMBRYO).all(|item| store.count(item) > 0) && planet.guards > 1.0);
    }

    #[test]
    fn robots_without_fuel_break() {
        let (mut planet, mut store) = (planet(), Store::default());
        (planet.minerals, planet.mine, planet.mine_robots) = (0, 1, 2);
        store.grow(&mut planet, DAY);
        assert_eq!((planet.mine_robots, store.count(CORPSE)), (0, 2));
    }
}
