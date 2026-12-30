//! The whole space game: the galaxy with its colonies, the flight through
//! one of its systems, and what the player is told and asked to do.

use crate::contact::Contact;
use crate::economy::{self, GEOLOGIST, SCIENTIST, Store};
use crate::flight::{BodyKind, EMBRYO, Event, FUEL, Flight, Role, Ship, ShipId};
use crate::mission::Mission;
use crate::player::Choice;
use crate::random::Random;
use crate::script::Script;
use crate::story::Story;
use crate::{galaxy, names, script};
use parkan_formats::scenario;
use parkan_formats::starmap::StarMap;
use serde::{Deserialize, Serialize};

pub const SMALL_JUMPER: usize = 13;
pub const LARGE_JUMPER: usize = 21;
pub const KEY: usize = 24;
/// Fuel for one unit of the map.
const JUMP_COST: f64 = 1000.0 / 640.0;
/// How long a ship needs from planet to planet, for each planet.
const VISIT_TIME: u64 = 520_000 / 270;
const MOST_VISITS: u64 = 200;
/// Once in how many times a new colony has something: the number of the item.
const GOODS: [(usize, usize); 6] =
    [(EMBRYO, 2), (7, 2), (GEOLOGIST, 3), (10, 4), (11, 5), (SCIENTIST, 8)];
/// Planets that vanish come back for this long before their end.
pub const BACK_IN_TIME: u64 = 18_000;

#[derive(Clone, Deserialize, Serialize)]
pub struct Campaign {
    pub map: StarMap,
    pub flight: Flight,
    /// Of each planet.
    pub stores: Vec<Store>,
    /// When the player left each system; 0 if never there.
    pub left: Vec<u64>,
    /// Until when nobody in a system knows anything new.
    pub informed: Vec<u64>,
    pub story: Story,
    pub mission: Option<Mission>,
    pub contact: Option<Contact>,
    /// What the player was told and may want to read again.
    pub notes: Vec<String>,
    pub(crate) script: Option<Script>,
    #[serde(skip)]
    pub(crate) scenes: Vec<Vec<scenario::Event>>,
    /// What to show now.
    #[serde(skip)]
    pub messages: Vec<String>,
}

/// Why there is no way to a system.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoJump {
    Here,
    NoJumper,
    NoLargeJumper,
    Fuel(u32),
    Dead,
}

impl Campaign {
    /// `scenes` are the meetings of `SPSCENAR.LIB`, in their order.
    pub fn new(seed: u64, scenes: Vec<Vec<scenario::Event>>) -> Self {
        let mut map = galaxy::create(&mut Random::new(seed));
        let flight = Flight::new(&mut map, seed);
        let mut campaign = Self {
            stores: vec![Store::default(); map.planets.len()],
            left: vec![0; map.systems.len()],
            informed: vec![0; map.systems.len()],
            map,
            flight,
            story: Story::default(),
            mission: None,
            contact: None,
            notes: Vec::new(),
            script: None,
            scenes,
            messages: Vec::new(),
        };
        campaign.settle(0);
        // A transport calls for help, and knows where to begin.
        campaign.map.systems[0].event = script::RESCUE;
        campaign.start_script();
        campaign
    }

    /// After a saved game was read, which does not hold the meetings.
    pub fn set_scenes(&mut self, scenes: Vec<Vec<scenario::Event>>) {
        self.scenes = scenes;
    }

    /// Whether a saved game makes sense.
    pub fn is_valid(&self) -> bool {
        let (systems, planets) = (self.map.systems.len(), self.map.planets.len());
        let moons = self.map.satellites.len();
        self.flight.is_valid()
            && self.flight.system < systems
            && self.stores.len() == planets
            && self.left.len() == systems
            && self.informed.len() == systems
            && self.map.systems.iter().all(|system| {
                system.planets.end <= planets
                    && system.pirate_base.is_none_or(|moon| moon < moons)
                    && system.clans.iter().all(|&clan| usize::from(clan) < names::CLAN_NAMES.len())
            })
            && self.map.planets.iter().all(|planet| {
                planet.satellites.end <= moons
                    && planet.system < systems
                    && usize::from(planet.clan) < names::CLAN_NAMES.len()
                    && usize::from(planet.garrison) < names::CLAN_NAMES.len()
            })
            && self.map.satellites.iter().all(|moon| moon.planet < planets)
            && self.flight.bodies.iter().all(|body| match body.kind {
                BodyKind::Star => true,
                BodyKind::Planet(planet) => planet < planets,
                BodyKind::Satellite(moon) => moon < moons,
            })
            && self.story.is_valid(systems, planets)
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.messages.push(text.into());
    }

    pub fn note(&mut self, text: String) {
        if !self.notes.contains(&text) {
            self.notes.push(text);
        }
    }

    pub fn fuel(&self) -> u32 {
        self.flight.player.items[FUEL]
    }

    /// A tick of the flight. What happens stays in `flight.events`.
    pub fn advance(&mut self, controls: &crate::player::Controls) {
        self.flight.events.clear();
        self.flight.advance(&mut self.map, controls);
        self.run_script();
        self.follow_mission();
        for event in self.flight.events.clone() {
            match event {
                Event::Visit(ship, body) => self.visit(ship, body),
                Event::Protest(id) => self.protest(id),
                Event::NoRoom(item) => {
                    self.say(format!("NO ROOM FOR {}", names::ITEM_LIST[item].name));
                }
                Event::PickedUp(item, count) => {
                    self.say(format!("PICKED UP: {} {}", count, names::ITEM_LIST[item].name));
                    self.use_finds();
                }
                _ => {}
            }
        }
        let gone = |contact: &Contact| !self.flight.ships.contains_key(&contact.ship);
        if self.contact.as_ref().is_some_and(gone) {
            self.contact = None;
        }
    }

    /// A transport or pirate comes to a planet.
    fn visit(&mut self, id: ShipId, body: usize) {
        let Some(BodyKind::Planet(planet)) = self.flight.bodies.get(body).map(|body| body.kind)
        else {
            return;
        };
        if let Some(mut ship) = self.flight.ships.remove(&id) {
            self.trade_with(planet, &mut ship);
            self.flight.ships.insert(id, ship);
        }
    }

    fn trade_with(&mut self, planet: usize, ship: &mut Ship) {
        let system = &self.map.systems[self.flight.system];
        let base = system.pirate_base.and_then(|moon| self.map.satellites.get_mut(moon));
        let (store, count) = (&mut self.stores[planet], system.planets.len());
        let planet = &mut self.map.planets[planet];
        store.grow(planet, self.flight.time);
        economy::visit(store, planet, count, ship, base, &mut self.flight.random);
    }

    /// Lets the colonies of a system do what they did since the last visit.
    fn settle(&mut self, system: usize) {
        let now = self.flight.time;
        let planets = self.map.systems[system].planets.clone();
        for planet in planets.clone() {
            let store = &mut self.stores[planet];
            if store.updated == 0 {
                for (item, times) in GOODS {
                    if self.flight.random.once_in(times) {
                        store.stock[item] += 1.0;
                    }
                }
                if let Some(item) = self.map.planets[planet].item {
                    store.stock[usize::from(item)] = 1.0;
                }
            }
        }
        let interval = VISIT_TIME * planets.len() as u64;
        let away = now - self.left[system].min(now);
        let visits = away.checked_div(interval).unwrap_or(0).min(MOST_VISITS);
        if planets.len() > 1 {
            let traders = self.flight.ships.iter();
            let traders =
                traders.filter(|(_, ship)| matches!(ship.role, Role::Transport | Role::Pirate));
            let traders: Vec<_> = traders.map(|(&id, _)| id).collect();
            for _ in 0..visits {
                for &id in &traders {
                    let planet = planets.start + self.flight.random.below(planets.len());
                    // What is to be found on the planet stays until the player was there.
                    if let Some(mut ship) = self.flight.ships.remove(&id) {
                        self.trade_with(planet, &mut ship);
                        self.flight.ships.insert(id, ship);
                    }
                }
            }
        }
        for planet in planets {
            self.stores[planet].grow(&mut self.map.planets[planet], now);
        }
    }

    pub fn jump_cost(&self, system: usize) -> u32 {
        let place = |system: usize| self.map.systems[system].position.map(f64::from);
        let away = crate::vector::distance(place(system), place(self.flight.system));
        crate::player::whole_number(away * JUMP_COST).unsigned_abs()
    }

    /// The fuel it takes to jump into a system.
    pub fn can_jump(&self, system: usize) -> Result<u32, NoJump> {
        let items = &self.flight.player.items;
        let cost = self.jump_cost(system);
        // The key also opens the way to the teleport.
        let secret = items[KEY] > 0 && self.story.teleport_system(&self.map) == Some(system);
        let hidden = system >= self.map.systems.len() - self.map.hidden;
        if self.flight.player.is_dead() {
            Err(NoJump::Dead)
        } else if system == self.flight.system {
            Err(NoJump::Here)
        } else if secret {
            Ok(0)
        } else if items[SMALL_JUMPER] == 0 && items[LARGE_JUMPER] == 0 {
            Err(NoJump::NoJumper)
        } else if hidden && items[LARGE_JUMPER] == 0 {
            Err(NoJump::NoLargeJumper)
        } else if items[FUEL] <= cost {
            Err(NoJump::Fuel(cost))
        } else {
            Ok(cost)
        }
    }

    pub fn jump(&mut self, system: usize) -> Result<(), NoJump> {
        let cost = self.can_jump(system)?;
        self.flight.player.items[FUEL] -= cost;
        if self.flight.player.items[KEY] > 0
            && self.story.teleport_system(&self.map) == Some(system)
        {
            // It opens the way once.
            self.flight.player.items[KEY] = 0;
        }
        self.flight.time += u64::from(cost);
        // Everybody forgets and forgives a little.
        for relation in &mut self.flight.relations[..=6] {
            *relation = *relation * 9 / 10;
        }
        for planet in self.map.systems[self.flight.system].planets.clone() {
            self.stores[planet].raids = self.stores[planet].raids.min(15) / 2;
        }
        self.arrive(system);
        Ok(())
    }

    /// Without any way in between.
    pub(crate) fn arrive(&mut self, system: usize) {
        self.fail_mission();
        self.contact = None;
        self.left[self.flight.system] = self.flight.time;
        self.story.appear(&mut self.map, system, self.flight.time);
        self.flight.enter(&mut self.map, system);
        self.settle(system);
        if self.story.wanderer == Some(system) {
            self.find_wanderer();
        }
        self.start_script();
    }

    /// The lost ship, without a crew.
    fn find_wanderer(&mut self) {
        let away = [(); 3].map(|()| f64::from(self.flight.random.below_i32(24_000) - 12_000));
        let mut cargo = [0; crate::flight::ITEMS];
        cargo[LARGE_JUMPER] = u32::from(self.flight.player.items[LARGE_JUMPER] == 0);
        self.flight.add_ship(Ship {
            class: Self::wanderer_class(),
            clan: galaxy::UNKNOWN,
            role: Role::Guard,
            attacking: false,
            is_from_meeting: false,
            position: crate::vector::add(self.flight.player.position, away),
            frame: crate::vector::Frame::default(),
            speed: 0,
            target: None,
            home: 0,
            hull: 40,
            damage: crate::flight::damage::CREW,
            maneuver: crate::flight::Maneuver::Free,
            ready: 0,
            orbit: 0.0,
            cargo,
        });
    }

    /// Meetings start when the player comes into a system.
    fn start_script(&mut self) {
        let system = &mut self.map.systems[self.flight.system];
        if system.event == 0 && system.pirates >= 3 {
            let liking = self.flight.relations[2] / 100;
            let fuel = i32::try_from(self.flight.player.items[FUEL] / 1000).unwrap_or(i32::MAX);
            let times = usize::try_from(12 + liking - fuel).unwrap_or(1).max(1);
            system.event = usize::from(self.flight.random.once_in(times));
        }
        let number = system.event;
        if number == script::ROBBERS {
            // Once is enough.
            system.event = 0;
        }
        let events = number.checked_sub(1).and_then(|number| self.scenes.get(number));
        self.script = events.map(|events| Script::new(number, events, self.flight.time));
    }

    /// Things that work as soon as they are on board.
    pub(crate) fn use_finds(&mut self) {
        let items = &mut self.flight.player.items;
        // Three parts of the lost ship make one that opens the shield.
        if [15, 18, 20].iter().all(|&item| items[item] > 0) && !self.story.wanderer_known() {
            (items[15], items[18]) = (0, 0);
            self.locate_wanderer();
        }
        // A better gun takes the place of the others.
        let items = &mut self.flight.player.items;
        if items[22] > 0 {
            items[19] = 0;
        }
        if items[19] > 0 || items[22] > 0 {
            items[17] = 0;
        }
    }

    /// Goes to the other map, which lies behind the teleport.
    pub fn teleport(&mut self, map: StarMap) {
        self.fail_mission();
        self.stores = vec![Store::default(); map.planets.len()];
        self.left = vec![0; map.systems.len()];
        self.informed = vec![0; map.systems.len()];
        self.map = map;
        self.story.beyond();
        let system = self.map.systems.iter().position(|system| system.event == 5).unwrap_or(0);
        self.flight.system = system;
        self.flight.enter(&mut self.map, system);
        self.settle(system);
        self.start_script();
    }

    /// Ships are asked what they want when the player looks at them.
    /// Returns false if there is none.
    pub fn choose_target(&mut self, choice: Choice) -> bool {
        let is_chosen = self.flight.choose_target(choice);
        if is_chosen {
            self.meet_target();
        }
        is_chosen
    }

    /// The next planet or moon, or the one before.
    pub fn choose_planet(&mut self, is_forward: bool) {
        let bodies = &self.flight.bodies;
        let is_planet =
            |&i: &usize| matches!(bodies[i].kind, BodyKind::Planet(_) | BodyKind::Satellite(_));
        let current = self.flight.player.planet.unwrap_or(0);
        let step = if is_forward { 1 } else { bodies.len() - 1 };
        let next = (1..=bodies.len()).map(|i| (current + i * step) % bodies.len()).find(is_planet);
        if let Some(next) = next {
            self.head_for(next);
        }
    }

    /// Whoever comes near is looked at if no other ship is (`431923`), and
    /// nobody if none is near (`410a2d`). Returns whether somebody came.
    pub fn look_around(&mut self) -> bool {
        let mut near: Vec<_> = self.flight.ships.iter().collect();
        near.retain(|(_, ship)| self.flight.detects(ship));
        if near.is_empty() {
            self.flight.player.target = None;
        }
        // Drones of the player are no news.
        let other = near.into_iter().find(|(_, ship)| ship.role != Role::Drone);
        let newcomer = other.map(|(&id, _)| id).filter(|_| self.flight.player.target.is_none());
        if let Some(id) = newcomer {
            self.choose_ship(id);
        }
        newcomer.is_some()
    }

    /// Makes a ship the target, and asks what it wants.
    pub fn choose_ship(&mut self, id: crate::flight::ShipId) {
        self.flight.player.target = Some(crate::flight::Target::Ship(id));
        self.meet_target();
    }

    /// Marks a planet or moon of this system, whatever ship is the target.
    pub fn head_for(&mut self, body: usize) {
        let player = &mut self.flight.player;
        player.planet = Some(body);
        if player.autopilot {
            player.course = Some(crate::flight::Target::Body(body));
        }
    }

    /// Whether ships are near that do not let the autopilot work.
    pub fn is_threatened(&self) -> bool {
        self.flight.ships.values().any(|ship| {
            ship.attacking
                && ship.target == Some(crate::flight::Target::Player)
                && crate::vector::distance(ship.position, self.flight.player.position)
                    < self.flight.player.radar()
        })
    }
}
