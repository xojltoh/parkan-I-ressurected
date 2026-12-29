//! The helmet with its gauges, and text.

use crate::game::{Game, MAX_HEALTH, WEAPONS};
use crate::library::{Library, open_archive};
use crate::render::Frame;
use crate::russian::shown;
use anyhow::{Context, Result};
use parkan_formats::archive::Archive;
use parkan_formats::font::{Font, encode};
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use std::path::Path;

/// The size of the screen the game was made for.
pub const SCREEN: [usize; 2] = [640, 480];
const GAUGE_STEPS: i32 = 16;
pub const GREEN: u32 = 0x0060_e060;
pub const RED: u32 = 0x00f0_5040;
pub const WHITE: u32 = 0x00e0_e0e0;

pub struct Hud {
    helmet: Sprite,
    /// Left and right, from empty to full.
    energy: [Vec<Sprite>; 2],
    damage: [Vec<Sprite>; 2],
    small: Font,
    large: Font,
    palette: Palette,
}

impl Hud {
    pub fn open(game: &Path, library: &Library) -> Result<Self> {
        let archive = open_archive(game, "HEAD.LIB")?;
        let gauge = |name: &str| -> Result<Vec<Sprite>> {
            (1..=GAUGE_STEPS).map(|i| sprite(&archive, &format!("{name}{i:02}.NGB"))).collect()
        };
        Ok(Self {
            helmet: sprite(&archive, "HEAD.NGB")?,
            energy: [gauge("LENERG")?, gauge("RENERG")?],
            damage: [gauge("LDAM")?, gauge("RDAM")?],
            small: font(&open_archive(game, "TOOLS.LIB")?, "SMALL.NFT")?,
            large: font(&library.system, "MEDIUM.NFT")?,
            palette: library.palette.clone(),
        })
    }

    pub fn draw(&self, frame: &mut Frame, game: &Game, helmet: bool) {
        redden(frame, game.player.pain);
        let player = &game.player;
        let weapon = &WEAPONS[player.weapon];
        let ammo = player.ammo[player.weapon];
        if helmet {
            paint(frame, &self.helmet, &self.palette);
            let health = step(player.health, MAX_HEALTH);
            let filled = step(ammo.cast_signed(), weapon.capacity.cast_signed());
            for (gauge, level) in self.energy.iter().zip([health, filled]) {
                paint(frame, &gauge[level], &self.palette);
            }
            let damage = step(MAX_HEALTH - player.health, MAX_HEALTH);
            for gauge in &self.damage {
                paint(frame, &gauge[damage], &self.palette);
            }
        }
        let color = if player.health > MAX_HEALTH / 4 { GREEN } else { RED };
        let (left, right, top) = if helmet { (112, 405, 395) } else { (12, 520, 430) };
        text(frame, &self.small, [left, top], color, "SUIT");
        text(frame, &self.large, [left, top + 10], color, &format!("{}%", player.health));
        let color = if ammo > 0 { GREEN } else { RED };
        text(frame, &self.small, [right, top], color, weapon.name);
        text(frame, &self.large, [right, top + 10], color, &ammo.to_string());
        let [clear, size] = game.progress();
        let robots = format!("ROBOTS HERE: {}   CLEAR: {clear} OF {size}", game.robots_left());
        centered(frame, &self.small, 30, WHITE, &robots);
        if let Some(message) = game.message() {
            centered(frame, &self.small, 48, GREEN, message);
        }
        // The point that is aimed at.
        let middle = SCREEN.map(|side| side / 2);
        for (x, y) in [(-6, 0), (-5, 0), (5, 0), (6, 0), (0, -6), (0, -5), (0, 5), (0, 6)] {
            let at = [middle[0].wrapping_add_signed(x), middle[1].wrapping_add_signed(y)];
            fill(frame, at, GREEN);
        }
        if game.is_over() {
            centered(frame, &self.large, 200, RED, "YOU ARE DEAD");
            centered(frame, &self.small, 245, WHITE, "F9: LOAD   ENTER: START AGAIN");
        }
    }

    /// Lines in the middle of the screen.
    pub fn page(&self, frame: &mut Frame, title: &str, lines: &[&str]) {
        for pixel in &mut frame.pixels {
            *pixel = *pixel >> 2 & 0x003f_3f3f;
        }
        centered(frame, &self.large, 90, GREEN, title);
        for (i, line) in lines.iter().enumerate() {
            centered(frame, &self.small, 140 + i * 15, WHITE, line);
        }
    }
}

pub fn font(archive: &Archive, name: &str) -> Result<Font> {
    let entry = archive.find(name).with_context(|| format!("no font {name}"))?;
    Font::parse(&archive.read(entry)?).with_context(|| name.to_owned())
}

pub fn sprite(archive: &Archive, name: &str) -> Result<Sprite> {
    let entry = archive.find(name).with_context(|| format!("no picture {name}"))?;
    Sprite::parse(&archive.read(entry)?).with_context(|| name.to_owned())
}

/// Draws a picture where it belongs on the screen.
pub fn paint(frame: &mut Frame, sprite: &Sprite, palette: &Palette) {
    let place = [sprite.left, sprite.top].map(|side| usize::try_from(side).unwrap_or(0));
    paint_at(frame, sprite, place, palette);
}

pub fn paint_at(frame: &mut Frame, sprite: &Sprite, [left, top]: [usize; 2], palette: &Palette) {
    let width = frame.width;
    // Where the pixels of a row belong, which is the same for all rows.
    let columns: Vec<_> = (0..sprite.width).map(|x| scaled(left + x, width, 0)).collect();
    for (y, pixels) in sprite.pixels.chunks_exact(sprite.width).enumerate() {
        let rows = scaled(top + y, frame.height, 1);
        for (pixel, column) in pixels.iter().zip(&columns) {
            if let Some(index) = pixel {
                let [r, g, b] = palette.color(*index);
                let color = u32::from_be_bytes([0, r, g, b]);
                for y in rows.clone() {
                    frame.pixels[y * width..][column.clone()].fill(color);
                }
            }
        }
    }
}

pub fn text(frame: &mut Frame, font: &Font, at: [usize; 2], color: u32, line: &str) {
    let mut x = at[0];
    for letter in shown(line).chars() {
        let glyph = &font.glyphs[usize::from(encode(letter))];
        for dot in &glyph.dots {
            // Color 0 is the shadow.
            let color = if dot.color == 0 { 0 } else { color };
            fill(frame, [x + dot.x, at[1] + dot.y], color);
        }
        x += glyph.advance;
    }
}

pub fn centered(frame: &mut Frame, font: &Font, y: usize, color: u32, line: &str) {
    text(frame, font, [(SCREEN[0].saturating_sub(width(font, line))) / 2, y], color, line);
}

pub fn width(font: &Font, line: &str) -> usize {
    shown(line).chars().map(|letter| font.glyphs[usize::from(encode(letter))].advance).sum()
}

/// Breaks a text into lines of no more than some width.
pub fn wrap(font: &Font, line: &str, most: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    // Its parts would not be known.
    for word in shown(line).split_whitespace() {
        let last = lines.last_mut().expect("there is always one");
        if last.is_empty() {
            last.push_str(word);
        } else if width(font, last) + width(font, " ") + width(font, word) <= most {
            last.push(' ');
            last.push_str(word);
        } else {
            lines.push(word.to_owned());
        }
    }
    lines
}

/// The gauge picture for a value.
fn step(value: i32, full: i32) -> usize {
    let last = GAUGE_STEPS - 1;
    usize::try_from((value * last).div_euclid(full.max(1)).clamp(0, last)).unwrap_or(0)
}

/// The pixels of a frame that show one of the original screen.
pub fn scaled(at: usize, full: usize, axis: usize) -> std::ops::Range<usize> {
    let edge = |at: usize| (at * full).div_ceil(SCREEN[axis]).min(full);
    edge(at)..edge(at + 1)
}

/// A pixel of the original screen, if it is there.
pub fn dot(frame: &mut Frame, at: [f64; 2], color: u32) {
    if at.iter().zip(SCREEN).all(|(&at, side)| (0.0..side as f64).contains(&at)) {
        fill(frame, at.map(|at| at as usize), color);
    }
}

pub fn fill(frame: &mut Frame, [x, y]: [usize; 2], color: u32) {
    for y in scaled(y, frame.height, 1) {
        for x in scaled(x, frame.width, 0) {
            frame.pixels[y * frame.width + x] = color;
        }
    }
}

fn redden(frame: &mut Frame, pain: f32) {
    let red = (pain * 90.0) as u32;
    if red > 0 {
        for pixel in &mut frame.pixels {
            let more = ((*pixel >> 16) + red).min(255);
            *pixel = more << 16 | *pixel & 0xffff;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_pixels_cover_the_frame_once() {
        for (full, axis) in [(640, 0), (1023, 0), (300, 0), (1100, 1)] {
            let mut next = 0;
            for at in 0..SCREEN[axis] {
                let range = scaled(at, full, axis);
                assert_eq!(range.start, next);
                next = range.end;
            }
            assert_eq!(next, full);
        }
    }

    #[test]
    fn gauges_are_empty_and_full_at_the_ends() {
        assert_eq!([step(0, 100), step(100, 100), step(250, 100), step(-5, 100)], [0, 15, 15, 0]);
        assert_eq!(step(99, 100), 14);
    }
}
