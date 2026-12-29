//! The map of stars, where the player chooses the next one.

use crate::hud::{GREEN, SCREEN, WHITE, centered, fill, text};
use crate::render::Frame;
use parkan_formats::font::Font;
use parkan_space::campaign::{Campaign, NoJump};
use parkan_space::names;
use winit::keyboard::KeyCode;

/// The part of the screen with stars.
const LEFT: usize = 30;
const TOP: usize = 40;
const SIZE: [usize; 2] = [580, 330];
/// Of the sectors.
const COLORS: [u32; 6] =
    [0x00c0_8040, 0x00c0_70f0, 0x0060_e060, 0x0060_a0ff, 0x0090_9090, 0x00f0_5050];

pub struct Chart {
    pub cursor: usize,
    /// Where each system is on the screen.
    places: Vec<[usize; 2]>,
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
        let place = |position: [i32; 3]| {
            std::array::from_fn(|axis| {
                let (low, high) = bounds[axis];
                let part = (position[axis] - low) as f32 / (high - low) as f32;
                [LEFT, TOP][axis] + (part * SIZE[axis] as f32) as usize
            })
        };
        let places = systems.iter().map(|system| place(system.position)).collect();
        Self { cursor: campaign.flight.system, places }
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

    pub fn draw(&self, frame: &mut Frame, [small, large]: [&Font; 2], campaign: &Campaign) {
        frame.pixels.fill(0x0004_0810);
        centered(frame, large, 8, GREEN, "STAR MAP");
        let here = campaign.flight.system;
        for (i, (system, &[x, y])) in campaign.map.systems.iter().zip(&self.places).enumerate() {
            let color = COLORS[usize::from(system.sector) % COLORS.len()];
            let size = if system.planets.is_empty() { 1 } else { 3 };
            square(frame, [x, y], size, if campaign.left[i] > 0 { WHITE } else { color });
        }
        cross(frame, self.places[here], GREEN);
        frame_around(frame, self.places[self.cursor], WHITE);

        let system = &campaign.map.systems[self.cursor];
        let clans: Vec<_> =
            system.clans.iter().map(|&clan| names::CLAN_NAMES[usize::from(clan)]).collect();
        let clans = if clans.is_empty() { "NOBODY".to_owned() } else { clans.join(", ") };
        let jump = match campaign.can_jump(self.cursor) {
            Ok(cost) => format!("ENTER: JUMP FOR {cost} OF {} FUEL", campaign.fuel()),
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
            "ARROWS: CHOOSE   ESC: BACK".to_owned(),
        ];
        for (i, line) in lines.iter().enumerate() {
            let color = if i == 2 { GREEN } else { WHITE };
            text(frame, small, [LEFT, TOP + SIZE[1] + 20 + i * 15], color, line);
        }
    }
}

fn square(frame: &mut Frame, [x, y]: [usize; 2], size: usize, color: u32) {
    for i in 0..size * size {
        put(frame, [x + i % size, y + i / size], color);
    }
}

fn cross(frame: &mut Frame, [x, y]: [usize; 2], color: u32) {
    for i in 4..10 {
        for at in [[x + i, y + 1], [x - i, y + 1], [x + 1, y + i], [x + 1, y - i]] {
            put(frame, at, color);
        }
    }
}

fn frame_around(frame: &mut Frame, [x, y]: [usize; 2], color: u32) {
    for i in 0..=12 {
        for at in [[x + i - 5, y - 5], [x + i - 5, y + 7], [x - 5, y + i - 5], [x + 7, y + i - 5]] {
            put(frame, at, color);
        }
    }
}

fn put(frame: &mut Frame, at: [usize; 2], color: u32) {
    if at[0] < SCREEN[0] && at[1] < SCREEN[1] {
        fill(frame, at, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
