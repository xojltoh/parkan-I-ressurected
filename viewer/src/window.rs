//! The interactive window.

use crate::controls::Shape;
use crate::game::{GUNS, Noise, Tone, WEAPONS};
use crate::hud::{Hud, SCREEN, fill};
use crate::keys::{self, ACTIONS, Keys, Place};
use crate::library::find_file;
use crate::menu::{Choice, Menu};
use crate::options::{LINES, Line, Options};
use crate::render::Frame;
use crate::save::{self, SLOTS, Save};
use crate::session::{Controls, Session};
use crate::sound::Speaker;
use crate::voyage::Voyage;
use anyhow::{Context, Result, anyhow};
use parkan_formats::cursor::Cursor;
use std::collections::HashSet;
use std::fs;
use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{
    DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::KeyCode;
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

/// Radians per unit of mouse movement.
const SENSITIVITY: f32 = 0.0025;
/// Taller windows are rendered at half resolution, then a third, and so on.
const MAX_HEIGHT: usize = 1100;
/// More pictures would only keep the processor busy.
const PICTURE_TIME: Duration = Duration::from_micros(16_600);

/// The corner and the size of the picture in a window, with the proportions of
/// the original screen; what is left stays black.
fn picture([width, height]: [usize; 2]) -> ([usize; 2], [usize; 2]) {
    let [wide, high] = SCREEN;
    let sides = [width.min(height * wide / high).max(1), height.min(width * high / wide).max(1)];
    ([(width.max(1) - sides[0]) / 2, (height.max(1) - sides[1]) / 2], sides)
}

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

struct App {
    session: Session,
    /// Which saved game F8 and F9 are about, and what is in it.
    slot: usize,
    menu: Menu,
    /// The mouse, on the screen the game was made for.
    pointer: [usize; 2],
    /// Whether the mouse is over the picture, which has a pointer of its own.
    is_pointer_seen: bool,
    cursors: Cursors,
    /// The space game, unless only a level is played.
    voyage: Option<Voyage>,
    hud: Hud,
    /// Nothing if the computer has no sound.
    speaker: Option<Speaker>,
    paused: bool,
    options: Options,
    /// The left and the right button of the mouse.
    firing: [bool; GUNS],
    holds_mouse: bool,
    keys: HashSet<KeyCode>,
    frame: Frame,
    last: Instant,
    surface: Option<Surface>,
    error: Option<anyhow::Error>,
}

pub fn run(folder: &Path, level: Option<&str>) -> Result<()> {
    let options =
        save::folder().and_then(|folder| Options::read(&folder)).unwrap_or_else(|error| {
            eprintln!("the usual options: {error:#}");
            Options::default()
        });
    // Any station will do until the ship lands on another one.
    let session = Session::open(folder, level.unwrap_or("LAB1"))?;
    let voyage = match level {
        None => {
            let mut voyage = Voyage::open(folder, &session)?;
            if options.introduction {
                voyage.introduce();
            }
            Some(voyage)
        }
        Some(_) => None,
    };
    let speaker = Speaker::open(folder, &session.assets.script)
        .inspect_err(|error| eprintln!("playing without sound: {error:#}"))
        .ok();
    let mut app = App {
        hud: Hud::open(folder, &session.library)?,
        session,
        slot: 0,
        menu: Menu::open(folder)?,
        pointer: [0, 0],
        is_pointer_seen: false,
        cursors: Cursors::open(folder)?,
        voyage,
        speaker,
        paused: false,
        options,
        firing: [false; GUNS],
        holds_mouse: false,
        keys: HashSet::new(),
        frame: Frame::new(0, 0),
        last: Instant::now(),
        surface: None,
        error: None,
    };
    app.apply_options();
    EventLoop::new()?.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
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
}

struct Cursors {
    arrow: Cursor,
    /// To the left, right, up and down.
    ways: [Cursor; 4],
}

impl Cursors {
    fn open(game: &Path) -> Result<Self> {
        let read = |name: &str| {
            let path = find_file(game, name)?.with_context(|| format!("no {name}"))?;
            fs::read(&path).with_context(|| path.display().to_string())
        };
        let arrow = Cursor::parse(&read("CURSOR.CUR")?).context("CURSOR.CUR")?;
        let program = read("PARKAN.EXE")?;
        let way = |number| {
            Cursor::from_program(&program, number)
                .with_context(|| format!("cursor {number} of PARKAN.EXE"))
        };
        Ok(Self { arrow, ways: [way(107)?, way(108)?, way(109)?, way(110)?] })
    }

    fn get(&self, shape: Shape) -> &Cursor {
        match shape {
            Shape::Arrow => &self.arrow,
            Shape::To(way) => &self.ways[way as usize],
        }
    }
}

impl App {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let attributes = Window::default_attributes()
            .with_title("Parkan")
            .with_inner_size(LogicalSize::new(1024, 768));
        let window = Rc::new(event_loop.create_window(attributes)?);
        let context = softbuffer::Context::new(Rc::clone(&window)).map_err(|e| anyhow!("{e}"))?;
        // Started from another program, it may be behind that one's window.
        window.focus_window();
        let surface = Surface::new(&context, window).map_err(|e| anyhow!("{e}"))?;
        self.surface = Some(surface);
        self.apply_options();
        self.last = Instant::now();
        Ok(())
    }

    fn apply_options(&mut self) {
        if let Some(speaker) = &mut self.speaker {
            speaker.music_level = f32::from(self.options.music) / 100.0;
            speaker.sound_level = f32::from(self.options.sound) / 100.0;
        }
        if let Some(voyage) = &mut self.voyage {
            voyage.keys = self.options.keys.clone();
        }
        if let Some(surface) = &self.surface {
            let screen = self.options.whole_screen.then_some(Fullscreen::Borderless(None));
            surface.window().set_fullscreen(screen);
        }
    }

    /// Changes the options and keeps them for the next time.
    fn set_options(&mut self, change: impl FnOnce(&mut Options)) {
        change(&mut self.options);
        self.apply_options();
        if let Err(error) = save::folder().and_then(|folder| self.options.write(&folder)) {
            eprintln!("the options are not kept: {error:#}");
        }
    }

    /// Tells the player how it went; a failure is no reason to stop.
    fn report(&mut self, result: Result<&'static str>) {
        match result {
            Ok(text) => self.say(text),
            Err(error) => {
                eprintln!("{error:#}");
                self.say("THAT DID NOT WORK");
            }
        }
    }

    fn say(&mut self, text: &str) {
        match self.voyage.as_mut().filter(|voyage| voyage.is_in_space()) {
            Some(voyage) => voyage.say(text),
            None => self.session.game.say(text),
        }
    }

    fn is_in_space(&self) -> bool {
        self.voyage.as_ref().is_some_and(Voyage::is_in_space)
    }

    /// Whether the player is dead, in space or aboard.
    fn is_over(&self) -> bool {
        match self.voyage.as_ref().filter(|voyage| voyage.is_in_space()) {
            Some(voyage) => voyage.is_over(),
            None => self.session.game.is_over(),
        }
    }

    fn restart(&mut self) -> Result<()> {
        match &mut self.voyage {
            Some(voyage) => voyage.restart(&mut self.session),
            None => self.session.restart(),
        }
    }

    fn save(&self) -> Result<()> {
        let mut save = self.session.snapshot();
        save.voyage = self.voyage.as_ref().map(|voyage| voyage.state.clone());
        save.write(&save::folder()?, self.slot)
    }

    /// What is saved in each slot.
    fn titles() -> Vec<String> {
        let title = |slot| match save::folder().and_then(|folder| Save::read(&folder, slot)) {
            Ok(Some(save)) => save.title(),
            Ok(None) => "-".to_owned(),
            Err(error) => {
                eprintln!("{error:#}");
                "CANNOT BE READ".to_owned()
            }
        };
        (0..SLOTS).map(title).collect()
    }

    fn choose(&mut self, event_loop: &ActiveEventLoop, choice: Choice) -> Result<()> {
        match choice {
            Choice::Continue => self.pause(false),
            Choice::ShowSlots => self.menu.titles = Self::titles(),
            Choice::Load(slot) => {
                self.slot = slot;
                let result = self.load();
                self.report(result);
            }
            Choice::Save(_) if self.is_over() => {}
            Choice::Save(slot) => {
                self.slot = slot;
                let result = self.save();
                self.pause(false);
                self.report(result.map(|()| "SAVED"));
            }
            Choice::ShowOptions => {
                self.menu.show_options();
                self.menu.titles = self.options.titles();
            }
            Choice::ShowKeys => self.menu.show_keys(self.place()),
            Choice::Bind(action, key) => self.set_options(|options| {
                options.keys.bind(&ACTIONS[action], key);
            }),
            Choice::ResetKeys => self.set_options(|options| options.keys = Keys::default()),
            Choice::Change(line) => match LINES.get(line) {
                Some(Line::Keys) => self.menu.show_keys(self.place()),
                Some(&line) => {
                    self.set_options(|options| options.change(line));
                    self.menu.titles = self.options.titles();
                }
                None => {}
            },
            Choice::Restart => {
                self.pause(false);
                self.restart()?;
                if let Some(voyage) = self.voyage.as_mut().filter(|_| self.options.introduction) {
                    voyage.introduce();
                }
            }
            Choice::Quit => event_loop.exit(),
        }
        Ok(())
    }

    /// Returns what to tell the player.
    fn load(&mut self) -> Result<&'static str> {
        let Some(save) = Save::read(&save::folder()?, self.slot)? else {
            return Ok("NO SAVED GAME");
        };
        match (&mut self.voyage, &save.voyage) {
            (Some(voyage), Some(state)) => voyage.load(state.clone())?,
            (None, None) => {}
            (Some(_), None) => return Ok("THE SAVED GAME IS OF ONE LEVEL ONLY"),
            (None, Some(_)) => return Ok("THE SAVED GAME IS OF THE WHOLE GAME"),
        }
        self.session.load(save)?;
        self.pause(false);
        Ok("LOADED")
    }

    fn pause(&mut self, paused: bool) {
        if paused && !self.paused {
            self.menu.reset();
        }
        self.paused = paused;
        self.firing = [false; GUNS];
    }

    /// The mouse is free while there is something to point at.
    fn hold_mouse(&mut self) {
        let holds = !self.paused && !self.voyage.as_ref().is_some_and(Voyage::is_pointing);
        if let Some(surface) = &self.surface
            && self.holds_mouse != holds
        {
            self.holds_mouse = holds;
            grab(surface.window(), holds);
            self.show_system_pointer();
        }
    }

    /// The pointer of the system is seen only beside the picture.
    fn show_system_pointer(&self) {
        if let Some(surface) = &self.surface {
            surface.window().set_cursor_visible(!self.holds_mouse && !self.is_pointer_seen);
        }
    }

    fn draw_pointer(&mut self) {
        if self.holds_mouse || !self.is_pointer_seen {
            return;
        }
        let voyage = self.voyage.as_ref().filter(|_| !self.paused);
        let shape = voyage.map_or(Shape::Arrow, Voyage::shape);
        let Cursor { tip, width, pixels } = self.cursors.get(shape);
        for (i, pixel) in pixels.iter().enumerate() {
            let at = [i % width, i / width];
            let at: [usize; 2] =
                std::array::from_fn(|axis| (self.pointer[axis] + at[axis]).wrapping_sub(tip[axis]));
            if let Some([r, g, b]) = *pixel
                && at[0] < SCREEN[0]
                && at[1] < SCREEN[1]
            {
                fill(&mut self.frame, at, u32::from_be_bytes([0, r, g, b]));
            }
        }
    }

    fn click(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        if self.paused {
            if let Some(choice) = self.menu.click(self.pointer) {
                return self.choose(event_loop, choice);
            }
        } else if let Some(voyage) = self.voyage.as_mut().filter(|voyage| voyage.is_pointing()) {
            self.firing[0] = voyage.click(&mut self.session)?;
        } else {
            self.firing[0] = true;
        }
        Ok(())
    }

    /// Frees the mouse in the cockpit, and shoots on foot.
    fn click_right(&mut self) {
        match self.voyage.as_mut().filter(|voyage| voyage.is_in_space() || voyage.has_page()) {
            Some(voyage) => voyage.click_right(),
            None => self.firing[1] = true,
        }
    }

    /// The place on the screen the game was made for.
    fn point(&mut self, x: f64, y: f64) {
        let Some(surface) = &self.surface else { return };
        let size = surface.window().inner_size();
        let (corner, sides) = picture([size.width, size.height].map(|side| side as usize));
        let place = [x, y].map(|at| at.max(0.0) as usize);
        let place: [usize; 2] = std::array::from_fn(|i| {
            let at = place[i].saturating_sub(corner[i]) * SCREEN[i] / sides[i].max(1);
            at.min(SCREEN[i] - 1)
        });
        self.pointer = place;
        let is_seen = (0..2).all(|i| {
            let edge = corner[i] as f64;
            (edge..edge + sides[i] as f64).contains(&[x, y][i])
        });
        if self.is_pointer_seen != is_seen {
            self.is_pointer_seen = is_seen;
            self.show_system_pointer();
        }
        if self.paused {
            self.menu.point(place);
        } else if let Some(voyage) = &mut self.voyage {
            voyage.point(place);
        }
    }

    /// Which game the player is in.
    fn place(&self) -> Place {
        if self.is_in_space() { Place::Space } else { Place::Foot }
    }

    /// Whose keys count now. Menus, computers and films have their own, which
    /// always are the same.
    fn place_of_keys(&self) -> Option<Place> {
        let has_other = |voyage: &Voyage| voyage.has_page() || voyage.films.is_showing();
        let is_free = !self.paused && !self.voyage.as_ref().is_some_and(has_other);
        is_free.then(|| self.place())
    }

    fn controls(&self, keys: &HashSet<KeyCode>) -> Controls {
        let held = |key| keys.contains(&key);
        let axis = |more, less| f32::from(i8::from(held(more)) - i8::from(held(less)));
        Controls {
            ahead: axis(KeyCode::KeyW, KeyCode::KeyS),
            aside: axis(KeyCode::KeyD, KeyCode::KeyA),
            up: axis(KeyCode::Space, KeyCode::KeyC),
            fast: held(KeyCode::ShiftLeft) || held(KeyCode::ShiftRight),
            climb: held(KeyCode::Insert) || held(KeyCode::KeyQ),
            fire: self.firing,
        }
    }

    fn advance(&mut self) -> Result<()> {
        // A long pause, such as loading, must not turn into a jump.
        let seconds = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        if self.paused {
            self.menu.advance(seconds);
        } else {
            self.advance_games(seconds)?;
        }
        if let Some(voyage) = &mut self.voyage
            && let Some(speaker) = &mut self.speaker
        {
            if voyage.films.is_showing() {
                if let Some(sound) = voyage.films.take_sound() {
                    speaker.start_film(sound);
                }
                speaker.pause_film(self.paused);
                speaker.leave();
                return speaker.play_music(Tone::Film, seconds);
            }
            speaker.stop_film();
        }
        let arrived = self.session.take_arrival();
        if self.is_in_space() {
            return self.sound_in_space(seconds);
        }
        if arrived {
            self.announce_level()?;
        }
        let noises = std::mem::take(&mut self.session.game.noises);
        if let Some(speaker) = &mut self.speaker {
            speaker.play_music(self.session.game.tone(), seconds)?;
            let camera = &self.session.camera;
            speaker.listen(camera);
            for Noise { sound, place } in noises {
                speaker.play(sound, place, camera)?;
            }
            for (name, volume) in self.voyage.iter_mut().flat_map(|v| v.sounds.drain(..)) {
                speaker.play_in_space(name, volume)?;
            }
        }
        Ok(())
    }

    fn advance_games(&mut self, seconds: f32) -> Result<()> {
        let keys = match self.place_of_keys() {
            Some(place) => self.options.keys.meanings(place, &self.keys),
            None => self.keys.clone(),
        };
        if let Some(voyage) = &mut self.voyage {
            voyage.is_firing = self.firing[0] && voyage.is_in_space() && !voyage.is_pointing();
            voyage.advance(&mut self.session, &keys, seconds)?;
            if voyage.has_page() || voyage.is_in_space() || voyage.films.is_showing() {
                return Ok(());
            }
        }
        self.session.advance(self.controls(&keys), seconds)
    }

    fn sound_in_space(&mut self, seconds: f32) -> Result<()> {
        let Some(voyage) = &mut self.voyage else { return Ok(()) };
        let sounds = std::mem::take(&mut voyage.sounds);
        if let Some(speaker) = &mut self.speaker {
            speaker.leave();
            speaker.play_music(voyage.tone(), seconds)?;
            for (name, volume) in sounds {
                speaker.play_in_space(name, volume)?;
            }
        }
        Ok(())
    }

    fn announce_level(&mut self) -> Result<()> {
        if let Some(surface) = &self.surface {
            let title = format!("Parkan - level {}", self.session.level_name());
            surface.window().set_title(&title);
        }
        if let Some(speaker) = &mut self.speaker {
            speaker.enter(&self.session.scene.places)?;
        }
        Ok(())
    }

    fn redraw(&mut self) -> Result<()> {
        self.advance()?;
        self.hold_mouse();
        let Some(surface) = &mut self.surface else { return Ok(()) };
        let size = surface.window().inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        let size = [size.width, size.height].map(|side| side as usize);
        let ([left, top], sides) = picture(size);
        let scale = sides[1].div_ceil(MAX_HEIGHT);
        let [w, h] = sides.map(|side| side.div_ceil(scale));
        if (self.frame.width, self.frame.height) != (w, h) {
            self.frame = Frame::new(w, h);
        }
        let light = f32::from(u8::from(self.options.bright));
        let voyage = self.voyage.as_ref();
        let has_film = voyage.is_some_and(|voyage| voyage.films.is_showing());
        if let Some(voyage) = voyage.filter(|_| has_film) {
            voyage.draw_film(&mut self.frame);
        } else if let Some(voyage) = voyage.filter(|voyage| voyage.is_in_space()) {
            voyage.draw_space(&mut self.frame);
        } else {
            self.session.draw(&mut self.frame, light);
            let Session { game, glass, .. } = &self.session;
            self.hud.draw(&mut self.frame, game, glass, &self.options);
            if self.paused {
                self.hud.draw_progress(&mut self.frame, &self.session.game);
            }
        }
        if let Some(voyage) = voyage.filter(|_| !has_film) {
            voyage.draw_page(&mut self.frame, &self.session);
        }
        if self.paused {
            self.menu.draw(&mut self.frame, &self.options.keys);
        }
        self.draw_pointer();

        let Some(surface) = &mut self.surface else { return Ok(()) };
        surface.resize(width, height).map_err(|e| anyhow!("{e}"))?;
        let mut buffer = surface.buffer_mut().map_err(|e| anyhow!("{e}"))?;
        for (y, row) in buffer.chunks_mut(size[0]).enumerate() {
            let Some(y) = y.checked_sub(top).filter(|&y| y < sides[1]) else {
                row.fill(0);
                continue;
            };
            let source = &self.frame.pixels[y / scale * w..][..w];
            let (before, row) = row.split_at_mut(left);
            let (row, after) = row.split_at_mut(sides[0]);
            before.fill(0);
            after.fill(0);
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = source[x / scale];
            }
        }
        buffer.present().map_err(|e| anyhow!("{e}"))?;
        std::thread::sleep(PICTURE_TIME.saturating_sub(self.last.elapsed()));
        surface.window().request_redraw();
        Ok(())
    }

    fn press(&mut self, event_loop: &ActiveEventLoop, key: KeyCode) -> Result<()> {
        let is_for_all = matches!(key, KeyCode::F5 | KeyCode::F8 | KeyCode::F9);
        if self.paused && (self.menu.is_asking() || !is_for_all) {
            let choice = self.menu.press(key);
            return choice.map_or(Ok(()), |choice| self.choose(event_loop, choice));
        }
        let key = match self.place_of_keys() {
            Some(place) => self.options.keys.meaning(place, key),
            None => Some(key),
        };
        let Some(key) = key else { return Ok(()) };
        if !self.paused
            && let Some(voyage) = &mut self.voyage
            && voyage.press(&mut self.session, key)?
        {
            return Ok(());
        }
        match key {
            KeyCode::Escape => self.pause(true),
            KeyCode::Enter if self.is_over() => return self.restart(),
            KeyCode::F9 => {
                let result = self.load();
                self.report(result);
            }
            KeyCode::F5 | KeyCode::F8 if !self.is_over() => {
                let result = self.save();
                self.report(result.map(|()| "SAVED"));
            }
            KeyCode::KeyK | KeyCode::KeyM => {
                self.set_options(Options::toggle_music);
            }
            // The rest is for the indoor game.
            _ if self.is_in_space() => {}
            KeyCode::PageDown if self.voyage.is_none() => return self.session.change_level(false),
            KeyCode::PageUp if self.voyage.is_none() => return self.session.change_level(true),
            KeyCode::Digit1 => self.session.game.choose_weapon(1),
            KeyCode::Digit2 => self.session.game.choose_weapon(2),
            KeyCode::Digit3 => self.session.game.choose_weapon(3),
            KeyCode::Digit4 => self.set_options(|options| options.change(Line::AimMark)),
            KeyCode::KeyX => {
                let game = &mut self.session.game;
                game.follows_shots = !game.follows_shots;
                game.say(if game.follows_shots {
                    "THE VIEW FOLLOWS ROCKETS AND BULLETS"
                } else {
                    "THE VIEW STAYS WITH YOU"
                });
            }
            KeyCode::Home => {
                let is_free = self.session.get_free();
                self.session.game.say(if is_free {
                    "BACK AT THE ENTRANCE"
                } else {
                    "NOT DURING A FIGHT"
                });
            }
            KeyCode::KeyF => self.session.toggle_flying(),
            KeyCode::ControlLeft | KeyCode::ControlRight => self.session.change_posture(),
            KeyCode::KeyH => self.set_options(|options| options.change(Line::View)),
            KeyCode::KeyL => self.set_options(|options| options.change(Line::Brightness)),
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
                // The menu would be in front of a film that nobody stopped.
                if !self.voyage.as_ref().is_some_and(|voyage| voyage.films.is_showing()) {
                    self.pause(true);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button, .. } => match button {
                MouseButton::Left => {
                    self.firing[0] = false;
                    if let Some(voyage) = &mut self.voyage {
                        voyage.release();
                    }
                }
                MouseButton::Right => self.firing[1] = false,
                _ => {}
            },
            WindowEvent::MouseInput { button: MouseButton::Left, .. } => {
                let result = self.click(event_loop);
                self.check(event_loop, result);
            }
            WindowEvent::MouseInput { button: MouseButton::Right, .. } if !self.paused => {
                self.click_right();
            }
            WindowEvent::CursorMoved { position, .. } => self.point(position.x, position.y),
            WindowEvent::CursorLeft { .. } => self.is_pointer_seen = false,
            WindowEvent::MouseWheel { delta, .. } if !self.paused => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => lines,
                    // A touch pad reports many small ones.
                    MouseScrollDelta::PixelDelta(pixels) if pixels.y.abs() > 8.0 => pixels.y as f32,
                    MouseScrollDelta::PixelDelta(_) => 0.0,
                };
                // Those beside the laser.
                let count = WEAPONS.len() - 1;
                let step = if up > 0.0 { count - 1 } else { usize::from(up < 0.0) };
                let gun = self.session.game.player.gun() - 1;
                self.session.game.choose_weapon((gun + step) % count + 1);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let Some(key) = keys::place_of(&event) else { return };
                if event.state == ElementState::Released {
                    self.keys.remove(&key);
                } else if self.keys.insert(key) {
                    let result = self.press(event_loop, key);
                    self.check(event_loop, result);
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && !self.paused
        {
            let speed = f64::from(self.options.mouse_speed) / 100.0;
            let x = x * speed;
            let y = if self.options.is_mouse_reversed { -y * speed } else { y * speed };
            match self.voyage.as_mut().filter(|voyage| voyage.is_in_space() || voyage.has_page()) {
                Some(voyage) if voyage.is_pointing() => {}
                Some(voyage) => voyage.turn(x, y),
                None => self.session.turn(-x as f32 * SENSITIVITY, -y as f32 * SENSITIVITY),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_keeps_its_proportions() {
        assert_eq!(picture([960, 720]), ([0, 0], [960, 720]));
        assert_eq!(picture([1920, 1080]), ([240, 0], [1440, 1080]));
        assert_eq!(picture([800, 1000]), ([0, 200], [800, 600]));
        for size in [[1, 1], [1, 900], [900, 1], [3024, 1964], [1001, 751]] {
            let (corner, sides) = picture(size);
            assert!((0..2).all(|i| sides[i] > 0 && corner[i] + sides[i] <= size[i]), "{size:?}");
        }
    }
}
