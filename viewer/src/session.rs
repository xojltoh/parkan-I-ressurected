//! A game being played: where the player is, in which level, and what is
//! there. Knows nothing of windows, so it can be tested without one.

use crate::assets::Assets;
use crate::game::{Game, Noise, Orders};
use crate::library::Library;
use crate::render::{Camera, Frame};
use crate::save::Save;
use crate::scene::Scene;
use crate::walk::{EYE_HEIGHT, Walker};
use anyhow::{Context, Result, ensure};
use parkan_formats::world::World;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Units per second.
const SPEED: f32 = 450.0;
const FAST: f32 = 2.0;

pub struct Session {
    pub library: Library,
    pub assets: Assets,
    pub game: Game,
    pub scene: Scene,
    pub camera: Camera,
    /// Nothing when flying.
    walker: Option<Walker>,
    names: Vec<String>,
    level: usize,
    station: Option<Station>,
    /// The level or station a new game starts in.
    first: String,
    /// Seconds played.
    time: f32,
    /// Whether the level is new since `take_arrival`.
    arrived: bool,
}

/// What the player wants to do. Directions are from -1 to 1.
#[derive(Clone, Copy, Default)]
pub struct Controls {
    pub ahead: f32,
    pub aside: f32,
    /// Jumps when on foot.
    pub up: f32,
    pub fast: bool,
    pub fire: bool,
}

/// The world a level is part of.
struct Station {
    name: String,
    world: World,
    /// The number of the level there.
    zone: usize,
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

fn new_game(station: Option<&Station>) -> Game {
    // Without a clock every game is the same, which does no harm.
    let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    Game::new(time.as_nanos() as u64, station.map_or(1, |station| station.world.zones.len()))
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
        let (scene, camera) = library.load(&names[level])?;
        let mut session = Self {
            assets: Assets::open(folder, &library)?,
            library,
            game: new_game(station.as_ref()),
            scene,
            camera,
            walker: Some(Walker::new(&camera)),
            names,
            level,
            station,
            first: first.to_owned(),
            time: 0.0,
            arrived: true,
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

    pub fn level_name(&self) -> &str {
        &self.names[self.level]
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

    pub fn restart(&mut self) -> Result<()> {
        self.start(&self.first.clone())
    }

    fn start(&mut self, name: &str) -> Result<()> {
        let (level, station) = find(&self.library, &self.names, name)?;
        self.station = station;
        self.game = new_game(self.station.as_ref());
        self.open_level(level, None)
    }

    fn open_level(&mut self, level: usize, gate: Option<usize>) -> Result<()> {
        let (scene, start) = self.library.load(&self.names[level])?;
        self.camera = gate.and_then(|gate| scene.arrival(gate)).unwrap_or(start);
        (self.level, self.scene) = (level, scene);
        self.walker = self.walker.as_ref().map(|_| Walker::new(&self.camera));
        self.arrived = true;
        self.populate()
    }

    /// Fills the level that was just opened with robots and items.
    fn populate(&mut self) -> Result<()> {
        // A station may have the same level twice.
        let zone = self.station.as_ref().map_or(0, |station| station.zone);
        let level = format!("{zone} {}", self.level_name());
        let eye = self.camera.position;
        self.game.enter(&level, &self.scene, eye, &mut self.assets, &self.library.palette)?;
        self.scene.break_lamps(self.game.broken_lamps());
        Ok(())
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        let station = self.station.as_ref().map(|station| (station.name.clone(), station.zone));
        let place = (self.camera, self.walker.clone());
        let movers = self.scene.movers.iter().map(|mover| mover.open).collect();
        let level = self.level_name().to_owned();
        Save::new(station, level, place, movers, self.game.clone()).write(folder)
    }

    /// Returns whether there was a saved game.
    pub fn restore(&mut self, folder: &Path) -> Result<bool> {
        let Some(save) = Save::read(folder)? else { return Ok(false) };
        let level = position(&self.names, &save.level)?;
        let station = match save.station {
            Some((name, zone)) => Some(self.saved_station(name, zone, &save.level)?),
            None => None,
        };
        (self.station, self.game) = (station, save.game);
        self.open_level(level, None)?;
        (self.camera, self.walker) = (save.camera, save.walker);
        for (mover, open) in self.scene.movers.iter_mut().zip(save.movers) {
            mover.open = open.clamp(0.0, 1.0);
        }
        Ok(true)
    }

    fn saved_station(&self, name: String, zone: usize, level: &str) -> Result<Station> {
        let world = self.library.world(&name)?.context("the station does not exist")?;
        let there = world.zones.get(zone).map(|zone| zone.level.as_str());
        let matches = there.is_some_and(|there| there.eq_ignore_ascii_case(level));
        ensure!(matches, "the station has another level {zone}");
        Ok(Station { name, world, zone })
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
            self.camera.yaw += left;
            self.camera.pitch = (self.camera.pitch + up).clamp(-1.5, 1.5);
        }
    }

    pub fn advance(&mut self, controls: Controls, seconds: f32) -> Result<()> {
        self.time += seconds;
        if !self.game.is_over() {
            self.work_movers(seconds);
            self.travel(controls, seconds);
        }
        let orders = Orders { fire: controls.fire };
        self.game.update(&self.scene, &self.camera, self.feet(), orders, seconds);
        self.scene.break_lamps(self.game.broken_lamps());
        self.pass_gate()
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
            if let Some(sound) = mover.update(feet, &robots, seconds) {
                self.game.noises.push(Noise { sound, place: Some(mover.center) });
            }
        }
    }

    fn travel(&mut self, controls: Controls, seconds: f32) {
        let Controls { ahead, aside, up, fast, .. } = controls;
        let step = seconds * SPEED * if fast { FAST } else { 1.0 };
        let right = self.camera.right();
        if let Some(walker) = &mut self.walker {
            // Diagonal steps are not longer.
            let scale = step / ahead.hypot(aside).max(1.0);
            let (sin, cos) = self.camera.yaw.sin_cos();
            let step = [
                (cos * ahead + right[0] * aside) * scale,
                (sin * ahead + right[1] * aside) * scale,
            ];
            walker.walk(&mut self.camera, &self.scene, step, up > 0.0, seconds);
            return;
        }
        let forward = self.camera.forward();
        for (i, value) in self.camera.position.iter_mut().enumerate() {
            *value += (forward[i] * ahead + right[i] * aside) * step;
        }
        self.camera.position[2] += up * step;
    }

    /// Goes to the next level if the player walks into a gate.
    fn pass_gate(&mut self) -> Result<()> {
        let (Some(walker), Some(station)) = (&self.walker, &mut self.station) else {
            return Ok(());
        };
        let Some(gate) = self.scene.departure(self.camera.position, walker.feet) else {
            return Ok(());
        };
        let zones = &station.world.zones;
        let Some(&link) = zones[station.zone].gates.get(gate) else { return Ok(()) };
        let next = zones.get(link.zone).context("a gate leads nowhere")?;
        station.zone = link.zone;
        let level = position(&self.names, &next.level)?;
        self.open_level(level, Some(link.gate))
    }

    /// Nothing is drawn darker than `min_light`.
    pub fn draw(&self, frame: &mut Frame, min_light: f32) {
        let actors = self.game.actors(&self.assets, &self.camera, self.time);
        frame.draw(&self.scene, &actors, &self.camera, min_light, self.time);
    }
}
