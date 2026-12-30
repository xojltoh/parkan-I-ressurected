//! Flying through a system: planets, ships and what they shoot at each
//! other. Works in ticks, 25 a second.

use crate::class::{CLASSES, FIRST_DRONE, GUN_POWER, MISSILES, ORBITER};
use crate::galaxy::{EMPTY, PARKAN};
use crate::pilot;
use crate::player::{Controls, FAILING, Player, system};
use crate::random::Random;
use crate::vector::{
    Frame, Vector, across_corners, add, distance, length, passes, scale, subtract, turn, unit,
};
use parkan_formats::starmap::StarMap;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const TICKS_PER_SECOND: u64 = 25;
/// Units in one unit of the star map's orbits.
pub const ORBIT_UNIT: f64 = 1000.0;
pub const CLANS: usize = 10;
pub const ITEMS: usize = 26;
pub const EMBRYO: usize = 6;
/// Opens shields of planets.
pub const PENETRATOR: usize = 25;
/// How far a ship is away at least that a drone is sent to.
const DRONE_ROOM: f64 = 500.0;
const CORPSE: usize = 7;
pub const FUEL: usize = 8;
pub const PIRATES: u8 = 2;
/// A clan that thinks less of the player attacks.
pub const HATE: i32 = -5;

/// How near something has to come to the player to touch the ship.
const REACH: f64 = 34.0;
const SHOT_LIFE: u64 = 50;
const SHOT_SPEED: i32 = 100;
/// The computer aims at ships that are nearer.
const AIM_DISTANCE: f64 = 3000.0;
const MISSILE_TURN: f64 = 0.0447;
const MINE_POWER: i32 = 5;
/// Planets send their guards when somebody comes so near.
const GUARDED: f64 = 30_000.0;
const MAX_GUARDS: u8 = 11;
/// Crashes happen above this speed; below it ships may dock.
const CRASH_SPEED: i32 = 25;
/// Of the radius of a planet: from here on a ship lands.
const LANDING: f64 = 1.6;
const REPAIR_TIME: u64 = 100;

pub type ShipId = u32;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum BodyKind {
    Star,
    /// The number in the map.
    Planet(usize),
    Satellite(usize),
}

/// Something that stays where it is.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Body {
    pub kind: BodyKind,
    pub picture: u8,
    pub radius: f64,
    pub position: Vector,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Target {
    Player,
    Ship(ShipId),
    /// The number of a body in the flight.
    Body(usize),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Role {
    Guard,
    Transport,
    Pirate,
    Orbiter,
    /// Of the player.
    Drone,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Maneuver {
    /// Whatever the role asks for.
    Free,
    /// Straight away from a fight that leads nowhere, until some tick.
    Escape(u64),
    /// Without engines or a crew.
    Drift,
    /// Around the body it belongs to.
    Orbit,
    /// Back to the player.
    Return,
    /// On the course it has, whatever happens.
    Straight,
}

/// Bits of what is broken in a ship.
pub mod damage {
    pub const REACTOR: u8 = 1;
    pub const GUNS: u8 = 2;
    pub const REPAIR: u8 = 4;
    pub const ENGINE: u8 = 8;
    pub const AIM: u8 = 16;
    pub const CREW: u8 = 32;
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Ship {
    pub class: usize,
    pub clan: u8,
    pub role: Role,
    pub attacking: bool,
    /// Whether it came for a meeting.
    #[serde(default)]
    pub is_from_meeting: bool,
    pub position: Vector,
    pub frame: Frame,
    pub speed: i32,
    pub target: Option<Target>,
    /// The body it belongs to.
    pub home: usize,
    pub hull: i32,
    pub damage: u8,
    pub maneuver: Maneuver,
    /// When it can shoot again.
    pub ready: u64,
    pub orbit: f64,
    pub cargo: [u32; ITEMS],
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Owner {
    Player,
    Ship(ShipId),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Shot {
    pub kind: usize,
    pub owner: Owner,
    pub position: Vector,
    pub step: Vector,
    pub end: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Missile {
    pub kind: usize,
    pub owner: Owner,
    pub target: Option<Target>,
    pub position: Vector,
    pub ahead: Vector,
    pub speed: i32,
    pub end: u64,
}

/// Thrown out of a broken ship.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Capsule {
    pub item: usize,
    pub count: u32,
    pub position: Vector,
    pub goal: Vector,
}

/// What happened, for those who show and play it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A planet cannot be landed on.
    Shielded,
    /// A place, how large, and how many pieces fly off.
    Explosion(Vector, f64, usize),
    /// A ship comes or goes: where, and how large.
    Flash(Vector, f64),
    /// A shot hits a ship.
    Spark(Vector),
    Gun(Vector),
    Missile(Vector),
    MineLaid,
    /// The player's ship is hit.
    Hit,
    Crash,
    PickedUp(usize, u32),
    NoRoom(usize),
    /// A clan is hurt by the player and says so.
    Protest(ShipId),
    /// A transport or pirate comes to a body.
    Visit(ShipId, usize),
    DroneBack,
    /// A ship is near enough for the docking key.
    MayDock(ShipId),
    Docked(ShipId),
    Landed(usize),
    Died,
    /// The end of a mission, and whether it was successful.
    MissionOver(bool),
    /// A planet belongs to the player from now on.
    Won,
    /// A ship that just came speaks to the player.
    Called(ShipId),
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Flight {
    /// The number of the system in the map.
    pub system: usize,
    pub bodies: Vec<Body>,
    pub ships: BTreeMap<ShipId, Ship>,
    pub shots: Vec<Shot>,
    pub missiles: Vec<Missile>,
    pub mines: Vec<Vector>,
    pub capsules: Vec<Capsule>,
    pub player: Player,
    /// What the clans think of the player.
    pub relations: [i32; CLANS],
    pub tick: u64,
    /// Seconds since the beginning of time; autopilots let it pass faster.
    pub time: u64,
    pub random: Random,
    pub(crate) next_ship: ShipId,
    #[serde(skip)]
    pub events: Vec<Event>,
}

impl Flight {
    /// Before the first planets of a new game.
    pub fn new(map: &mut StarMap, seed: u64) -> Self {
        let mut relations = [0; CLANS];
        (relations[6], relations[7], relations[8]) = (1000, 1000, -1000);
        let mut flight = Self {
            system: 0,
            bodies: Vec::new(),
            ships: BTreeMap::new(),
            shots: Vec::new(),
            missiles: Vec::new(),
            mines: Vec::new(),
            capsules: Vec::new(),
            player: Player::default(),
            relations,
            tick: 0,
            time: 86_400,
            random: Random::new(seed),
            next_ship: 0,
            events: Vec::new(),
        };
        flight.enter(map, 0);
        // Where the third planet is straight ahead, with the first behind.
        if let [first, .., third] = &map.planets[map.systems[0].planets.clone()][..3] {
            let place = |position: [i32; 3]| scale(position.map(f64::from), ORBIT_UNIT);
            let (from, to) = (place(first.position), place(third.position));
            let ahead = unit(subtract(to, from));
            flight.player.position = subtract(to, scale(ahead, 20.0 * ORBIT_UNIT));
            flight.player.frame = Frame::default().facing(ahead);
        }
        flight
    }

    /// Whether nothing in a saved flight points to what is not there.
    pub fn is_valid(&self) -> bool {
        let body = |body: usize| body < self.bodies.len();
        let target = |target: Option<Target>| !matches!(target, Some(Target::Body(i)) if !body(i));
        let clan = |clan: u8| usize::from(clan) < CLANS;
        self.random.is_valid()
            && self.player.is_valid()
            && target(self.player.target)
            && target(self.player.course)
            && self.player.planet.is_none_or(body)
            && self.ships.values().all(|ship| {
                ship.class < CLASSES.len()
                    && clan(ship.clan)
                    && body(ship.home)
                    && target(ship.target)
            })
            && self.shots.iter().all(|shot| shot.kind < GUN_POWER.len())
            && self.missiles.iter().all(|missile| missile.kind < MISSILES.len())
            && self.capsules.iter().all(|capsule| capsule.item < ITEMS)
    }

    /// Comes into a system, far above its planets.
    pub fn enter(&mut self, map: &mut StarMap, system: usize) {
        self.system = system;
        self.bodies = bodies(map, system);
        self.ships.clear();
        self.shots.clear();
        self.missiles.clear();
        self.mines.clear();
        self.capsules.clear();
        let place = [500.0 * ORBIT_UNIT; 3];
        self.player.position = place;
        self.player.frame = Frame::default().facing(unit(scale(place, -1.0)));
        (self.player.target, self.player.course, self.player.planet) = (None, None, None);
        self.populate(map);
    }

    fn populate(&mut self, map: &StarMap) {
        let planets: Vec<_> = (0..self.bodies.len())
            .filter_map(|body| match self.bodies[body].kind {
                BodyKind::Planet(planet) => Some((body, planet)),
                _ => None,
            })
            .collect();
        for &(body, planet) in &planets {
            // They belong to whoever has the planet.
            let clan = map.planets[planet].clan;
            match map.planets[planet].governor {
                EMPTY => self.launch(body, usize::from(EMPTY), clan, Role::Orbiter, 0),
                class => self.launch(body, usize::from(class), clan, Role::Transport, 0),
            }
        }
        let system = &map.systems[self.system];
        let fighters: Vec<_> = system.clans.iter().filter(|&&clan| clan < 6).copied().collect();
        if planets.is_empty() || fighters.is_empty() {
            return;
        }
        for (i, &(body, _)) in (0..system.pirates).zip(planets.iter().cycle()) {
            let class = fighters[self.random.below(fighters.len())];
            self.launch(body, usize::from(class), PIRATES, Role::Pirate, i);
        }
    }

    /// Puts a ship near a body, some places aside from others.
    fn launch(&mut self, home: usize, class: usize, clan: u8, role: Role, aside: u8) {
        let body = &self.bodies[home];
        let (near, own_radius) = (body.position, body.radius);
        let row = f64::from(aside) * 1000.0;
        let above = 1000.0 + f64::from(self.random.below_f32(1000));
        let (offset, target, maneuver) = match role {
            Role::Guard | Role::Drone => ([row, -above, own_radius + 1000.0], None, Maneuver::Free),
            Role::Transport | Role::Pirate => {
                let target = self.other_planet(home).map(Target::Body);
                ([row, -above, -own_radius - 1000.0], target, Maneuver::Free)
            }
            Role::Orbiter => ([-10.0, -5.0, -own_radius - 500.0], None, Maneuver::Orbit),
        };
        let mut cargo = [0; ITEMS];
        cargo[EMBRYO] = u32::from(self.random.below_u8(3)) + 1;
        let class_data = &CLASSES[class];
        let ship = Ship {
            class,
            clan,
            role,
            attacking: false,
            is_from_meeting: false,
            position: add(near, offset),
            frame: Frame::default(),
            speed: if role == Role::Guard { 0 } else { class_data.cruise },
            target,
            home,
            hull: class_data.hull,
            damage: 0,
            maneuver,
            ready: self.tick,
            orbit: length(offset),
            cargo,
        };
        self.add_ship(ship);
    }

    pub(crate) fn add_ship(&mut self, ship: Ship) -> ShipId {
        let id = self.next_ship;
        self.next_ship += 1;
        self.ships.insert(id, ship);
        id
    }

    fn other_planet(&mut self, home: usize) -> Option<usize> {
        let others: Vec<_> = (0..self.bodies.len())
            .filter(|&i| i != home && matches!(self.bodies[i].kind, BodyKind::Planet(_)))
            .collect();
        (!others.is_empty()).then(|| others[self.random.below(others.len())])
    }

    pub fn place(&self, target: Target) -> Option<Vector> {
        match target {
            Target::Player => Some(self.player.position),
            Target::Ship(id) => self.ships.get(&id).map(|ship| ship.position),
            Target::Body(body) => self.bodies.get(body).map(|body| body.position),
        }
    }

    pub fn advance(&mut self, map: &mut StarMap, controls: &Controls) {
        self.tick += 1;
        if self.tick.is_multiple_of(TICKS_PER_SECOND) {
            self.time += 1;
        }
        self.steer_player(controls);
        self.call_guards(map);
        self.move_ships();
        self.move_shots();
        self.move_missiles();
        self.meet_mines();
        self.collect_capsules();
        self.meet_ships(controls.dock);
        self.meet_bodies(map.systems[self.system].special > 0);
        if self.tick.is_multiple_of(REPAIR_TIME) {
            for ship in self.ships.values_mut() {
                if ship.damage & damage::REPAIR == 0 && ship.hull < CLASSES[ship.class].hull {
                    ship.hull += 1;
                }
            }
        }
        if self.player.is_dead() && !self.events.contains(&Event::Died) {
            self.events.push(Event::Died);
        }
    }

    fn call_guards(&mut self, map: &mut StarMap) {
        for body in 0..self.bodies.len() {
            let BodyKind::Planet(number) = self.bodies[body].kind else { continue };
            let planet = &mut map.planets[number];
            let near = distance(self.bodies[body].position, self.player.position) < GUARDED;
            if !near || planet.guards < 1.0 || planet.clan >= 7 {
                continue;
            }
            let mut called = 0;
            while called < MAX_GUARDS && planet.guards >= 1.0 {
                planet.guards -= 1.0;
                self.launch(body, usize::from(planet.clan), planet.clan, Role::Guard, called);
                called += 1;
            }
        }
    }

    fn move_ships(&mut self) {
        let ids: Vec<_> = self.ships.keys().copied().collect();
        for id in ids {
            let Some(mut ship) = self.ships.remove(&id) else { continue };
            let keep = pilot::fly(self, id, &mut ship);
            if keep {
                self.ships.insert(id, ship);
            } else {
                self.forget(id);
            }
        }
    }

    /// Comes to its goal; returns whether the ship is still there.
    pub(crate) fn arrive(&mut self, id: ShipId, ship: &mut Ship, body: usize) -> bool {
        match ship.role {
            Role::Guard => return false,
            Role::Transport | Role::Pirate => {
                self.events.push(Event::Visit(id, body));
                ship.target = self.other_planet(body).map(Target::Body);
            }
            Role::Orbiter | Role::Drone => {}
        }
        true
    }

    /// Nobody can follow or attack a ship that is gone.
    pub(crate) fn forget(&mut self, id: ShipId) {
        let gone = Some(Target::Ship(id));
        for target in [&mut self.player.target, &mut self.player.course] {
            target.take_if(|target| Some(*target) == gone);
        }
        let relations = self.relations;
        // In a meeting, they go on with the others (`433850`).
        let next = |pirates: bool| {
            let mut others = self
                .ships
                .iter()
                .filter(|(_, ship)| ship.is_from_meeting && pirates == (ship.role == Role::Pirate));
            others.next().map(|(&id, _)| Target::Ship(id))
        };
        let (pirate, victim) = (next(true), next(false));
        for ship in self.ships.values_mut().filter(|ship| ship.target == gone) {
            let next = if ship.role == Role::Pirate { victim } else { pirate };
            if ship.attacking && ship.role != Role::Drone && next.is_some() {
                ship.target = next;
            } else {
                pilot::lose_target(ship, relations[usize::from(ship.clan)] < HATE);
            }
        }
        for missile in self.missiles.iter_mut().filter(|missile| missile.target == gone) {
            missile.target = None;
        }
    }

    fn move_shots(&mut self) {
        let shots = std::mem::take(&mut self.shots);
        for mut shot in shots {
            let hit = match shot.owner {
                Owner::Ship(_)
                    if passes(shot.position, shot.step, self.player.position) < REACH =>
                {
                    self.hurt_player(GUN_POWER[shot.kind]);
                    true
                }
                _ => match self.struck(shot.owner, shot.position, shot.step) {
                    Some(id) => {
                        self.events.push(Event::Spark(shot.position));
                        self.hurt_ship(id, GUN_POWER[shot.kind], Some(shot.owner));
                        true
                    }
                    None => false,
                },
            };
            shot.position = add(shot.position, shot.step);
            if !hit && shot.end > self.tick {
                self.shots.push(shot);
            }
        }
    }

    /// The first ship on a way, if it is not whoever shot. Shots of ships reach
    /// farther than those of the player, but only where they are after each
    /// tick (`42ce46`).
    fn struck(&self, owner: Owner, from: Vector, step: Vector) -> Option<ShipId> {
        let hits = self.ships.iter().filter(|&(&id, ship)| {
            let size = CLASSES[ship.class].size;
            match owner {
                Owner::Player => passes(from, step, ship.position) < size * 0.6,
                Owner::Ship(owner) => {
                    let way = subtract(add(from, step), ship.position);
                    owner != id && across_corners(way) < size * 1.5
                }
            }
        });
        hits.map(|(&id, ship)| (id, distance(from, ship.position)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    fn move_missiles(&mut self) {
        let missiles = std::mem::take(&mut self.missiles);
        for mut missile in missiles {
            let step = scale(missile.ahead, missile.speed.into());
            let power = MISSILES[missile.kind].power;
            let mine = self.mines.iter().position(|&mine| {
                missile.owner != Owner::Player && passes(missile.position, step, mine) < REACH
            });
            let hit = if let Some(mine) = mine {
                self.mines.swap_remove(mine);
                true
            } else if missile.owner != Owner::Player
                && passes(missile.position, step, self.player.position) < REACH
            {
                self.hurt_player(power);
                true
            } else if let Some(id) = self.struck(missile.owner, missile.position, step) {
                self.hurt_ship(id, power, Some(missile.owner));
                true
            } else {
                false
            };
            if hit || missile.end <= self.tick {
                self.events.push(Event::Explosion(missile.position, 40.0, 0));
                continue;
            }
            missile.position = add(missile.position, step);
            if let Some(place) = missile.target.and_then(|target| self.place(target)) {
                let goal = unit(subtract(place, missile.position));
                missile.ahead = turn(missile.ahead, goal, MISSILE_TURN);
            }
            self.missiles.push(missile);
        }
    }

    fn meet_mines(&mut self) {
        for i in (0..self.mines.len()).rev() {
            let mine = self.mines[i];
            let near = |ship: &Ship| distance(ship.position, mine) < CLASSES[ship.class].size * 1.5;
            let Some(id) = self.ships.iter().find(|(_, ship)| near(ship)).map(|(&id, _)| id) else {
                continue;
            };
            self.mines.swap_remove(i);
            self.events.push(Event::Explosion(mine, 40.0, 0));
            self.hurt_ship(id, MINE_POWER, None);
        }
    }

    fn collect_capsules(&mut self) {
        let capsules = std::mem::take(&mut self.capsules);
        for mut capsule in capsules {
            let away = distance(capsule.position, self.player.position);
            // The player flies past it within a tick.
            if away < REACH + f64::from(self.player.speed.abs()) {
                let taken = self.player.stow(capsule.item, capsule.count);
                self.events.push(if taken > 0 {
                    Event::PickedUp(capsule.item, taken)
                } else {
                    Event::NoRoom(capsule.item)
                });
                continue;
            }
            let way = subtract(capsule.goal, capsule.position);
            if length(way) > 1.0 {
                capsule.position = add(capsule.position, unit(way));
                self.capsules.push(capsule);
            }
        }
    }

    fn hurt_player(&mut self, power: i32) {
        self.events.push(Event::Hit);
        self.player.hurt(power, &mut self.random);
    }

    /// Something hits a ship. Whoever shot makes an enemy.
    pub fn hurt_ship(&mut self, id: ShipId, power: i32, by: Option<Owner>) {
        // Those who are aimed at shoot back (`42d16c`), others do not mind.
        let is_aimed_at = by.is_some_and(|by| match by {
            Owner::Ship(shooter) => {
                self.ships.get(&shooter).is_some_and(|ship| ship.target == Some(Target::Ship(id)))
            }
            Owner::Player => false,
        });
        let Some(ship) = self.ships.get_mut(&id) else { return };
        ship.hull -= power;
        match by {
            Some(Owner::Player) if ship.role != Role::Drone => {
                let relation = &mut self.relations[usize::from(ship.clan)];
                *relation -= 3;
                if *relation < HATE {
                    ship.attacking = true;
                    ship.target = Some(Target::Player);
                }
                self.events.push(Event::Protest(id));
            }
            Some(Owner::Ship(shooter)) if is_aimed_at => {
                ship.attacking = true;
                ship.target = Some(Target::Ship(shooter));
                if ship.speed == 0 {
                    ship.speed = CLASSES[ship.class].cruise;
                }
            }
            _ => {}
        }
        let below = (-ship.hull).min(power);
        for _ in 0..below {
            // The first thing from there on that still works.
            let start = self.random.below(8);
            let bits = (0..8).map(|i| 1_u8 << ((start + i) % 8));
            let working = bits.into_iter().find(|bit| ship.damage & bit == 0);
            ship.damage |= working.unwrap_or(damage::REACTOR);
        }
        if ship.damage & damage::REACTOR != 0 {
            self.explode(id);
            return;
        }
        if ship.damage & (damage::CREW | damage::ENGINE) != 0 {
            ship.maneuver =
                if ship.role == Role::Drone { Maneuver::Return } else { Maneuver::Drift };
            ship.speed = CLASSES[ship.class].cruise;
        }
        if ship.damage & damage::CREW != 0 {
            ship.cargo[CORPSE] += std::mem::take(&mut ship.cargo[EMBRYO]);
        }
    }

    fn explode(&mut self, id: ShipId) {
        let Some(ship) = self.ships.remove(&id) else { return };
        let size = CLASSES[ship.class].size;
        self.events.push(Event::Explosion(ship.position, size * 4.0, 25));
        for item in 0..ITEMS {
            // Robots do not survive, and fuel burns.
            let kind = if item == EMBRYO { CORPSE } else { item };
            if ship.cargo[item] > 0 && item != FUEL {
                let goal = [(); 3].map(|()| f64::from(self.random.below_f32(20_000)) - 10_000.0);
                self.capsules.push(Capsule {
                    item: kind,
                    count: ship.cargo[item],
                    position: ship.position,
                    goal: add(ship.position, goal),
                });
            }
        }
        self.forget(id);
    }

    /// Crashes into ships or docks to them.
    fn meet_ships(&mut self, dock: bool) {
        let near = self.ships.iter().find(|(_, ship)| {
            distance(ship.position, self.player.position) < CLASSES[ship.class].size * 1.1
                && ship.role != Role::Drone
        });
        let Some((&id, ship)) = near else { return };
        let away = unit(subtract(self.player.position, ship.position));
        let (hull, clan, size) =
            (ship.hull.max(1), usize::from(ship.clan), CLASSES[ship.class].size);
        let speeds = subtract(
            scale(self.player.frame.ahead, self.player.speed.into()),
            scale(ship.frame.ahead, ship.speed.into()),
        );
        if length(speeds) >= f64::from(CRASH_SPEED) {
            self.events.push(Event::Crash);
            self.player.hurt(hull, &mut self.random);
            self.relations[clan] -= 5;
            self.explode(id);
        } else if dock {
            self.player.speed = 0;
            self.player.throttle = 0;
            self.events.push(Event::Docked(id));
        } else {
            // Not through each other.
            self.player.position =
                add(self.place(Target::Ship(id)).unwrap_or_default(), scale(away, size * 1.1));
            self.events.push(Event::MayDock(id));
        }
    }

    /// Nobody lands on a planet with a shield without the thing that opens it
    /// (`42c668`).
    fn meet_bodies(&mut self, is_shielded: bool) {
        for (i, body) in self.bodies.iter().enumerate() {
            let away = subtract(body.position, self.player.position);
            let ahead = crate::vector::dot(away, self.player.frame.ahead) > 0.0;
            match body.kind {
                BodyKind::Star if length(away) < body.radius => {
                    self.player.destroy();
                    return;
                }
                BodyKind::Star => {}
                _ if ahead && length(away) < body.radius * LANDING => {
                    if is_shielded && self.player.items[PENETRATOR] == 0 {
                        // Back where it came from.
                        let frame = &mut self.player.frame;
                        frame.right = scale(frame.right, -1.0);
                        frame.ahead = scale(frame.ahead, -1.0);
                        let step = scale(frame.ahead, body.radius * 1.1);
                        self.player.position = add(self.player.position, step);
                        self.player.stop_autopilot();
                        self.events.push(Event::Shielded);
                        return;
                    }
                    self.events.push(Event::Landed(i));
                    self.player.throttle = 0;
                    self.player.speed = 0;
                    self.player.autopilot = false;
                    return;
                }
                _ => {}
            }
        }
    }

    /// Beside a ship again.
    pub(crate) fn undock(&mut self, id: ShipId) {
        if let Some(ship) = self.ships.get(&id) {
            let away = unit(subtract(self.player.position, ship.position));
            let size = CLASSES[ship.class].size;
            self.player.position = add(ship.position, scale(away, size * 2.0));
            self.player.frame = self.player.frame.facing(away);
        }
    }

    /// The planets break to pieces.
    pub(crate) fn lose_planets(&mut self) {
        for body in self.bodies.iter().skip(1) {
            self.events.push(Event::Explosion(body.position, body.radius * 1.5, 25));
        }
        self.bodies.retain(|body| body.kind == BodyKind::Star);
        // Nobody has a home here any more.
        self.ships.clear();
        (self.player.target, self.player.course, self.player.planet) = (None, None, None);
    }

    /// Back in space, facing away from a body.
    pub fn take_off(&mut self, body: usize) {
        let Some(body) = self.bodies.get(body) else { return };
        let up = unit(subtract(self.player.position, body.position));
        self.player.position = add(body.position, scale(up, body.radius * 2.0));
        self.player.frame = self.player.frame.facing(up);
        self.player.speed = 1;
        self.player.throttle = self.player.cruise();
    }

    pub(crate) fn fire_missile(
        &mut self,
        owner: Owner,
        kind: usize,
        target: Option<Target>,
        from: (Vector, Vector, i32),
    ) {
        let (position, ahead, speed) = from;
        let missile = &MISSILES[kind];
        self.events.push(Event::Missile(position));
        self.missiles.push(Missile {
            kind,
            owner,
            target,
            position,
            ahead,
            speed: missile.speed + speed.max(0),
            end: self.tick + missile.life,
        });
    }

    pub(crate) fn shoot(
        &mut self,
        owner: Owner,
        kind: usize,
        from: Vector,
        ahead: Vector,
        speed: i32,
    ) {
        self.shots.push(Shot {
            kind,
            owner,
            position: from,
            step: scale(ahead, f64::from(speed + SHOT_SPEED)),
            end: self.tick + SHOT_LIFE,
        });
    }

    /// Where to shoot to hit the target of the player, which moves on
    /// meanwhile. Needs a working gun and computer.
    pub fn aim(&self) -> Option<Vector> {
        let player = &self.player;
        let Some(Target::Ship(id)) = player.target else { return None };
        let ship = self.ships.get(&id)?;
        let away = distance(ship.position, player.position);
        let works = |system: usize| player.systems[system] > FAILING;
        let can_aim = away <= AIM_DISTANCE && works(system::GUN) && works(system::COMPUTER);
        let ticks = away / f64::from((player.speed + SHOT_SPEED).max(1));
        can_aim.then(|| add(ship.position, scale(ship.frame.ahead, f64::from(ship.speed) * ticks)))
    }

    /// Sends a drone against the marked ship, unless that is too near (`403862`).
    pub fn launch_drone(&mut self) {
        let target = match self.player.target {
            Some(Target::Ship(id)) => self.ships.get(&id),
            _ => None,
        };
        let is_far = |ship: &Ship| distance(ship.position, self.player.position) >= DRONE_ROOM;
        if !target.is_some_and(is_far) {
            return;
        }
        let Some(kind) = self.player.take_drone() else { return };
        let class = FIRST_DRONE + kind;
        let frame = self.player.frame;
        let ship = Ship {
            class,
            clan: PARKAN,
            role: Role::Drone,
            attacking: true,
            is_from_meeting: false,
            position: add(self.player.position, scale(frame.down, 60.0)),
            frame,
            speed: CLASSES[class].cruise,
            target: self.player.target,
            home: 0,
            hull: CLASSES[class].hull,
            damage: 0,
            maneuver: Maneuver::Free,
            ready: self.tick,
            orbit: 0.0,
            cargo: [0; ITEMS],
        };
        self.add_ship(ship);
    }

    /// Calls the drone back that is the target (`403867`), or all of them.
    pub fn recall_drones(&mut self) {
        let is_drone = |ship: &Ship| ship.role == Role::Drone;
        let marked = match self.player.target {
            Some(Target::Ship(id)) if self.ships.get(&id).is_some_and(is_drone) => Some(id),
            _ => None,
        };
        let drones = self.ships.iter_mut().filter(|(_, ship)| is_drone(ship));
        for (_, ship) in drones.filter(|&(&id, _)| marked.is_none_or(|marked| marked == id)) {
            ship.maneuver = Maneuver::Return;
            ship.attacking = false;
            ship.target = Some(Target::Player);
        }
    }
}

fn bodies(map: &StarMap, number: usize) -> Vec<Body> {
    let system = &map.systems[number];
    let star = |size: f32, position| Body {
        kind: BodyKind::Star,
        picture: system.class % 10,
        radius: size.into(),
        position,
    };
    let mut bodies = vec![star(system.size, [0.0; 3])];
    // Giants have a companion.
    if (11..80).contains(&system.class) {
        let smaller = system.size * 2.0 / 3.0;
        let away = f64::from(system.size + smaller) * 5.0;
        bodies.push(Body {
            picture: system.class / 10,
            ..star(smaller, [away * 0.6, away * 0.4, away * 0.7])
        });
    }
    let place = |position: [i32; 3]| scale(position.map(f64::from), ORBIT_UNIT);
    for number in system.planets.clone() {
        let planet = &map.planets[number];
        let position = place(planet.position);
        bodies.push(Body {
            kind: BodyKind::Planet(number),
            picture: planet.picture,
            radius: planet.radius.into(),
            position,
        });
        bodies.extend(planet.satellites.clone().map(|number| {
            let moon = &map.satellites[number];
            Body {
                kind: BodyKind::Satellite(number),
                picture: moon.picture,
                radius: moon.radius.into(),
                position: add(position, place(moon.position)),
            }
        }));
    }
    bodies
}

const _: () = assert!(ORBITER == EMPTY as usize, "who governs tells the class of the ship");
