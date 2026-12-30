//! Robots: they walk straight on, turn at obstacles, and shoot at the player
//! if they are hostile. The rules and numbers are those of `WALK3D.DLL`.

use crate::game::{Body, HEAD, unit};
use crate::render::{Camera, Point, subtract};
use crate::scene::Scene;
use crate::walk::{EYE_HEIGHT, Up, Walker, floor_below, obstacle};
use crate::works::Duty;
use parkan_space::random::Random;
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_4, FRAC_PI_8};

/// Robots act this often, or every few times.
const TICK: f32 = 0.09;
/// How far they walk each time, if they are not scaled.
const STEP: f32 = 30.0;
/// Pictures of an attack before and with the shot.
const AIMING: usize = 3;
/// How near the largest robot must be to shoot.
const SHORT_RANGE: f32 = 900.0;
const TALKING_RANGE: f32 = 512.0;
/// Seconds of a picture of a breaking robot.
const BREAKING_FRAME: f32 = 0.13;
/// How many pictures there are of each kind.
const BREAKING: [u8; 10] = [8, 8, 7, 9, 8, 8, 7, 7, 7, 7];
/// How much deeper the floor ahead may be. A guess.
const DROP: f32 = 100.0;
const KNEE: f32 = 50.0;
/// From the middle to a side, for each unit of height.
const WIDTH: f32 = 0.22;
/// Between a robot and a wall.
const GAP: f32 = 8.0;
const DIRECTIONS: usize = 8;

/// The type numbers of the game are the index plus 101.
pub const KINDS: [Kind; 10] = [
    kind(19, 60, [0.9, 256.0], [1, 4], &[-70.0, 70.0], 137.0, [50, 50, 0, 0], Some(24)),
    kind(7, 60, [1.0, 256.0], [2, 4], &[0.0], 95.0, [0, 50, 50, 0], Some(25)),
    kind(30, 60, [1.0, 128.0], [1, 5], &[16.0], 70.0, [50, 50, 0, 0], None),
    kind(41, 60, [0.91, 256.0], [2, 4], &[-40.0, 40.0], 60.0, [25, 25, 25, 25], Some(26)),
    kind(52, 100, [1.0, 256.0], [1, 4], &[70.0], 150.0, [75, 0, 0, 25], Some(27)),
    kind(63, 60, [1.0, 256.0], [1, 4], &[0.0], 77.0, [60, 0, 40, 0], Some(28)),
    kind(74, 550, [2.2, 256.0], [0, 4], &[-20.0, 20.0], 133.0, [25, 25, 25, 25], Some(29)),
    kind(85, 60, [1.0, 256.0], [1, 4], &[10.0], 80.0, [50, 0, 50, 0], Some(30)),
    kind(96, 60, [1.0, 256.0], [1, 4], &[-60.0, 60.0], 73.0, [0, 90, 0, 10], Some(31)),
    kind(107, 120, [1.0, 256.0], [1, 5], &[-50.0, 50.0], 133.0, [30, 30, 20, 20], Some(32)),
];

pub const SMALLEST: usize = 2;
const LARGEST: usize = 6;
/// The kinds that leave nothing when they break (`100134b3`).
const WITHOUT_REMAINS: [usize; 2] = [SMALLEST, 3];

pub struct Kind {
    /// The first of its prototypes: eight directions, death, attack.
    prototype: usize,
    health: i32,
    /// Everything about a robot grows with its scale.
    scale: f32,
    height: f32,
    /// How often it lets a tick pass, and how many pictures its attack has.
    delay: u8,
    attack: usize,
    /// Its guns: how far to the left, and how far below the top.
    guns: &'static [f32],
    gun_depth: f32,
    /// How many of a hundred shots are from each weapon.
    chances: [usize; 4],
    /// The sound it makes near the player.
    voice: Option<usize>,
}

#[expect(clippy::too_many_arguments, reason = "keeps the table of robots readable")]
const fn kind(
    prototype: usize,
    health: i32,
    [scale, size]: [f32; 2],
    [delay, attack]: [u8; 2],
    guns: &'static [f32],
    gun_depth: f32,
    chances: [usize; 4],
    voice: Option<usize>,
) -> Kind {
    let (height, attack) = (scale * size, attack as usize);
    Kind { prototype, health, scale, height, delay, attack, guns, gun_depth, chances, voice }
}

impl Kind {
    pub fn prototypes(&self) -> std::ops::Range<usize> {
        self.prototype..self.prototype + DIRECTIONS + 2
    }

    /// Seconds between decisions.
    fn pause(&self) -> f32 {
        TICK * (f32::from(self.delay) + 1.0)
    }

    fn step(&self) -> f32 {
        STEP * self.scale
    }

    /// Whether there is room for it.
    pub fn fits(&self, scene: &Scene, [x, y, z]: Point) -> bool {
        obstacle(scene, [x, y, z + KNEE], [x, y, z + self.height * 0.9]).is_none()
    }

    fn choose_weapon(&self, random: &mut Random) -> usize {
        let mut number = random.below(100);
        let chosen = self.chances.iter().position(|&chance| {
            let chosen = number < chance;
            number = number.saturating_sub(chance);
            chosen
        });
        chosen.unwrap_or(0)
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
    /// Seconds until the next decision.
    pause: f32,
    /// How much less room than it needs it puts up with, from 0 to 1, where
    /// there is no better way.
    #[serde(default)]
    squeeze: f32,
    #[serde(default)]
    pub duty: Duty,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
enum Task {
    Walk,
    Attack { fired: bool },
    Broken,
}

pub enum Act {
    Speak(usize),
    /// Each shot has a place and a direction.
    Fire {
        weapon: usize,
        shots: Vec<[Point; 2]>,
    },
}

impl Robot {
    pub fn new(kind: usize, [x, y, z]: Point, yaw: f32) -> Self {
        let view = Camera { position: [x, y, z + EYE_HEIGHT], yaw, pitch: 0.0 };
        Self {
            kind,
            view,
            walker: Walker::new(&view),
            health: KINDS[kind].health,
            task: Task::Walk,
            clock: 0.0,
            pause: 1.0,
            squeeze: 0.0,
            duty: Duty::Guard,
        }
    }

    /// Whether a saved robot can exist.
    pub fn is_valid(&self) -> bool {
        self.kind < KINDS.len() && (0.0..=1.0).contains(&self.squeeze)
    }

    pub fn kind(&self) -> &'static Kind {
        &KINDS[self.kind]
    }

    fn feet(&self) -> Point {
        let [x, y, _] = self.view.position;
        [x, y, self.walker.feet]
    }

    pub fn body(&self) -> Body {
        let height = self.kind().height;
        Body { feet: self.feet(), radius: height * WIDTH, height: height * 0.9 }
    }

    pub fn is_broken(&self) -> bool {
        self.task == Task::Broken
    }

    /// Whether it is broken, and nothing is to be seen of it any more.
    pub fn is_gone(&self) -> bool {
        self.is_broken() && self.clock >= f32::from(BREAKING[self.kind]) * BREAKING_FRAME
    }

    /// Whether another robot can be made of what is left of it.
    pub fn has_remains(&self) -> bool {
        !WITHOUT_REMAINS.contains(&self.kind)
    }

    /// It breaks if less than `least` of its strength is left, and turns to
    /// who shot otherwise.
    pub fn damage(&mut self, damage: i32, least: i32, shooter: Point) {
        self.health -= damage;
        if self.health < least {
            self.begin(Task::Broken);
        } else {
            self.notice(shooter);
        }
    }

    /// Turns to somebody, unless it is busy.
    pub fn notice(&mut self, place: Point) {
        if self.task == Task::Walk {
            self.face(place);
        }
    }

    fn begin(&mut self, task: Task) {
        self.task = task;
        self.clock = 0.0;
        self.pause = self.kind().pause();
    }

    /// The mood is below 0 if robots dislike the player.
    pub fn update(
        &mut self,
        scene: &Scene,
        player: Option<Body>,
        mood: i32,
        random: &mut Random,
        seconds: f32,
    ) -> Option<Act> {
        self.clock += seconds;
        let target =
            player.map(|body| [body.feet[0], body.feet[1], body.feet[2] + body.height - HEAD]);
        match self.task {
            Task::Walk => {
                self.advance(scene, seconds);
                self.pause -= seconds;
                if self.pause > 0.0 {
                    return None;
                }
                self.pause = self.kind().pause();
                self.decide(scene, target?, mood, random)
            }
            Task::Attack { fired } => self.attack(scene, target, fired, random),
            Task::Broken => None,
        }
    }

    fn advance(&mut self, scene: &Scene, seconds: f32) {
        if !self.is_free(scene, self.view.yaw, self.squeeze) {
            return;
        }
        let way = self.kind().step() / self.kind().pause() * seconds;
        let (sin, cos) = self.view.yaw.sin_cos();
        self.walker.walk(&mut self.view, scene, [cos * way, sin * way], Up::No, seconds);
    }

    fn decide(
        &mut self,
        scene: &Scene,
        target: Point,
        mood: i32,
        random: &mut Random,
    ) -> Option<Act> {
        let angry = |limit: i32, random: &mut Random| mood < limit - random.below_i32(15);
        if angry(-5, random) && self.may_shoot(scene, target) {
            self.face(target);
            self.begin(Task::Attack { fired: false });
            return None;
        }
        // Friends come too, to talk.
        let comes = angry(0, random) && random.below(100) < 7;
        if comes || mood > 0 && random.below(100) < 5 {
            self.face(target);
        }
        self.turn_at_obstacles(scene, random);
        let [x, y, _] = subtract(target, self.view.position);
        let talks = x.hypot(y) < TALKING_RANGE && random.below(100) < 3;
        self.kind().voice.filter(|_| talks).map(Act::Speak)
    }

    /// Whether it can go on in a direction. The original only looks straight
    /// ahead, and half of a robot may walk inside of a wall.
    fn is_free(&self, scene: &Scene, yaw: f32, squeeze: f32) -> bool {
        let [x, y, z] = self.feet();
        let side = (self.kind().height * WIDTH + GAP) * (1.0 - squeeze);
        let way = self.kind().step() + side.max(36.0);
        let (sin, cos) = yaw.sin_cos();
        let ahead = [x + cos * way, y + sin * way];
        let at = |[x, y]: [f32; 2], height: f32| [x, y, z + height];
        let floor = floor_below(scene, at(ahead, KNEE));
        floor.is_some_and(|floor| floor > z - DROP)
            && obstacle(scene, at([x, y], KNEE), at(ahead, KNEE)).is_none()
            && self.kind().fits(scene, at(ahead, 0.0))
            && (squeeze >= 1.0
                || [side, 0.0, -side].into_iter().all(|side| {
                    let aside = |[x, y]: [f32; 2]| [x - sin * side, y + cos * side];
                    let (here, there) = (aside([x, y]), aside(ahead));
                    // Pipes and tables are above the knees.
                    [KNEE, self.kind().height * 0.5].into_iter().all(|height| {
                        obstacle(scene, at([x, y], height), at(here, height)).is_none()
                            && obstacle(scene, at(here, height), at(there, height)).is_none()
                    })
                }))
    }

    /// Looks to both sides for the nearest direction that is free.
    fn turn_at_obstacles(&mut self, scene: &Scene, random: &mut Random) {
        let side = if random.below(2) == 0 { FRAC_PI_8 } else { -FRAC_PI_8 };
        let turns = (1_u8..=8).flat_map(|n| [f32::from(n) * side, f32::from(n) * -side]);
        let turns = std::iter::once(0.0).chain(turns);
        let directions: Vec<_> = turns.map(|turn| self.view.yaw + turn).collect();
        for squeeze in [0.0, 0.4, 1.0] {
            let mut free = directions.iter().filter(|&&yaw| self.is_free(scene, yaw, squeeze));
            if let Some(&yaw) = free.next() {
                (self.view.yaw, self.squeeze) = (yaw, squeeze);
                return;
            }
        }
    }

    /// Where its guns are, and how far each is from the middle. Without those
    /// that stick through a wall.
    fn guns(&self, scene: &Scene) -> impl Iterator<Item = [Point; 2]> {
        let kind = self.kind();
        let [x, y, z] = self.feet();
        let (sin, cos) = self.view.yaw.sin_cos();
        let up = z + kind.height - kind.gun_depth * kind.scale;
        let guns = kind.guns.iter().map(move |left| {
            let left = left * kind.scale;
            let aside = [-sin * left, cos * left, 0.0];
            [[x + aside[0], y + aside[1], up], aside]
        });
        guns.filter(move |&[gun, _]| obstacle(scene, [x, y, up], gun).is_none())
    }

    fn may_shoot(&self, scene: &Scene, target: Point) -> bool {
        // The three pictures from behind do not turn into an attack.
        let [x, y, _] = subtract(target, self.view.position);
        self.direction(target).abs_diff(DIRECTIONS / 2) > 1
            && (self.kind != LARGEST || x.hypot(y) < SHORT_RANGE)
            && self.guns(scene).any(|[gun, _]| obstacle(scene, gun, target).is_none())
    }

    fn attack(
        &mut self,
        scene: &Scene,
        target: Option<Point>,
        fired: bool,
        random: &mut Random,
    ) -> Option<Act> {
        let ticks = (self.clock / TICK) as usize;
        if ticks > self.kind().attack {
            self.begin(Task::Walk);
        } else if ticks >= AIMING && !fired {
            self.task = Task::Attack { fired: true };
            let target = target?;
            // Two guns shoot side by side, not at one point.
            let shots = self.guns(scene).map(|[gun, aside]| {
                let aside = if self.kind().guns.len() > 1 { aside } else { [0.0; 3] };
                let target = std::array::from_fn(|i| target[i] + aside[i]);
                [gun, unit(subtract(target, gun))]
            });
            return Some(Act::Fire {
                weapon: self.kind().choose_weapon(random),
                shots: shots.collect(),
            });
        }
        None
    }

    fn face(&mut self, target: Point) {
        let away = subtract(target, self.view.position);
        self.view.yaw = away[1].atan2(away[0]);
    }

    /// The prototype and the number of the picture seen from a place.
    pub fn picture(&self, from: Point) -> (usize, usize) {
        let first = self.kind().prototype;
        let ticks = |tick: f32| (self.clock / tick) as usize;
        match self.task {
            Task::Walk => (first + self.direction(from), ticks(self.kind().pause())),
            Task::Broken => (first + DIRECTIONS, ticks(BREAKING_FRAME)),
            Task::Attack { .. } => (first + DIRECTIONS + 1, ticks(TICK).saturating_sub(1)),
        }
    }

    /// 0 if it faces the place, 4 if it turns its back to it. In 2 it looks
    /// to the left.
    fn direction(&self, from: Point) -> usize {
        let away = subtract(from, self.view.position);
        let turned = away[1].atan2(away[0]) - self.view.yaw;
        let eighths = (turned / FRAC_PI_4).round() as i32;
        eighths.rem_euclid(8) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::Solid;

    /// A floor that ends at -1000 and 1000 of the first axis, and a wall at
    /// 600.
    fn scene() -> Scene {
        let (near, far) = (1000.0, 9000.0);
        let floor = [[-near, -far, 0.0], [near, -far, 0.0], [near, far, 0.0], [-near, far, 0.0]];
        let wall = [[600.0, -4.0 * far, -far], [600.0, 4.0 * far, -far], [600.0, 0.0, 4.0 * far]];
        let triangles = [[floor[0], floor[1], floor[2]], [floor[0], floor[2], floor[3]], wall];
        Scene {
            solids: triangles.map(|corners| Solid::new(corners, None)).into(),
            ..Scene::default()
        }
    }

    const PLAYER: Body = Body { feet: [0.0; 3], radius: 34.0, height: 172.0 };

    fn play(robot: &mut Robot, player: Body, mood: i32, seconds: f32) -> Vec<Act> {
        let (scene, mut random) = (scene(), Random::new(7));
        let steps = 0..(seconds * 30.0) as usize;
        let act = |_| robot.update(&scene, Some(player), mood, &mut random, 1.0 / 30.0);
        steps.filter_map(act).collect()
    }

    #[test]
    fn walks_until_a_wall_or_an_edge() {
        for yaw in [0.0, std::f32::consts::PI] {
            for kind in 0..KINDS.len() {
                let mut robot = Robot::new(kind, [0.0; 3], yaw);
                for _ in 0..120 {
                    play(&mut robot, PLAYER, 0, 1.0);
                    let [x, _, z] = robot.body().feet;
                    assert!((-1000.0..600.0).contains(&x) && z == 0.0, "{kind}: {x} {z}");
                }
            }
        }
    }

    #[test]
    fn only_hostile_robots_shoot_and_only_ahead() {
        let shots = |mood, yaw, seconds| {
            let mut robot = Robot::new(0, [-900.0, 0.0, 0.0], yaw);
            let acts = play(&mut robot, PLAYER, mood, seconds);
            acts.iter().filter(|act| matches!(act, Act::Fire { .. })).count()
        };
        assert_eq!(shots(0, 0.0, 20.0), 0);
        assert_eq!(shots(-5, 0.0, 20.0), 0);
        // An attack takes five ticks, and two more pass before the next.
        assert!((13..=15).contains(&shots(-20, 0.0, 10.0)), "{}", shots(-20, 0.0, 10.0));
        assert_eq!(shots(-20, std::f32::consts::PI, 1.1), 0);
        // Not even with a gun that would reach through the wall.
        let behind_wall = Body { feet: [800.0, 0.0, 0.0], ..PLAYER };
        let mut robot = Robot::new(0, [560.0, 0.0, 0.0], 1.0);
        let acts = play(&mut robot, behind_wall, -20, 60.0);
        assert!(!acts.iter().any(|act| matches!(act, Act::Fire { .. })));
    }

    #[test]
    fn two_guns_shoot_side_by_side() {
        let mut robot = Robot::new(0, [-900.0, 0.0, 0.0], 0.0);
        let acts = play(&mut robot, PLAYER, -20, 3.0);
        let shots = acts.into_iter().find_map(|act| match act {
            Act::Fire { shots, .. } => Some(shots),
            Act::Speak(_) => None,
        });
        let [[right, a], [left, b]] = shots.unwrap().try_into().unwrap();
        assert!((left[1] - right[1] - 126.0).abs() < 0.1, "{left:?} {right:?}");
        assert!((right[2] - 107.1).abs() < 0.1);
        assert!(subtract(a, b).iter().all(|part| part.abs() < 0.001));
    }

    #[test]
    fn weapons_are_chosen_by_their_chances() {
        for kind in &KINDS {
            assert_eq!(kind.chances.iter().sum::<usize>(), 100);
            let mut random = Random::new(3);
            let mut counts = [0; 4];
            for _ in 0..10_000 {
                counts[kind.choose_weapon(&mut random)] += 1;
            }
            for (count, chance) in counts.into_iter().zip(kind.chances) {
                assert!((chance * 100).abs_diff(count) < 300, "{count} {chance}");
            }
        }
    }
}
