//! The indoor game: robots, weapons, items and the player's health.

use crate::assets::{Assets, ITEM_KINDS};
use crate::library::Extent;
use crate::passage::Passage;
use crate::render::{Actors, Camera, Light, Point, cross, dot, subtract};
use crate::robot::{self, KINDS, Robot, SMALLEST};
use crate::scene::{Gate, Scene, Sprite};
use crate::speech::{Feeling, Speech};
use crate::walk::{EYE_HEIGHT, obstacle, room_at};
use crate::works::{self, Duty};
use parkan_formats::image::Palette;
use parkan_formats::level::{Danger, Room as Kind};
use parkan_space::economy::CORPSE;
use parkan_space::names::ITEM_LIST;
use parkan_space::random::Random;
use parkan_space::visit::{Deeds, Makers, Place, Robots, Stay, Works};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_HEALTH: i32 = 100;
/// Robots break when their strength gets below this.
const BROKEN: i32 = 10;
/// The laser takes this much of its battery, which fills up by itself. Both
/// are guesses.
const LASER_COST: u32 = 20;
const RECHARGE: f32 = 12.0;
/// How long it takes to heal somebody nearly dead, in the original too.
const HEALING_TIME: f32 = 3.0;
/// How long somebody can be in a dangerous room for each percent of health.
/// `WALKER.CFG` has a part in 350 for each 50 ticks.
const DANGER_TIME: f32 = 50.0 * 3.5 * TICK;
/// The unit of time in which the game counts speeds and pauses; a guess.
const TICK: f32 = 1.0 / 12.0;
const SHOT_LIFE: f32 = 6.0;
/// From `WALK3D.DLL` and `LIGHT32.DLL`, in the units of levels.
const SHOT_LIGHT: f32 = 68_000.0;
/// Shots start below the eye.
const MUZZLE: f32 = 30.0;
const REACH: f32 = 80.0;
/// A thing no more than 30 of 320 pixels from the middle is looked at, from up
/// to 537600 of the game's units away, which are 70 to one here.
const MIDDLE: f32 = 30.0 / 320.0;
const SIGHT: f32 = 7680.0;
/// The middle of things above the floor.
const LIFT: f32 = 20.0;
/// The player above the eye.
pub const HEAD: f32 = 12.0;
/// Longer than any view in the levels.
const FAR: f32 = 20_000.0;
const FRAMES_PER_SECOND: f32 = 14.0;
const MESSAGE_TIME: f32 = 4.0;
/// Long enough to bridge the pauses between shots.
const FIGHT_TIME: f32 = 10.0;
/// Robots do not appear closer than this to someone who enters.
const CLEARANCE: f32 = 700.0;
/// It comes from the space game in the original. With this, robots attack
/// after some hesitation.
const START_MOOD: i32 = -10;
const MAX_ROBOTS: usize = 6;
/// What a clan thinks of each thing that is taken from it.
const THEFT: i32 = -2;
const FRIENDLY: i32 = 100;
/// Below this mood robots may attack.
const HOSTILE: i32 = -5;
/// How far robots are heard.
const HEARING: f32 = 700.0;

// Items, by the numbers the game gives them.
const FUEL: usize = 8;
/// From here on, things are hidden where a level has places for that.
const FIRST_HIDDEN: usize = 13;
const FIRST_AMMO: usize = 26;
/// Kinds of rooms where friends keep everything.
const STORES: std::ops::RangeInclusive<i16> = 31..=40;
/// Boxes of ammunition in a level (`10028650`): each kind is there unless a
/// number below this is at most 10.
const AMMO_CHANCES: [usize; 3] = [60, 40, 20];
/// What is in a box.
const PACKS: [u32; 3] = [10, 8, 4];

// Sounds, by their numbers in `PARKAN.SCT`.
const ROBOT_BREAKS: usize = 5;
const PLAYER_DIES: usize = 6;
const PICK_UP: usize = 11;
const SWITCH_WEAPON: usize = 12;
const HEALED: usize = 22;
const HURT: usize = 36;

/// From `WALK3D.DLL`.
pub struct Weapon {
    pub name: &'static str,
    pub capacity: u32,
    sound: usize,
    impact_sound: usize,
    /// In units of the level per tick.
    speed: f32,
    /// Ticks between shots.
    pause: f32,
    pub damage: i32,
    /// The prototype of its explosion.
    impact: usize,
}

const fn weapon(
    name: &'static str,
    capacity: u32,
    sound: usize,
    speed: f32,
    pause: f32,
    damage: i32,
    impact: usize,
) -> Weapon {
    // The game multiplies speeds by 97 of its units, 70 to one of the level.
    let speed = speed * 97.0;
    Weapon { name, capacity, sound, impact_sound: sound + 1, speed, pause, damage, impact }
}

pub const WEAPONS: [Weapon; 4] = [
    weapon("LASER", 2000, 13, 3.5, 2.0, 5, 6),
    weapon("AMMO", 20, 15, 2.5, 5.0, 10, 2),
    weapon("BULLETS", 10, 17, 2.0, 15.0, 20, 3),
    weapon("ROCKETS", 5, 19, 1.5, 30.0, 50, 4),
];

/// A sound that something makes, and where, unless it is the player.
#[derive(Clone)]
pub struct Noise {
    pub sound: usize,
    pub place: Option<Point>,
}

/// What music fits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tone {
    Calm,
    Fight,
    /// No robots are left in the level.
    Cleared,
    Dead,
    /// A film has its own music.
    Film,
    /// Flying through a system of a sector.
    Space(u8),
}

/// Who and what of a place is in the levels nobody has seen yet.
#[derive(Clone, Default, Deserialize, Serialize)]
struct Crew {
    robots: Robots,
    #[serde(default)]
    makers: Makers,
    /// What of a mine and plant is not closed.
    #[serde(default)]
    works: Option<Works>,
    /// Whether nobody saw a level with robots yet. Guards fill the first one.
    #[serde(default)]
    is_entrance: bool,
    /// Items that nobody has found a place for, the last number first.
    finds: Vec<(usize, u32)>,
    /// How much fuel is in a can.
    #[serde(default)]
    can: u32,
    /// How many levels with secret places are left, as far as anybody knows.
    #[serde(default)]
    secrets: usize,
    /// Whether nobody minds when the player takes something: friends, and
    /// planets of nobody (`416a10`).
    #[serde(default)]
    is_own: bool,
    /// Whether all is where the stores are.
    #[serde(default)]
    is_stored: bool,
    /// How many levels are left among which all is divided, also those that
    /// nobody can get to.
    #[serde(default)]
    zones: usize,
    /// How many of them one can get to.
    levels: usize,
    /// How many robots were there at first, without those there is no room for.
    all: Robots,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Game {
    pub player: Player,
    /// What is in each level that was visited.
    levels: BTreeMap<String, Population>,
    level: String,
    /// How many levels the station has.
    size: usize,
    #[serde(skip)]
    shots: Vec<Shot>,
    #[serde(skip)]
    effects: Vec<Effect>,
    #[serde(skip)]
    pub noises: Vec<Noise>,
    #[serde(skip)]
    message: Option<(String, f32)>,
    /// What the player looks at.
    #[serde(skip)]
    seen: Option<String>,
    /// The view goes along with what the other gun shoots.
    #[serde(skip)]
    pub follows_shots: bool,
    /// Seconds until a fight counts as over.
    #[serde(skip)]
    fight: f32,
    random: Random,
    /// What robots think of the player: below 0, they are hostile.
    mood: i32,
    /// How many broken robots can be used to make others.
    #[serde(default)]
    remains: u32,
    /// Without it, levels are filled as they allow.
    #[serde(default)]
    crew: Option<Crew>,
    /// What robots say here.
    #[serde(default)]
    pub speech: Speech,
    #[serde(skip)]
    condition: Condition,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Player {
    pub health: i32,
    /// The gun beside the laser. It was 0 in saved games of old.
    weapon: usize,
    pub ammo: [u32; 4],
    /// Items that have no use yet.
    pub cargo: BTreeMap<usize, u32>,
    /// Seconds until the laser and the other gun can shoot again.
    #[serde(default)]
    pauses: [f32; GUNS],
    charge: f32,
    /// Fades from 1 after a hit.
    pub pain: f32,
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct Population {
    robots: Vec<Robot>,
    items: Vec<Item>,
    /// Not in games saved before lamps could break.
    #[serde(default)]
    broken_lamps: Vec<usize>,
    /// Who and what is in the rooms that are not there now.
    #[serde(default)]
    absent: BTreeMap<u8, (Vec<Robot>, Vec<Item>)>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Item {
    kind: usize,
    position: Point,
    /// How many of something to take along; others are used at once.
    #[serde(default)]
    cargo: Option<u32>,
}

#[derive(Clone)]
struct Shot {
    weapon: usize,
    position: Point,
    /// Of length 1.
    direction: Point,
    age: f32,
    by_player: bool,
    /// The view goes along with it.
    is_followed: bool,
    beyond: Beyond,
}

/// The gate behind which something is, in the coordinates of the level there.
type Beyond = Option<usize>;

#[derive(Clone)]
struct Effect {
    prototype: usize,
    position: Point,
    age: f32,
    beyond: Beyond,
}

/// The level the player is in, or one behind an open gate.
#[derive(Clone, Copy)]
struct Room<'a> {
    level: &'a str,
    scene: &'a Scene,
    passage: Option<&'a Passage>,
}

impl Room<'_> {
    fn beyond(&self) -> Beyond {
        self.passage.map(|passage| passage.gate)
    }

    /// Where the player hears something from.
    fn heard(&self, place: Point) -> Point {
        self.passage.map_or(place, |passage| passage.outward(place))
    }

    /// Someone in the level of the player, in the coordinates of this one.
    fn place(&self, body: Body) -> Body {
        let feet = self.passage.map_or(body.feet, |passage| passage.inward(body.feet));
        Body { feet, ..body }
    }
}

/// Whom or what a shot hits.
#[derive(Clone, Copy)]
enum Victim {
    Robot(usize),
    Player,
    Lamp(usize),
}

/// The player holds the laser and one other gun, each with its own trigger.
pub const GUNS: usize = 2;

/// What the player wants to do.
#[derive(Clone, Copy, Default)]
pub struct Orders {
    pub fire: [bool; GUNS],
}

/// What a place does to the player.
#[derive(Clone, Copy, Debug, Default)]
pub struct Influence {
    pub heals: bool,
    pub danger: Option<Danger>,
}

/// How a place has changed the player so far.
#[derive(Clone, Copy, Default)]
struct Condition {
    is_healing: bool,
    danger: Option<Danger>,
    /// Seconds in the danger, and parts of a percent that were healed.
    exposure: f32,
    healed: f32,
}

/// The place of someone who can be hit.
#[derive(Clone, Copy)]
pub struct Body {
    pub feet: Point,
    pub radius: f32,
    pub height: f32,
}

impl Game {
    pub fn new(seed: u64, size: usize) -> Self {
        let capacity = WEAPONS.each_ref().map(|weapon| weapon.capacity);
        Self {
            player: Player {
                health: MAX_HEALTH,
                weapon: 1,
                ammo: [capacity[0], capacity[1], 0, 0],
                cargo: BTreeMap::new(),
                pauses: [0.0; GUNS],
                charge: 0.0,
                pain: 0.0,
            },
            levels: BTreeMap::new(),
            level: String::new(),
            size,
            shots: Vec::new(),
            effects: Vec::new(),
            noises: Vec::new(),
            message: None,
            seen: None,
            follows_shots: false,
            fight: 0.0,
            speech: Speech::default(),
            random: Random::new(seed),
            mood: START_MOOD,
            remains: 0,
            crew: None,
            condition: Condition::default(),
        }
    }

    /// A visit to a place of the space game with so many levels, some of them
    /// with secret places, and with what the player has on.
    pub fn visit(
        seed: u64,
        extent: Extent,
        stay: &Stay,
        relation: i32,
        player: Option<Player>,
    ) -> Self {
        let mut game = Self::new(seed, extent.levels);
        let mut finds = stay.finds.clone();
        finds.sort_unstable_by(|a, b| b.cmp(a));
        let cans = match stay.place {
            Place::Planet(..) => 16,
            Place::Moon(..) => 8,
            Place::Ship(_) | Place::Parkan => 2,
        };
        let fuel: u32 = finds.iter().filter(|(item, _)| *item == FUEL).map(|(_, n)| n).sum();
        game.crew = Some(Crew {
            robots: stay.robots,
            makers: stay.makers,
            works: stay.works,
            is_entrance: true,
            finds,
            can: (fuel / cans).max(1),
            secrets: extent.with_secrets,
            is_own: stay.free,
            is_stored: stay.free,
            zones: extent.zones,
            levels: extent.levels,
            all: stay.robots,
        });
        game.mood = if stay.own { FRIENDLY } else { relation.clamp(-FRIENDLY, FRIENDLY) };
        if let Some(player) = player {
            let (health, cargo) = (MAX_HEALTH, BTreeMap::new());
            game.player = Player { health, cargo, pain: 0.0, ..player };
        }
        game
    }

    /// What happened since the visit began.
    pub fn deeds(&self) -> Deeds {
        let [mut left, all] =
            self.crew.as_ref().map_or_else(Default::default, |crew| [crew.robots, crew.all]);
        for robot in self.levels.values().flat_map(working) {
            *group(&mut left, robot.duty) += 1;
        }
        Deeds {
            broken: Robots {
                guards: all.guards.saturating_sub(left.guards),
                miners: all.miners.saturating_sub(left.miners),
                workers: all.workers.saturating_sub(left.workers),
            },
            remains: self.remains,
            cleared: left == Robots::default(),
            relation: self.mood,
            taken: self.player.cargo.iter().map(|(&item, &count)| (item, count)).collect(),
        }
    }

    /// What of a mine and plant there is here.
    pub fn works(&self) -> Option<Works> {
        self.crew.as_ref()?.works
    }

    /// Whether robots here would shoot.
    pub fn is_guarded(&self) -> bool {
        self.mood < HOSTILE && self.robots_left() > 0
    }

    /// Whether nothing in a saved game is impossible.
    pub fn is_valid(&self) -> bool {
        let level = |level: &Population| {
            let absent = level.absent.values();
            let (robots, items): (Vec<_>, Vec<_>) = absent.map(|(a, b)| (a, b)).unzip();
            level.robots.iter().chain(robots.into_iter().flatten()).all(Robot::is_valid)
                && level
                    .items
                    .iter()
                    .chain(items.into_iter().flatten())
                    .all(|item| item.kind < ITEM_KINDS)
        };
        let known = |crew: &Crew| crew.finds.iter().all(|&(item, _)| item < ITEM_KINDS);
        self.player.weapon < WEAPONS.len()
            && self.random.is_valid()
            && self.levels.values().all(level)
            && self.crew.as_ref().is_none_or(known)
    }

    /// Comes into a level, which is as it was left. Levels are told apart by
    /// any names.
    pub fn enter(
        &mut self,
        level: &str,
        scene: &Scene,
        player: Point,
        assets: &mut Assets,
        palette: &Palette,
    ) -> anyhow::Result<()> {
        self.shots.clear();
        self.effects.clear();
        level.clone_into(&mut self.level);
        self.prepare(level, scene, player, assets, palette)
    }

    /// Goes through an open gate, with everything that is in the air. What was
    /// there is behind the gate `back` now.
    pub fn pass(&mut self, passage: &Passage) {
        passage.level.clone_into(&mut self.level);
        let pass = |beyond: &mut Beyond| {
            let stays = beyond.is_none_or(|gate| gate == passage.gate);
            *beyond = if beyond.is_none() { Some(passage.back) } else { None };
            stays
        };
        self.shots.retain_mut(|shot| pass(&mut shot.beyond));
        self.effects.retain_mut(|effect| pass(&mut effect.beyond));
    }

    /// Fills a level that will be seen, unless it was seen before.
    pub fn prepare(
        &mut self,
        level: &str,
        scene: &Scene,
        player: Point,
        assets: &mut Assets,
        palette: &Palette,
    ) -> anyhow::Result<()> {
        if !self.levels.contains_key(level) {
            let population = match &mut self.crew {
                Some(crew) => Population::of(crew, scene, &mut self.random),
                None => Population::new(scene, player, &mut self.random),
            };
            self.levels.insert(level.to_owned(), population);
        }
        for robot in self.levels[level].all_robots() {
            for prototype in robot.kind().prototypes() {
                assets.prepare(prototype, palette)?;
            }
        }
        for weapon in &WEAPONS {
            assets.prepare(weapon.impact, palette)?;
        }
        Ok(())
    }

    pub fn is_over(&self) -> bool {
        self.player.health <= 0
    }

    pub fn tone(&self) -> Tone {
        if self.is_over() {
            Tone::Dead
        } else if self.fight > 0.0 {
            Tone::Fight
        } else if self.robots_left() == 0 {
            Tone::Cleared
        } else {
            Tone::Calm
        }
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_ref().map(|(text, _)| text).or(self.seen.as_ref()).map(String::as_str)
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), MESSAGE_TIME));
    }

    /// The rooms of a level that are not there, if it was seen before.
    pub fn absent_rooms(&self, level: &str) -> Option<Vec<u8>> {
        self.levels.get(level).map(|level| level.absent.keys().copied().collect())
    }

    /// Makes other rooms absent, before the scene does.
    pub fn change_rooms(&mut self, level: &str, scene: &Scene, absent: &[u8]) {
        if let Some(level) = self.levels.get_mut(level) {
            level.change_rooms(scene, absent);
        }
    }

    fn population(&mut self, level: &str) -> &mut Population {
        // Filled when it was entered or seen.
        self.levels.entry(level.to_owned()).or_default()
    }

    /// Robots in the level that still work.
    pub fn robots_left(&self) -> usize {
        self.levels.get(&self.level).map_or(0, |level| working(level).count())
    }

    /// How many levels were visited and have no robots left, and how many
    /// there are.
    pub fn progress(&self) -> [usize; 2] {
        let clear = self.levels.values().filter(|level| working(level).next().is_none());
        [clear.count(), self.size]
    }

    /// Where the feet of robots are.
    pub fn robot_places(&self) -> Vec<Point> {
        self.robot_places_in(&self.level)
    }

    pub fn robot_places_in(&self, level: &str) -> Vec<Point> {
        let level = self.levels.get(level);
        let robots = level.into_iter().flat_map(|level| &level.robots);
        robots.filter(|robot| !robot.is_broken()).map(|robot| robot.body().feet).collect()
    }

    /// So that levels look the same at all times.
    #[cfg(test)]
    pub fn remove_robots(&mut self) {
        for level in self.levels.values_mut() {
            level.robots.clear();
            level.absent.values_mut().for_each(|(robots, _)| robots.clear());
        }
    }

    /// Puts a robot that breaks at once into the level, instead of all items.
    #[cfg(test)]
    pub fn break_robot(
        &mut self,
        kind: usize,
        place: Point,
        assets: &mut Assets,
        palette: &Palette,
    ) -> anyhow::Result<()> {
        let mut robot = Robot::new(kind, place, 0.0);
        robot.damage(i32::MAX, BROKEN);
        for prototype in robot.kind().prototypes() {
            assets.prepare(prototype, palette)?;
        }
        let level = self.level.clone();
        let population = self.population(&level);
        population.items.clear();
        population.robots.push(robot);
        Ok(())
    }

    /// Those of levels not yet seen as well.
    #[cfg(test)]
    pub fn remove_crew(&mut self) {
        self.remove_robots();
        if let Some(crew) = &mut self.crew {
            crew.robots = Robots::default();
        }
    }

    /// Everything that lies in the levels seen so far, and the robots there.
    #[cfg(test)]
    pub fn inventory(&self) -> (Vec<usize>, usize) {
        let items = self.levels.values().flat_map(|level| &level.items).map(|item| item.kind);
        (items.collect(), self.levels.values().map(|level| working(level).count()).sum())
    }

    pub fn broken_lamps(&self) -> &[usize] {
        self.broken_lamps_in(&self.level)
    }

    pub fn broken_lamps_in(&self, level: &str) -> &[usize] {
        self.levels.get(level).map_or(&[], |level| &level.broken_lamps)
    }

    pub fn choose_weapon(&mut self, weapon: usize) {
        if weapon != self.player.gun() && (1..WEAPONS.len()).contains(&weapon) {
            self.player.weapon = weapon;
            self.player.pauses[1] = self.player.pauses[1].max(0.3);
            self.noises.push(Noise { sound: SWITCH_WEAPON, place: None });
        }
    }

    pub fn update(
        &mut self,
        scene: &Scene,
        passages: &[Passage],
        camera: &Camera,
        feet: f32,
        orders: Orders,
        seconds: f32,
    ) {
        let [x, y, _] = camera.position;
        let body =
            Body { feet: [x, y, feet], radius: 34.0, height: camera.position[2] - feet + HEAD };
        if let Some((_, left)) = &mut self.message {
            *left -= seconds;
        }
        self.message.take_if(|(_, left)| *left <= 0.0);
        self.fight = (self.fight - seconds).max(0.0);
        self.player.rest(seconds);
        for (gun, fires) in orders.fire.into_iter().enumerate() {
            if fires && !self.is_over() {
                self.fire(gun, scene, camera);
            }
        }
        let level = self.level.clone();
        let here = Room { level: &level, scene, passage: None };
        self.move_robots(here, (!self.is_over()).then_some(body), seconds);
        self.speech.wait(seconds);
        if !self.is_over() {
            self.hear_robots(scene, camera.position);
        }
        for passage in passages {
            let room =
                Room { level: &passage.level, scene: &passage.scene, passage: Some(passage) };
            // Whom one cannot see from the gate is hidden from those behind it.
            let middle = scene.gate(passage.gate).map(Gate::middle);
            let seen = middle.is_some_and(|m| obstacle(scene, m, camera.position).is_none());
            let player = (seen && !self.is_over()).then(|| room.place(body));
            self.move_robots(room, player, seconds);
        }
        self.move_shots(here, passages, body, seconds);
        self.effects.iter_mut().for_each(|effect| effect.age += seconds);
        self.effects.retain(|effect| effect.age < 1.2);
        if !self.is_over() {
            self.pick_up(body.feet);
        }
    }

    fn fire(&mut self, gun: usize, scene: &Scene, camera: &Camera) {
        let player = &mut self.player;
        if player.pauses[gun] > 0.0 {
            return;
        }
        let weapon = player.weapons()[gun];
        let kind = &WEAPONS[weapon];
        let cost = if weapon == 0 { LASER_COST } else { 1 };
        let Some(left) = player.ammo[weapon].checked_sub(cost) else { return };
        player.ammo[weapon] = left;
        player.pauses[gun] = kind.pause * TICK;
        let (direction, right) = (camera.forward(), camera.right());
        // The laser is on the left. From the hand, but to what is in the middle of the view.
        let [x, y, z] = camera.position;
        let side = if gun == 0 { -10.0 } else { 10.0 };
        let hand = [x + right[0] * side, y + right[1] * side, z - MUZZLE];
        let ahead = |way: f32| std::array::from_fn(|i| camera.position[i] + direction[i] * way);
        let level = self.levels.get(&self.level);
        let robots = level.into_iter().flat_map(working);
        let hits = robots.filter_map(|robot| robot.body().hit(camera.position, ahead(FAR)));
        let hits = hits.chain(obstacle(scene, camera.position, ahead(FAR)));
        // Not so near that the shot goes aside.
        let target = ahead((hits.fold(1.0, f32::min) * FAR).max(150.0));
        self.noises.push(Noise { sound: kind.sound, place: None });
        self.shots.push(Shot {
            weapon,
            position: hand,
            direction: unit(subtract(target, hand)),
            age: 0.0,
            by_player: true,
            is_followed: gun > 0
                && self.follows_shots
                && self.shots.iter().all(|shot| !shot.is_followed),
            beyond: None,
        });
    }

    pub fn is_fighting(&self) -> bool {
        self.fight > 0.0
    }

    /// Where the shot is that the view goes along with.
    pub fn followed(&self) -> Option<Point> {
        self.shots.iter().find(|shot| shot.is_followed).map(|shot| shot.position)
    }

    /// Tells what thing is in the middle of the view (`1000f1a0`).
    pub fn look(&mut self, scene: &Scene, camera: &Camera, zoom: f32) {
        let [ahead, right] = [camera.forward(), camera.right()];
        let down = cross(ahead, right);
        let items = self.levels.get(&self.level).into_iter().flat_map(|level| &level.items);
        let seen = items.filter_map(|item| {
            let [x, y, z] = item.position;
            // Not the floor below it.
            let place = [x, y, z + LIFT];
            let way = subtract(place, camera.position);
            let depth = dot(way, ahead);
            let is_central =
                [right, down].iter().all(|&axis| (dot(way, axis) * zoom).abs() < depth * MIDDLE);
            let is_seen = is_central
                && dot(way, way) < SIGHT * SIGHT
                && obstacle(scene, camera.position, place).is_none();
            is_seen.then_some((depth, item))
        });
        let nearest = seen.min_by(|a, b| a.0.total_cmp(&b.0));
        self.seen = nearest.map(|(_, item)| match item.cargo {
            Some(count) if item.kind == FUEL => format!("YOU SEE: FUEL ({count} UNITS)"),
            Some(_) => format!("YOU SEE: {}", ITEM_LIST[item.kind].name),
            None => format!("YOU SEE: {}", item_name(item.kind)),
        });
    }

    fn move_robots(&mut self, room: Room, target: Option<Body>, seconds: f32) {
        let temper = self.mood;
        let mut population = std::mem::take(self.population(room.level));
        for robot in &mut population.robots {
            let act = robot.update(room.scene, target, temper, &mut self.random, seconds);
            let place = Some(room.heard(robot.body().feet));
            match act {
                Some(robot::Act::Speak(sound)) => self.noises.push(Noise { sound, place }),
                Some(robot::Act::Fire { weapon, shots }) => {
                    self.fight = FIGHT_TIME;
                    self.noises.push(Noise { sound: WEAPONS[weapon].sound, place });
                    let shots = shots.into_iter().map(|[position, direction]| Shot {
                        weapon,
                        position,
                        direction,
                        age: 0.0,
                        by_player: false,
                        is_followed: false,
                        beyond: room.beyond(),
                    });
                    self.shots.extend(shots);
                }
                None => {}
            }
        }
        // What is left of a robot can be picked up (`100134e4`).
        population.robots.retain(|robot| {
            let is_gone = robot.is_gone();
            if is_gone && robot.has_remains() {
                let position = robot.body().feet;
                population.items.push(Item { kind: CORPSE, position, cargo: Some(1) });
            }
            !is_gone
        });
        *self.population(room.level) = population;
    }

    /// Lets a robot nearby say something, if there is nothing else to read.
    fn hear_robots(&mut self, scene: &Scene, ear: Point) {
        if self.message.is_some() || !self.speech.may_speak() {
            return;
        }
        let near = |robot: &&Robot| {
            let body = robot.body();
            let [x, y, z] = body.feet;
            let head = [x, y, z + body.height];
            let away = subtract(head, ear);
            dot(away, away) < HEARING * HEARING && obstacle(scene, ear, head).is_none()
        };
        let is_heard = self.levels.get(&self.level).and_then(|l| working(l).find(near)).is_some();
        if is_heard && let Some(line) = self.speech.greet(Feeling::new(self.mood), &mut self.random)
        {
            self.say(line);
        }
    }

    fn move_shots(&mut self, here: Room, passages: &[Passage], player: Body, seconds: f32) {
        let mut shots = std::mem::take(&mut self.shots);
        shots.retain_mut(|shot| {
            let way = WEAPONS[shot.weapon].speed / TICK * seconds;
            let from = shot.position;
            let to = std::array::from_fn(|i| from[i] + shot.direction[i] * way);
            shot.age += seconds;
            shot.position = to;
            let there = passages.iter().find(|passage| shot.beyond == Some(passage.gate));
            let room = match there {
                Some(passage) => {
                    Room { level: &passage.level, scene: &passage.scene, passage: Some(passage) }
                }
                None if shot.beyond.is_none() => here,
                // The door has closed behind it.
                None => return false,
            };
            let (scene, player) = (room.scene, room.place(player));
            let wall = obstacle(scene, from, to);
            let robots = &self.levels.get(room.level).map_or(&[][..], |level| &level.robots);
            let victim = if shot.by_player {
                let hits = robots.iter().enumerate().filter(|(_, robot)| !robot.is_broken());
                let hits = hits.filter_map(|(i, robot)| Some((robot.body().hit(from, to)?, i)));
                hits.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(part, i)| (part, Victim::Robot(i)))
            } else {
                player.hit(from, to).map(|part| (part, Victim::Player))
            };
            let lamps = scene.lamps.iter().enumerate().filter(|(_, lamp)| !lamp.broken);
            let lamps =
                lamps.filter_map(|(i, lamp)| Some((lamp.body().hit(from, to)?, Victim::Lamp(i))));
            let victim = lamps.chain(victim).min_by(|a, b| a.0.total_cmp(&b.0));
            let victim = victim.filter(|(part, _)| wall.is_none_or(|wall| *part < wall));
            let end = victim.map(|(part, _)| part).or(wall);
            if let Some((part, passage)) = leaves(room, passages, from, to)
                && end.is_none_or(|end| part < end)
            {
                shot.position = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * part);
                // The levels are drawn from the player's one.
                shot.is_followed = false;
                if there.is_some() {
                    shot.position = passage.outward(shot.position);
                    shot.direction = passage.direction_outward(shot.direction);
                    shot.beyond = None;
                } else {
                    shot.position = passage.inward(shot.position);
                    shot.direction = passage.direction_inward(shot.direction);
                    shot.beyond = Some(passage.gate);
                }
                return true;
            }
            let Some(part) = end else { return shot.age < SHOT_LIFE };
            // A little before the wall, so that all of it can be seen.
            let part = (part * way - 12.0).max(0.0);
            let position = std::array::from_fn(|i| from[i] + shot.direction[i] * part);
            self.explode(shot.weapon, room, position);
            match victim {
                Some((_, Victim::Robot(i))) => self.damage_robot(room, i, shot.weapon),
                Some((_, Victim::Player)) => self.damage_player(WEAPONS[shot.weapon].damage),
                Some((_, Victim::Lamp(i))) => self.population(room.level).broken_lamps.push(i),
                None => {}
            }
            false
        });
        self.shots = shots;
    }

    fn explode(&mut self, weapon: usize, room: Room, position: Point) {
        let Weapon { impact, impact_sound, .. } = WEAPONS[weapon];
        self.effects.push(Effect { prototype: impact, position, age: 0.0, beyond: room.beyond() });
        self.noises.push(Noise { sound: impact_sound, place: Some(room.heard(position)) });
    }

    fn damage_robot(&mut self, room: Room, robot: usize, weapon: usize) {
        self.fight = FIGHT_TIME;
        // Its clan minds each hit, not only the last (`1000c25f`). Nobody comes
        // to help, and it does not turn around, unless they are angry enough.
        self.mood -= 1 + WEAPONS[weapon].damage / 10;
        let level = self.population(room.level);
        let robot = &mut level.robots[robot];
        robot.damage(WEAPONS[weapon].damage, BROKEN);
        let (is_broken, feet) = (robot.is_broken(), robot.body().feet);
        let has_remains = robot.has_remains();
        if !is_broken {
            let feeling = Feeling::new(self.mood);
            if let Some(line) = self.speech.complain(feeling, &mut self.random) {
                self.say(line);
            }
            return;
        }
        let place = Some(room.heard(feet));
        let cleared = working(level).next().is_none();
        self.remains += u32::from(has_remains);
        self.noises.push(Noise { sound: ROBOT_BREAKS, place });
        if cleared && room.passage.is_none() {
            let [clear, size] = self.progress();
            self.say(if clear < size { "NO ROBOTS LEFT HERE" } else { "THE STATION IS YOURS" });
        }
    }

    /// Heals the player or warns of dangers, as the place demands.
    pub fn feel(&mut self, place: Influence, seconds: f32) {
        if self.is_over() {
            return;
        }
        let was_healing = std::mem::take(&mut self.condition.is_healing);
        if place.heals && self.player.health < MAX_HEALTH {
            if !was_healing {
                self.say("SHIELD RECOVERING PROCEDURE STARTED");
                self.noises.push(Noise { sound: HEALED, place: None });
                self.condition.healed = 0.0;
            }
            self.condition.is_healing = true;
            self.condition.healed += seconds * MAX_HEALTH as f32 / HEALING_TIME;
            let whole = self.condition.healed as i32;
            self.condition.healed -= whole as f32;
            self.player.health = (self.player.health + whole).min(MAX_HEALTH);
            if self.player.health == MAX_HEALTH {
                self.say("YOUR SHIELD IS RECOVERED");
            }
        }
        if place.danger != self.condition.danger {
            (self.condition.danger, self.condition.exposure) = (place.danger, 0.0);
            if let Some(danger) = place.danger {
                self.say(warning(danger));
            }
        }
        if place.danger.is_some() {
            self.condition.exposure += seconds;
            if self.condition.exposure >= DANGER_TIME {
                self.condition.exposure -= DANGER_TIME;
                self.damage_player(1);
            }
        }
    }

    /// The danger of this room, and for how long the player was in it.
    pub fn danger(&self) -> Option<(Danger, f32)> {
        self.condition.danger.map(|danger| (danger, self.condition.exposure))
    }

    fn damage_player(&mut self, damage: i32) {
        if self.is_over() {
            return;
        }
        self.player.health = (self.player.health - damage).max(0);
        self.player.pain = 1.0;
        self.fight = FIGHT_TIME;
        let sound = if self.is_over() { PLAYER_DIES } else { HURT + self.random.below(5) };
        self.noises.push(Noise { sound, place: None });
    }

    fn pick_up(&mut self, feet: Point) {
        let player = &mut self.player;
        let Some(level) = self.levels.get_mut(&self.level) else { return };
        let mut found = None;
        level.items.retain(|item| {
            let away = subtract(item.position, feet);
            let near = found.is_none()
                && away[0].hypot(away[1]) < REACH
                && away[2].abs() < EYE_HEIGHT
                && player.take(item.kind, item.cargo);
            if near {
                found = Some((item.kind, item.cargo));
            }
            !near
        });
        if let Some((kind, cargo)) = found {
            if self.crew.as_ref().is_some_and(|crew| !crew.is_own) {
                self.mood += THEFT;
            }
            self.noises.push(Noise { sound: PICK_UP, place: None });
            match cargo {
                Some(count) => self.say(format!("{} {count}", ITEM_LIST[kind].name)),
                None => self.say(item_name(kind)),
            }
        }
    }

    /// Everything to be drawn in the level, or in one behind a gate, with the
    /// camera in its coordinates.
    pub fn actors<'a>(
        &self,
        assets: &'a Assets,
        passage: Option<&Passage>,
        camera: &Camera,
        seconds: f32,
    ) -> Actors<'a> {
        let (level, beyond) =
            passage.map_or((&self.level, None), |passage| (&passage.level, Some(passage.gate)));
        let mut actors = Actors { textures: &assets.textures, ..Actors::default() };
        let Some(level) = self.levels.get(level) else { return actors };
        for robot in &level.robots {
            let (prototype, frame) = robot.picture(camera.position);
            let Some(clip) = assets.clip(prototype) else { continue };
            let last = clip.frames.len() - 1;
            let frame = if robot.is_broken() { frame.min(last) } else { frame % (last + 1) };
            let [x, y, z] = robot.body().feet;
            actors.sprites.push(Sprite {
                center: [x, y, z + clip.size / 2.0],
                size: clip.size,
                frames: vec![clip.frames[frame]],
                glow: false,
                mirrored: clip.mirrored,
            });
        }
        for effect in self.effects.iter().filter(|effect| effect.beyond == beyond) {
            let Some(clip) = assets.clip(effect.prototype) else { continue };
            let frame = (effect.age * FRAMES_PER_SECOND) as usize;
            let Some(&frame) = clip.frames.get(frame) else { continue };
            actors.sprites.push(Sprite {
                center: effect.position,
                size: clip.size,
                frames: vec![frame],
                glow: true,
                mirrored: false,
            });
        }
        for item in &level.items {
            actors.surfaces.extend(assets.item(item.kind, item.position, seconds));
        }
        for shot in self.shots.iter().filter(|shot| shot.beyond == beyond) {
            actors.surfaces.extend(assets.projectile(shot.weapon, shot.position, shot.direction));
        }
        actors.lights = self.lights(beyond).collect();
        actors
    }

    fn lights(&self, beyond: Beyond) -> impl Iterator<Item = Light> {
        self.shots.iter().filter(move |shot| shot.beyond == beyond).map(|shot| Light {
            position: shot.position,
            strength: SHOT_LIGHT * (0.1 + 0.5 * shot.weapon as f32),
        })
    }
}

impl Player {
    /// The gun beside the laser.
    pub fn gun(&self) -> usize {
        self.weapon.max(1)
    }

    pub fn weapons(&self) -> [usize; GUNS] {
        [0, self.gun()]
    }

    /// How far each gun is ready to shoot again, from 0 to 1.
    pub fn readiness(&self) -> [f32; GUNS] {
        let weapons = self.weapons();
        std::array::from_fn(|gun| {
            let pause = WEAPONS[weapons[gun]].pause * TICK;
            (1.0 - self.pauses[gun] / pause).max(0.0)
        })
    }

    fn rest(&mut self, seconds: f32) {
        for pause in &mut self.pauses {
            *pause = (*pause - seconds).max(0.0);
        }
        self.pain = (self.pain - seconds * 2.0).max(0.0);
        self.charge += seconds * RECHARGE;
        let whole = self.charge as u32;
        self.charge -= whole as f32;
        self.ammo[0] = (self.ammo[0] + whole).min(WEAPONS[0].capacity);
    }

    /// Whether there is a use for an item, which is then used up, or it is
    /// taken along.
    fn take(&mut self, kind: usize, cargo: Option<u32>) -> bool {
        if let Some(count) = cargo {
            *self.cargo.entry(kind).or_default() += count;
            return true;
        }
        let Some(pack) = kind.checked_sub(FIRST_AMMO).filter(|&pack| pack < PACKS.len()) else {
            *self.cargo.entry(kind).or_default() += 1;
            return true;
        };
        let (ammo, limit) = (&mut self.ammo[pack + 1], WEAPONS[pack + 1].capacity);
        let has_room = *ammo < limit;
        if has_room {
            *ammo = (*ammo + PACKS[pack]).min(limit);
        }
        has_room
    }
}

fn warning(danger: Danger) -> &'static str {
    match danger {
        Danger::Chemicals => "DANGEROUS ZONE: CHEMICAL CONTAMINATION!",
        Danger::Radiation => "DANGEROUS ZONE: RADIOACTIVE CONTAMINATION!",
        Danger::Heat => "DANGEROUS ZONE: ABNORMAL TEMPERATURE!",
        Danger::Virus => "DANGEROUS ZONE: VIRUS CONTAMINATION!",
    }
}

/// Takes some of the places.
fn draw(places: &mut Vec<Point>, count: usize, random: &mut Random) -> Vec<Point> {
    let count = count.min(places.len());
    (0..count).map(|_| places.swap_remove(random.below(places.len()))).collect()
}

fn robot(kind: usize, place: Point, duty: Duty, random: &mut Random) -> Robot {
    let yaw = random.below(8) as f32 * std::f32::consts::FRAC_PI_4;
    let mut robot = Robot::new(kind, place, yaw);
    robot.duty = duty;
    robot
}

/// The ammunition in a level.
fn supplies(places: &mut Vec<Point>, random: &mut Random) -> Vec<Item> {
    let mut items = Vec::new();
    for (i, chance) in AMMO_CHANCES.into_iter().enumerate() {
        if random.below(chance) > 10 {
            let places = draw(places, 1, random).into_iter();
            let kind = FIRST_AMMO + i;
            items.extend(places.map(|position| Item { kind, position, cargo: None }));
        }
    }
    items
}

/// How many robots there are for a purpose.
fn group(robots: &mut Robots, duty: Duty) -> &mut u32 {
    match duty {
        Duty::Guard => &mut robots.guards,
        Duty::Mine => &mut robots.miners,
        Duty::Plant => &mut robots.workers,
    }
}

impl Crew {
    /// How many of something are in a level (`10027e30`): a part for each level
    /// that is left, but at least one, or all where friends have their stores.
    fn share(&self, count: usize, has_stores: bool) -> usize {
        if count == 0 || self.is_stored && has_stores {
            count
        } else {
            (count / self.zones.max(1)).max(1)
        }
    }

    fn populate(&mut self, scene: &Scene, random: &mut Random) -> Population {
        let room = |place: Point| {
            let number = scene.rivals.room_of(place)?;
            Some((number, *scene.rooms.get(usize::from(number))?))
        };
        let is_there = |place: &Point| {
            room(*place).is_none_or(|(number, room)| {
                !scene.rivals.absent.contains(&number) && works::is_open(room, self.works)
            })
        };
        let there = |places: &[Point]| places.iter().copied().filter(is_there).collect::<Vec<_>>();
        let duty = |place: Point| room(place).map_or(Duty::Guard, |(_, room)| works::duty(room));
        let places = &scene.places;
        let (free, shelves, secrets) =
            (there(&places.robots), there(&places.items), there(&places.secrets));
        let is_open = |room: &Kind| works::is_open(*room, self.works);
        let has_stores =
            scene.rooms.iter().any(|room| STORES.contains(&room.kind) && is_open(room));
        let robots = self.post(free, duty, has_stores, random);
        let items = self.spread(shelves, secrets, has_stores, random);
        self.zones = self.zones.saturating_sub(1);
        self.levels = self.levels.saturating_sub(1);
        if self.levels == 0 {
            // Nobody misses those there is no room for.
            for duty in [Duty::Guard, Duty::Plant, Duty::Mine] {
                *group(&mut self.all, duty) -= std::mem::take(group(&mut self.robots, duty));
            }
        }
        Population { robots, items, ..Population::default() }
    }

    /// The robots of a level: those who work are only where they work, and as
    /// many as there is room for. Guards fill the entrance before.
    fn post(
        &mut self,
        mut places: Vec<Point>,
        duty_at: impl Fn(Point) -> Duty,
        has_stores: bool,
        random: &mut Random,
    ) -> Vec<Robot> {
        let mut robots = Vec::new();
        if places.is_empty() {
            return robots;
        }
        let is_entrance = std::mem::take(&mut self.is_entrance);
        for duty in [Duty::Guard, Duty::Plant, Duty::Mine] {
            let left = *group(&mut self.robots, duty) as usize;
            let is_guard = duty == Duty::Guard;
            let count = if is_guard && !is_entrance { self.share(left, has_stores) } else { left };
            let mut fitting: Vec<_> =
                places.extract_if(.., |place| is_guard || duty_at(*place) == duty).collect();
            let chosen = draw(&mut fitting, count, random);
            places.append(&mut fitting);
            *group(&mut self.robots, duty) -= chosen.len() as u32;
            let clan = if is_guard { self.makers.guards } else { self.makers.workers };
            let kind = robot::of_clan(clan);
            robots.extend(chosen.into_iter().map(|place| robot(kind, place, duty, random)));
        }
        robots
    }

    /// The items of a level. Rare ones are in a secret place, with a chance
    /// that makes sure that they are in the last one at the latest.
    fn spread(
        &mut self,
        mut places: Vec<Point>,
        mut secrets: Vec<Point>,
        has_stores: bool,
        random: &mut Random,
    ) -> Vec<Item> {
        let mut items = Vec::new();
        let mut finds = std::mem::take(&mut self.finds);
        for (kind, left) in &mut finds {
            let amount = if *kind == FUEL { self.can.max(1) } else { 1 };
            let count = self.share((*left / amount) as usize, has_stores);
            let chosen = if *kind < FIRST_HIDDEN || self.secrets == 0 {
                draw(&mut places, count, random)
            } else if secrets.is_empty() {
                continue;
            } else if 100 / self.secrets >= random.below(100) {
                draw(&mut secrets, count, random)
            } else {
                self.secrets = (self.secrets - 1).max(1);
                continue;
            };
            *left -= amount * chosen.len() as u32;
            let item = |position| Item { kind: *kind, position, cargo: Some(amount) };
            items.extend(chosen.into_iter().map(item));
        }
        finds.retain(|&(_, left)| left > 0);
        self.finds = finds;
        items.extend(supplies(&mut places, random));
        items
    }
}

impl Population {
    fn all_robots(&self) -> impl Iterator<Item = &Robot> {
        self.robots.iter().chain(self.absent.values().flat_map(|(robots, _)| robots))
    }

    /// Takes away what is in rooms that are not there.
    fn sorted(mut self, scene: &Scene) -> Self {
        self.leave_rooms(&scene.rivals.absent, |place| scene.rivals.room_of(place));
        self
    }

    fn leave_rooms(&mut self, absent: &[u8], room: impl Fn(Point) -> Option<u8>) {
        for &gone in absent {
            let is_there = |place: Point| room(place) == Some(gone);
            let robots = self.robots.extract_if(.., |robot| is_there(robot.body().feet)).collect();
            let items = self.items.extract_if(.., |item| is_there(item.position)).collect();
            self.absent.insert(gone, (robots, items));
        }
    }

    /// Other rooms are absent from now on.
    fn change_rooms(&mut self, scene: &Scene, absent: &[u8]) {
        let back = std::mem::take(&mut self.absent);
        self.leave_rooms(absent, |[x, y, z]| room_at(scene, [x, y, z + EYE_HEIGHT]));
        for (room, (robots, items)) in back {
            if let Some(there) = self.absent.get_mut(&room) {
                there.0.extend(robots);
                there.1.extend(items);
            } else {
                self.robots.extend(robots);
                self.items.extend(items);
            }
        }
    }

    /// About half of the places the level has for robots are used, but none
    /// near the player.
    fn new(scene: &Scene, player: Point, random: &mut Random) -> Self {
        let far = |places: &[Point]| -> Vec<_> {
            let away = |place: &Point| subtract(*place, player);
            let is_far = |place: &&Point| dot(away(place), away(place)) > CLEARANCE * CLEARANCE;
            places.iter().filter(is_far).copied().collect()
        };
        let count = scene.places.robots.len().div_ceil(2).min(MAX_ROBOTS);
        let robots = draw(&mut far(&scene.places.robots), count, random);
        let robots = robots.into_iter().map(|place| {
            let fitting: Vec<_> =
                (0..KINDS.len()).filter(|&kind| KINDS[kind].fits(scene, place)).collect();
            let kind = fitting.get(random.below(fitting.len().max(1))).copied();
            robot(kind.unwrap_or(SMALLEST), place, Duty::Guard, random)
        });
        Self {
            robots: robots.collect(),
            items: supplies(&mut far(&scene.places.items), random),
            ..Self::default()
        }
        .sorted(scene)
    }

    /// The share of one level of all that is in a place.
    fn of(crew: &mut Crew, scene: &Scene, random: &mut Random) -> Self {
        crew.populate(scene, random).sorted(scene)
    }
}

impl Body {
    /// How much of the way between two points is free before the body.
    pub fn hit(&self, from: Point, to: Point) -> Option<f32> {
        let way = subtract(to, from);
        let offset = subtract(from, self.feet);
        let length = way[0] * way[0] + way[1] * way[1];
        // Where the way enters the circle around the body.
        let along = offset[0] * way[0] + offset[1] * way[1];
        let outside = offset[0] * offset[0] + offset[1] * offset[1] - self.radius * self.radius;
        let part = if outside <= 0.0 {
            0.0
        } else {
            let root = along * along - length * outside;
            if root < 0.0 || length <= 0.0 {
                return None;
            }
            (-along - root.sqrt()) / length
        };
        let height = offset[2] + way[2] * part;
        ((0.0..=1.0).contains(&part) && (0.0..=self.height).contains(&height)).then_some(part)
    }
}

/// Where a shot goes through an open gate, and which.
fn leaves<'a>(
    room: Room<'a>,
    passages: &'a [Passage],
    from: Point,
    to: Point,
) -> Option<(f32, &'a Passage)> {
    let passages = room.passage.map_or(passages, std::slice::from_ref);
    passages.iter().find_map(|passage| {
        let gate = if room.passage.is_some() { passage.back } else { passage.gate };
        Some((room.scene.gate(gate)?.crossing(from, to)?, passage))
    })
}

fn working(level: &Population) -> impl Iterator<Item = &Robot> {
    level.all_robots().filter(|robot| !robot.is_broken())
}

fn item_name(kind: usize) -> &'static str {
    match kind {
        6 => "SPARE PARTS",
        FIRST_AMMO => "MACHINE GUN AMMO",
        27 => "CANNON BULLETS",
        28 => "ROCKETS",
        _ => "CARGO",
    }
}

pub fn unit(vector: Point) -> Point {
    let length = dot(vector, vector).sqrt().max(f32::MIN_POSITIVE);
    vector.map(|value| value / length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Lamp;
    use crate::walk::Solid;

    /// A floor, and a wall across at 600 if wanted.
    fn scene(wall: bool) -> Scene {
        let mut scene = Scene::default();
        let far = 9000.0;
        let mut triangles = vec![[[-far, -far, 0.0], [far, -far, 0.0], [0.0, far, 0.0]]];
        if wall {
            triangles.push([[600.0, -far, -far], [600.0, far, -far], [600.0, 0.0, far]]);
        }
        scene.solids = triangles.into_iter().map(|corners| Solid::new(corners, None)).collect();
        scene
    }

    const CAMERA: Camera = Camera { position: [0.0, 0.0, EYE_HEIGHT], yaw: 0.0, pitch: 0.0 };
    const FIRE: Orders = Orders { fire: [true, false] };
    const FIRE_OTHER: Orders = Orders { fire: [false, true] };

    fn game(robots: Vec<Robot>, items: Vec<Item>) -> Game {
        let mut game = Game::new(5, 2);
        game.levels.insert(String::new(), Population { robots, items, ..Population::default() });
        game
    }

    fn play(game: &mut Game, scene: &Scene, orders: Orders, seconds: f32) {
        for _ in 0..(seconds * 30.0) as usize {
            game.update(scene, &[], &CAMERA, 0.0, orders, 1.0 / 30.0);
        }
    }

    fn sounds(game: &Game) -> Vec<usize> {
        game.noises.iter().map(|noise| noise.sound).collect()
    }

    #[test]
    fn shots_break_robots_unless_a_wall_is_between() {
        // It stands with its back to the player.
        let robot = || vec![Robot::new(1, [900.0, 0.0, 0.0], 0.0)];
        let mut hidden = game(robot(), Vec::new());
        play(&mut hidden, &scene(true), FIRE, 4.0);
        assert_eq!(hidden.robots_left(), 1);
        assert_eq!(hidden.player.health, MAX_HEALTH);

        let mut seen = game(robot(), Vec::new());
        play(&mut seen, &scene(false), FIRE, 4.0);
        assert_eq!(seen.robots_left(), 0);
        assert_eq!(seen.progress(), [1, 2]);
        assert!(sounds(&seen).contains(&ROBOT_BREAKS));
        assert_eq!(seen.robot_places().len(), 0);
        play(&mut seen, &scene(false), Orders::default(), 8.0);
        assert!(seen.levels[""].robots.is_empty(), "removed after a while");
    }

    #[test]
    fn robots_and_items_wait_in_rooms_that_are_not_there() {
        let mut scene = Scene::default();
        let floor = |[x, y]: [f32; 2], room| {
            let corners = [[x, y, 0.0], [x + 800.0, y, 0.0], [x, y + 800.0, 0.0]];
            (corners, room)
        };
        scene.grounds = vec![floor([0.0, 0.0], 0), floor([5000.0, 0.0], 1)];
        let (here, there) = ([100.0, 100.0, 0.0], [5100.0, 100.0, 0.0]);
        scene.rivals.places = vec![(here, 0), (there, 1)];
        scene.rivals.absent = vec![1];
        let robots = [here, there].map(|place| Robot::new(1, place, 0.0)).into();
        let items = vec![Item { kind: FIRST_AMMO, position: there, cargo: None }];
        let level = Population { robots, items, ..Population::default() }.sorted(&scene);
        assert_eq!((level.robots.len(), level.items.len()), (1, 0));

        let mut game = game(Vec::new(), Vec::new());
        game.levels.insert(String::new(), level);
        assert_eq!(game.robots_left(), 2, "all count");
        assert_eq!(game.absent_rooms(""), Some(vec![1]));
        game.change_rooms("", &scene, &[0]);
        assert_eq!(game.robot_places(), [there]);
        assert_eq!((game.levels[""].items.len(), game.robots_left()), (1, 2));
        assert_eq!(game.absent_rooms(""), Some(vec![0]));
        game.change_rooms("", &scene, &[]);
        assert_eq!((game.robot_places().len(), game.robots_left()), (2, 2));
    }

    #[test]
    fn shots_go_through_open_gates_and_back() {
        let wall = |toward: f32| {
            let side = 200.0 * toward;
            let corners = [[-side, 0.0], [side, 0.0], [side, 300.0], [-side, 300.0]];
            Gate::new(0, corners.map(|[y, z]| [600.0, y, z]), None)
        };
        let (mut here, mut there) = (scene(false), scene(false));
        (here.gates, there.gates) = (vec![wall(-1.0)], vec![wall(1.0)]);
        let passage = Passage::new((&here, 0), (there, 0), 1, "next".to_owned()).unwrap();
        // Behind the gate, with its back to the player.
        let robot = Robot::new(1, [900.0, 0.0, 0.0], 0.0);
        let mut game = game(Vec::new(), Vec::new());
        game.levels
            .insert("next".to_owned(), Population { robots: vec![robot], ..Population::default() });
        let passages = [passage];
        let mut lit = false;
        for _ in 0..120 {
            game.update(&here, &passages, &CAMERA, 0.0, FIRE, 1.0 / 30.0);
            lit |= game.lights(Some(0)).next().is_some();
        }
        assert!(lit, "shots shine on the other side");
        assert_eq!(game.robot_places_in("next").len(), 0);
        assert!(sounds(&game).contains(&ROBOT_BREAKS));

        // One that comes back is among those here again.
        let far = [610.0, 0.0, 100.0];
        game.shots = vec![Shot {
            weapon: 0,
            position: far,
            direction: [-1.0, 0.0, 0.0],
            age: 0.0,
            by_player: true,
            is_followed: false,
            beyond: Some(0),
        }];
        game.update(&here, &passages, &CAMERA, 0.0, Orders::default(), 1.0 / 30.0);
        assert!(game.shots[0].beyond.is_none() && game.shots[0].direction[0] < -0.9);
        // Who goes through sees it behind the gate.
        game.pass(&passages[0]);
        assert_eq!((game.shots[0].beyond, game.level.as_str()), (Some(0), "next"));
    }

    #[test]
    fn friendly_robots_fight_when_they_had_enough() {
        let scene = scene(false);
        let robot = |kind, y| Robot::new(kind, [900.0, y, 0.0], std::f32::consts::PI);
        // The big one stands a lot.
        let mut game = game(vec![robot(6, 300.0), robot(1, 0.0)], Vec::new());
        game.mood = 20;
        let room = Room { level: "", scene: &scene, passage: None };
        // One shot is forgiven, by the one that was hit as well.
        game.damage_robot(room, 0, 1);
        play(&mut game, &scene, Orders::default(), 10.0);
        assert_eq!((game.mood, game.player.health), (18, MAX_HEALTH));
        for _ in 0..20 {
            game.damage_robot(room, 0, 1);
        }
        play(&mut game, &scene, Orders::default(), 10.0);
        assert!(game.player.health < MAX_HEALTH);
    }

    /// A place with so many levels.
    fn crew(robots: Robots, finds: Vec<(usize, u32)>, levels: usize) -> Crew {
        Crew { robots, all: robots, finds, zones: levels, levels, ..Crew::default() }
    }

    #[test]
    fn everything_is_divided_among_the_levels() {
        let mut scene = scene(false);
        let places = |x| (0_u8..9).map(|i| [x, 200.0 * f32::from(i), 0.0]).collect::<Vec<_>>();
        (scene.places.robots, scene.places.items) = (places(900.0), places(800.0));
        let robots = Robots::guards(12);
        let mut random = Random::new(4);
        // Cans of 10, and one of something else in each level while there is any.
        let finds = vec![(24, 1), (FUEL, 65), (7, 2)];
        let crew = Crew { can: 10, is_entrance: true, ..crew(robots, finds, 3) };
        let count = |level: &Population, kind| {
            level.items.iter().filter(|item| item.kind == kind && item.cargo.is_some()).count()
        };
        let mut divided = crew.clone();
        let levels: Vec<_> =
            (0..3).map(|_| Population::of(&mut divided, &scene, &mut random)).collect();
        let robots: Vec<_> = levels.iter().map(|level| level.robots.len()).collect();
        assert_eq!(robots, [9, 1, 2], "guards fill the first level");
        let items: Vec<_> =
            levels.iter().map(|l| [24, FUEL, 7].map(|kind| count(l, kind))).collect();
        assert_eq!(items, [[1, 2, 1], [0, 2, 1], [0, 2, 0]]);
        assert_eq!(divided.finds, [(FUEL, 5)], "less than a can");
        // Friends have it all where they store things.
        let mut stored = Crew { is_stored: true, ..crew };
        let level = Population::of(&mut stored, &scene, &mut random);
        assert_eq!(count(&level, FUEL), 2);
        scene.rooms = vec![parkan_formats::level::Room { kind: 31, danger: None }];
        let level = Population::of(&mut stored, &scene, &mut random);
        assert_eq!(count(&level, FUEL), 4);
    }

    #[test]
    fn robots_are_where_they_work() {
        let mut scene = scene(false);
        let room = |kind| parkan_formats::level::Room { kind, danger: None };
        scene.rooms = vec![room(0), room(21), room(22), room(1), room(0)];
        let places = (0_u8..15).map(|i| ([900.0, 200.0 * f32::from(i), 0.0], i / 3));
        scene.rivals.places = places.collect();
        scene.rivals.absent = vec![4];
        scene.places.robots = scene.rivals.places.iter().map(|&(place, _)| place).collect();
        let mut crew = Crew {
            works: Some(Works { shafts: 1, shops: 1 }),
            makers: Makers { guards: 2, workers: 4 },
            ..crew(Robots { guards: 0, miners: 4, workers: 2 }, Vec::new(), 2)
        };
        let mut random = Random::new(4);
        let mut rooms = |crew: &mut Crew| {
            let level = crew.populate(&scene, &mut random);
            let robots = level.robots.iter().map(|robot| {
                assert_eq!(robot.kind().prototypes(), KINDS[4].prototypes());
                (robot.duty, scene.rivals.room_of(robot.body().feet).unwrap())
            });
            robots.collect::<Vec<_>>()
        };
        // Three have room in the shaft, and two in the shop.
        let [mine, shop] = [(Duty::Mine, 1), (Duty::Plant, 3)];
        assert_eq!(rooms(&mut crew), [shop, shop, mine, mine, mine]);
        assert_eq!(rooms(&mut crew), [mine]);
        (crew.robots, crew.all) = (Robots::guards(20), Robots::guards(20));
        (crew.is_entrance, crew.makers.guards) = (true, 4);
        assert_eq!(rooms(&mut crew).len(), 9, "nobody is where nobody can go");
    }

    #[test]
    fn robots_without_room_are_not_missed() {
        let mut scene = scene(false);
        scene.places.robots = vec![[900.0, 0.0, 0.0]];
        let mut game = Game::new(5, 1);
        game.crew = Some(crew(Robots::guards(5), Vec::new(), 1));
        let crew = game.crew.as_mut().unwrap();
        let population = Population::of(crew, &scene, &mut game.random);
        game.levels.insert(String::new(), population);
        assert_eq!((game.deeds().broken.all(), game.deeds().cleared), (0, false));
        game.population("").robots.clear();
        assert_eq!((game.deeds().broken.all(), game.deeds().cleared), (1, true));
    }

    #[test]
    fn shots_put_out_lamps() {
        let mut scene = scene(false);
        let sprite = Sprite {
            center: [500.0, 0.0, EYE_HEIGHT],
            size: 64.0,
            frames: vec![],
            glow: true,
            mirrored: false,
        };
        scene.lamps = vec![Lamp { sprite, broken: false }];
        let mut game = game(Vec::new(), Vec::new());
        play(&mut game, &scene, FIRE, 0.1);
        assert!(game.lights(None).next().is_some(), "shots shine");
        for _ in 0..60 {
            play(&mut game, &scene, FIRE, 0.1);
            scene.break_lamps(game.broken_lamps());
        }
        assert_eq!(game.broken_lamps(), [0], "only once");
        assert!(scene.lamps[0].broken);
    }

    #[test]
    fn robots_shoot_the_player_until_dead() {
        let robots = (0_u8..4)
            .map(|i| Robot::new(1, [900.0, f32::from(i) * 150.0, 0.0], std::f32::consts::PI));
        let mut game = game(robots.collect(), Vec::new());
        play(&mut game, &scene(false), Orders::default(), 60.0);
        assert!(game.is_over());
        assert_eq!(game.player.health, 0);
        assert_eq!(sounds(&game).iter().filter(|&&sound| sound == PLAYER_DIES).count(), 1);
        let shots = game.player.ammo;
        play(&mut game, &scene(false), FIRE, 1.0);
        assert_eq!(game.player.ammo, shots, "the dead do not shoot");
    }

    #[test]
    fn music_follows_the_fight() {
        let scene = scene(false);
        let robot = Robot::new(0, [500.0, 0.0, 0.0], 0.0);
        let mut game = game(vec![robot], Vec::new());
        assert_eq!(game.tone(), Tone::Calm);
        let room = Room { level: "", scene: &scene, passage: None };
        game.damage_robot(room, 0, 0);
        assert_eq!(game.tone(), Tone::Fight);
        game.fight = 0.0;
        game.population("").robots.clear();
        assert_eq!(game.tone(), Tone::Cleared);
        game.damage_player(10_000);
        play(&mut game, &scene, Orders::default(), 0.1);
        assert_eq!(game.tone(), Tone::Dead, "even while others still shoot");
    }

    #[test]
    fn places_heal_and_hurt() {
        let mut game = game(Vec::new(), Vec::new());
        let healer = Influence { heals: true, danger: None };
        game.feel(healer, 1.0);
        assert!(game.message().is_none(), "nothing to heal");
        game.player.health = 1;
        for _ in 0..14 {
            game.feel(healer, 0.1);
        }
        assert!((40..60).contains(&game.player.health), "{}", game.player.health);
        for _ in 0..20 {
            game.feel(healer, 0.1);
        }
        assert_eq!(game.player.health, MAX_HEALTH);
        assert_eq!(game.message(), Some("YOUR SHIELD IS RECOVERED"));
        let danger = Influence { heals: false, danger: Some(Danger::Heat) };
        for _ in 0..350 {
            game.feel(danger, 0.1);
        }
        assert_eq!(game.player.health, MAX_HEALTH - 2);
        assert_eq!(game.danger().map(|(danger, _)| danger), Some(Danger::Heat));
        game.feel(Influence::default(), 0.1);
        assert!(game.danger().is_none());
        game.player.health = 0;
        game.feel(healer, 10.0);
        assert!(game.is_over(), "the dead are not healed");
    }

    #[test]
    fn weapons_need_ammunition_and_time() {
        let mut game = game(Vec::new(), Vec::new());
        game.choose_weapon(1);
        play(&mut game, &scene(false), FIRE_OTHER, 2.0);
        let left = game.player.ammo[1];
        assert!((15..=17).contains(&left), "{left}");
        play(&mut game, &scene(false), FIRE_OTHER, 20.0);
        assert_eq!(game.player.ammo[1], 0);
        assert_eq!(sounds(&game).iter().filter(|&&sound| sound == 15).count(), 20);
        assert_eq!(game.player.ammo[0], WEAPONS[0].capacity, "the laser has its own trigger");
        for wrong in [0, 9] {
            game.choose_weapon(wrong);
            assert_eq!(game.player.gun(), 1);
        }
        play(&mut game, &scene(false), Orders { fire: [true; GUNS] }, 0.1);
        assert!(game.player.ammo[0] < WEAPONS[0].capacity && game.player.readiness()[0] < 1.0);
        play(&mut game, &scene(false), Orders::default(), 2.0);
        assert!(game.player.readiness().iter().all(|&ready| ready >= 1.0));
    }

    #[test]
    fn items_are_taken_when_they_help() {
        let item = |kind| Item { kind, position: [30.0, 0.0, 0.0], cargo: None };
        let far = Item { kind: FIRST_AMMO, position: [500.0, 0.0, 0.0], cargo: None };
        let mut game = game(Vec::new(), vec![item(FIRST_AMMO), item(27), item(6), far]);
        play(&mut game, &scene(false), Orders::default(), 1.0);
        assert_eq!(game.player.ammo[1..3], [WEAPONS[1].capacity, PACKS[1]]);
        assert_eq!(game.player.cargo[&6], 1);
        assert_eq!(game.levels[""].items.len(), 2, "not needed, too far");
        game.player.ammo[1] = 15;
        play(&mut game, &scene(false), Orders::default(), 1.0);
        assert_eq!(game.player.ammo[1], WEAPONS[1].capacity, "no more than the gun holds");
        assert_eq!(game.levels[""].items.len(), 1);
    }

    #[test]
    fn clans_dislike_thieves() {
        for (is_own, relation) in [(false, THEFT), (true, 0)] {
            let item = Item { kind: 9, position: [30.0, 0.0, 0.0], cargo: Some(1) };
            let mut game = game(Vec::new(), vec![item]);
            game.mood = 0;
            game.crew = Some(Crew { is_own, ..Crew::default() });
            play(&mut game, &scene(false), Orders::default(), 1.0);
            assert_eq!((game.player.cargo[&9], game.mood), (1, relation));
        }
    }

    #[test]
    fn broken_robots_leave_their_remains() {
        for kind in 0..robot::KINDS.len() {
            let mut game = game(vec![Robot::new(kind, [900.0, 0.0, 0.0], 0.0)], Vec::new());
            game.population("").robots[0].damage(1000, BROKEN);
            play(&mut game, &scene(false), Orders::default(), 0.5);
            assert_eq!((game.levels[""].robots.len(), game.levels[""].items.len()), (1, 0));
            play(&mut game, &scene(false), Orders::default(), 1.0);
            let Population { robots, items, .. } = &game.levels[""];
            assert!(robots.is_empty(), "{kind} is still seen");
            let remains: Vec<_> = items.iter().map(|item| (item.kind, item.position)).collect();
            let expected = [(CORPSE, [900.0, 0.0, 0.0])];
            // The flying one and the big one leave nothing.
            assert_eq!(remains, expected[..usize::from(![2, 3].contains(&kind))], "{kind}");
            assert_eq!(game.robots_left(), 0);
        }
    }

    #[test]
    fn hidden_things_are_in_secret_places() {
        let mut open = scene(false);
        open.places.items = vec![[800.0, 0.0, 0.0]];
        let mut secret = scene(false);
        secret.places.items = open.places.items.clone();
        secret.places.secrets = vec![[700.0, 0.0, 0.0], [600.0, 0.0, 0.0]];
        let mut found = [0; 3];
        for seed in 0..100 {
            let mut random = Random::new(seed);
            let mut crew = Crew { secrets: 2, ..crew(Robots::default(), vec![(24, 1)], 4) };
            for (i, scene) in [&open, &secret, &secret, &open].into_iter().enumerate() {
                let level = Population::of(&mut crew, scene, &mut random);
                for item in level.items.iter().filter(|item| item.kind == 24) {
                    assert!(scene.places.secrets.contains(&item.position));
                    found[i] += 1;
                }
            }
        }
        assert_eq!(found.iter().sum::<i32>(), 100);
        assert!(found[0] == 0 && (30..70).contains(&found[1]), "{found:?}");
    }

    #[test]
    fn bodies_are_hit_from_all_sides() {
        let body = Body { feet: [100.0, 0.0, 50.0], radius: 10.0, height: 100.0 };
        let hit = |from, to| body.hit(from, to);
        assert_eq!(hit([0.0, 0.0, 60.0], [180.0, 0.0, 60.0]), Some(0.5));
        assert_eq!(hit([0.0, 0.0, 60.0], [80.0, 0.0, 60.0]), None);
        assert_eq!(hit([0.0, 20.0, 60.0], [180.0, 20.0, 60.0]), None);
        assert_eq!(hit([0.0, 0.0, 40.0], [180.0, 0.0, 40.0]), None);
        assert_eq!(hit([100.0, 0.0, 60.0], [100.0, 0.0, 300.0]), Some(0.0));
        assert_eq!(hit([200.0, 0.0, 60.0], [300.0, 0.0, 60.0]), None);
    }

    #[test]
    fn nobody_appears_next_to_the_player() {
        let mut scene = scene(false);
        scene.places.robots = (0_u8..20).map(|i| [f32::from(i) * 100.0, 0.0, 0.0]).collect();
        let level = Population::new(&scene, [0.0; 3], &mut Random::new(3));
        assert_eq!(level.robots.len(), MAX_ROBOTS);
        assert!(level.robots.iter().all(|robot| robot.body().feet[0] > CLEARANCE));
    }

    #[test]
    fn what_is_in_the_middle_of_the_view_is_named() {
        let open = scene(false);
        let mut game = Game::new(1, 1);
        game.level = "here".to_owned();
        let level = game.levels.entry("here".to_owned()).or_default();
        level.items = vec![
            Item { kind: FUEL, position: [900.0, 0.0, 150.0], cargo: Some(27) },
            Item { kind: 6, position: [1000.0, 400.0, 150.0], cargo: None },
        ];
        game.look(&open, &CAMERA, 1.0);
        assert_eq!(game.message(), Some("YOU SEE: FUEL (27 UNITS)"));
        game.look(&open, &Camera { yaw: 0.38, ..CAMERA }, 1.0);
        assert_eq!(game.message(), Some("YOU SEE: SPARE PARTS"));
        game.look(&open, &Camera { yaw: 0.2, ..CAMERA }, 1.0);
        assert!(game.message().is_none(), "neither is in the middle");
        game.look(&scene(true), &CAMERA, 1.0);
        assert!(game.message().is_none(), "it is behind a wall");
        game.look(&open, &CAMERA, 1.0);
        game.say("NEWS");
        assert_eq!(game.message(), Some("NEWS"));
    }

    #[test]
    fn the_view_follows_a_rocket_until_it_hits() {
        let scene = scene(true);
        let mut game = Game::new(1, 1);
        game.player.ammo = [2000; 4];
        let other = Orders { fire: [true, true] };
        game.update(&scene, &[], &CAMERA, 0.0, other, 0.01);
        assert!(game.followed().is_none(), "not asked for");
        (0..200).for_each(|_| {
            game.update(&scene, &[], &CAMERA, 0.0, Orders::default(), 0.05);
        });
        game.follows_shots = true;
        game.update(&scene, &[], &CAMERA, 0.0, other, 0.001);
        let place = game.followed().expect("it was just shot");
        assert!(place[0] > 0.0 && place[1] < 0.0, "that of the right gun: {place:?}");
        (0..200).for_each(|_| {
            game.update(&scene, &[], &CAMERA, 0.0, Orders::default(), 0.05);
        });
        assert!(game.followed().is_none());
    }
}
