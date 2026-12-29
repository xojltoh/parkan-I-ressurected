//! The interactive window.

use crate::render::{Camera, Frame};
use crate::scene::{Library, Scene};
use crate::walk::{EYE_HEIGHT, Walker};
use anyhow::{Context, Result, anyhow, ensure};
use parkan_formats::world::World;
use std::collections::HashSet;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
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

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

struct App {
    library: Library,
    names: Vec<String>,
    level: usize,
    /// The world the level is part of, and its number there.
    world: Option<(World, usize)>,
    scene: Scene,
    camera: Camera,
    bright: bool,
    /// Nothing when flying.
    walker: Option<Walker>,
    started: Instant,
    keys: HashSet<KeyCode>,
    frame: Frame,
    last: Instant,
    surface: Option<Surface>,
    error: Option<anyhow::Error>,
}

pub fn run(library: Library, level: Option<&str>) -> Result<()> {
    let names = library.level_names();
    ensure!(!names.is_empty(), "the game has no levels");
    // The first station of the game.
    let name = level.unwrap_or("LAB1");
    let (name, world) = match library.world(name)? {
        Some(world) => {
            let first = world.zones.first().context("the world is empty")?.level.clone();
            (first, Some((world, 0)))
        }
        None => (name.to_owned(), library.world_of(name)?),
    };
    let level = position(&names, &name)?;
    let (scene, camera) = library.load(&names[level])?;
    let mut app = App {
        library,
        names,
        level,
        world,
        scene,
        camera,
        bright: false,
        walker: Some(Walker::new(&camera)),
        started: Instant::now(),
        keys: HashSet::new(),
        frame: Frame::new(0, 0),
        last: Instant::now(),
        surface: None,
        error: None,
    };
    EventLoop::new()?.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

fn position(names: &[String], name: &str) -> Result<usize> {
    let found = names.iter().position(|n| n.eq_ignore_ascii_case(name));
    found.with_context(|| format!("no level {name}; there are: {}", names.join(" ")))
}

impl App {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let attributes = Window::default_attributes()
            .with_title(self.title())
            .with_inner_size(LogicalSize::new(1024, 768));
        let window = Rc::new(event_loop.create_window(attributes)?);
        // Systems support one or the other; looking around works without.
        let _ = window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
        window.set_cursor_visible(false);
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
        self.world = self.library.world_of(&self.names[level])?;
        self.open_level(level, None)
    }

    fn open_level(&mut self, level: usize, gate: Option<usize>) -> Result<()> {
        let (scene, start) = self.library.load(&self.names[level])?;
        self.camera = gate.and_then(|gate| scene.arrival(gate)).unwrap_or(start);
        (self.level, self.scene) = (level, scene);
        self.walker = self.walker.as_ref().map(|_| Walker::new(&self.camera));
        if let Some(surface) = &self.surface {
            surface.window().set_title(&self.title());
        }
        Ok(())
    }

    /// Goes to the next level if the player walks into a gate.
    fn pass_gate(&mut self) -> Result<()> {
        let (Some(walker), Some((world, zone))) = (&self.walker, &mut self.world) else {
            return Ok(());
        };
        let Some(gate) = self.scene.departure(self.camera.position, walker.feet) else {
            return Ok(());
        };
        let Some(&link) = world.zones[*zone].gates.get(gate) else { return Ok(()) };
        let next = world.zones.get(link.zone).context("a gate leads nowhere")?;
        *zone = link.zone;
        let level = position(&self.names, &next.level)?;
        self.open_level(level, Some(link.gate))
    }

    fn advance(&mut self) {
        // A long pause, such as loading, must not turn into a jump.
        let seconds = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        let held = |key| f32::from(u8::from(self.keys.contains(&key)));
        let fast = held(KeyCode::ShiftLeft) + held(KeyCode::ShiftRight) > 0.0;
        let step = seconds * SPEED * if fast { FAST } else { 1.0 };
        let ahead = held(KeyCode::KeyW) - held(KeyCode::KeyS);
        let aside = held(KeyCode::KeyD) - held(KeyCode::KeyA);
        let up = held(KeyCode::Space) - held(KeyCode::KeyC);
        let right = self.camera.right();
        let [x, y, eye] = self.camera.position;
        let feet = self.walker.as_ref().map_or(eye - EYE_HEIGHT, |walker| walker.feet);
        for mover in &mut self.scene.movers {
            mover.update([x, y, feet], seconds);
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
        self.advance();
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
        let seconds = self.started.elapsed().as_secs_f32();
        self.frame.draw(&self.scene, &self.camera, f32::from(u8::from(self.bright)), seconds);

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
            WindowEvent::Focused(false) => self.keys.clear(),
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(key) = event.physical_key else { return };
                if event.state == ElementState::Released {
                    self.keys.remove(&key);
                } else if self.keys.insert(key) {
                    let result = match key {
                        KeyCode::Escape => {
                            event_loop.exit();
                            Ok(())
                        }
                        KeyCode::PageDown => self.change_level(1),
                        KeyCode::PageUp => self.change_level(self.names.len() - 1),
                        KeyCode::KeyF => {
                            self.walker = match self.walker {
                                Some(_) => None,
                                None => Some(Walker::new(&self.camera)),
                            };
                            Ok(())
                        }
                        KeyCode::KeyL => {
                            self.bright = !self.bright;
                            Ok(())
                        }
                        _ => Ok(()),
                    };
                    self.check(event_loop, result);
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event {
            self.camera.yaw -= x as f32 * SENSITIVITY;
            self.camera.pitch = (self.camera.pitch - y as f32 * SENSITIVITY).clamp(-1.5, 1.5);
        }
    }
}
