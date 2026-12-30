//! A game being played: where the player is, in which level, and what is
//! there. Knows nothing of windows, so it can be tested without one.

use crate::assets::Assets;
use crate::game::{GUNS, Game, Influence, Noise, Orders};
use crate::library::{Extent, Library};
use crate::passage::Passage;
use crate::render::{Camera, Frame, Part, Point, dot, subtract};
use crate::save::Save;
use crate::scene::{Scene, Threshold};
use crate::spyglass::Spyglass;
use crate::walk::{EYE_HEIGHT, Up, Walker, room_at};
use anyhow::{Context, Result, ensure};
use parkan_formats::world::{Link, World};
use parkan_space::visit::Stay;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Units per second.
const SPEED: f32 = 450.0;
const FAST: f32 = 2.0;
const SHIP_REACH: f32 = 500.0;
/// How near one must be to use a computer.
const SCREEN_REACH: f32 = 260.0;
/// The original heals at 100 before the wall; this is to its middle.
const HEALER_REACH: f32 = 170.0;
/// The room of the player's ship with the controls.
const COCKPIT: u8 = 0;

// Sounds in the script.
const INTO_WATER: usize = 33;
const OUT_OF_WATER: usize = 34;

pub struct Session {
    pub library: Library,
    pub assets: Assets,
    pub game: Game,
    pub scene: Scene,
    pub camera: Camera,
    /// The levels behind the gates that are open.
    passages: Vec<Passage>,
    /// Nothing when flying.
    walker: Option<Walker>,
    names: Vec<String>,
    level: usize,
    station: Option<Station>,
    /// The level or station a new game starts in.
    first: String,
    /// Whether weapons are those of an earlier visit in the space game.
    has_visited: bool,
    entrance: Point,
    /// Where the player came into this level.
    way_in: Camera,
    /// Seconds played.
    time: f32,
    /// Whether the level is new since `take_arrival`.
    arrived: bool,
    pub glass: Spyglass,
}

/// What the player wants to do. Directions are from -1 to 1.
#[derive(Clone, Copy, Default)]
pub struct Controls {
    pub ahead: f32,
    pub aside: f32,
    /// Jumps when on foot.
    pub up: f32,
    /// Whoever stands looks through the spyglass instead.
    pub fast: bool,
    /// Ahead, and up the walls there.
    pub climb: bool,
    pub fire: [bool; GUNS],
}

/// The world a level is part of.
struct Station {
    name: String,
    world: World,
    /// The number of the level there.
    zone: usize,
}

/// Where a gate of the current level leads.
fn link(station: Option<&Station>, gate: usize) -> Option<Link> {
    let station = station?;
    station.world.zones[station.zone].gates.get(gate).copied()
}

/// The first level of a station, or a level and the station it is part of.
fn find(library: &Library, names: &[String], name: &str) -> Result<(usize, Option<Station>)> {
    if let Some(world) = library.world(name)? {
        let first = world.zones.first().context("the world is empty")?;
        let level = position(names, &first.level)?;
        return Ok((level, Some(Station { name: name.to_owned(), world, zone: 0 })));
    }
    let station = library.world_of(name)?;
    let station = station.map(|(name, world, zone)| Station { name, world, zone });
    Ok((position(names, name)?, station))
}

/// The name of a level for the game: a station may have the same one twice.
fn key(zone: usize, level: &str) -> String {
    format!("{zone} {level}")
}

/// Without a clock every game is the same, which does no harm.
pub fn seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64
}

fn size(station: Option<&Station>) -> usize {
    station.map_or(1, |station| station.world.zones.len())
}

/// Of rooms in the same place, leaves those near the player.
fn choose_rooms(game: &mut Game, level: &str, scene: &mut Scene, room: Option<u8>) {
    if scene.rivals.is_empty() {
        return;
    }
    if let Some(absent) = game.absent_rooms(level) {
        scene.rivals.absent = absent;
    }
    let Some(room) = room else { return };
    let mut absent = scene.rivals.absent_from(room);
    absent.sort_unstable();
    absent.dedup();
    if absent != scene.rivals.absent {
        game.change_rooms(level, scene, &absent);
        scene.rivals.absent = absent;
    }
}

fn new_game(station: Option<&Station>) -> Game {
    Game::new(seed(), size(station))
}

fn position(names: &[String], name: &str) -> Result<usize> {
    let found = names.iter().position(|n| n.eq_ignore_ascii_case(name));
    found.with_context(|| format!("no level {name}; there are: {}", names.join(" ")))
}

impl Session {
    pub fn open(folder: &Path, first: &str) -> Result<Self> {
        let library = Library::open(folder)?;
        let names = library.level_names();
        ensure!(!names.is_empty(), "the game has no levels");
        let (level, station) = find(&library, &names, first)?;
        let (scene, camera) = library.load(&names[level], None)?;
        let mut session = Self {
            assets: Assets::open(folder, &library)?,
            library,
            game: new_game(station.as_ref()),
            scene,
            camera,
            passages: Vec::new(),
            walker: Some(Walker::new(&camera)),
            names,
            level,
            station,
            first: first.to_owned(),
            has_visited: false,
            entrance: camera.position,
            way_in: camera,
            time: 0.0,
            arrived: true,
            glass: Spyglass::default(),
        };
        session.populate()?;
        Ok(session)
    }

    /// Starts again in the same level, but its gates lead nowhere.
    #[cfg(test)]
    pub fn leave_station(&mut self) -> Result<()> {
        self.station = None;
        self.game = Game::new(self.level as u64, 1);
        self.populate()
    }

    /// Starts a game in a level of a station, in front of a gate.
    #[cfg(test)]
    pub fn face_gate(&mut self, station: &str, zone: usize, gate: usize) -> Result<()> {
        let world = self.library.world(station)?.context("no station")?;
        let level = position(&self.names, &world.zones[zone].level)?;
        self.station = Some(Station { name: station.to_owned(), world, zone });
        self.game = new_game(self.station.as_ref());
        self.open_level(level)?;
        self.camera = self.scene.arrival(gate).context("no gate")?;
        self.camera.yaw += std::f32::consts::PI;
        self.walker = Some(Walker::new(&self.camera));
        let level = key(self.zone_number(), self.level_name());
        let room = self.scene.gate(gate).and_then(|gate| gate.room);
        choose_rooms(&mut self.game, &level, &mut self.scene, room);
        Ok(())
    }

    /// Stands or falls where the camera is.
    #[cfg(test)]
    pub fn stand_up(&mut self) {
        self.walker = Some(Walker::new(&self.camera));
    }

    /// Leaves only the remains of one robot, ahead of the player.
    #[cfg(test)]
    pub fn break_robot(&mut self, kind: usize) -> Result<()> {
        self.game.remove_robots();
        let ([x, y, z], [ahead, aside, _]) = (self.camera.position, self.camera.forward());
        let place = [x + ahead * 250.0, y + aside * 250.0, z - EYE_HEIGHT];
        self.game.break_robot(kind, place, &mut self.assets, &self.library.palette)
    }

    /// The number of the level in its station.
    #[cfg(test)]
    pub fn zone(&self) -> Option<usize> {
        self.station.as_ref().map(|station| station.zone)
    }

    fn zone_number(&self) -> usize {
        self.station.as_ref().map_or(0, |station| station.zone)
    }

    pub fn level_name(&self) -> &str {
        &self.names[self.level]
    }

    /// Lights that blink are the same in all pictures from then on.
    #[cfg(test)]
    pub fn stop_blinking(&mut self) {
        self.time = 0.0;
    }

    /// Whether another level was entered since the last call.
    pub fn take_arrival(&mut self) -> bool {
        std::mem::take(&mut self.arrived)
    }

    /// Starts a game in a level after or, backwards, before this one, in the
    /// order of their names.
    pub fn change_level(&mut self, backwards: bool) -> Result<()> {
        let step = if backwards { self.names.len() - 1 } else { 1 };
        let level = (self.level + step) % self.names.len();
        self.start(&self.names[level].clone())
    }

    /// Comes into a place of the space game.
    pub fn visit(&mut self, stay: &Stay, relation: i32) -> Result<()> {
        let (level, station) = find(&self.library, &self.names, &stay.world)?;
        self.station = station;
        let player = self.has_visited.then(|| self.game.player.clone());
        let extent = match &self.station {
            Some(station) => self.library.survey(&station.world, stay.works)?,
            None => Extent { levels: 1, with_robots: 1, with_items: 1, ..Extent::default() },
        };
        let follows_shots = self.game.follows_shots;
        self.game = Game::visit(seed(), extent, stay, relation, player);
        self.game.follows_shots = follows_shots;
        self.has_visited = true;
        self.open_level(level)?;
        self.entrance = self.camera.position;
        Ok(())
    }

    /// Whether the player is where the visit began, and the ship waits.
    pub fn is_at_ship(&self) -> bool {
        let away = subtract(self.camera.position, self.entrance);
        self.station.as_ref().is_none_or(|station| station.zone == 0)
            && dot(away, away) < SHIP_REACH * SHIP_REACH
    }

    /// Whether the player went back into the cockpit, to fly on.
    pub fn is_in_cockpit(&self) -> bool {
        self.is_on_own_ship() && room_at(&self.scene, self.camera.position) == Some(COCKPIT)
    }

    /// Whether this level is a part of the player's ship.
    fn is_on_own_ship(&self) -> bool {
        self.scene.screens.iter().any(|screen| screen.is_ours)
    }

    /// What the place does to the player.
    fn influence(&self) -> Influence {
        let eye = self.camera.position;
        let is_near = |place: &Point| {
            let away = subtract(*place, eye);
            dot(away, away) < HEALER_REACH * HEALER_REACH
        };
        let room =
            room_at(&self.scene, eye).and_then(|room| self.scene.rooms.get(usize::from(room)));
        Influence {
            heals: self.scene.healers.iter().any(is_near),
            danger: room.and_then(|room| room.danger),
        }
    }

    /// Whether the computer the player stands at is the one of the ship.
    pub fn screen(&self) -> Option<bool> {
        let near = self.scene.screens.iter().filter(|screen| {
            let away = subtract(self.camera.position, screen.center);
            dot(away, away) < SCREEN_REACH * SCREEN_REACH
        });
        near.map(|screen| screen.is_ours).next()
    }

    /// Puts the player before the nearest computer that is not the ship's.
    #[cfg(test)]
    pub fn go_to_screen(&mut self) -> Result<()> {
        let world = &self.station.as_ref().context("no station")?.world;
        for (zone, level) in world.zones.iter().map(|zone| zone.level.clone()).enumerate() {
            let (scene, _) = self.library.load(&level, None)?;
            let Some(screen) = scene.screens.iter().find(|screen| !screen.is_ours) else {
                continue;
            };
            let center = screen.center;
            self.station.as_mut().context("no station")?.zone = zone;
            self.open_level(position(&self.names, &level)?)?;
            self.game.remove_robots();
            self.camera.position = center;
            return Ok(());
        }
        // Moons have none.
        let name = &self.station.as_ref().context("no station")?.name;
        ensure!(name.starts_with("SAT"), "no computer");
        self.return_to_ship()
    }

    /// Puts the player where the visit began.
    #[cfg(test)]
    pub fn return_to_ship(&mut self) -> Result<()> {
        let station = self.station.as_mut().context("no station")?;
        station.zone = 0;
        let level = position(&self.names, &station.world.zones[0].level)?;
        self.open_level(level)?;
        self.game.remove_robots();
        self.camera.position = self.entrance;
        Ok(())
    }

    /// The next visit starts with new weapons.
    pub fn forget_visits(&mut self) {
        self.has_visited = false;
    }

    pub fn restart(&mut self) -> Result<()> {
        self.start(&self.first.clone())
    }

    fn start(&mut self, name: &str) -> Result<()> {
        let (level, station) = find(&self.library, &self.names, name)?;
        self.station = station;
        self.game = new_game(self.station.as_ref());
        self.open_level(level)
    }

    fn open_level(&mut self, level: usize) -> Result<()> {
        (self.scene, self.camera) = self.library.load(&self.names[level], self.game.works())?;
        self.level = level;
        self.way_in = self.camera;
        self.passages.clear();
        self.walker = self.walker.as_ref().map(|_| Walker::new(&self.camera));
        self.arrived = true;
        self.populate()
    }

    /// Fills the level that was just opened with robots and items.
    fn populate(&mut self) -> Result<()> {
        let level = key(self.zone_number(), self.level_name());
        let eye = self.camera.position;
        if let Some(absent) = self.game.absent_rooms(&level) {
            self.scene.rivals.absent = absent;
        }
        let room = room_at(&self.scene, eye);
        choose_rooms(&mut self.game, &level, &mut self.scene, room);
        self.game.enter(&level, &self.scene, eye, &mut self.assets, &self.library.palette)?;
        self.scene.break_lamps(self.game.broken_lamps());
        Ok(())
    }

    /// All that is needed to go on from here, apart from the space game.
    pub fn snapshot(&self) -> Save {
        let station = self.station.as_ref().map(|station| (station.name.clone(), station.zone));
        let place = (self.camera, self.walker.clone());
        let movers = self.scene.movers.iter().map(|mover| mover.open).collect();
        let level = self.level_name().to_owned();
        Save::new(station, level, place, movers, self.game.clone(), self.entrance)
    }

    pub fn load(&mut self, save: Save) -> Result<()> {
        let level = position(&self.names, &save.level)?;
        let station = match save.station {
            Some((name, zone)) => Some(self.saved_station(name, zone, &save.level)?),
            None => None,
        };
        (self.station, self.game) = (station, save.game);
        self.open_level(level)?;
        // Only the first level of a station has a start of its own.
        let gate = self.scene.gates.first().filter(|_| self.zone_number() > 0);
        self.way_in = gate.and_then(|gate| self.scene.arrival(gate.number)).unwrap_or(self.way_in);
        (self.camera, self.walker) = (save.camera, save.walker);
        self.entrance = save.entrance.unwrap_or(self.camera.position);
        self.has_visited = save.voyage.is_some();
        for (mover, open) in self.scene.movers.iter_mut().zip(save.movers) {
            mover.open = open.clamp(0.0, 1.0);
        }
        Ok(())
    }

    fn saved_station(&self, name: String, zone: usize, level: &str) -> Result<Station> {
        let world = self.library.world(&name)?.context("the station does not exist")?;
        let there = world.zones.get(zone).map(|zone| zone.level.as_str());
        let matches = there.is_some_and(|there| there.eq_ignore_ascii_case(level));
        ensure!(matches, "the station has another level {zone}");
        Ok(Station { name, world, zone })
    }

    /// Lies down, or stands up as soon as there is room.
    pub fn change_posture(&mut self) {
        if let Some(walker) = &mut self.walker {
            walker.lies = !walker.lies;
        }
    }

    /// Whoever fell into a hole nobody can climb out of goes back to where the
    /// level was entered. The original has such holes, and no way out.
    pub fn get_free(&mut self) -> bool {
        if self.game.is_over() || self.game.is_fighting() {
            return false;
        }
        self.camera = self.way_in;
        self.walker = self.walker.as_ref().map(|_| Walker::new(&self.camera));
        true
    }

    pub fn toggle_flying(&mut self) {
        self.walker = match self.walker {
            Some(_) => None,
            None => Some(Walker::new(&self.camera)),
        };
    }

    /// Turns the view to the left and up, in radians.
    pub fn turn(&mut self, left: f32, up: f32) {
        if !self.game.is_over() {
            let zoom = self.glass.zoom();
            self.camera.yaw += left / zoom;
            self.camera.pitch = (self.camera.pitch + up / zoom).clamp(-1.5, 1.5);
        }
    }

    pub fn advance(&mut self, controls: Controls, seconds: f32) -> Result<()> {
        self.time += seconds;
        let walks = controls.ahead != 0.0 || controls.aside != 0.0 || controls.climb;
        self.glass.advance(controls.fast && !self.game.is_over(), walks, seconds);
        let controls = if self.glass.is_used() {
            Controls { fire: controls.fire, ..Controls::default() }
        } else {
            controls
        };
        if !self.game.is_over() {
            self.work_movers(seconds);
            self.find_passages()?;
            let old = self.camera.position;
            self.travel(controls, seconds);
            let [was_wet, is_wet] =
                [old, self.camera.position].map(|eye| self.scene.is_under_water(eye));
            if was_wet != is_wet {
                let sound = if is_wet { INTO_WATER } else { OUT_OF_WATER };
                self.game.noises.push(Noise { sound, place: None });
            }
            self.pass_gate(old)?;
            if !self.scene.rivals.is_empty() {
                let level = key(self.zone_number(), self.level_name());
                let room = room_at(&self.scene, self.camera.position);
                choose_rooms(&mut self.game, &level, &mut self.scene, room);
            }
        }
        self.game.feel(self.influence(), seconds);
        let orders = Orders { fire: controls.fire };
        let feet = self.feet();
        self.game.update(&self.scene, &self.passages, &self.camera, feet, orders, seconds);
        self.game.look(&self.scene, &self.camera, self.glass.zoom());
        self.scene.break_lamps(self.game.broken_lamps());
        for passage in &mut self.passages {
            passage.scene.break_lamps(self.game.broken_lamps_in(&passage.level));
        }
        Ok(())
    }

    fn feet(&self) -> f32 {
        let eye = self.camera.position[2];
        self.walker.as_ref().map_or(eye - EYE_HEIGHT, |walker| walker.feet)
    }

    fn work_movers(&mut self, seconds: f32) {
        let [x, y, _] = self.camera.position;
        let feet = [x, y, self.feet()];
        let robots = self.game.robot_places();
        for mover in &mut self.scene.movers {
            // What leads nowhere stays closed.
            if mover.gate.is_some_and(|gate| link(self.station.as_ref(), gate).is_none()) {
                continue;
            }
            if let Some(sound) = mover.update(feet, &robots, seconds) {
                self.game.noises.push(Noise { sound, place: Some(mover.center) });
            }
        }
        for passage in &mut self.passages {
            let feet = passage.inward(feet);
            let robots = self.game.robot_places_in(&passage.level);
            let open = self.scene.door(passage.gate).map_or(1.0, |(_, open)| open);
            let mut noises = Vec::new();
            for mover in &mut passage.scene.movers {
                // The gate has one door, though both levels have it. The others
                // lead to where nobody can look from here.
                if let Some(gate) = mover.gate {
                    mover.open = if gate == passage.back { open } else { 0.0 };
                } else if let Some(sound) = mover.update(feet, &robots, seconds) {
                    noises.push((sound, mover.center));
                }
            }
            let noises = noises.into_iter();
            let noises =
                noises.map(|(sound, at)| Noise { sound, place: Some(passage.outward(at)) });
            self.game.noises.extend(noises);
        }
    }

    /// Loads the levels behind gates that begin to open, and forgets those
    /// behind closed ones.
    fn find_passages(&mut self) -> Result<()> {
        let scene = &self.scene;
        let is_open = |gate: usize| scene.door(gate).is_none_or(|(_, open)| open > 0.0);
        self.passages.retain(|passage| is_open(passage.gate));
        let gates: Vec<_> = scene.gates.iter().map(|gate| gate.number).collect();
        for gate in gates {
            let known = self.passages.iter().any(|passage| passage.gate == gate);
            if known || self.scene.door(gate).is_none_or(|(_, open)| open <= 0.0) {
                continue;
            }
            let Some(link) = link(self.station.as_ref(), gate) else { continue };
            let passage = self.open_passage(gate, link)?;
            self.passages.push(passage);
        }
        self.choose_threshold();
        Ok(())
    }

    /// Lets the player walk through the gate right ahead. Others may be in the
    /// same corner, and what is behind them would be in the way.
    fn choose_threshold(&mut self) {
        let eye = self.camera.position;
        let near = self
            .passages
            .iter()
            .filter_map(|passage| Some((self.scene.gate(passage.gate)?.approach(eye)?, passage)));
        let nearest = near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, passage)| passage);
        let old = self.scene.threshold.as_ref().map(|threshold| threshold.gate);
        if old != nearest.map(|passage| passage.gate) {
            self.scene.threshold = nearest
                .map(|passage| Threshold { gate: passage.gate, solids: passage.threshold() });
        }
    }

    fn open_passage(&mut self, gate: usize, link: Link) -> Result<Passage> {
        let station = self.station.as_ref().context("a gate outside of a station")?;
        let next = station.world.zones.get(link.zone).context("a gate leads nowhere")?;
        let name = &self.names[position(&self.names, &next.level)?];
        let (scene, _) = self.library.load(name, self.game.works())?;
        let level = key(link.zone, name);
        let there = (scene, link.gate);
        let mut passage = Passage::new((&self.scene, gate), there, link.zone, level)?;
        let eye = passage.inward(self.camera.position);
        let room = passage.far_gate().and_then(|gate| gate.room);
        choose_rooms(&mut self.game, &passage.level, &mut passage.scene, room);
        let (assets, palette) = (&mut self.assets, &self.library.palette);
        self.game.prepare(&passage.level, &passage.scene, eye, assets, palette)?;
        passage.scene.break_lamps(self.game.broken_lamps_in(&passage.level));
        Ok(passage)
    }

    fn travel(&mut self, controls: Controls, seconds: f32) {
        let Controls { mut ahead, aside, up, fast, climb, .. } = controls;
        let step = seconds * SPEED * if fast { FAST } else { 1.0 };
        let right = self.camera.right();
        if let Some(walker) = &mut self.walker {
            let up = match (climb, up > 0.0) {
                (true, _) => Up::Climb,
                (false, true) => Up::Jump,
                (false, false) => Up::No,
            };
            if climb {
                ahead = 1.0;
            }
            // Diagonal steps are not longer.
            let scale = step / ahead.hypot(aside).max(1.0);
            let (sin, cos) = self.camera.yaw.sin_cos();
            let step = [
                (cos * ahead + right[0] * aside) * scale,
                (sin * ahead + right[1] * aside) * scale,
            ];
            walker.walk(&mut self.camera, &self.scene, step, up, seconds);
            return;
        }
        let forward = self.camera.forward();
        for (i, value) in self.camera.position.iter_mut().enumerate() {
            *value += (forward[i] * ahead + right[i] * aside) * step;
        }
        self.camera.position[2] += up * step;
    }

    /// Goes to the next level if the player went through a gate. Nothing jumps,
    /// as that level is there already; the one left stays behind the gate.
    fn pass_gate(&mut self, old: Point) -> Result<()> {
        let eye = self.camera.position;
        let crossed = self.passages.iter().position(|passage| {
            let gate = self.scene.gate(passage.gate);
            gate.is_some_and(|gate| gate.crossing(old, eye).is_some())
        });
        let Some(crossed) = crossed else { return Ok(()) };
        let passage = self.passages.swap_remove(crossed);
        let station = self.station.as_mut().context("a gate outside of a station")?;
        let next = &station.world.zones[passage.zone].level;
        let left = key(station.zone, &self.names[self.level]);
        self.level = position(&self.names, next)?;
        let zone = std::mem::replace(&mut station.zone, passage.zone);
        let camera = passage.camera(&self.camera);
        if let Some(walker) = &mut self.walker {
            walker.feet += camera.position[2] - eye[2];
        }
        self.camera = camera;
        self.game.pass(&passage);
        let mut old = std::mem::take(&mut self.scene);
        old.threshold = None;
        let (scene, back) = passage.reverse(old, zone, left);
        self.scene = scene;
        self.way_in = self.scene.arrival(back.gate).unwrap_or(self.camera);
        self.passages = vec![back];
        self.arrived = true;
        Ok(())
    }

    /// Nothing is drawn darker than `min_light`.
    pub fn draw(&self, frame: &mut Frame, min_light: f32) {
        frame.zoom = self.glass.zoom();
        let position = self.game.followed().unwrap_or(self.camera.position);
        let eye = Camera { position, ..self.camera };
        let part = |scene, passage: Option<&Passage>, camera: Camera, opening| {
            let actors = self.game.actors(&self.assets, passage, &camera, self.time);
            Part { scene, actors, camera, opening }
        };
        let mut parts = vec![part(&self.scene, None, eye, None)];
        // The nearest gate last, as it may be before another one.
        let away = |passage: &&Passage| {
            let gate = self.scene.gate(passage.gate);
            gate.map_or(f32::INFINITY, |gate| gate.ahead(eye.position).abs())
        };
        let mut passages: Vec<_> = self.passages.iter().collect();
        passages.sort_by(|a, b| away(b).total_cmp(&away(a)));
        for passage in passages {
            let Some(gate) = passage.far_gate() else { continue };
            let (door, open) = passage.scene.door(passage.back).unzip();
            let camera = passage.camera(&eye);
            // Leaves are on both sides, but there is only one door that rises.
            let door = door.filter(|_| !gate.double);
            let opening = Some((gate.opening(open.unwrap_or(1.0)), door));
            parts.push(part(&passage.scene, Some(passage), camera, opening));
        }
        frame.draw(&parts, min_light, self.time);
    }
}
