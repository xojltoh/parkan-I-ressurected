//! The interactive window.

use crate::game::{Noise, WEAPONS};
use crate::hud::Hud;
use crate::render::Frame;
use crate::save;
use crate::session::{Controls, Session};
use crate::sound::Speaker;
use anyhow::{Result, anyhow};
use std::collections::HashSet;
use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{
    DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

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

struct Options {
    helmet: bool,
    bright: bool,
}

struct App {
    session: Session,
    hud: Hud,
    /// Nothing if the computer has no sound.
    speaker: Option<Speaker>,
    paused: bool,
    options: Options,
    firing: bool,
    keys: HashSet<KeyCode>,
    frame: Frame,
    last: Instant,
    surface: Option<Surface>,
    error: Option<anyhow::Error>,
}

pub fn run(folder: &Path, level: Option<&str>) -> Result<()> {
    // The first station of the game.
    let session = Session::open(folder, level.unwrap_or("LAB1"))?;
    let speaker = Speaker::open(folder, &session.assets.script)
        .inspect_err(|error| eprintln!("playing without sound: {error:#}"))
        .ok();
    let mut app = App {
        hud: Hud::open(folder, &session.library)?,
        session,
        speaker,
        paused: false,
        options: Options { helmet: true, bright: false },
        firing: false,
        keys: HashSet::new(),
        frame: Frame::new(0, 0),
        last: Instant::now(),
        surface: None,
        error: None,
    };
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
    window.set_cursor_visible(!grab);
}

impl App {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let attributes = Window::default_attributes()
            .with_title("Parkan")
            .with_inner_size(LogicalSize::new(1024, 768));
        let window = Rc::new(event_loop.create_window(attributes)?);
        grab(&window, true);
        let context = softbuffer::Context::new(Rc::clone(&window)).map_err(|e| anyhow!("{e}"))?;
        let surface = Surface::new(&context, window).map_err(|e| anyhow!("{e}"))?;
        self.surface = Some(surface);
        self.last = Instant::now();
        Ok(())
    }

    /// Tells the player how it went; a failure is no reason to stop.
    fn report(&mut self, result: Result<&str>) {
        match result {
            Ok(text) => self.session.game.say(text),
            Err(error) => {
                eprintln!("{error:#}");
                self.session.game.say("THAT DID NOT WORK");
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

    fn controls(&self) -> Controls {
        let held = |key| self.keys.contains(&key);
        let axis = |more, less| f32::from(i8::from(held(more)) - i8::from(held(less)));
        Controls {
            ahead: axis(KeyCode::KeyW, KeyCode::KeyS),
            aside: axis(KeyCode::KeyD, KeyCode::KeyA),
            up: axis(KeyCode::Space, KeyCode::KeyC),
            fast: held(KeyCode::ShiftLeft) || held(KeyCode::ShiftRight),
            fire: self.firing,
        }
    }

    fn advance(&mut self) -> Result<()> {
        // A long pause, such as loading, must not turn into a jump.
        let seconds = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        if !self.paused {
            self.session.advance(self.controls(), seconds)?;
        }
        if self.session.take_arrival() {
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
        let light = f32::from(u8::from(self.options.bright));
        self.session.draw(&mut self.frame, light);
        self.hud.draw(&mut self.frame, &self.session.game, self.options.helmet);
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
            KeyCode::Enter if self.paused || self.session.game.is_over() => {
                self.pause(false);
                return self.session.restart();
            }
            KeyCode::F9 => {
                let result = save::folder().and_then(|folder| self.session.restore(&folder));
                if matches!(result, Ok(true)) {
                    self.pause(false);
                }
                self.report(result.map(|found| if found { "LOADED" } else { "NO SAVED GAME" }));
            }
            _ if self.paused => {}
            KeyCode::F5 if !self.session.game.is_over() => {
                let result = save::folder().and_then(|folder| self.session.save(&folder));
                self.report(result.map(|()| "SAVED"));
            }
            KeyCode::PageDown => return self.session.change_level(false),
            KeyCode::PageUp => return self.session.change_level(true),
            KeyCode::Digit1 => self.session.game.choose_weapon(0),
            KeyCode::Digit2 => self.session.game.choose_weapon(1),
            KeyCode::Digit3 => self.session.game.choose_weapon(2),
            KeyCode::Digit4 => self.session.game.choose_weapon(3),
            KeyCode::KeyF => self.session.toggle_flying(),
            KeyCode::KeyH => self.options.helmet = !self.options.helmet,
            KeyCode::KeyL => self.options.bright = !self.options.bright,
            KeyCode::KeyM => {
                if let Some(speaker) = &mut self.speaker {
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
                self.session
                    .game
                    .choose_weapon((self.session.game.player.weapon + step) % WEAPONS.len());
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
        {
            self.session.turn(-x as f32 * SENSITIVITY, -y as f32 * SENSITIVITY);
        }
    }
}
