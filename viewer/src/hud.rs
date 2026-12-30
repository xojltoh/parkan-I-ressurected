//! The helmet with its gauges, and text.

use crate::game::{Game, MAX_HEALTH, Player, WEAPONS};
use crate::library::{Library, open_archive};
use crate::options::Options;
use crate::render::Frame;
use crate::russian::shown;
use crate::spyglass::Spyglass;
use anyhow::{Context, Result};
use parkan_formats::archive::Archive;
use parkan_formats::font::{Font, encode};
use parkan_formats::image::Palette;
use parkan_formats::level::Danger;
use parkan_formats::sprite::Sprite;
use std::path::Path;

/// The size of the screen the game was made for.
pub const SCREEN: [usize; 2] = [640, 480];
const GAUGE_STEPS: i32 = 16;
pub const GREEN: u32 = 0x0060_e060;
pub const RED: u32 = 0x00f0_5040;
pub const WHITE: u32 = 0x00e0_e0e0;
pub const YELLOW: u32 = 0x00f0_e080;

/// Where the pictures belong, from `WALK3D.DLL`; the left one of each pair is
/// about the laser, the right one about the other gun.
const CHARGES: [[usize; 2]; 2] = [[24, 118], [576, 118]];
const RELOADS: [[usize; 2]; 2] = [[16, 145], [600, 145]];
const READY: [[usize; 2]; 2] = [[24, 111], [600, 111]];
const NOT_READY: [[usize; 2]; 2] = [[24, 127], [600, 127]];
const LIFE: [usize; 2] = [104, 368];
const GUN: [usize; 2] = [408, 375];
const LIFE_STEPS: i32 = 10;
/// The pictures of a danger, in turns, and their place.
const DANGERS: [(Danger, &str, [usize; 2]); 4] = [
    (Danger::Radiation, "RAD", [176, 349]),
    (Danger::Virus, "VIRUS", [208, 344]),
    (Danger::Chemicals, "CHEM", [380, 344]),
    (Danger::Heat, "HOT", [444, 349]),
];
const DANGER_STEPS: i32 = 6;
const DANGERS_PER_SECOND: f32 = 12.0;
/// By weapon.
const GUNS: [&str; 4] = ["LASR_GUN", "PTURS1", "PTURS2", "PTURS3"];

pub struct Hud {
    helmet: Sprite,
    /// Left and right, from empty to full.
    charges: [Vec<Sprite>; 2],
    reloads: [Vec<Sprite>; 2],
    /// Left and right, off and on.
    ready: [Vec<Sprite>; 2],
    not_ready: [Vec<Sprite>; 2],
    /// From unhurt to nearly dead.
    life: Vec<Sprite>,
    guns: Vec<Sprite>,
    /// In the order of `DANGERS`.
    dangers: Vec<Vec<Sprite>>,
    small: Font,
    large: Font,
    palette: Palette,
}

impl Hud {
    pub fn open(game: &Path, library: &Library) -> Result<Self> {
        let archive = open_archive(game, "HEAD.LIB")?;
        let row = |name: &str, count: i32| -> Result<Vec<Sprite>> {
            (1..=count).map(|i| sprite(&archive, &format!("{name}{i:02}.NGB"))).collect()
        };
        let life = open_archive(game, "COMP.LIB")?;
        let goods = open_archive(game, "INVENT.LIB")?;
        Ok(Self {
            helmet: sprite(&archive, "HEAD.NGB")?,
            charges: [row("LENERG", GAUGE_STEPS)?, row("RENERG", GAUGE_STEPS)?],
            reloads: [row("LDAM", GAUGE_STEPS)?, row("RDAM", GAUGE_STEPS)?],
            ready: [row("LR", 2)?, row("RR", 2)?],
            not_ready: [row("LNOT", 2)?, row("RNOT", 2)?],
            life: (1..=LIFE_STEPS)
                .map(|i| sprite(&life, &format!("LIFE{i}.NGB")))
                .collect::<Result<_>>()?,
            guns: GUNS
                .iter()
                .map(|name| sprite(&goods, &format!("{name}.INV")))
                .collect::<Result<_>>()?,
            dangers: DANGERS
                .iter()
                .map(|(_, name, _)| row(name, DANGER_STEPS))
                .collect::<Result<_>>()?,
            small: font(&open_archive(game, "TOOLS.LIB")?, "SMALL.NFT")?,
            large: font(&library.system, "MEDIUM.NFT")?,
            palette: library.palette.clone(),
        })
    }

    pub fn draw(&self, frame: &mut Frame, game: &Game, glass: &Spyglass, options: &Options) {
        redden(frame, game.player.pain);
        if options.helmet {
            self.draw_helmet(frame, &game.player);
            if let Some((danger, seconds)) = game.danger() {
                let step = (seconds * DANGERS_PER_SECOND) as usize % DANGER_STEPS as usize;
                for ((kind, _, place), pictures) in DANGERS.iter().zip(&self.dangers) {
                    if *kind == danger {
                        paint_at(frame, &pictures[step], *place, &self.palette);
                    }
                }
            }
        } else {
            self.draw_bars(frame, &game.player);
        }
        glass.draw(frame, &self.small);
        if let Some(message) = game.message() {
            centered(frame, &self.small, 48, GREEN, message);
        }
        if options.aim_mark {
            let middle = SCREEN.map(|side| side / 2);
            for (x, y) in [(-6, 0), (-5, 0), (5, 0), (6, 0), (0, -6), (0, -5), (0, 5), (0, 6)] {
                let at = [middle[0].wrapping_add_signed(x), middle[1].wrapping_add_signed(y)];
                fill(frame, at, GREEN);
            }
        }
        if game.is_over() {
            centered(frame, &self.large, 200, RED, "YOU ARE DEAD");
            centered(frame, &self.small, 245, WHITE, "F9: LOAD   ENTER: START AGAIN");
        }
    }

    fn draw_helmet(&self, frame: &mut Frame, player: &Player) {
        let palette = &self.palette;
        paint(frame, &self.helmet, palette);
        let weapons = player.weapons();
        let readiness = player.readiness();
        for side in 0..weapons.len() {
            let weapon = weapons[side];
            let ammo = player.ammo[weapon];
            let charge = step(ammo.cast_signed(), WEAPONS[weapon].capacity.cast_signed());
            let reload = (readiness[side] * (GAUGE_STEPS - 1) as f32) as usize;
            let is_ready = ammo > 0 && readiness[side] >= 1.0;
            paint_at(frame, &self.charges[side][charge], CHARGES[side], palette);
            paint_at(frame, &self.reloads[side][reload], RELOADS[side], palette);
            paint_at(frame, &self.ready[side][usize::from(is_ready)], READY[side], palette);
            let lamp = &self.not_ready[side][usize::from(!is_ready)];
            paint_at(frame, lamp, NOT_READY[side], palette);
        }
        let hurt = (MAX_HEALTH - player.health) * LIFE_STEPS / MAX_HEALTH;
        let hurt = usize::try_from(hurt.clamp(0, LIFE_STEPS - 1)).unwrap_or(0);
        paint_at(frame, &self.life[hurt], LIFE, palette);
        paint_at(frame, &self.guns[player.gun()], GUN, palette);
    }

    /// What the original shows when the whole screen is for the view. Colors
    /// are from a row of the palette that goes from dark red to yellow.
    fn draw_bars(&self, frame: &mut Frame, player: &Player) {
        const LONG: usize = 100;
        let color = |index: usize| {
            let [r, g, b] = self.palette.color(u8::try_from(index).unwrap_or(u8::MAX));
            u32::from_be_bytes([0, r, g, b])
        };
        let left = usize::try_from(player.health.clamp(0, MAX_HEALTH) * 100 / MAX_HEALTH)
            .unwrap_or_default();
        area(frame, [9, 459], [LONG + 3, 13], 0);
        area(frame, [10, 460], [left, 11], color(80 + left / 4));
        let middle = 10 + LONG.saturating_sub(width(&self.small, "SHIELD")) / 2;
        text(frame, &self.small, [middle, 458 - self.small.height], GREEN, "SHIELD");
        for (i, weapon) in WEAPONS.iter().enumerate() {
            let y = 430 + i * 12;
            let is_chosen = i == player.gun();
            let ink = if is_chosen { WHITE } else { GREEN };
            text(frame, &self.small, [480, y], ink, weapon.name);
            // The laser has a hundred shots in each part, and no gaps.
            let (each, pitch) = if i == 0 { (100, 3) } else { (1, 4) };
            let [count, full] = [player.ammo[i], weapon.capacity].map(|n| (n / each) as usize);
            for part in 0..count {
                let x = 530 + part * pitch;
                area(frame, [x - 1, y - 1], [5, 11], 0);
                // Twice as much as usual can be carried.
                let shade = full.saturating_sub(part) * (30 / full.max(1));
                area(frame, [x, y], [3, 9], color(106 - shade.min(30)));
            }
        }
    }

    /// What is left to do here, for the menu.
    pub fn draw_progress(&self, frame: &mut Frame, game: &Game) {
        let [clear, size] = game.progress();
        let robots = format!("ROBOTS HERE: {}   CLEAR: {clear} OF {size}", game.robots_left());
        centered(frame, &self.small, 48, WHITE, &robots);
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

pub fn paint_at(frame: &mut Frame, sprite: &Sprite, place: [usize; 2], palette: &Palette) {
    stamp(frame, sprite, place, palette, |_, color| color);
}

/// Adds a picture to what is behind it.
pub fn glow_at(frame: &mut Frame, sprite: &Sprite, place: [usize; 2], palette: &Palette) {
    stamp(frame, sprite, place, palette, |old, color| {
        let [old, color] = [old, color].map(u32::to_be_bytes);
        u32::from_be_bytes(std::array::from_fn(|i| old[i].saturating_add(color[i])))
    });
}

fn stamp(
    frame: &mut Frame,
    sprite: &Sprite,
    [left, top]: [usize; 2],
    palette: &Palette,
    mix: impl Fn(u32, u32) -> u32,
) {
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
                    for old in &mut frame.pixels[y * width..][column.clone()] {
                        *old = mix(*old, color);
                    }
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

pub fn area(frame: &mut Frame, [left, top]: [usize; 2], [width, height]: [usize; 2], color: u32) {
    for y in top..(top + height).min(SCREEN[1]) {
        for x in left..(left + width).min(SCREEN[0]) {
            fill(frame, [x, y], color);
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
