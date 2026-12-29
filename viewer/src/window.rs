//! The interactive window.

use crate::render::{Camera, Frame};
use crate::scene::{Library, Scene};
use anyhow::{Context, Result, anyhow, ensure};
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
const SPEED: f32 = 400.0;
const FAST: f32 = 4.0;
/// Radians per unit of mouse movement.
const SENSITIVITY: f32 = 0.0025;
/// Taller windows are rendered at half resolution, then a third, and so on.
const MAX_HEIGHT: u32 = 1100;

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

struct App {
    library: Library,
    names: Vec<String>,
    level: usize,
    scene: Scene,
    camera: Camera,
    bright: bool,
    keys: HashSet<KeyCode>,
    frame: Frame,
    last: Instant,
    surface: Option<Surface>,
    error: Option<anyhow::Error>,
}

pub fn run(library: Library, level: Option<&str>) -> Result<()> {
    let names = library.level_names();
    ensure!(!names.is_empty(), "the game has no levels");
    let level = match level {
        Some(name) => names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name))
            .with_context(|| format!("no level {name}; there are: {}", names.join(" ")))?,
        None => 0,
    };
    let (scene, camera) = library.load(&names[level])?;
    let mut app = App {
        library,
        names,
        level,
        scene,
        camera,
        bright: false,
        keys: HashSet::new(),
        frame: Frame::new(0, 0),
        last: Instant::now(),
        surface: None,
        error: None,
    };
    EventLoop::new()?.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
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

    fn change_level(&mut self, step: usize) -> Result<()> {
        self.level = (self.level + step) % self.names.len();
        (self.scene, self.camera) = self.library.load(&self.names[self.level])?;
        if let Some(surface) = &self.surface {
            surface.window().set_title(&self.title());
        }
        Ok(())
    }

    fn fly(&mut self) {
        // A long pause, such as loading, must not turn into a jump.
        let seconds = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        let held = |key| f32::from(u8::from(self.keys.contains(&key)));
        let fast = held(KeyCode::ShiftLeft) + held(KeyCode::ShiftRight) > 0.0;
        let step = seconds * SPEED * if fast { FAST } else { 1.0 };
        let ahead = held(KeyCode::KeyW) - held(KeyCode::KeyS);
        let aside = held(KeyCode::KeyD) - held(KeyCode::KeyA);
        let up = held(KeyCode::Space) - held(KeyCode::KeyC);
        let (forward, right) = (self.camera.forward(), self.camera.right());
        for (i, value) in self.camera.position.iter_mut().enumerate() {
            *value += (forward[i] * ahead + right[i] * aside) * step;
        }
        self.camera.position[2] += up * step;
    }

    fn redraw(&mut self) -> Result<()> {
        self.fly();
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
        self.frame.draw(&self.scene, &self.camera, f32::from(u8::from(self.bright)));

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
