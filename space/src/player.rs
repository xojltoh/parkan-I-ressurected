//! The player's ship: energy, damage, weapons and what it carries.

use crate::class::{self, CLASSES, Class, GUN_POWER, STEALTHY};
use crate::flight::{BodyKind, EMBRYO, Event, FUEL, Flight, ITEMS, Owner, Ship, ShipId, Target};
use crate::random::Random;
use crate::vector::{
    Frame, Vector, across, add, distance, dot, length, passes, scale, subtract, unit,
};
use serde::{Deserialize, Serialize};

pub const SYSTEMS: usize = 8;
/// What a system is worth when it is whole.
pub const WHOLE: i32 = 15;
/// Systems at or below do not work well, and only a plant repairs them.
pub const FAILING: i32 = 3;
const WORN: i32 = 5;
pub const MAX_DRONES: u32 = 6;

/// Numbers of systems.
pub mod system {
    pub const SHIELD: usize = 0;
    pub const GUN: usize = 1;
    pub const RADAR: usize = 2;
    pub const ENGINE: usize = 3;
    pub const LIFE: usize = 4;
    pub const HULL: usize = 5;
    pub const GYRO: usize = 6;
    pub const COMPUTER: usize = 7;
}

// Items.
const FIRST_DRONE: usize = 2;
const DRONES: usize = 4;
const RECOVERY_UNIT: usize = 14;
const POWER_GENERATOR: usize = 16;
const NUCLEAR_GUN: usize = 17;
const PROTON_GUN: usize = 19;
const LASER_GUN: usize = 22;
const SUPER_RADAR: usize = 23;
const LASER: usize = 3;
const MISSILE_ITEMS: [usize; 2] = [0, 1];

/// Energy one shot takes.
const SHOT_ENERGY: i32 = 5;
const MISSILE_PAUSE: u64 = 40;
const MINE_PAUSE: u64 = 30;
/// How much of the reserve for the boost each tick takes, and gives back
/// (`43131c`).
const BOOST_TAKES: f64 = 0.001;
const BOOST_RESTS: f64 = 0.005;
/// A quarter turn has this many steps, and ships turn up to twelve per tick.
const TURN_STEP: f64 = 1.570_75 / 640.0;
const FASTEST_TURN: f64 = 12.0;
/// With the autopilot, which also lets the time pass faster.
const AUTOPILOT_SPEED: i32 = 4000;
const AUTOPILOT_TURN: f64 = 0.06;
/// How far from a ship the autopilot stops.
const NEAR_SHIP: f64 = 3000.0;
/// How far from the middle of a body the autopilot stops, in radii.
const STOP: f64 = 4.0;
/// How far from the middle of a star it passes, in radii.
const DETOUR: f64 = 1.5;

#[allow(clippy::struct_excessive_bools, reason = "each is a key")]
#[derive(Clone, Copy, Debug, Default)]
pub struct Controls {
    /// To the right, down and clockwise, from -1 to 1.
    pub turn: Vector,
    pub faster: i32,
    pub boost: bool,
    pub fire: bool,
    pub missile: bool,
    pub mine: bool,
    pub dock: bool,
}

/// How energy is shared out: shield, gun, radar, engine.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Shares(pub [u8; 4]);

#[derive(Clone, Deserialize, Serialize)]
pub struct Player {
    pub position: Vector,
    pub frame: Frame,
    pub speed: i32,
    /// The speed wanted.
    pub throttle: i32,
    pub shield: i32,
    pub systems: [i32; SYSTEMS],
    pub shares: Shares,
    /// Energy ready for the gun.
    pub charge: i32,
    pub items: [u32; ITEMS],
    pub missile: usize,
    pub target: Option<Target>,
    pub autopilot: bool,
    /// Where the autopilot goes, whatever is the target meanwhile.
    #[serde(default)]
    pub course: Option<Target>,
    /// The body that was chosen last in this system.
    #[serde(default)]
    pub planet: Option<usize>,
    /// How much faster than cruising the boost is, from 0 to 1.
    #[serde(default = "full_reserve")]
    reserve: f64,
    #[serde(default)]
    is_boosted: bool,
    spin: Vector,
    next_shot: u64,
    next_missile: u64,
    next_mine: u64,
    next_charge: u64,
    next_shield: u64,
    next_repair: [u64; SYSTEMS],
}

fn full_reserve() -> f64 {
    1.0
}

/// Which ship to choose as the target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Choice {
    /// The one nearest to the middle of the window.
    Ahead,
    Next,
    Previous,
}

impl Player {
    pub fn stop_autopilot(&mut self) {
        (self.autopilot, self.course) = (false, None);
    }

    pub fn can_shoot(&self, tick: u64) -> bool {
        self.next_shot <= tick && self.systems[system::GUN] > FAILING && self.charge >= SHOT_ENERGY
    }

    pub fn can_launch(&self, tick: u64) -> bool {
        self.next_missile <= tick && self.has(MISSILE_ITEMS[self.missile]) && self.target.is_some()
    }
}

impl Default for Player {
    fn default() -> Self {
        let mut items = [0; ITEMS];
        for (item, count) in [(0, 4), (1, 4), (FIRST_DRONE, 1), (EMBRYO, 2), (FUEL, 250)] {
            items[item] = count;
        }
        Self {
            position: [0.0; 3],
            frame: Frame::default(),
            speed: 0,
            throttle: 0,
            shield: 5,
            systems: [WHOLE; SYSTEMS],
            shares: Shares([1; 4]),
            charge: 0,
            items,
            missile: 0,
            target: None,
            autopilot: false,
            course: None,
            planet: None,
            reserve: full_reserve(),
            is_boosted: false,
            spin: [0.0; 3],
            next_shot: 0,
            next_missile: 0,
            next_mine: 0,
            next_charge: 0,
            next_shield: 0,
            next_repair: [0; SYSTEMS],
        }
    }
}

impl Player {
    pub(crate) fn is_valid(&self) -> bool {
        self.missile < MISSILE_ITEMS.len()
            && (0.0..=1.0).contains(&self.reserve)
            && self.systems.iter().all(|value| *value <= WHOLE)
    }

    pub fn is_dead(&self) -> bool {
        self.systems[system::HULL] <= 0 || self.systems[system::LIFE] <= 0
    }

    fn has(&self, item: usize) -> bool {
        self.items[item] > 0
    }

    /// Energy for each of shield, gun, radar and engine.
    pub fn energy(&self) -> [i32; 4] {
        let whole = if self.has(POWER_GENERATOR) { 40 } else { 20 };
        let parts: i32 = self.shares.0.iter().map(|&share| i32::from(share)).sum();
        self.shares.0.map(|share| whole / parts.max(1) * i32::from(share))
    }

    pub fn most_shield(&self) -> i32 {
        self.energy()[0]
    }

    fn pace(&self, whole: f64) -> i32 {
        let energy = f64::from(self.energy()[3]);
        let part = (energy / 40.0).midpoint(1.0);
        let failing = self.systems[system::ENGINE] <= FAILING;
        whole_number(whole * part * if failing { 0.5 } else { 1.0 })
    }

    pub fn cruise(&self) -> i32 {
        self.pace(15.0)
    }

    pub fn fastest(&self) -> i32 {
        self.pace(30.0)
    }

    /// The boost gets weaker while it is on. After it the ship goes on as fast
    /// as it can without (`403470`).
    fn wanted_speed(&mut self, controls: &Controls) -> i32 {
        let cruise = self.cruise();
        let was_boosted = std::mem::replace(&mut self.is_boosted, controls.boost);
        if controls.boost {
            self.reserve = (self.reserve - BOOST_TAKES).max(0.0);
            return cruise + whole_number(f64::from(self.fastest() - cruise) * self.reserve);
        }
        self.reserve = (self.reserve + BOOST_RESTS).min(1.0);
        let throttle = if was_boosted { cruise } else { self.throttle };
        self.throttle = (throttle + controls.faster).clamp(-cruise, cruise);
        self.throttle
    }

    /// How far ships are seen and heard.
    pub fn radar(&self) -> f64 {
        f64::from(self.energy()[2]) * 600.0 + 8000.0
    }

    pub fn gun(&self) -> usize {
        [(LASER_GUN, LASER), (PROTON_GUN, 2), (NUCLEAR_GUN, 1)]
            .into_iter()
            .find_map(|(item, gun)| self.has(item).then_some(gun))
            .unwrap_or(0)
    }

    pub fn drones(&self) -> u32 {
        self.items[FIRST_DRONE..FIRST_DRONE + DRONES].iter().sum()
    }

    /// The classes of the drones in the hold.
    pub fn drones_held(&self) -> impl Iterator<Item = &'static Class> {
        let counts = self.items[FIRST_DRONE..FIRST_DRONE + DRONES].iter();
        counts
            .zip(&CLASSES[class::FIRST_DRONE..])
            .flat_map(|(&count, class)| (0..count).map(move |_| class))
    }

    /// Takes the simplest drone out of the hold.
    pub(crate) fn take_drone(&mut self) -> Option<usize> {
        let kind = (0..DRONES).find(|kind| self.has(FIRST_DRONE + kind))?;
        self.items[FIRST_DRONE + kind] -= 1;
        Some(kind)
    }

    /// Puts things into the hold; returns how many there was room for.
    pub fn stow(&mut self, item: usize, count: u32) -> u32 {
        let count = if (FIRST_DRONE..FIRST_DRONE + DRONES).contains(&item) {
            count.min(MAX_DRONES.saturating_sub(self.drones()))
        } else {
            count
        };
        self.items[item] += count;
        count
    }

    pub(crate) fn destroy(&mut self) {
        self.systems[system::HULL] = 0;
    }

    /// The shield takes what it can, then one system after another.
    pub(crate) fn hurt(&mut self, power: i32, random: &mut Random) {
        self.shield -= power;
        let mut left = -self.shield.min(0);
        self.shield = self.shield.max(0);
        let mut index = random.below(SYSTEMS);
        for _ in 0..SYSTEMS {
            let taken = left.min(self.systems[index]);
            self.systems[index] -= taken;
            left -= taken;
            index = (index + 1) % SYSTEMS;
        }
    }

    fn recharge(&mut self, tick: u64) {
        let [shield, gun, ..] = self.energy();
        let pause = |energy: i32, work: u64, most: u64| {
            u64::try_from(energy).ok().and_then(|e| work.checked_div(e)).unwrap_or(most).min(most)
        };
        self.charge = self.charge.min(gun);
        self.shield = self.shield.min(shield);
        if self.next_charge <= tick {
            self.charge = (self.charge + 1).min(gun);
            self.next_charge = tick + pause(gun, 160, 15);
        }
        if self.next_shield <= tick {
            if self.systems[system::SHIELD] > FAILING {
                self.shield = (self.shield + 1).min(shield);
            }
            self.next_shield = tick + pause(shield, 800, 100);
        }
    }

    /// The recovery unit works most on what is worn most.
    fn repair(&mut self, tick: u64) {
        let worn: i32 = self.systems.iter().map(|value| WHOLE - value).sum();
        if !self.has(RECOVERY_UNIT) || worn == 0 {
            return;
        }
        for (value, next) in self.systems.iter_mut().zip(&mut self.next_repair) {
            let share = u64::try_from((WHOLE - *value) * 48 / worn.max(48)).unwrap_or(0);
            let Some(pause) = 200_u64.checked_div(share) else {
                continue;
            };
            if *next <= tick {
                if *value > WORN {
                    *value += 1;
                }
                *next = tick + pause + 100;
            }
        }
    }
}

#[allow(clippy::cast_possible_truncation, reason = "speeds are small")]
pub(crate) fn whole_number(value: f64) -> i32 {
    value as i32
}

impl Flight {
    pub(crate) fn steer_player(&mut self, controls: &Controls) {
        let tick = self.tick;
        self.player.recharge(tick);
        self.player.repair(tick);
        if self.player.is_dead() {
            return;
        }
        if self.player.autopilot {
            self.follow_autopilot();
            self.fight(controls);
            return;
        }
        let player = &mut self.player;
        for (spin, turn) in player.spin.iter_mut().zip(controls.turn) {
            // It takes half a second to turn as fast as possible.
            let goal = turn.clamp(-1.0, 1.0) * FASTEST_TURN;
            *spin += (goal - *spin).clamp(-1.0, 1.0);
        }
        player.frame = player.frame.turned(scale(player.spin, TURN_STEP));
        let goal = player.wanted_speed(controls);
        player.speed += (goal - player.speed).clamp(-1, 1);
        player.position = add(player.position, scale(player.frame.ahead, player.speed.into()));
        self.fight(controls);
    }

    /// The autopilot does not keep anybody from shooting (`426590`).
    fn fight(&mut self, controls: &Controls) {
        let tick = self.tick;
        if controls.fire {
            self.fire_gun();
        }
        if controls.missile {
            self.launch_missile();
        }
        if controls.mine && self.player.next_mine <= tick {
            self.player.next_mine = tick + MINE_PAUSE;
            let behind = scale(self.player.frame.ahead, -40.0);
            self.mines.push(add(self.player.position, behind));
            self.events.push(Event::MineLaid);
        }
    }

    /// To the marked planet (`403bd0`), or to the target if there is none.
    /// Returns whether there is one of them.
    pub fn start_autopilot(&mut self) -> bool {
        let player = &mut self.player;
        player.course = player.planet.map(Target::Body).or(player.target);
        player.autopilot = player.course.is_some();
        player.autopilot
    }

    fn follow_autopilot(&mut self) {
        let goal = self.player.course.or(self.player.target).and_then(|target| {
            let radius = match target {
                Target::Body(body) => self.bodies.get(body)?.radius * STOP,
                _ => NEAR_SHIP,
            };
            Some((self.place(target)?, radius))
        });
        let Some((place, radius)) = goal else {
            self.player.stop_autopilot();
            return;
        };
        let way = subtract(place, self.player.position);
        let left = length(way) - radius;
        let goal = self.around_stars(way);
        let player = &mut self.player;
        let ahead = crate::vector::turn(player.frame.ahead, goal, AUTOPILOT_TURN);
        player.frame = player.frame.facing(ahead);
        if left <= 0.0 {
            player.stop_autopilot();
            player.throttle = player.cruise();
            player.speed = player.throttle;
        } else if dot(ahead, goal) > 0.999 {
            let step = left.min(AUTOPILOT_SPEED.into());
            player.position = add(player.position, scale(goal, step.max(1.0)));
            // As long as it would take at full speed.
            let seconds = step / f64::from(player.fastest().max(1)) / 25.0;
            self.time += u64::from(whole_number(seconds.max(0.0)).unsigned_abs()) + 1;
        }
    }

    /// The direction to fly for a way that may lead through a star.
    fn around_stars(&self, way: Vector) -> Vector {
        let from = self.player.position;
        let in_the_way = self.bodies.iter().find(|body| {
            // A little less than the detour, which would else be in its own way.
            let near = body.radius * DETOUR * 0.95;
            body.kind == BodyKind::Star
                && passes(from, way, body.position) < near
                // The star is not where the way ends.
                && distance(add(from, way), body.position) > near
        });
        let Some(star) = in_the_way else { return unit(way) };
        let to_star = subtract(star.position, from);
        let ahead = unit(to_star);
        let mut side = across(way, ahead);
        if length(side) < 1.0 {
            // Straight behind the star any side will do, but always the same.
            side =
                across(if ahead[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }, ahead);
        }
        let turn = (star.radius * DETOUR / length(to_star).max(1.0)).min(1.0);
        add(scale(ahead, (1.0 - turn * turn).sqrt()), scale(unit(side), turn))
    }

    fn fire_gun(&mut self) {
        let player = &mut self.player;
        if !player.can_shoot(self.tick) {
            return;
        }
        player.charge -= SHOT_ENERGY;
        let missing = 1.0 - f64::from(player.charge) / 40.0;
        player.next_shot = self.tick + 2 + u64::from(whole_number(missing * 13.0).unsigned_abs());
        let gun = player.gun().min(GUN_POWER.len() - 1);
        let (frame, position, speed) = (player.frame, player.position, player.speed);
        let (rows, aside) = if gun == LASER { (5, 35.0) } else { (1, 14.0) };
        for row in 0..rows {
            let start = add(position, scale(frame.ahead, f64::from(row) * 25.0));
            for side in [aside, -aside] {
                let from = add(start, scale(frame.right, side));
                // Both meet far ahead.
                let goal = add(position, scale(frame.ahead, 3000.0));
                let speed = if gun == LASER { 100 } else { speed.max(0) };
                self.shoot(Owner::Player, gun, from, unit(subtract(goal, from)), speed);
            }
        }
        self.events.push(Event::Gun(position));
    }

    fn launch_missile(&mut self) {
        let player = &mut self.player;
        let item = MISSILE_ITEMS[player.missile];
        if !player.can_launch(self.tick) {
            return;
        }
        player.items[item] -= 1;
        player.next_missile = self.tick + MISSILE_PAUSE;
        let from = add(player.position, scale(player.frame.down, 20.0));
        let start = (from, player.frame.ahead, player.speed);
        let (kind, target) = (player.missile, player.target);
        self.fire_missile(Owner::Player, kind, target, start);
    }

    /// Whether the radar shows a ship.
    pub fn detects(&self, ship: &Ship) -> bool {
        let player = &self.player;
        distance(ship.position, player.position) < player.radar()
            && (ship.class != STEALTHY || player.has(SUPER_RADAR))
    }

    /// Chooses one of the ships in reach of the radar.
    /// Returns false, and keeps the target, if there are none.
    pub fn choose_target(&mut self, choice: Choice) -> bool {
        let player = &self.player;
        let see = |ship: &Ship| player.frame.see(subtract(ship.position, player.position));
        let seen = self.ships.iter().filter(|(_, ship)| self.detects(ship));
        let seen: Vec<_> = seen.map(|(&id, ship)| (id, see(ship))).collect();
        // They keep their order, wherever they fly.
        let current = seen.iter().position(|&(id, _)| player.target == Some(Target::Ship(id)));
        let chosen = match choice {
            Choice::Ahead => {
                let ahead = |&(_, place): &(ShipId, Vector)| place[2] / length(place).max(1.0);
                seen.iter().max_by(|a, b| ahead(a).total_cmp(&ahead(b)))
            }
            Choice::Next => seen.get(current.map_or(0, |i| (i + 1) % seen.len())),
            Choice::Previous => match current {
                Some(i) if i > 0 => seen.get(i - 1),
                _ => seen.last(),
            },
        };
        if let Some(&(id, _)) = chosen {
            self.player.target = Some(Target::Ship(id));
        }
        chosen.is_some()
    }
}
