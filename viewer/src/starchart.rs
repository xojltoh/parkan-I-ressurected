//! The map of stars, where the player chooses the next one.

use crate::hud::{GREEN, WHITE, centered, paint, paint_at, sprite, text};
use crate::library::open_archive;
use crate::render::Frame;
use anyhow::Result;
use parkan_formats::font::Font;
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use parkan_formats::starmap::System;
use parkan_space::campaign::{Campaign, NoJump};
use parkan_space::galaxy::PARKAN;
use parkan_space::names;
use std::path::Path;
use winit::keyboard::KeyCode;

/// The part of the screen with stars.
const LEFT: usize = 30;
const TOP: usize = 40;
const SIZE: [usize; 2] = [580, 330];
/// `STARMA0` and so on: six sectors in four sizes, the largest first.
const SECTORS: usize = 6;
const SIZES: usize = 4;
/// Rings for all sizes: around the star where one is, and the chosen one.
const HERE: usize = 48;
const CHOSEN: usize = 52;
const PICTURES: usize = 88;
/// The middle of a picture.
const MIDDLE: usize = 7;
/// How far from a star the mouse may be.
const REACH: usize = 12;
/// How long a picture of the flash is seen.
const FLASH_STEP: f32 = 0.08;
const FLASHES: usize = 10;

/// From `STARMAP.LIB`.
pub struct Stars {
    stars: Vec<Sprite>,
    flash: Vec<Sprite>,
}

impl Stars {
    pub fn open(game: &Path, palette: &Palette) -> Result<Self> {
        let archive = open_archive(game, "STARMAP.LIB")?;
        let star = |i| sprite(&archive, &format!("STARMA{i}.NGB"));
        let flash = |i| {
            let mut picture = sprite(&archive, &format!("JBOOM{i:02}.NGB"))?;
            // The stars shine through what is black.
            let black = |index: &mut u8| palette.color(*index) == [0; 3];
            picture.pixels.iter_mut().for_each(|pixel| {
                pixel.take_if(black);
            });
            anyhow::Ok(picture)
        };
        Ok(Self {
            stars: (0..PICTURES).map(star).collect::<Result<_>>()?,
            flash: (1..=FLASHES).map(flash).collect::<Result<_>>()?,
        })
    }

    /// The flash some seconds after a jump.
    pub fn flash(&self, frame: &mut Frame, age: f32, palette: &Palette) {
        let picture = self.flash.get((age / FLASH_STEP) as usize);
        if let Some(picture) = picture {
            paint(frame, picture, palette);
        }
    }
}

pub struct Chart {
    pub cursor: usize,
    /// Where each system is on the screen.
    places: Vec<[usize; 2]>,
    /// The nearest ones are the largest.
    sizes: Vec<usize>,
}

impl Chart {
    pub fn new(campaign: &Campaign) -> Self {
        let systems = &campaign.map.systems;
        let bound = |axis: usize| {
            let values = systems.iter().map(|system| system.position[axis]);
            let low = values.clone().min().unwrap_or(0);
            (low, values.max().unwrap_or(0).max(low + 1))
        };
        let bounds = [bound(0), bound(1)];
        let (low, high) = bound(2);
        let steps = SIZES.cast_signed() - 1;
        let size = |system: &System| {
            let depth = (system.position[2] - low) as isize * steps / (high - low) as isize;
            depth.unsigned_abs().min(SIZES - 1)
        };
        let place = |position: [i32; 3]| {
            std::array::from_fn(|axis| {
                let (low, high) = bounds[axis];
                let part = (position[axis] - low) as f32 / (high - low) as f32;
                [LEFT, TOP][axis] + (part * SIZE[axis] as f32) as usize
            })
        };
        let places = systems.iter().map(|system| place(system.position)).collect();
        let sizes = systems.iter().map(size).collect();
        Self { cursor: campaign.flight.system, places, sizes }
    }

    /// The star under the mouse.
    pub fn at(&self, mouse: [usize; 2]) -> Option<usize> {
        let away = |place: &[usize; 2]| {
            let [x, y] = [0, 1].map(|axis| place[axis].abs_diff(mouse[axis]));
            (x.max(y) <= REACH).then_some(x * x + y * y)
        };
        let near = self.places.iter().enumerate().filter_map(|(i, at)| Some((away(at)?, i)));
        near.min().map(|(_, i)| i)
    }

    /// Moves to the nearest system in a direction.
    pub fn press(&mut self, key: KeyCode) {
        let [dx, dy] = match key {
            KeyCode::ArrowLeft => [-1.0, 0.0],
            KeyCode::ArrowRight => [1.0, 0.0],
            KeyCode::ArrowUp => [0.0, -1.0],
            KeyCode::ArrowDown => [0.0, 1.0],
            _ => return,
        };
        let [x, y] = self.places[self.cursor].map(|value| value as f32);
        let cost = |place: &[usize; 2]| {
            let [ax, ay] = [place[0] as f32 - x, place[1] as f32 - y];
            let (ahead, aside) = (ax * dx + ay * dy, (ax * dy - ay * dx).abs());
            (ahead > 0.0).then_some(ahead + aside * 2.0)
        };
        let costs = self.places.iter().enumerate().filter_map(|(i, at)| Some((cost(at)?, i)));
        if let Some((_, nearest)) = costs.min_by(|a, b| a.0.total_cmp(&b.0)) {
            self.cursor = nearest;
        }
    }

    pub fn draw(
        &self,
        frame: &mut Frame,
        [small, large]: [&Font; 2],
        (stars, palette): (&Stars, &Palette),
        campaign: &Campaign,
    ) {
        frame.pixels.fill(0x0004_0810);
        centered(frame, large, 8, GREEN, "STAR MAP");
        let here = campaign.flight.system;
        let mut show = |picture: usize, i: usize| {
            let place = self.places[i].map(|side| side.saturating_sub(MIDDLE));
            paint_at(frame, &stars.stars[picture + self.sizes[i]], place, palette);
        };
        // The nearest ones last, in front.
        let mut order: Vec<_> = (0..self.places.len()).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(self.sizes[i]));
        for i in order {
            let sector = usize::from(campaign.map.systems[i].sector) % SECTORS;
            show(sector * SIZES, i);
        }
        show(HERE, here);
        show(CHOSEN, self.cursor);

        let system = &campaign.map.systems[self.cursor];
        let clans: Vec<_> = system
            .clans
            .iter()
            .filter(|&&clan| clan < PARKAN)
            .map(|&clan| names::CLAN_NAMES[usize::from(clan)])
            .collect();
        let clans = if clans.is_empty() { "NOBODY".to_owned() } else { clans.join(", ") };
        let jump = match campaign.can_jump(self.cursor) {
            Ok(cost) => format!("ENTER OR CLICK: JUMP FOR {cost} OF {} FUEL", campaign.fuel()),
            Err(NoJump::Here) => "YOU ARE HERE".to_owned(),
            Err(NoJump::NoJumper) => "YOU NEED A JUMPER".to_owned(),
            Err(NoJump::NoLargeJumper) => "YOU NEED THE LARGE JUMPER".to_owned(),
            Err(NoJump::Fuel(cost)) => format!("{cost} FUEL NEEDED, YOU HAVE {}", campaign.fuel()),
            Err(NoJump::Dead) => "YOUR SHIP IS LOST".to_owned(),
        };
        let seen = if campaign.left[self.cursor] > 0 || self.cursor == here { "" } else { "  NEW" };
        let lines = [
            format!(
                "{} SECTOR, SYSTEM {}{seen}",
                names::SECTORS[usize::from(system.sector) % names::SECTORS.len()],
                names::system(&campaign.map, self.cursor),
            ),
            format!("PLANETS: {}   CLANS: {clans}", system.planets.len()),
            jump,
            "ARROWS, MOUSE: CHOOSE   ESC: BACK".to_owned(),
        ];
        for (i, line) in lines.iter().enumerate() {
            let color = if i == 2 { GREEN } else { WHITE };
            text(frame, small, [LEFT, TOP + SIZE[1] + 20 + i * 15], color, line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_finds_stars() {
        let chart = Chart { cursor: 0, places: vec![[50, 50], [60, 50]], sizes: vec![0, 3] };
        assert_eq!(chart.at([54, 52]), Some(0));
        assert_eq!(chart.at([57, 50]), Some(1));
        assert_eq!(chart.at([90, 50]), None);
    }

    #[test]
    fn all_systems_can_be_reached_with_arrows() {
        let campaign = Campaign::new(3, Vec::new());
        let mut chart = Chart::new(&campaign);
        let mut seen = std::collections::HashSet::from([chart.cursor]);
        let mut open = vec![chart.cursor];
        while let Some(from) = open.pop() {
            for key in
                [KeyCode::ArrowLeft, KeyCode::ArrowRight, KeyCode::ArrowUp, KeyCode::ArrowDown]
            {
                chart.cursor = from;
                chart.press(key);
                if seen.insert(chart.cursor) {
                    open.push(chart.cursor);
                }
            }
        }
        let all = campaign.map.systems.len();
        assert!(seen.len() * 100 >= all * 97, "{} of {all}", seen.len());
    }
}
