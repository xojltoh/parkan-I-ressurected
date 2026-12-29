//! The interactive window.

use crate::assets::Assets;
use crate::game::{Game, Noise, Orders, WEAPONS};
use crate::hud::Hud;
use crate::render::{Camera, Frame};
use crate::save::{self, Save};
use crate::scene::{Library, Scene};
use crate::sound::Speaker;
use crate::walk::{EYE_HEIGHT, Walker};
use anyhow::{Context, Result, anyhow, ensure};
use parkan_formats::world::World;
use std::collections::HashSet;
use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{
    DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

/// Units per second.
const SPEED: f32 = 450.0;
const FAST: f32 = 2.0;
/// Radians per unit of mouse movement.
const SENSITIVITY: f32 = 0.0025;
/// Taller windows are rendered at half resolution, then a third, and so on.
const MAX_HEIGHT: u32 = 1100;

const HELP: [&str; 13] = [
    "MOUSE, LEFT BUTTON: LOOK, SHOOT",
    "W A S D: MOVE",
    "SPACE: JUMP",
    "SHIFT: RUN",
    "1 2 3 4, WHEEL: WEAPONS",
    "F5, F9: SAVE, LOAD",
    "H: HELMET",
    "M: MUSIC",
    "L: FULL BRIGHTNESS",
    "",
    "ESC: CONTINUE",
    "ENTER: START AGAIN",
    "Q: QUIT",
];

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

/// The world a level is part of.
struct Station {
    name: String,
    world: World,
    /// The number of the level there.
    zone: usize,
}

struct Options {
    helmet: bool,
    bright: bool,
}

struct App {
    library: Library,
    assets: Assets,
    hud: Hud,
    /// Nothing if the computer has no sound.
    speaker: Option<Speaker>,
    game: Game,
    /// The level or station a new game starts in.
    first: String,
    paused: bool,
    options: Options,
    firing: bool,
    names: Vec<String>,
    level: usize,
    station: Option<Station>,
    scene: Scene,
    camera: Camera,
    /// Nothing when flying.
    walker: Option<Walker>,
    /// Seconds played.
    time: f32,
    keys: HashSet<KeyCode>,
    frame: Frame,
    last: Instant,
    surface: Option<Surface>,
    error: Option<anyhow::Error>,
}

pub fn run(folder: &Path, level: Option<&str>) -> Result<()> {
    let library = Library::open(folder)?;
    let names = library.level_names();
    ensure!(!names.is_empty(), "the game has no levels");
    // The first station of the game.
    let name = level.unwrap_or("LAB1");
    let (level, station) = find(&library, &names, name)?;
    let (scene, camera) = library.load(&names[level])?;
    let assets = Assets::open(folder, &library)?;
    let speaker = Speaker::open(folder, &assets.script)
        .inspect_err(|error| eprintln!("playing without sound: {error:#}"))
        .ok();
    let mut app = App {
        hud: Hud::open(folder, &library)?,
        library,
        assets,
        speaker,
        game: new_game(station.as_ref()),
        first: name.to_owned(),
        paused: false,
        options: Options { helmet: true, bright: false },
        firing: false,
        names,
        level,
        station,
        scene,
        camera,
        walker: Some(Walker::new(&camera)),
        time: 0.0,
        keys: HashSet::new(),
        frame: Frame::new(0, 0),
        last: Instant::now(),
        surface: None,
        error: None,
    };
    app.meet_level()?;
    EventLoop::new()?.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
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

/// Keeps the mouse in the window, or lets it go.
fn grab(window: &Window, grab: bool) {
    // Systems support one or the other; looking around works without.
    let _ = if grab {
        window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
    } else {
        window.set_cursor_grab(CursorGrabMode::None)
    };
    window.set_cursor_visible(!grab);
}

impl App {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let attributes = Window::default_attributes()
            .with_title(self.title())
            .with_inner_size(LogicalSize::new(1024, 768));
        let window = Rc::new(event_loop.create_window(attributes)?);
        grab(&window, true);
        let context = softbuffer::Context::new(Rc::clone(&window)).map_err(|e| anyhow!("{e}"))?;
        let surface = Surface::new(&context, window).map_err(|e| anyhow!("{e}"))?;
        self.surface = Some(surface);
        self.last = Instant::now();
        Ok(())
    }

    fn title(&self) -> String {
        format!("Parkan - level {}", self.names[self.level])
    }

    /// Shows the next or an earlier level in the order of their names.
    fn change_level(&mut self, step: usize) -> Result<()> {
        let level = (self.level + step) % self.names.len();
        let (_, station) = find(&self.library, &self.names, &self.names[level])?;
        self.station = station;
        self.game = new_game(self.station.as_ref());
        self.open_level(level, None)
    }

    fn open_level(&mut self, level: usize, gate: Option<usize>) -> Result<()> {
        let (scene, start) = self.library.load(&self.names[level])?;
        self.camera = gate.and_then(|gate| scene.arrival(gate)).unwrap_or(start);
        (self.level, self.scene) = (level, scene);
        self.walker = self.walker.as_ref().map(|_| Walker::new(&self.camera));
        self.meet_level()?;
        if let Some(surface) = &self.surface {
            surface.window().set_title(&self.title());
        }
        Ok(())
    }

    /// Fills the level that was just opened with robots, items and noises.
    fn meet_level(&mut self) -> Result<()> {
        let (level, eye) = (&self.names[self.level], self.camera.position);
        // A station may have the same level twice.
        let zone = self.station.as_ref().map_or(0, |station| station.zone);
        let level = format!("{zone} {level}");
        self.game.enter(&level, &self.scene, eye, &mut self.assets, &self.library.palette)?;
        if let Some(speaker) = &mut self.speaker {
            speaker.enter(&self.scene.places)?;
        }
        Ok(())
    }

    fn restart(&mut self) -> Result<()> {
        let (level, station) = find(&self.library, &self.names, &self.first)?;
        self.station = station;
        self.game = new_game(self.station.as_ref());
        self.pause(false);
        self.open_level(level, None)
    }

    fn save(&mut self) -> Result<()> {
        let station = self.station.as_ref().map(|station| (station.name.clone(), station.zone));
        let place = (self.camera, self.walker.clone());
        let movers = self.scene.movers.iter().map(|mover| mover.open).collect();
        let level = self.names[self.level].clone();
        Save::new(station, level, place, movers, self.game.clone()).write(&save::folder()?)
    }

    /// Returns whether there was a saved game.
    fn restore(&mut self) -> Result<bool> {
        let Some(save) = Save::read(&save::folder()?)? else { return Ok(false) };
        let level = position(&self.names, &save.level)?;
        let station = match save.station {
            Some((name, zone)) => {
                let world = self.library.world(&name)?.context("the station does not exist")?;
                let there = world.zones.get(zone).map(|zone| zone.level.as_str());
                let matches = there.is_some_and(|there| there.eq_ignore_ascii_case(&save.level));
                ensure!(matches, "the station has another level {zone}");
                Some(Station { name, world, zone })
            }
            None => None,
        };
        (self.station, self.game) = (station, save.game);
        self.open_level(level, None)?;
        (self.camera, self.walker) = (save.camera, save.walker);
        for (mover, open) in self.scene.movers.iter_mut().zip(save.movers) {
            mover.open = open.clamp(0.0, 1.0);
        }
        self.pause(false);
        Ok(true)
    }

    /// Tells the player how it went; a failure is no reason to stop.
    fn report(&mut self, result: Result<&str>) {
        match result {
            Ok(text) => self.game.say(text),
            Err(error) => {
                eprintln!("{error:#}");
                self.game.say("THAT DID NOT WORK");
            }
        }
    }

    fn pause(&mut self, paused: bool) {
        self.paused = paused;
        self.firing = false;
        if let Some(surface) = &self.surface {
            grab(surface.window(), !paused);
        }
    }

    fn act(&mut self, feet: f32, seconds: f32) -> Result<()> {
        let orders = Orders { fire: self.firing };
        self.game.update(&self.scene, &self.camera, feet, orders, seconds);
        let noises = std::mem::take(&mut self.game.noises);
        if let Some(speaker) = &self.speaker {
            speaker.listen(&self.camera);
            for Noise { sound, place } in noises {
                speaker.play(sound, place, &self.camera)?;
            }
        }
        Ok(())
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

    fn advance(&mut self) -> Result<()> {
        // A long pause, such as loading, must not turn into a jump.
        let seconds = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        if self.paused {
            return Ok(());
        }
        self.time += seconds;
        self.travel(seconds);
        let eye = self.camera.position[2];
        let feet = self.walker.as_ref().map_or(eye - EYE_HEIGHT, |walker| walker.feet);
        self.act(feet, seconds)
    }

    fn travel(&mut self, seconds: f32) {
        if self.game.is_over() {
            return;
        }
        let held = |key| f32::from(u8::from(self.keys.contains(&key)));
        let fast = held(KeyCode::ShiftLeft) + held(KeyCode::ShiftRight) > 0.0;
        let step = seconds * SPEED * if fast { FAST } else { 1.0 };
        let ahead = held(KeyCode::KeyW) - held(KeyCode::KeyS);
        let aside = held(KeyCode::KeyD) - held(KeyCode::KeyA);
        let up = held(KeyCode::Space) - held(KeyCode::KeyC);
        let right = self.camera.right();
        let [x, y, eye] = self.camera.position;
        let feet = self.walker.as_ref().map_or(eye - EYE_HEIGHT, |walker| walker.feet);
        let robots = self.game.robot_places();
        for mover in &mut self.scene.movers {
            if let Some(sound) = mover.update([x, y, feet], &robots, seconds) {
                self.game.noises.push(Noise { sound, place: Some(mover.center) });
            }
        }
        if let Some(walker) = &mut self.walker {
            // Diagonal steps are not longer.
            let scale = step / ahead.hypot(aside).max(1.0);
            let (sin, cos) = self.camera.yaw.sin_cos();
            let step = [
                (cos * ahead + right[0] * aside) * scale,
                (sin * ahead + right[1] * aside) * scale,
            ];
            let jump = self.keys.contains(&KeyCode::Space);
            walker.walk(&mut self.camera, &self.scene, step, jump, seconds);
            return;
        }
        let forward = self.camera.forward();
        for (i, value) in self.camera.position.iter_mut().enumerate() {
            *value += (forward[i] * ahead + right[i] * aside) * step;
        }
        self.camera.position[2] += up * step;
    }

    fn redraw(&mut self) -> Result<()> {
        self.advance()?;
        self.pass_gate()?;
        let Some(surface) = &mut self.surface else { return Ok(()) };
        let size = surface.window().inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        let scale = height.get().div_ceil(MAX_HEIGHT);
        let [w, h] = [width, height].map(|side| side.get().div_ceil(scale) as usize);
        if (self.frame.width, self.frame.height) != (w, h) {
            self.frame = Frame::new(w, h);
        }
        let actors = self.game.actors(&self.assets, &self.camera, self.time);
        let light = f32::from(u8::from(self.options.bright));
        self.frame.draw(&self.scene, &actors, &self.camera, light, self.time);
        self.hud.draw(&mut self.frame, &self.game, self.options.helmet);
        if self.paused {
            self.hud.page(&mut self.frame, "PARKAN", &HELP);
        }

        surface.resize(width, height).map_err(|e| anyhow!("{e}"))?;
        let mut buffer = surface.buffer_mut().map_err(|e| anyhow!("{e}"))?;
        let scale = scale as usize;
        for (y, row) in buffer.chunks_mut(size.width as usize).enumerate() {
            let source = &self.frame.pixels[y / scale * w..][..w];
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = source[x / scale];
            }
        }
        buffer.present().map_err(|e| anyhow!("{e}"))?;
        surface.window().request_redraw();
        Ok(())
    }

    fn press(&mut self, key: KeyCode) -> Result<()> {
        match key {
            KeyCode::Escape => self.pause(!self.paused),
            KeyCode::Enter if self.paused || self.game.is_over() => return self.restart(),
            KeyCode::F9 => {
                let result = self.restore();
                self.report(result.map(|found| if found { "LOADED" } else { "NO SAVED GAME" }));
            }
            _ if self.paused => {}
            KeyCode::F5 if !self.game.is_over() => {
                let result = self.save();
                self.report(result.map(|()| "SAVED"));
            }
            KeyCode::PageDown => return self.change_level(1),
            KeyCode::PageUp => return self.change_level(self.names.len() - 1),
            KeyCode::Digit1 => self.game.choose_weapon(0),
            KeyCode::Digit2 => self.game.choose_weapon(1),
            KeyCode::Digit3 => self.game.choose_weapon(2),
            KeyCode::Digit4 => self.game.choose_weapon(3),
            KeyCode::KeyF => {
                self.walker = match self.walker {
                    Some(_) => None,
                    None => Some(Walker::new(&self.camera)),
                };
            }
            KeyCode::KeyH => self.options.helmet = !self.options.helmet,
            KeyCode::KeyL => self.options.bright = !self.options.bright,
            KeyCode::KeyM => {
                if let Some(speaker) = &self.speaker {
                    speaker.toggle_music();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn check(&mut self, event_loop: &ActiveEventLoop, result: Result<()>) {
        if let Err(error) = result {
            self.error = Some(error);
            event_loop.exit();
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.surface.is_none() {
            let result = self.open(event_loop);
            self.check(event_loop, result);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                let result = self.redraw();
                self.check(event_loop, result);
            }
            WindowEvent::Resized(_) => {
                if let Some(surface) = &self.surface {
                    surface.window().request_redraw();
                }
            }
            // Releases are not reported to a window in the background.
            WindowEvent::Focused(false) => {
                self.keys.clear();
                self.pause(true);
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                if self.paused && state == ElementState::Pressed {
                    self.pause(false);
                } else {
                    self.firing = state == ElementState::Pressed;
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !self.paused => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => lines,
                    // A touch pad reports many small ones.
                    MouseScrollDelta::PixelDelta(pixels) if pixels.y.abs() > 8.0 => pixels.y as f32,
                    MouseScrollDelta::PixelDelta(_) => 0.0,
                };
                let step = if up > 0.0 { WEAPONS.len() - 1 } else { usize::from(up < 0.0) };
                self.game.choose_weapon((self.game.player.weapon + step) % WEAPONS.len());
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(key) = event.physical_key else { return };
                if event.state == ElementState::Released {
                    self.keys.remove(&key);
                } else if self.keys.insert(key) {
                    if key == KeyCode::KeyQ && self.paused {
                        event_loop.exit();
                    }
                    let result = self.press(key);
                    self.check(event_loop, result);
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && !self.paused
            && !self.game.is_over()
        {
            self.camera.yaw -= x as f32 * SENSITIVITY;
            self.camera.pitch = (self.camera.pitch - y as f32 * SENSITIVITY).clamp(-1.5, 1.5);
        }
    }
}
