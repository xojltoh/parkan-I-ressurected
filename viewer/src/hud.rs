//! The helmet with its gauges, and text.

use crate::game::{Game, MAX_HEALTH, WEAPONS};
use crate::library::{Library, open_archive};
use crate::render::Frame;
use anyhow::{Context, Result};
use parkan_formats::archive::Archive;
use parkan_formats::font::Font;
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use std::path::Path;

/// The size of the screen the game was made for.
const SCREEN: [usize; 2] = [640, 480];
const GAUGE_STEPS: i32 = 16;
const GREEN: u32 = 0x0060_e060;
const RED: u32 = 0x00f0_5040;
const WHITE: u32 = 0x00e0_e0e0;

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
        let font = |archive: &Archive, name: &str| {
            let entry = archive.find(name).with_context(|| format!("no font {name}"))?;
            Font::parse(&archive.read(entry)?).with_context(|| name.to_owned())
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
            self.sprite(frame, &self.helmet);
            let health = step(player.health, MAX_HEALTH);
            let filled = step(ammo.cast_signed(), weapon.capacity.cast_signed());
            for (gauge, level) in self.energy.iter().zip([health, filled]) {
                self.sprite(frame, &gauge[level]);
            }
            let damage = step(MAX_HEALTH - player.health, MAX_HEALTH);
            self.damage.iter().for_each(|gauge| self.sprite(frame, &gauge[damage]));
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

    fn sprite(&self, frame: &mut Frame, sprite: &Sprite) {
        let origin = [sprite.left, sprite.top].map(|side| usize::try_from(side).unwrap_or(0));
        let [xs, ys] = [0, 1].map(|axis| {
            let size = [sprite.width, sprite.height][axis];
            let full = [frame.width, frame.height][axis];
            scaled(origin[axis], full, axis).start..scaled(origin[axis] + size - 1, full, axis).end
        });
        for y in ys {
            let row = (y * SCREEN[1] / frame.height).saturating_sub(origin[1]);
            for x in xs.clone() {
                let column = (x * SCREEN[0] / frame.width).saturating_sub(origin[0]);
                if row < sprite.height
                    && column < sprite.width
                    && let Some(index) = sprite.pixels[row * sprite.width + column]
                {
                    let [r, g, b] = self.palette.color(index);
                    frame.pixels[y * frame.width + x] = u32::from_be_bytes([0, r, g, b]);
                }
            }
        }
    }
}

fn sprite(archive: &Archive, name: &str) -> Result<Sprite> {
    let entry = archive.find(name).with_context(|| format!("no picture {name}"))?;
    Sprite::parse(&archive.read(entry)?).with_context(|| name.to_owned())
}

fn text(frame: &mut Frame, font: &Font, at: [usize; 2], color: u32, line: &str) {
    let mut x = at[0];
    for byte in line.bytes() {
        let glyph = &font.glyphs[usize::from(byte)];
        for dot in &glyph.dots {
            // Color 0 is the shadow.
            let color = if dot.color == 0 { 0 } else { color };
            fill(frame, [x + dot.x, at[1] + dot.y], color);
        }
        x += glyph.advance;
    }
}

fn centered(frame: &mut Frame, font: &Font, y: usize, color: u32, line: &str) {
    let width: usize = line.bytes().map(|c| font.glyphs[usize::from(c)].advance).sum();
    text(frame, font, [(SCREEN[0].saturating_sub(width)) / 2, y], color, line);
}

/// The gauge picture for a value.
fn step(value: i32, full: i32) -> usize {
    let last = GAUGE_STEPS - 1;
    usize::try_from((value * last).div_euclid(full.max(1)).clamp(0, last)).unwrap_or(0)
}

/// The pixels of a frame that show one of the original screen.
fn scaled(at: usize, full: usize, axis: usize) -> std::ops::Range<usize> {
    let edge = |at: usize| (at * full).div_ceil(SCREEN[axis]).min(full);
    edge(at)..edge(at + 1)
}

fn fill(frame: &mut Frame, [x, y]: [usize; 2], color: u32) {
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
