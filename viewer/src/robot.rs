//! Robots: they walk around, chase the player and shoot.

use crate::game::{Body, Random, unit};
use crate::render::{Camera, Point, subtract};
use crate::scene::Scene;
use crate::walk::{EYE_HEIGHT, Walker, obstacle};
use serde::{Deserialize, Serialize};

/// How far robots see, and how near they come.
const SIGHT: f32 = 2600.0;
const RANGE: f32 = 1500.0;
const NEAR: f32 = 320.0;
/// Seconds of a run or death picture, and of an attack picture.
const FRAME: f32 = 0.13;
const ATTACK_FRAME: f32 = 0.16;
/// The attack picture on which the shot leaves.
const FIRING_FRAME: usize = 2;
/// Broken robots lie for a while.
const REST: f32 = 6.0;
const DIRECTIONS: usize = 8;

/// The type numbers of the game are the index plus 101.
pub const KINDS: [Kind; 10] = [
    kind(19, 60, 0, 170.0, None),
    kind(7, 60, 1, 190.0, Some(25)),
    kind(30, 60, 0, 230.0, None),
    kind(41, 60, 2, 120.0, Some(26)),
    kind(52, 100, 1, 170.0, Some(27)),
    kind(63, 60, 1, 180.0, Some(28)),
    kind(74, 550, 3, 100.0, Some(29)),
    kind(85, 60, 0, 170.0, Some(30)),
    kind(96, 60, 2, 130.0, Some(31)),
    kind(107, 120, 0, 150.0, Some(32)),
];

/// Strength and pictures are from `WALK3D.DLL` and `PARKAN.SCT`; weapons and
/// speeds are guesses.
pub struct Kind {
    /// The first of its prototypes: eight directions, death, attack, rest.
    prototype: usize,
    health: i32,
    pub weapon: usize,
    speed: f32,
    /// The sound it makes when it sees the player.
    voice: Option<usize>,
}

const fn kind(
    prototype: usize,
    health: i32,
    weapon: usize,
    speed: f32,
    voice: Option<usize>,
) -> Kind {
    Kind { prototype, health, weapon, speed, voice }
}

impl Kind {
    pub fn prototypes(&self) -> std::ops::Range<usize> {
        self.prototype..self.prototype + DIRECTIONS + 3
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Robot {
    kind: usize,
    view: Camera,
    walker: Walker,
    health: i32,
    task: Task,
    /// Seconds since the task began.
    clock: f32,
    /// Seconds until it can shoot again.
    pause: f32,
    /// Where the player was last seen.
    trail: Option<Point>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
enum Task {
    Rest,
    Walk(Point),
    Attack { fired: bool },
    Broken,
}

pub enum Act {
    Speak(usize),
    Fire { from: Point, direction: Point },
}

impl Robot {
    pub fn new(kind: usize, [x, y, z]: Point, yaw: f32) -> Self {
        let view = Camera { position: [x, y, z + EYE_HEIGHT], yaw, pitch: 0.0 };
        Self {
            kind,
            view,
            walker: Walker::new(&view),
            health: KINDS[kind].health,
            task: Task::Rest,
            clock: 0.0,
            pause: 1.0,
            trail: None,
        }
    }

    /// Whether a saved robot can exist.
    pub fn is_valid(&self) -> bool {
        self.kind < KINDS.len()
    }

    pub fn kind(&self) -> &'static Kind {
        &KINDS[self.kind]
    }

    pub fn body(&self) -> Body {
        let [x, y, _] = self.view.position;
        Body { feet: [x, y, self.walker.feet], radius: 55.0, height: 230.0 }
    }

    pub fn is_broken(&self) -> bool {
        self.task == Task::Broken
    }

    pub fn is_gone(&self) -> bool {
        self.is_broken() && self.clock > REST
    }

    /// It breaks if less than `least` of its strength is left, and goes to
    /// see who shot otherwise.
    pub fn damage(&mut self, damage: i32, least: i32, shooter: Point) {
        self.health -= damage;
        self.trail = Some(shooter);
        if self.health < least {
            self.begin(Task::Broken);
        }
    }

    fn begin(&mut self, task: Task) {
        self.task = task;
        self.clock = 0.0;
    }

    pub fn update(
        &mut self,
        scene: &Scene,
        player: Option<Body>,
        random: &mut Random,
        seconds: f32,
    ) -> Option<Act> {
        self.clock += seconds;
        self.pause -= seconds;
        if self.is_broken() {
            return None;
        }
        let target = player.map(|body| [body.feet[0], body.feet[1], body.feet[2] + 120.0]);
        let seen = target.filter(|&target| self.sees(scene, target));
        let noticed = seen.is_some() && self.trail.is_none();
        if let Some(target) = seen {
            self.trail = Some(target);
        }
        let act = match self.task {
            Task::Attack { fired } => self.attack(seen, fired, random),
            _ if seen.is_some_and(|target| self.may_shoot(target)) => {
                self.begin(Task::Attack { fired: false });
                None
            }
            Task::Walk(goal) => {
                self.advance(scene, goal, seen.is_some(), seconds);
                None
            }
            _ => {
                self.choose_goal(scene, random);
                None
            }
        };
        let voice = self.kind().voice.filter(|_| noticed).map(Act::Speak);
        act.or(voice)
    }

    fn sees(&self, scene: &Scene, target: Point) -> bool {
        let away = subtract(target, self.view.position);
        let distance = away[0].hypot(away[1]);
        let forward = self.view.forward();
        // Behind its back only if it already knows, or if someone is close.
        let ahead = away[0] * forward[0] + away[1] * forward[1] > 0.0;
        distance < SIGHT
            && (ahead || self.trail.is_some() || distance < NEAR)
            && obstacle(scene, self.view.position, target).is_none()
    }

    fn may_shoot(&self, target: Point) -> bool {
        let away = subtract(target, self.view.position);
        self.pause <= 0.0 && away[0].hypot(away[1]) < RANGE
    }

    fn attack(&mut self, seen: Option<Point>, fired: bool, random: &mut Random) -> Option<Act> {
        let frame = (self.clock / ATTACK_FRAME) as usize;
        if let Some(target) = seen {
            self.face(target);
        }
        if frame >= 2 * FIRING_FRAME {
            self.pause = 0.8 + random.below(1200) as f32 / 1000.0;
            self.begin(Task::Rest);
        } else if frame >= FIRING_FRAME && !fired {
            self.task = Task::Attack { fired: true };
            let [x, y, z] = self.view.position;
            let from = [x, y, z - 20.0];
            let target = seen.or(self.trail)?;
            let aim = unit(subtract(target, from));
            let direction = unit(aim.map(|value| value + random.spread() * 0.035));
            return Some(Act::Fire { from, direction });
        }
        None
    }

    fn face(&mut self, target: Point) {
        let away = subtract(target, self.view.position);
        self.view.yaw = away[1].atan2(away[0]);
    }

    fn advance(&mut self, scene: &Scene, goal: Point, seen: bool, seconds: f32) {
        self.face(goal);
        let old = self.view.position;
        let away = subtract(goal, old);
        let distance = away[0].hypot(away[1]);
        let step = (self.kind().speed * seconds).min(distance);
        let (sin, cos) = self.view.yaw.sin_cos();
        self.walker.walk(&mut self.view, scene, [cos * step, sin * step], false, seconds);
        let new = self.view.position;
        let moved = (new[0] - old[0]).hypot(new[1] - old[1]);
        let near = distance < if seen { NEAR } else { 40.0 };
        // Someone in sight may have moved.
        let outdated = seen && self.clock > 1.0;
        if near || outdated || moved < step * 0.3 {
            if !seen && (near || moved < step * 0.3) {
                self.trail = None;
            }
            self.begin(Task::Rest);
        }
    }

    /// Goes after the player, or to a place it can walk to in a straight line.
    fn choose_goal(&mut self, scene: &Scene, random: &mut Random) {
        if let Some(goal) = self.trail {
            let away = subtract(goal, self.view.position);
            if away[0].hypot(away[1]) > NEAR {
                self.begin(Task::Walk(goal));
            } else if self.clock > 3.0 {
                self.trail = None;
            }
            return;
        }
        let places = &scene.places;
        let count = places.robots.len() + places.items.len();
        if self.clock < 1.5 || count == 0 {
            return;
        }
        let chosen = random.below(count);
        let mut all = places.robots.iter().chain(&places.items);
        let Some(&[x, y, z]) = all.nth(chosen) else { return };
        let goal = [x, y, z + EYE_HEIGHT];
        if obstacle(scene, self.view.position, goal).is_none() {
            self.begin(Task::Walk(goal));
        } else {
            // Not all robots try again at the same time.
            self.clock = 1.0 + random.below(400) as f32 / 1000.0;
        }
    }

    /// The prototype and the number of the picture seen from a place.
    pub fn picture(&self, from: Point) -> (usize, usize) {
        let first = self.kind().prototype;
        let frame = (self.clock / FRAME) as usize;
        let direction = self.direction(from);
        match self.task {
            Task::Walk(_) => (first + direction, frame),
            Task::Broken => (first + DIRECTIONS, frame),
            Task::Attack { .. } => (first + DIRECTIONS + 1, (self.clock / ATTACK_FRAME) as usize),
            Task::Rest => (first + DIRECTIONS + 2, direction),
        }
    }

    /// 0 if it faces the place, 4 if it turns its back to it. In 2 it looks
    /// to the left.
    fn direction(&self, from: Point) -> usize {
        let away = subtract(from, self.view.position);
        let turned = away[1].atan2(away[0]) - self.view.yaw;
        let eighths = (turned / std::f32::consts::FRAC_PI_4).round() as i32;
        eighths.rem_euclid(8) as usize
    }
}
