//! Walks through the levels of a real installation as a player would, with
//! doors, lifts, jumps, water and gates, and looks for what cannot be reached.

use crate::library::Library;
use crate::movers::Mover;
use crate::render::{Camera, Point, dot, subtract};
use crate::scene::Scene;
use crate::walk::{EYE_HEIGHT, LYING, Solid, Up, Walker, floor_below, obstacle, room_at};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, thread};

const TICK: f32 = 1.0 / 30.0;
/// Units per tick on foot.
const STEP: f32 = 15.0;
/// Two places as near are the same.
const CELL: f32 = 60.0;
const THREADS: usize = 6;
/// How long to climb a wall, for 900 up.
const CLIMB: usize = 300;
/// How far one gets up in a tick, and a little more.
const CLIMBED: f32 = 5.5;
/// How often to try to leave a narrow place, and in how many to give up.
const TRIES: usize = 400;
const FAILURES: usize = 30;
/// Levels are cut into squares as large, to look only at walls nearby.
const SQUARE: f32 = 1000.0;
/// The longest way from one node to the next, swimming, and half a square.
const REACH: f32 = 1500.0 + SQUARE / 2.0;
/// The stations of the story, and one planet.
const STORY: &str = "JUMPER PRICH TIME STATION TELE ARGUS LAB1";

/// Places for supplies that lifts and beams stand in, and pockets that are left
/// only by loading a game.
const KNOWN: [&str; 13] = [
    "034n: no way to Item",
    "zh_z5: no way to Item",
    "031: no way to Item",
    "zone_42: no way to Item",
    "zone_45: no way to Item",
    " 031: 55 places without",
    " 031b: 4 places without",
    " mine011: 8 places without",
    " zone_43: 18 places without",
    " plant03: 1 places without",
    " plant03a: 2 places without",
    " mine05: 2 places without",
    " 031: 2 places without",
];

/// How to get on, the usual way first.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Walk,
    Jump,
    LongJump,
    Crawl,
    Climb,
    StepOff,
}

const WAYS: [Way; 5] = [Way::Walk, Way::Crawl, Way::Jump, Way::LongJump, Way::Climb];

/// Whether lifts are down and the player lies, the room if others are in its
/// place, and a cell.
type Key = ([bool; 2], Option<u8>, [i32; 3]);

/// A level of a station, and the gate one comes in by.
type Entry = (usize, Option<usize>);

struct Node {
    room: Option<u8>,
    down: bool,
    lies: bool,
    feet: Point,
    next: Vec<usize>,
    explored: [bool; WAYS.len()],
    /// Directions with a wall or an edge, where a jump may help.
    hindered: [bool; 8],
}

struct Explorer {
    scene: Scene,
    nodes: Vec<Node>,
    known: HashMap<Key, usize>,
    squares: HashMap<[i32; 2], Vec<Solid>>,
    /// The one that is in the scene now, instead of all walls.
    square: Option<[i32; 2]>,
    /// Where one comes in: through a gate, or nothing for the start.
    entries: Vec<(Option<usize>, usize)>,
}

/// What can be done in a level.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Goal {
    Leave(usize),
    Item(Point),
    /// A place where things of the story are.
    Secret(Point),
    Robot(Point),
    Computer(Point),
}

/// What is known about a level: for each way in, what can be reached.
struct Report {
    goals: Vec<Goal>,
    entries: BTreeMap<Option<usize>, Vec<bool>>,
    /// A place without a way out, and how many there are.
    trap: Option<(Point, usize)>,
}

fn eye([x, y, z]: Point) -> Point {
    [x, y, z + EYE_HEIGHT]
}

fn is_near(a: Point, b: Point, flat: f32, height: f32) -> bool {
    let away = subtract(a, b);
    away[0].hypot(away[1]) < flat && away[2].abs() < height
}

/// Goes in one direction, and then waits for the ground.
fn go(scene: &Scene, feet: Point, yaw: f32, way: Way, lies: bool) -> Option<Point> {
    let mut camera = Camera { position: eye(feet), yaw, pitch: 0.0 };
    let mut walker = Walker::new(&camera);
    if lies {
        (walker.lies, walker.height) = (true, LYING);
        camera.position[2] = feet[2] + LYING;
    }
    let (ticks, speed) = match way {
        Way::Walk | Way::Crawl => (4, STEP),
        Way::StepOff => (10, STEP),
        _ if scene.is_under_water(camera.position) => (90, STEP),
        Way::Jump => (22, STEP),
        Way::LongJump => (22, STEP * 2.0),
        Way::Climb => (CLIMB, STEP),
    };
    let up = match way {
        Way::Jump | Way::LongJump => Up::Jump,
        Way::Climb => Up::Climb,
        _ => Up::No,
    };
    let step = [yaw.cos() * speed, yaw.sin() * speed];
    for _ in 0..ticks {
        let old = (camera.position, walker.feet);
        walker.walk(&mut camera, scene, step, up, TICK);
        // Below a ceiling, or on top of the wall.
        let is_there = is_near(camera.position, eye(feet), CELL * 2.0, f32::INFINITY);
        if way == Way::Climb && (old == (camera.position, walker.feet) || !is_there) {
            break;
        }
    }
    land(scene, camera, walker)
}

/// Climbs a wall, and steps from there to floors beside it.
fn climb_aside(scene: &Scene, feet: Point, yaw: f32, lies: bool) -> Vec<Point> {
    let mut camera = Camera { position: eye(feet), yaw, pitch: 0.0 };
    let mut walker = Walker::new(&camera);
    if lies {
        (walker.lies, walker.height) = (true, LYING);
        camera.position[2] = feet[2] + LYING;
    }
    let mut found: Vec<Point> = Vec::new();
    for tick in 0..CLIMB {
        let old = walker.feet;
        walker.walk(&mut camera, scene, [yaw.cos() * STEP, yaw.sin() * STEP], Up::Climb, TICK);
        let [x, y, _] = camera.position;
        // The wall may be some steps away.
        let is_done = tick > 8 && walker.feet <= old;
        if is_done || !is_near([x, y, 0.0], [feet[0], feet[1], 0.0], CELL * 2.0, 1.0) {
            break;
        }
        for side in [yaw - FRAC_PI_2, yaw + FRAC_PI_2] {
            let there = [x + side.cos() * CELL, y + side.sin() * CELL, walker.feet];
            let is_new = |floor: f32| {
                // Just passed, and not one that is easily reached.
                (0.0..CLIMBED).contains(&(walker.feet - floor)) && floor > feet[2] + 100.0
            };
            if floor_below(scene, there).is_some_and(is_new) {
                let (mut camera, mut walker) = (camera, walker.clone());
                for _ in 0..8 {
                    let step = [side.cos() * STEP, side.sin() * STEP];
                    walker.walk(&mut camera, scene, step, Up::Climb, TICK);
                }
                found.extend(land(scene, camera, walker));
            }
        }
    }
    found
}

/// Waits for the ground.
fn land(scene: &Scene, mut camera: Camera, mut walker: Walker) -> Option<Point> {
    for _ in 0..300 {
        let old = walker.feet;
        walker.walk(&mut camera, scene, [0.0; 2], Up::No, TICK);
        if (walker.feet - old).abs() < 0.01 {
            return Some([camera.position[0], camera.position[1], walker.feet]);
        }
    }
    None
}

/// Whether somebody who lies there has room to stand up.
fn can_stand(scene: &Scene, feet: Point) -> bool {
    let [x, y, z] = feet;
    let mut camera = Camera { position: [x, y, z + LYING], yaw: 0.0, pitch: 0.0 };
    let mut walker = Walker::new(&camera);
    (walker.feet, walker.height) = (z, LYING);
    walker.walk(&mut camera, scene, [0.0; 2], Up::No, 1.0);
    walker.height > LYING
}

impl Explorer {
    fn open(library: &Library, name: &str) -> Result<Self> {
        let (scene, camera) = library.load(name, None)?;
        let mut explorer = Self {
            scene,
            nodes: Vec::new(),
            known: HashMap::new(),
            squares: HashMap::new(),
            square: None,
            entries: Vec::new(),
        };
        let gates: Vec<_> =
            explorer.scene.gates.iter().map(|gate| (gate.number, gate.room)).collect();
        for (gate, room) in gates {
            let camera = explorer.scene.arrival(gate).context("no gate")?;
            explorer.enter_room(room);
            explorer.enter(Some(gate), camera.position);
        }
        explorer.enter_room(room_at(&explorer.scene, camera.position));
        explorer.enter(None, camera.position);
        Ok(explorer)
    }

    fn enter(&mut self, gate: Option<usize>, [x, y, z]: Point) {
        let node = self.arrive([x, y, z - EYE_HEIGHT], false, false);
        self.entries.push((gate, node));
    }

    fn enter_room(&mut self, room: Option<u8>) {
        if let Some(room) = room.filter(|_| !self.scene.rivals.is_empty()) {
            self.scene.rivals.absent = self.scene.rivals.absent_from(room);
        }
    }

    fn key(&self, feet: Point, down: bool, lies: bool) -> Key {
        let scene = &self.scene;
        // Elsewhere it does not matter where lifts are.
        let mut lifts = scene.movers.iter().filter(|mover| !mover.is_door());
        let down = down && lifts.any(|lift| is_near(lift.center, feet, 700.0, f32::INFINITY));
        let room = if scene.rivals.is_empty() { None } else { room_at(scene, eye(feet)) };
        ([down, lies], room, feet.map(|v| (v / CELL).floor() as i32))
    }

    fn find(&self, feet: Point, down: bool, lies: bool) -> Option<usize> {
        self.known.get(&self.key(feet, down, lies)).copied()
    }

    fn arrive(&mut self, feet: Point, down: bool, lies: bool) -> usize {
        let key = self.key(feet, down, lies);
        let ([down, _], room, _) = key;
        let new = self.nodes.len();
        let node = *self.known.entry(key).or_insert(new);
        if node == new {
            let (next, explored) = (Vec::new(), [false; WAYS.len()]);
            let hindered = [false; 8];
            self.nodes.push(Node { room, down, lies, feet, next, explored, hindered });
        }
        node
    }

    fn join(&mut self, from: usize, feet: Point, down: bool) {
        let to = self.arrive(feet, down, self.nodes[from].lies);
        self.nodes[from].next.push(to);
    }

    /// Finds all there is with one more way to get on.
    fn explore(&mut self, most: usize) {
        let mut queue: VecDeque<_> = (0..self.nodes.len()).map(|node| (node, most)).collect();
        while let Some((node, way)) = queue.pop_front() {
            if std::mem::replace(&mut self.nodes[node].explored[way], true) {
                continue;
            }
            let first_new = self.nodes.len();
            self.leave(node, way);
            let new = first_new..self.nodes.len();
            queue.extend(new.flat_map(|node| (0..=most).map(move |way| (node, way))));
        }
        self.put_back();
    }

    /// Makes the scene as it is at a node, with the walls near it only.
    fn prepare(&mut self, node: usize) {
        let Node { room, down, feet, .. } = self.nodes[node];
        self.enter_room(room);
        for mover in &mut self.scene.movers {
            // Doors open by themselves.
            mover.open = f32::from(u8::from(down || mover.is_door()));
        }
        let square = [feet[0], feet[1]].map(|v| (v / SQUARE).floor() as i32);
        if self.square == Some(square) {
            return;
        }
        self.put_back();
        let near = self.squares.entry(square).or_insert_with(|| {
            let [x, y] = square.map(|v| (v as f32 + 0.5) * SQUARE);
            let near = self.scene.solids.iter().filter(|solid| solid.is_near([x, y, 0.0], REACH));
            near.cloned().collect()
        });
        std::mem::swap(&mut self.scene.solids, near);
        self.square = Some(square);
    }

    /// Gives the scene all walls again.
    fn put_back(&mut self) {
        if let Some(near) = self.square.take().and_then(|square| self.squares.get_mut(&square)) {
            std::mem::swap(&mut self.scene.solids, near);
        }
    }

    fn leave(&mut self, node: usize, way: usize) {
        let Node { down, lies, feet, hindered, .. } = self.nodes[node];
        if WAYS[way] == Way::Crawl && !lies && hindered.contains(&true) {
            let below = self.arrive(feet, down, true);
            self.nodes[node].next.push(below);
            // Even where there is room to stand up.
            self.nodes[below].hindered = hindered;
        }
        if lies && !matches!(WAYS[way], Way::Walk | Way::Climb) || WAYS[way] == Way::Crawl {
            return;
        }
        self.prepare(node);
        let scene = &self.scene;
        let stands = lies && can_stand(scene, feet);
        let places = std::array::from_fn::<_, 8, _>(|turn| {
            let helps =
                way == 0 && (!lies || !stands || hindered[turn]) || way > 0 && hindered[turn];
            helps.then(|| go(scene, feet, turn as f32 * FRAC_PI_4, WAYS[way], lies)).flatten()
        });
        let ledges: Vec<_> = (0..8_u8)
            .filter(|&turn| WAYS[way] == Way::Climb && hindered[usize::from(turn)])
            .flat_map(|turn| climb_aside(scene, feet, f32::from(turn) * FRAC_PI_4, lies))
            .collect();
        if stands {
            let above = self.arrive(feet, down, false);
            self.nodes[node].next.push(above);
        }
        if way == 0 {
            let is_hindered = places.map(|there| {
                there.is_none_or(|there| {
                    let [x, y, z] = subtract(there, feet);
                    x.hypot(y) < 50.0 || z < -48.0
                })
            });
            // Those who can stand up did not try all directions.
            let is_new = !lies || !stands;
            self.nodes[node].hindered =
                std::array::from_fn(|i| if is_new { is_hindered[i] } else { hindered[i] });
        }
        for there in places.into_iter().flatten().chain(ledges) {
            self.join(node, there, down);
        }
        if way == 0 && !lies {
            self.move_lifts(node);
        }
    }

    /// The lifts go, with those who stand on them.
    fn move_lifts(&mut self, node: usize) {
        let Node { down, feet, .. } = self.nodes[node];
        let mut lifts = self.scene.movers.iter();
        let next = match lifts.find_map(|mover| mover.stops(feet)) {
            Some([high, low]) => {
                let (here, there) = if down { (low, high) } else { (high, low) };
                if (feet[2] - here).abs() < 24.0 {
                    self.step_off(node, there);
                    Some([feet[0], feet[1], there])
                } else {
                    // Those below are not crushed.
                    (feet[2] > here || down).then_some(feet)
                }
            }
            None => Some(feet),
        };
        if let Some(there) = next {
            self.join(node, there, !down);
        }
    }

    /// Leaves a lift on its way, where it passes other floors.
    fn step_off(&mut self, node: usize, end: f32) {
        let Node { down, feet: [x, y, start], .. } = self.nodes[node];
        let is_on = |mover: &Mover, place: Point| mover.stops(place).is_some();
        let scene = &mut self.scene;
        let Some(lift) = scene.movers.iter().position(|mover| is_on(mover, [x, y, start])) else {
            return;
        };
        let stops = ((end - start).abs() / 40.0) as usize;
        let mut places = Vec::new();
        for i in 1..stops {
            let part = i as f32 / stops as f32;
            scene.movers[lift].open = if down { 1.0 - part } else { part };
            let feet = [x, y, start + (end - start) * part];
            let there = (0..8_u8).filter_map(|turn| {
                go(scene, feet, f32::from(turn) * FRAC_PI_4, Way::StepOff, false)
            });
            places.extend(there.filter(|&there| !is_on(&scene.movers[lift], there)));
        }
        for there in places {
            self.join(node, there, !down);
        }
    }

    fn goals(&self) -> Vec<Goal> {
        let Scene { gates, places, screens, .. } = &self.scene;
        let gates = gates.iter().map(|gate| Goal::Leave(gate.number));
        let items = places.items.iter().map(|&place| Goal::Item(place));
        let secrets = places.secrets.iter().map(|&place| Goal::Secret(place));
        let robots = places.robots.iter().map(|&place| Goal::Robot(place));
        let screens = screens.iter().map(|screen| Goal::Computer(screen.center));
        gates.chain(items).chain(secrets).chain(robots).chain(screens).collect()
    }

    /// Where a goal is reached.
    fn places_of(&self, goal: Goal) -> Vec<usize> {
        let all = (0..self.nodes.len()).map(|node| (node, self.nodes[node].feet));
        let found = |is_there: &dyn Fn(Point) -> bool| {
            all.clone().filter(|&(_, feet)| is_there(feet)).map(|(node, _)| node).collect()
        };
        match goal {
            Goal::Leave(gate) => {
                let Some(gate) = self.scene.gate(gate) else { return Vec::new() };
                found(&|feet| {
                    gate.approach(eye(feet)).is_some_and(|ahead| ahead < 120.0)
                        && (gate.center[2] - feet[2]).abs() < 100.0
                })
            }
            Goal::Item(place) | Goal::Secret(place) => {
                found(&|feet| is_near(feet, place, 80.0 + CELL / 2.0, EYE_HEIGHT))
            }
            Goal::Computer(place) => found(&|feet| {
                let away = subtract(eye(feet), place);
                dot(away, away) < 260.0 * 260.0
            }),
            // It is enough to see them.
            Goal::Robot(place) => {
                let near = found(&|feet| is_near(feet, place, 120.0, EYE_HEIGHT));
                if !near.is_empty() {
                    return near;
                }
                let chest = [place[0], place[1], place[2] + 120.0];
                found(&|feet| {
                    is_near(feet, place, 1500.0, 1500.0)
                        && obstacle(&self.scene, eye(feet), chest).is_none()
                })
            }
        }
    }

    fn reached(&self, start: usize) -> HashSet<usize> {
        let mut found = HashSet::from([start]);
        let mut queue = vec![start];
        while let Some(node) = queue.pop() {
            queue.extend(self.nodes[node].next.iter().filter(|&&next| found.insert(next)));
        }
        found
    }

    /// The places from which one can leave the level.
    fn free(&self) -> HashSet<usize> {
        // Backwards from all ways out.
        let mut before = vec![Vec::new(); self.nodes.len()];
        for (node, from) in self.nodes.iter().enumerate() {
            from.next.iter().for_each(|&next| before[next].push(node));
        }
        let mut queue: Vec<_> = self.entries.iter().map(|&(_, node)| node).collect();
        let mut free: HashSet<_> = queue.iter().copied().collect();
        while let Some(node) = queue.pop() {
            queue.extend(before[node].iter().filter(|&&node| free.insert(node)));
        }
        free
    }

    /// Tries to get out of narrow places in any direction, as players do.
    fn struggle(&mut self) {
        let (mut free, mut failures, mut random) = (self.free(), 0, 1_u32);
        for node in 0..self.nodes.len() {
            if free.contains(&node) || failures > FAILURES {
                continue;
            }
            self.prepare(node);
            let Node { down, lies, feet, .. } = self.nodes[node];
            let mut place = feet;
            let mut out = None;
            for i in 0..TRIES {
                if i % 20 == 0 {
                    place = feet;
                }
                random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let yaw = (random >> 16) as f32 / 65536.0 * TAU;
                let way = WAYS[(random >> 8) as usize % WAYS.len()];
                let Some(there) = go(&self.scene, place, yaw, way, lies) else { continue };
                place = there;
                out = self.find(there, down, lies).filter(|node| free.contains(node));
                if out.is_some() {
                    break;
                }
            }
            if let Some(out) = out {
                self.nodes[node].next.push(out);
                free = self.free();
            } else {
                failures += 1;
            }
        }
        self.put_back();
    }

    fn report(&self) -> Report {
        let goals = self.goals();
        let places: Vec<_> = goals.iter().map(|&goal| self.places_of(goal)).collect();
        let entries = self.entries.iter().map(|&(gate, start)| {
            let reached = self.reached(start);
            let is_reached =
                |places: &Vec<usize>| places.iter().any(|place| reached.contains(place));
            (gate, places.iter().map(is_reached).collect())
        });
        let free = self.free();
        let mut traps = (0..self.nodes.len()).filter(|node| !free.contains(node));
        let first = traps.next().map(|node| self.nodes[node].feet);
        let trap = first.map(|place| (place, traps.count() + 1));
        Report { entries: entries.collect(), goals, trap }
    }
}

impl Report {
    fn is_good(&self) -> bool {
        self.trap.is_none() && self.entries.values().flatten().all(|&reached| reached)
    }
}

fn study(library: &Library, name: &str) -> Result<Report> {
    let mut explorer = Explorer::open(library, name)?;
    explorer.explore(0);
    let mut report = explorer.report();
    for way in 1..WAYS.len() {
        if report.is_good() {
            break;
        }
        explorer.explore(way);
        report = explorer.report();
    }
    if report.trap.is_some() {
        explorer.struggle();
        report = explorer.report();
    }
    Ok(report)
}

/// Goes from level to level; returns what is wrong with a station.
fn check(library: &Library, name: &str, levels: &BTreeMap<String, Report>) -> Result<Vec<String>> {
    let world = library.world(name)?.context("no world")?;
    let report = |zone: usize| &levels[&world.zones[zone].level.to_uppercase()];
    // For each way into each level, where it leads.
    let mut ways: BTreeMap<Entry, Vec<Entry>> = BTreeMap::new();
    let mut queue = vec![(0, None)];
    while let Some((zone, entry)) = queue.pop() {
        if ways.contains_key(&(zone, entry)) {
            continue;
        }
        let there = report(zone);
        let Some(reached) = there.entries.get(&entry) else {
            ways.insert((zone, entry), Vec::new());
            continue;
        };
        let gates = there.goals.iter().zip(reached).filter_map(|(goal, reached)| match goal {
            Goal::Leave(gate) if *reached => world.zones[zone].gates.get(*gate),
            _ => None,
        });
        let next: Vec<_> = gates.map(|link| (link.zone, Some(link.gate))).collect();
        queue.extend(&next);
        ways.insert((zone, entry), next);
    }
    let mut faults = Vec::new();
    for (number, zone) in world.zones.iter().enumerate() {
        let level = &zone.level;
        let entries: Vec<_> = ways.keys().filter(|(zone, _)| *zone == number).collect();
        if entries.is_empty() {
            faults.push(format!("{number} {level}: never entered"));
            continue;
        }
        let there = report(number);
        for (i, goal) in there.goals.iter().enumerate() {
            let mut reached = entries.iter().filter_map(|(_, entry)| there.entries.get(entry));
            if !reached.any(|reached| reached[i]) {
                faults.push(format!("{number} {level}: no way to {goal:?}"));
            }
        }
        if let Some((place, count)) = there.trap {
            faults.push(format!("{number} {level}: {count} places without way out: {place:?}"));
        }
    }
    let mut back: BTreeSet<_> = ways.keys().filter(|(zone, _)| *zone == 0).copied().collect();
    while let Some((&way, _)) =
        ways.iter().find(|(way, next)| !back.contains(way) && next.iter().any(|n| back.contains(n)))
    {
        back.insert(way);
    }
    let lost = ways.keys().filter(|way| !back.contains(way));
    faults.extend(lost.map(|(zone, entry)| format!("no way back from {zone} by {entry:?}")));
    Ok(faults.into_iter().map(|fault| format!("{name} {fault}")).collect())
}

fn study_all(game: &Path, names: &[String]) -> Result<BTreeMap<String, Report>> {
    let next = AtomicUsize::new(0);
    let work = || -> Result<Vec<(String, Report)>> {
        let library = Library::open(game)?;
        let mut reports = Vec::new();
        while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
            let report = study(&library, name).with_context(|| name.clone())?;
            reports.push((name.clone(), report));
        }
        Ok(reports)
    };
    let reports = thread::scope(|scope| {
        let threads: Vec<_> = (0..THREADS).map(|_| scope.spawn(work)).collect();
        let join = |thread: thread::ScopedJoinHandle<_>| thread.join().expect("a test panicked");
        threads.into_iter().map(join).collect::<Result<Vec<_>>>()
    })?;
    Ok(reports.into_iter().flatten().collect())
}

/// Tries the stations in `WORLDS`, or those of the story.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn everything_can_be_reached() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let worlds = env::var("WORLDS").unwrap_or_else(|_| STORY.to_owned());
    let library = Library::open(&game)?;
    let mut names = BTreeSet::new();
    for name in worlds.split_whitespace() {
        let world = library.world(name)?.with_context(|| format!("no world {name}"))?;
        names.extend(world.zones.iter().map(|zone| zone.level.to_uppercase()));
    }
    let levels = study_all(&game, &names.into_iter().collect::<Vec<_>>())?;
    let faults = worlds.split_whitespace().map(|name| check(&library, name, &levels));
    let faults = faults.collect::<Result<Vec<_>>>()?.concat();
    let is_known = |fault: &String| KNOWN.iter().any(|known| fault.contains(known));
    let (known, faults): (Vec<_>, Vec<_>) = faults.into_iter().partition(is_known);
    println!("{} levels; known:\n{}", levels.len(), known.join("\n"));
    ensure!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
    Ok(())
}
