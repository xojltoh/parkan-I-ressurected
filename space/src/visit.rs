//! Going aboard planets, moons and ships: who is there, what is to be found,
//! what is for sale, and what is different afterwards.

use crate::campaign::{Campaign, KEY, LARGE_JUMPER, SMALL_JUMPER};
use crate::contact::LAST_NEWS;
use crate::economy::{self, CORPSE, FIRST_RARE, GEOLOGIST, SCIENTIST};
use crate::flight::{
    BodyKind, CLANS, EMBRYO, Event, FUEL, HATE, ITEMS, PIRATES, Role, ShipId, damage,
};
use crate::galaxy::{EMPTY, PARKAN};
use crate::mission::{Mission, Task};
use crate::names::ITEM_LIST;
use crate::player::WHOLE;
use crate::story::{HEGEMOUNT_HERE, KOSTIN};
use parkan_formats::dialogue::Topic;
use parkan_formats::starmap::Planet;
use serde::{Deserialize, Serialize};

const STATIONS: u8 = 23;
const MOONS: u8 = 5;
/// Who guards the places of the story.
const ELITE: u8 = 25;
/// The clan that guards the end of the story.
const HIDERS: u8 = 6;
const PART_PRICE: u32 = 10;
/// Fuel in one can, at least.
const CAN: u32 = 50;
/// Of the fuel of others, the part that stands around in cans.
const LOOSE: u32 = 40;
/// Of the things sold in a colony.
const SALE: std::ops::Range<usize> = 0..EMBRYO;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Place {
    /// The number of a body and that of the planet.
    Planet(usize, usize),
    Moon(usize, usize),
    Ship(ShipId),
    /// The player's own ship.
    Parkan,
}

/// What only one place has.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Secret {
    TimeMachine,
    Teleport,
    Hegemount,
    /// The end of the game.
    Shield,
}

/// Where the player is, away from the ship.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Stay {
    pub place: Place,
    /// The entry of `WLD.LIB` without its extension.
    pub world: String,
    /// Whose robots are there.
    pub clan: u8,
    /// Whether everything there belongs to the player.
    pub own: bool,
    /// Whether nothing costs anything there, as nobody asks for fuel.
    #[serde(default)]
    pub free: bool,
    pub robots: Robots,
    /// The clans that sent the guards and those who work: each has its own
    /// kind of robots.
    #[serde(default)]
    pub makers: Makers,
    /// What of a planet's mine and plant is there. Without it, nothing is
    /// closed.
    #[serde(default)]
    pub works: Option<Works>,
    /// Things that lie around, and how many of each.
    pub finds: Vec<(usize, u32)>,
    pub news: String,
    /// What becomes of the news once the player has read it.
    #[serde(default)]
    unread: Option<Unread>,
    /// What a thing costs, and what is paid for one.
    prices: [u32; ITEMS],
    pays: [u32; ITEMS],
    pub mission: Option<Mission>,
    pub secret: Option<Secret>,
}

/// News aboard count when the computer is read, not before (`418ad3`).
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
enum Unread {
    /// The next part of the story.
    Story,
    /// Only something to remember.
    Note,
}

/// Whose robots are in a place.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Makers {
    pub guards: u8,
    pub workers: u8,
}

impl Makers {
    /// `4165b0`
    fn of(planet: &Planet, secret: Option<Secret>) -> Self {
        let guards = match (secret, planet.garrison) {
            (Some(Secret::Shield), _) => HIDERS,
            (Some(Secret::Hegemount), _) | (_, EMPTY) => PIRATES,
            (_, garrison) => garrison,
        };
        Self { guards, workers: planet.clan }
    }

    fn one(clan: u8) -> Self {
        Self { guards: clan, workers: clan }
    }
}

/// Robots by where they are.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(from = "SavedRobots")]
pub struct Robots {
    /// These can be anywhere.
    pub guards: u32,
    pub miners: u32,
    /// Those in the plant.
    pub workers: u32,
}

/// Saved games of old have only the sum.
#[derive(Deserialize)]
#[serde(untagged)]
enum SavedRobots {
    All(u32),
    Groups { guards: u32, miners: u32, workers: u32 },
}

impl From<SavedRobots> for Robots {
    fn from(saved: SavedRobots) -> Self {
        match saved {
            SavedRobots::All(guards) => Self::guards(guards),
            SavedRobots::Groups { guards, miners, workers } => Self { guards, miners, workers },
        }
    }
}

impl Robots {
    pub fn guards(guards: u32) -> Self {
        Self { guards, ..Self::default() }
    }

    pub fn all(self) -> u32 {
        self.guards.saturating_add(self.miners).saturating_add(self.workers)
    }
}

/// How many shafts and shops a planet has. The others are closed.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Works {
    pub shafts: u8,
    pub shops: u8,
}

/// What the player did there.
#[derive(Clone, Debug, Default)]
pub struct Deeds {
    pub broken: Robots,
    /// How many of them can be used to make others.
    pub remains: u32,
    /// Whether no robot is left.
    pub cleared: bool,
    /// What the clan thinks of the player now.
    pub relation: i32,
    pub taken: Vec<(usize, u32)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoDeal {
    NotSold,
    NotWanted,
    NoneLeft,
    NoFuel,
    NoRoom,
}

impl NoDeal {
    pub fn text(self) -> &'static str {
        match self {
            Self::NotSold => "NOT FOR SALE",
            Self::NotWanted => "NOBODY WANTS THAT HERE",
            Self::NoneLeft => "NONE LEFT",
            Self::NoFuel => "NOT ENOUGH FUEL",
            Self::NoRoom => "NO ROOM ON BOARD",
        }
    }
}

/// The player's own clan, the base and nobody ask for no fuel.
fn is_free(clan: u8) -> bool {
    matches!(clan, 6 | PARKAN | EMPTY)
}

impl Campaign {
    /// Goes down to a planet or moon.
    pub fn land(&mut self, body: usize) -> Option<Stay> {
        match self.flight.bodies.get(body)?.kind {
            BodyKind::Star => None,
            BodyKind::Planet(planet) => Some(self.land_on_planet(body, planet)),
            BodyKind::Satellite(moon) => Some(self.land_on_moon(body, moon)),
        }
    }

    fn land_on_planet(&mut self, body: usize, number: usize) -> Stay {
        let now = self.flight.time;
        self.stores[number].grow(&mut self.map.planets[number], now);
        self.free_planet(body, number);
        let event = self.map.systems[self.flight.system].event;
        let planet = &mut self.map.planets[number];
        let has_jumper = planet.item.map(usize::from) == Some(SMALL_JUMPER);
        let secret = if event == 5 {
            Some(Secret::Shield)
        } else if self.story.teleport == Some(number) {
            Some(Secret::Teleport)
        } else if self.story.time_machine == Some(number) && self.flight.player.items[KEY] > 0 {
            Some(Secret::TimeMachine)
        } else if event == HEGEMOUNT_HERE {
            Some(Secret::Hegemount)
        } else {
            None
        };
        let world = match secret {
            Some(Secret::Shield) => "ARGUS",
            Some(Secret::Teleport) => "TELE",
            Some(Secret::TimeMachine) => "TIME",
            Some(Secret::Hegemount) => "STATION",
            None if self.story.besieged == Some(number) => "PRICH",
            None if has_jumper => "JUMPER",
            None => &format!("LAB{}", planet.picture % STATIONS + 1),
        };
        let own = planet.clan == PARKAN;
        let workers = planet.mine_robots.saturating_add(planet.plant_robots);
        // Everybody has two guards for a worker (`41776b`).
        planet.defenders = match (secret, planet.clan) {
            (Some(_), _) => ELITE,
            (None, 0..=5 | PARKAN) => workers.saturating_mul(2),
            _ => planet.defenders,
        };
        let robots = Robots {
            guards: planet.defenders.into(),
            miners: planet.mine_robots.into(),
            workers: planet.plant_robots.into(),
        };
        let works = Some(Works { shafts: planet.mine, shops: planet.plant });
        let is_settled = planet.mine > 0 || planet.plant > 0;
        let clan = match secret {
            Some(Secret::Hegemount | Secret::Shield) => 2,
            Some(Secret::Teleport) => planet.garrison,
            _ if planet.clan < 9 && is_settled => planet.clan,
            _ => planet.garrison,
        };
        if matches!(secret, Some(Secret::Hegemount | Secret::Shield)) {
            self.flight.relations[2] = -1000;
        }
        let makers = Makers::of(planet, secret);
        let clan = clan.min(8);
        let anger = economy::anger(self.flight.relations[usize::from(clan)]);
        let random = &mut self.flight.random;
        let mut price = |item: usize| {
            let base = ITEM_LIST[item].price;
            if item == FUEL {
                1
            } else {
                base + random.below_i32(u16::try_from(base).unwrap_or(1).max(1)).unsigned_abs()
            }
        };
        let (mut prices, mut pays): ([u32; ITEMS], [u32; ITEMS]) =
            (std::array::from_fn(&mut price), std::array::from_fn(&mut price));
        for price in &mut prices {
            *price *= anger;
        }
        // Nobody buys for more than it sells.
        for (pay, price) in pays.iter_mut().zip(prices) {
            *pay = (*pay).min(price);
        }
        let free = is_free(planet.clan);
        if free {
            (prices, pays) = ([0; ITEMS], [0; ITEMS]);
        }
        let store = &self.stores[number];
        // Rockets and drones are locked away, and all but some of the fuel, but
        // not from those who ask for no fuel (`417861`).
        let loose = |item: usize| match item {
            FUEL if free => store.count(FUEL),
            FUEL => store.count(FUEL) / LOOSE,
            _ => store.count(item),
        };
        let finds = (EMBRYO..ITEMS).map(|item| (item, loose(item)));
        let finds = finds.filter(|&(_, count)| count > 0).collect();
        let news = self.headline(number);
        let mission = if secret.is_none() { self.offer_mission(body, number) } else { None };
        Stay {
            place: Place::Planet(body, number),
            world: world.to_owned(),
            clan,
            own,
            free,
            robots,
            makers,
            works,
            finds,
            news,
            unread: None,
            prices,
            pays,
            mission,
            secret,
        }
    }

    /// The planet under siege belongs to the player when its guards are beaten
    /// (`416652`).
    fn free_planet(&mut self, body: usize, number: usize) {
        let has_guards = self.has_guards(body);
        let planet = &mut self.map.planets[number];
        let is_guarded = planet.guards >= 1.0 || has_guards;
        if self.story.besieged == Some(number) && planet.clan != PARKAN && !is_guarded {
            (planet.clan, planet.garrison) = (PARKAN, PARKAN);
            self.flight.events.push(Event::Won);
            self.say("THE SIEGE IS OVER. THE PLANET BELONGS TO THE CLAN OF PARKAN NOW.");
        }
    }

    /// Whether ships still guard a planet. An orbiter is none of them.
    fn has_guards(&self, body: usize) -> bool {
        self.flight.ships.values().any(|ship| ship.role == Role::Guard && ship.home == body)
    }

    fn land_on_moon(&mut self, body: usize, number: usize) -> Stay {
        let base = self.map.systems[self.flight.system].pirate_base == Some(number);
        let moon = &self.map.satellites[number];
        let world = if base {
            format!("SATP{}", number % 2 + 1)
        } else {
            format!("SAT{}", moon.picture % MOONS + 1)
        };
        let fuel = economy::whole(moon.fuel);
        let robots = moon.pirates.max(0).unsigned_abs();
        let planets = self.map.systems[self.flight.system].planets.clone();
        let known = planets.map(|planet| {
            format!(
                "PLANET {}: {}",
                self.map.planets[planet].order + 1,
                self.stores[planet].count(FUEL)
            )
        });
        let known: Vec<_> = known.collect();
        Stay {
            place: Place::Moon(body, number),
            world,
            clan: PIRATES,
            own: false,
            free: false,
            robots: Robots::guards(robots),
            makers: Makers::one(crate::story::local(&self.map, self.flight.system)),
            works: None,
            finds: if fuel > 0 { vec![(FUEL, fuel)] } else { Vec::new() },
            news: format!("FUEL OF THE PLANETS. {}.", known.join("; ")),
            unread: None,
            prices: [0; ITEMS],
            pays: [0; ITEMS],
            mission: None,
            secret: None,
        }
    }

    /// Goes aboard a ship.
    pub fn board(&mut self, id: ShipId) -> Option<Stay> {
        let ship = self.flight.ships.get(&id)?.clone();
        let wanderer = ship.class == Self::wanderer_class();
        // Where a game starts, everybody knows how it goes on (`4186a5`).
        let begins = self.map.systems[self.flight.system].event == crate::script::RESCUE
            && self.story.step == 0;
        let (news, unread) = if wanderer {
            (KOSTIN.to_owned(), Some(Unread::Note))
        } else if begins
            || self.has_news()
                && (ship.clan == 2 && self.story.step == 11 || self.flight.random.once_in(3))
        {
            (self.next_news(), Some(Unread::Story))
        } else {
            (self.services(), None)
        };
        let loose = |(item, &count): (usize, &u32)| match item {
            EMBRYO => (item, 0),
            _ => (item, count),
        };
        let mut finds: Vec<_> =
            ship.cargo.iter().enumerate().map(loose).filter(|&(_, count)| count > 0).collect();
        let mut robots = ship.cargo[EMBRYO];
        if let Some(mission) = self.mission.clone().filter(|mission| mission.transport == Some(id))
        {
            let there = self.flight.ships.get_mut(&id)?;
            match mission.task {
                Task::GivePilot if self.flight.player.items[EMBRYO] > 0 && robots == 0 => {
                    self.flight.player.items[EMBRYO] -= 1;
                    there.cargo[EMBRYO] = 1;
                    there.damage &= !damage::CREW;
                    there.speed = crate::class::CLASSES[there.class].cruise;
                    robots = 1;
                    self.say("THE NEW PILOT IS ON BOARD.");
                }
                Task::BringHome => {
                    there.speed = crate::class::CLASSES[there.class].cruise;
                    self.say("THE TRANSPORT FLIES HOME.");
                }
                Task::TakePilots if robots > 0 => {
                    there.cargo[EMBRYO] = 0;
                    self.flight.player.items[EMBRYO] += robots;
                    robots = 0;
                    self.say("THE PILOTS ARE ON BOARD.");
                }
                _ => {}
            }
        }
        if wanderer && self.flight.player.items[LARGE_JUMPER] > 0 {
            finds.retain(|&(item, _)| item != LARGE_JUMPER);
        }
        Some(Stay {
            place: Place::Ship(id),
            world: format!("SHIP{}", ship.class.min(10)),
            clan: ship.clan.min(8),
            own: is_free(ship.clan),
            free: is_free(ship.clan),
            robots: Robots::guards(robots),
            makers: Makers::one(ship.clan),
            works: None,
            finds,
            news,
            unread,
            prices: [0; ITEMS],
            pays: [0; ITEMS],
            mission: None,
            secret: None,
        })
    }

    /// The player reads the news in a computer. Who leaves without that has
    /// learned nothing, and may hear the same again.
    pub fn read_news(&mut self, stay: &mut Stay) {
        match stay.unread.take() {
            Some(Unread::Story) => {
                let system = self.flight.system;
                if self.map.systems[system].event == crate::script::RESCUE {
                    if let Place::Ship(id) = stay.place
                        && self.is_from_script(id)
                        && self.flight.ships.get(&id).is_some_and(|s| s.role == Role::Transport)
                    {
                        self.trigger(crate::script::RESCUE, 6);
                    }
                    // There is nothing more to be heard from them.
                    self.map.systems[system].event = 0;
                }
                self.learn(&stay.news);
            }
            Some(Unread::Note) => self.note(stay.news.clone()),
            None => {}
        }
    }

    /// Leaves the cockpit for the room behind it.
    pub fn go_inside(&mut self) -> Stay {
        Stay {
            place: Place::Parkan,
            world: "PARKAN".to_owned(),
            clan: PARKAN,
            own: true,
            free: true,
            robots: Robots::default(),
            makers: Makers::one(PARKAN),
            works: None,
            finds: Vec::new(),
            news: self.services(),
            unread: None,
            prices: [0; ITEMS],
            pays: [0; ITEMS],
            mission: None,
            secret: None,
        }
    }

    /// Back to the ship, after what happened below.
    pub fn leave(&mut self, stay: &Stay, deeds: &Deeds) {
        // Robots of friends are friends whatever happens.
        let relation = self.flight.relations.get_mut(usize::from(stay.clan));
        if let Some(relation) = relation.filter(|_| !stay.own) {
            *relation = deeds.relation;
        }
        // The remains of robots belong to the place, until they are taken.
        match stay.place {
            Place::Planet(_, planet) => {
                self.stores[planet].stock[CORPSE] += economy::small(deeds.remains);
            }
            Place::Ship(id) => {
                if let Some(ship) = self.flight.ships.get_mut(&id) {
                    ship.cargo[CORPSE] += deeds.remains;
                }
            }
            Place::Moon(..) | Place::Parkan => {}
        }
        for &(item, count) in &deeds.taken {
            // Some of it may have been bought at the computer before.
            let count = match stay.place {
                Place::Planet(_, planet) => count.min(self.stores[planet].count(item)),
                _ => count,
            };
            if let Some(items) = self.flight.player.items.get_mut(item) {
                *items += count;
            }
        }
        match stay.place {
            Place::Planet(body, planet) => {
                self.leave_planet(stay, deeds, planet);
                self.flight.take_off(body);
            }
            Place::Moon(body, moon) => {
                let moon = &mut self.map.satellites[moon];
                let broken = i32::try_from(deeds.broken.all()).unwrap_or(i32::MAX);
                moon.pirates = if deeds.cleared { 0 } else { (moon.pirates - broken).max(0) };
                for &(item, count) in &deeds.taken {
                    if item == FUEL {
                        moon.fuel = (moon.fuel - economy::small(count)).max(0.0);
                    }
                }
                self.flight.take_off(body);
            }
            Place::Ship(id) => {
                if let Some(ship) = self.flight.ships.get_mut(&id) {
                    for &(item, count) in &deeds.taken {
                        ship.cargo[item] = ship.cargo[item].saturating_sub(count);
                    }
                    let broken = if deeds.cleared {
                        ship.cargo[EMBRYO]
                    } else {
                        deeds.broken.all().min(ship.cargo[EMBRYO])
                    };
                    ship.cargo[EMBRYO] -= broken;
                    if ship.cargo[EMBRYO] == 0 {
                        ship.damage |= damage::CREW;
                    }
                }
                self.flight.undock(id);
            }
            Place::Parkan => {}
        }
        self.use_finds();
    }

    fn leave_planet(&mut self, stay: &Stay, deeds: &Deeds, number: usize) {
        let has_guards = match stay.place {
            Place::Planet(body, _) => self.has_guards(body),
            _ => false,
        };
        let (planet, store) = (&mut self.map.planets[number], &mut self.stores[number]);
        for &(item, count) in &deeds.taken {
            store.stock[item] = (store.stock[item] - economy::small(count)).max(0.0);
            if planet.item.map(usize::from) == Some(item) && store.count(item) == 0 {
                store.stolen = true;
            }
        }
        let lose = |robots: &mut u8, broken: u32| {
            let is_empty = deeds.cleared && !stay.own;
            let broken = u8::try_from(broken).unwrap_or(u8::MAX);
            *robots = if is_empty { 0 } else { robots.saturating_sub(broken) };
        };
        lose(&mut planet.defenders, deeds.broken.guards);
        lose(&mut planet.mine_robots, deeds.broken.miners);
        lose(&mut planet.plant_robots, deeds.broken.workers);
        // Who brings robots founds a colony.
        while store.count(EMBRYO) > 0 {
            let room = if planet.organic > 0 && planet.plant == 0 { 12 } else { 10 };
            if planet.plant > 0 && planet.plant_robots < 16 {
                planet.plant_robots += 1;
            } else if planet.mine_robots < room {
                planet.mine_robots += 1;
            } else {
                break;
            }
            store.stock[EMBRYO] -= 1.0;
        }
        store.grow(planet, self.flight.time);
        // An empty planet needs a mine at work, another one nobody who is left,
        // not even of the robots just brought, and no ships (`417f3f`).
        let is_won = if planet.clan == EMPTY {
            planet.mine > 0 && planet.mine_robots > 0 || planet.plant > 0 && planet.plant_robots > 0
        } else {
            let left = [planet.mine_robots, planet.plant_robots, planet.defenders];
            left == [0; 3] && !has_guards
        };
        if stay.secret.is_none() && planet.clan != PARKAN && is_won {
            planet.clan = PARKAN;
            planet.garrison = PARKAN;
            planet.guards = 0.0;
            let name = crate::names::body(
                &self.map,
                &self.flight.bodies[match stay.place {
                    Place::Planet(body, _) => body,
                    _ => 0,
                }],
            );
            self.flight.events.push(Event::Won);
            self.say(format!("{name} BELONGS TO THE CLAN OF PARKAN NOW."));
        }
        if stay.secret == Some(Secret::Hegemount) && deeds.cleared {
            self.end_hegemount();
        }
    }

    fn colony(stay: &Stay) -> Option<usize> {
        match stay.place {
            Place::Planet(_, planet) => Some(planet),
            _ => None,
        }
    }

    /// Whether colonies of others want a thing, or the player's own keeps it.
    fn wants(&self, stay: &Stay, planet: usize, item: usize) -> bool {
        let planet = &self.map.planets[planet];
        let relation = self.flight.relations.get(usize::from(planet.clan)).copied().unwrap_or(0);
        if stay.own || planet.clan == EMPTY {
            return item < FIRST_RARE;
        }
        if relation < HATE {
            return false;
        }
        match item {
            GEOLOGIST => planet.mine < 2,
            10 => planet.organic > 0 && planet.plant < 2,
            11 => planet.organic > 0 && planet.plant < 4,
            SCIENTIST => planet.organic > 0 && planet.plant < 8,
            CORPSE | FUEL => false,
            _ => item < GEOLOGIST,
        }
    }

    /// Things that are sold or wanted: the number, how many are there, the
    /// price, and what is paid for one.
    pub fn goods(&self, stay: &Stay) -> Vec<(usize, u32, Option<u32>, Option<u32>)> {
        let Some(planet) = Self::colony(stay) else { return Vec::new() };
        let goods = (0..FIRST_RARE).map(|item| {
            let sold = SALE.contains(&item) || stay.own;
            let price = sold.then_some(stay.prices[item]);
            let pay = self.wants(stay, planet, item).then_some(stay.pays[item]);
            (item, self.stores[planet].count(item), price, pay)
        });
        goods.filter(|(_, _, price, pay)| price.is_some() || pay.is_some()).collect()
    }

    /// What robots talk about; nothing in a ship.
    pub fn topics(&self, stay: &Stay) -> Option<Vec<Topic>> {
        let number = match stay.place {
            Place::Ship(_) | Place::Parkan => return None,
            Place::Moon(..) => return Some(Vec::new()),
            Place::Planet(_, number) => number,
        };
        let planet = &self.map.planets[number];
        let has_embryos = self.flight.player.items[EMBRYO] > 0;
        let sells_news = !stay.own && self.has_news() && self.story.step < LAST_NEWS;
        let topics = [
            (Topic::WantsRobots, has_embryos && self.wants(stay, number, EMBRYO)),
            (Topic::Mission, stay.mission.is_some()),
            (Topic::Repair, self.repair_price(stay).is_some_and(|price| price > 0)),
            (Topic::Missiles, planet.plant >= 2),
            (Topic::Drones, planet.plant >= 4),
            (Topic::Information, sells_news),
        ];
        Some(topics.into_iter().filter_map(|(topic, applies)| applies.then_some(topic)).collect())
    }

    /// Buys one of a thing, or as much fuel as fits a can.
    pub fn buy(&mut self, stay: &Stay, item: usize) -> Result<(), NoDeal> {
        let planet = Self::colony(stay).ok_or(NoDeal::NotSold)?;
        let sold = SALE.contains(&item) || stay.own && item < FIRST_RARE;
        if !sold {
            return Err(NoDeal::NotSold);
        }
        let there = self.stores[planet].count(item);
        let count = if item == FUEL { CAN.min(there) } else { 1 };
        if count == 0 || there < count {
            return Err(NoDeal::NoneLeft);
        }
        let price = stay.prices[item] * count;
        if price > self.fuel() {
            return Err(NoDeal::NoFuel);
        }
        if self.flight.player.stow(item, count) == 0 {
            return Err(NoDeal::NoRoom);
        }
        self.flight.player.items[FUEL] -= price;
        let stock = &mut self.stores[planet].stock;
        stock[item] -= economy::small(count);
        stock[FUEL] += economy::small(price);
        Ok(())
    }

    pub fn sell(&mut self, stay: &Stay, item: usize) -> Result<(), NoDeal> {
        let planet = Self::colony(stay).ok_or(NoDeal::NotWanted)?;
        if !self.wants(stay, planet, item) {
            return Err(NoDeal::NotWanted);
        }
        let there = self.flight.player.items[item];
        let count = if item == FUEL { CAN.min(there) } else { 1 };
        if count == 0 || there < count {
            return Err(NoDeal::NoneLeft);
        }
        let price = stay.pays[item];
        if self.stores[planet].count(FUEL) < price {
            return Err(NoDeal::NoFuel);
        }
        self.flight.player.items[item] -= count;
        self.flight.player.items[FUEL] += price;
        let stock = &mut self.stores[planet].stock;
        stock[item] += economy::small(count);
        stock[FUEL] -= economy::small(price);
        Ok(())
    }

    /// What it costs to make the ship whole; nothing if they cannot.
    pub fn repair_price(&self, stay: &Stay) -> Option<u32> {
        let planet = &self.map.planets[Self::colony(stay)?];
        let worn: i32 = self.flight.player.systems.iter().map(|value| WHOLE - value).sum();
        let anger = economy::anger(self.flight.relations[usize::from(planet.clan).min(CLANS - 1)]);
        let price = if stay.free { 0 } else { worn.unsigned_abs() * PART_PRICE * anger };
        (planet.plant > 0 && planet.plant_robots > 0 && worn > 0).then_some(price)
    }

    pub fn repair(&mut self, stay: &Stay) -> Result<(), NoDeal> {
        let price = self.repair_price(stay).ok_or(NoDeal::NotSold)?;
        let planet = Self::colony(stay).ok_or(NoDeal::NotSold)?;
        if self.fuel() < price {
            return Err(NoDeal::NoFuel);
        }
        self.flight.player.items[FUEL] -= price;
        self.stores[planet].stock[FUEL] += economy::small(price);
        self.flight.player.systems = [WHOLE; crate::player::SYSTEMS];
        Ok(())
    }

    /// Whether there is a plant for `renew_robots`.
    pub fn can_renew(&self, stay: &Stay) -> bool {
        Self::colony(stay).is_some_and(|planet| self.map.planets[planet].plant > 0)
    }

    /// Takes a robot apart again; tells whether there was one.
    pub fn undo_renewal(&mut self) -> bool {
        let items = &mut self.flight.player.items;
        let has_one = items[EMBRYO] > 0;
        if has_one {
            items[EMBRYO] -= 1;
            items[CORPSE] += 2;
        }
        has_one
    }

    /// Makes one robot out of two broken ones.
    pub fn renew_robots(&mut self, stay: &Stay) -> Result<(), NoDeal> {
        if !self.can_renew(stay) {
            return Err(NoDeal::NotSold);
        }
        let items = &mut self.flight.player.items;
        if items[CORPSE] < 2 {
            return Err(NoDeal::NoneLeft);
        }
        items[CORPSE] -= 2;
        items[EMBRYO] += 1;
        Ok(())
    }

    pub fn accept_mission(&mut self, stay: &mut Stay) {
        if let Some(mission) = stay.mission.take() {
            self.note(mission.text.clone());
            self.mission = Some(mission);
        }
    }
}
