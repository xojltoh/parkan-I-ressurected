//! Shows the indoor levels of Parkan: The Imperial Chronicles.

// Pixels, coordinates and colors are converted all the time here.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, clippy::cast_sign_loss)]

mod assets;
mod bearings;
mod cockpit;
mod controls;
mod display;
#[cfg(test)]
mod explore;
mod face;
mod film;
mod game;
mod hud;
mod keypage;
mod keys;
mod library;
mod light;
mod menu;
mod movers;
mod options;
#[cfg(test)]
mod original;
mod pages;
mod passage;
#[cfg(test)]
mod playthrough;
mod render;
mod robot;
mod rooms;
mod russian;
mod save;
mod scene;
mod session;
mod sky;
mod sound;
mod speech;
mod spyglass;
mod starchart;
mod terminal;
mod voyage;
mod walk;
mod window;
mod works;

use anyhow::{Context, Result, bail};
use library::Library;
use render::{Actors, Camera, Frame, Part};
use std::path::Path;
use std::{env, fs};

const USAGE: &str = "\
Usage: parkan-viewer GAME [LEVEL]
       parkan-viewer GAME LEVEL --shot FILE [YAW [PITCH]]

GAME is the folder of an original installation. LEVEL is a level such as 01A
or a station such as LAB1; its levels are joined by their outer doors.
--shot saves a picture instead of opening a window; angles are in degrees.

Mouse, W A S D   look and move     Left, right button   laser, other gun
Space            jump              1 2 3, wheel         other gun
Shift            faster            4                    aim mark
Shift, standing  spyglass          X                    follow rockets
Ctrl             lie down, stand up               Q, Ins   climb a wall
Escape           menu, options, quit
H                helmet            M                    music
F5, F9           save, load        L                    full brightness
F                fly or walk       Space, C             fly up, down
Home             stuck: back to where the level was entered
Page Up, Down    other level, as a new game";

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args[..] {
        [game] if !game.starts_with('-') => window::run(Path::new(game), None),
        [game, level] => window::run(Path::new(game), Some(level)),
        [game, level, "--shot", file, ref angles @ ..] if angles.len() <= 2 => {
            let (scene, start) = Library::open(Path::new(game))?.load(level, None)?;
            let angle = |i: usize, default: f32| match angles.get(i) {
                Some(degrees) => degrees.parse().map(f32::to_radians).context("invalid angle"),
                None => Ok(default),
            };
            let camera = Camera { yaw: angle(0, start.yaw)?, pitch: angle(1, 0.0)?, ..start };
            let mut frame = Frame::new(960, 720);
            let part = Part { scene: &scene, actors: Actors::default(), camera, opening: None };
            frame.draw(&[part], 0.0, 0.0);
            save(&frame, Path::new(file))
        }
        _ => bail!("{USAGE}"),
    }
}

fn save(frame: &Frame, path: &Path) -> Result<()> {
    let file = fs::File::create(path).with_context(|| format!("create {}", path.display()))?;
    let mut encoder =
        png::Encoder::new(file, u32::try_from(frame.width)?, u32::try_from(frame.height)?);
    encoder.set_color(png::ColorType::Rgb);
    let bytes: Vec<_> =
        frame.pixels.iter().flat_map(|p| p.to_be_bytes().into_iter().skip(1)).collect();
    encoder.write_header()?.write_image_data(&bytes)?;
    Ok(())
}
