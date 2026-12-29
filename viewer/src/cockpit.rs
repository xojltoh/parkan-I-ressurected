//! The instruments of the player's ship.

use crate::hud::{GREEN, RED, SCREEN, WHITE, centered, fill, font, paint, sprite, text};
use crate::library::{Library, open_archive};
use crate::render::Frame;
use anyhow::Result;
use parkan_formats::font::Font;
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use parkan_formats::starmap::StarMap;
use parkan_space::class::CLASSES;
use parkan_space::flight::{FUEL, Flight, HATE, Role, Target};
use parkan_space::names;
use parkan_space::player::{self, WHOLE};
use parkan_space::vector::{Vector, distance, length, scale, subtract};
use std::path::Path;

const AMBER: u32 = 0x00f0_b040;
const BLUE: u32 = 0x0070_90ff;
const DIM: u32 = 0x0040_5048;
/// The window: rows above and below belong to the cockpit.
const VIEW: [usize; 2] = [62, 306];
const MIDDLE: [f64; 2] = [320.0, 186.0];
/// Pixels at a distance of one.
const FOCAL: f64 = 320.0;
const LEFT: usize = 26;
const RIGHT: usize = 466;
const TOP: usize = 326;
const LINE: usize = 13;
const RADAR: [f64; 2] = [320.0, 397.0];
const RADAR_RADIUS: f64 = 68.0;
/// How flat the plane of the ship looks in the radar.
const FLAT: f64 = 0.36;
const SYSTEM_NAMES: [&str; player::SYSTEMS] =
    ["SHIELD", "GUN", "RADAR", "ENGINE", "HULL", "LIFE", "COMPUTER", "GYRO"];

pub struct Cockpit {
    cabin: Sprite,
    palette: Palette,
    small: Font,
    large: Font,
}

/// What the displays show beside the usual.
#[derive(Clone, Copy, Default)]
pub struct Displays {
    /// Damage instead of the state of flight.
    pub damage: bool,
    pub back: bool,
}

impl Cockpit {
    pub fn open(game: &Path, library: &Library, palette: &Palette) -> Result<Self> {
        Ok(Self {
            cabin: sprite(&open_archive(game, "SPACE.LIB")?, "KABINA.NGB")?,
            palette: palette.clone(),
            small: font(&open_archive(game, "TOOLS.LIB")?, "SMALL.NFT")?,
            large: font(&library.system, "MEDIUM.NFT")?,
        })
    }

    pub fn draw(&self, frame: &mut Frame, map: &StarMap, flight: &Flight, displays: Displays) {
        if !displays.back {
            Self::mark_target(frame, flight);
        }
        paint(frame, &self.cabin, &self.palette);
        darken(frame);
        Self::radar(frame, flight);
        if displays.damage {
            self.damage(frame, flight);
        } else {
            self.state(frame, flight);
        }
        self.target(frame, map, flight);
        let place = format!("{}  {}", names::system(map, flight.system), clock(flight.time));
        centered(frame, &self.small, 28, GREEN, &place);
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    pub fn say(&self, frame: &mut Frame, lines: &[&str]) {
        for (i, line) in lines.iter().enumerate() {
            centered(frame, &self.small, 72 + i * 14, GREEN, line);
        }
    }

    pub fn dead(&self, frame: &mut Frame) {
        centered(frame, &self.large, 150, RED, "YOUR SHIP IS LOST");
        centered(frame, &self.small, 190, WHITE, "F9: LOAD   ENTER: START AGAIN");
    }

    fn state(&self, frame: &mut Frame, flight: &Flight) {
        let player = &flight.player;
        let items = &player.items;
        let missile = names::ITEM_LIST[player.missile].name.trim_start_matches("MISSILE ");
        let lines = [
            (GREEN, format!("SPEED {} OF {}", player.speed, player.throttle)),
            (GREEN, format!("FUEL {}", items[FUEL])),
            (GREEN, format!("{missile}: {}", items[player.missile])),
            (GREEN, format!("DRONES {}", player.drones())),
        ];
        for (i, (color, line)) in lines.iter().enumerate() {
            text(frame, &self.small, [LEFT, TOP + i * LINE], *color, line);
        }
        let [shield, gun, radar, engine] = player.energy();
        let bars = [
            ("SHIELD", player.shield, shield, BLUE),
            ("GUN", player.charge, gun, AMBER),
            ("RADAR", radar, radar, GREEN),
            ("ENGINE", engine, engine, GREEN),
        ];
        for (i, (name, value, most, color)) in bars.into_iter().enumerate() {
            let y = TOP + (i + lines.len()) * LINE + 6;
            text(frame, &self.small, [LEFT, y], WHITE, name);
            bar(frame, [LEFT + 58, y + 2], [value, most], color);
        }
    }

    fn damage(&self, frame: &mut Frame, flight: &Flight) {
        for (i, (name, value)) in SYSTEM_NAMES.iter().zip(flight.player.systems).enumerate() {
            let y = TOP + i * LINE;
            let color = match value {
                ..=3 => RED,
                4..=9 => AMBER,
                _ => GREEN,
            };
            text(frame, &self.small, [LEFT, y], color, name);
            bar(frame, [LEFT + 70, y + 2], [value, WHOLE * 2], color);
        }
    }

    fn target(&self, frame: &mut Frame, map: &StarMap, flight: &Flight) {
        let mut lines = Vec::new();
        let away = flight
            .player
            .target
            .and_then(|target| flight.place(target))
            .map(|place| distance(place, flight.player.position));
        match flight.player.target {
            Some(Target::Ship(id)) if flight.ships.contains_key(&id) => {
                let ship = &flight.ships[&id];
                let class = &CLASSES[ship.class];
                let color = attitude(flight, ship.clan, ship.role);
                lines.push((color, class.name.to_owned()));
                lines.push((color, names::CLAN_NAMES[usize::from(ship.clan)].to_owned()));
                lines.push((WHITE, format!("HULL {} OF {}", ship.hull, class.hull)));
                lines.push((WHITE, format!("SPEED {}", ship.speed)));
            }
            Some(Target::Body(body)) if body < flight.bodies.len() => {
                let body = &flight.bodies[body];
                lines.push((GREEN, names::body(map, body)));
                if let parkan_space::flight::BodyKind::Planet(planet) = body.kind {
                    let planet = &map.planets[planet];
                    let clan = names::CLAN_NAMES[usize::from(planet.clan)];
                    lines.push((attitude(flight, planet.clan, Role::Guard), clan.to_owned()));
                    lines.push((WHITE, format!("MINERALS {}", planet.minerals)));
                    lines.push((WHITE, format!("ORGANIC {}", planet.organic)));
                    lines.push((WHITE, format!("MINE {}  PLANT {}", planet.mine, planet.plant)));
                }
            }
            _ => lines.push((DIM, "NO TARGET".to_owned())),
        }
        if let Some(away) = away {
            lines.push((WHITE, format!("DISTANCE {away:.0}")));
        }
        if flight.player.autopilot {
            lines.push((AMBER, "AUTOPILOT".to_owned()));
        }
        for (i, (color, line)) in lines.iter().enumerate() {
            text(frame, &self.small, [RIGHT, TOP + i * LINE], *color, line);
        }
    }

    /// A frame around the target and its distance, or an arrow to it.
    fn mark_target(frame: &mut Frame, flight: &Flight) {
        let player = &flight.player;
        for (x, y) in [(-9, 0), (-8, 0), (-7, 0), (7, 0), (8, 0), (9, 0), (0, -7), (0, 7)] {
            dot(frame, [MIDDLE[0] + f64::from(x), MIDDLE[1] + f64::from(y)], GREEN);
        }
        let Some(target) = player.target else { return };
        let Some(place) = flight.place(target) else { return };
        let [right, down, ahead] = player.frame.see(subtract(place, player.position));
        let color = if matches!(target, Target::Body(_)) { BLUE } else { RED };
        let limits = [300.0, 110.0];
        let at = [right, down].map(|side| side / ahead.max(1.0) * FOCAL);
        if ahead > 0.0 && at[0].abs() < limits[0] && at[1].abs() < limits[1] {
            for i in -10_i32..=10 {
                // Only the corners.
                if i.abs() > 5 {
                    let i = f64::from(i);
                    for (x, y) in [(i, -10.0), (i, 10.0), (-10.0, i), (10.0, i)] {
                        dot(frame, [MIDDLE[0] + at[0] + x, MIDDLE[1] + at[1] + y], color);
                    }
                }
            }
            return;
        }
        // At the edge, where to turn.
        let size = right.hypot(down).max(1.0);
        let way = [right / size, down / size];
        let reach = (limits[0] / way[0].abs().max(1e-6)).min(limits[1] / way[1].abs().max(1e-6));
        for i in 0..12 {
            let along = reach - f64::from(i);
            let half = i / 2;
            for aside in -half..=half {
                let aside = f64::from(aside);
                let x = MIDDLE[0] + way[0] * along - way[1] * aside;
                let y = MIDDLE[1] + way[1] * along + way[0] * aside;
                dot(frame, [x, y], color);
            }
        }
    }

    fn radar(frame: &mut Frame, flight: &Flight) {
        let player = &flight.player;
        let range = player.radar();
        let mut mark = |place: Vector, color: u32, size: i32| {
            let away = player.frame.see(subtract(place, player.position));
            if length(away) > range {
                return;
            }
            let [right, down, ahead] = scale(away, RADAR_RADIUS / range);
            let x = RADAR[0] + right;
            let (floor, y) = (RADAR[1] - ahead * FLAT, RADAR[1] - ahead * FLAT + down * 0.93);
            // A line to the plane of the ship.
            let (low, high) = (floor.min(y) as i32, floor.max(y) as i32);
            (low..high).for_each(|y| dot(frame, [x, f64::from(y)], color >> 1 & 0x007f_7f7f));
            for i in 0..size * size {
                dot(frame, [x + f64::from(i % size), y + f64::from(i / size)], color);
            }
        };
        for (&id, ship) in &flight.ships {
            let targeted = player.target == Some(Target::Ship(id));
            let size = if targeted { 4 } else { 3 };
            mark(ship.position, attitude(flight, ship.clan, ship.role), size);
        }
        flight.missiles.iter().for_each(|missile| mark(missile.position, AMBER, 2));
        flight.capsules.iter().for_each(|capsule| mark(capsule.position, WHITE, 2));
    }
}

/// The color of friends and enemies.
fn attitude(flight: &Flight, clan: u8, role: Role) -> u32 {
    if role == Role::Drone {
        return BLUE;
    }
    match flight.relations[usize::from(clan)] {
        relation if relation < HATE => RED,
        relation if relation > -HATE => GREEN,
        _ => WHITE,
    }
}

/// Days, hours, minutes and seconds.
pub fn clock(time: u64) -> String {
    let (minutes, hours) = (time / 60, time / 3600);
    format!("DAY {}  {:02}:{:02}:{:02}", hours / 24, hours % 24, minutes % 60, time % 60)
}

/// The displays are dark behind their text.
fn darken(frame: &mut Frame) {
    for x in (LEFT - 8..LEFT + 146).chain(RIGHT - 8..RIGHT + 146) {
        (VIEW[1] + 14..450).for_each(|y| fill(frame, [x, y], 0x000c_1410));
    }
}

fn bar(frame: &mut Frame, [x, y]: [usize; 2], [value, most]: [i32; 2], color: u32) {
    // Two for each unit, as there are 40 at most.
    for i in 0..usize::try_from(most * 2).unwrap_or(0).min(80) {
        let color = if i < usize::try_from(value * 2).unwrap_or(0) { color } else { DIM };
        (0..5).for_each(|row| fill(frame, [x + i, y + row], color));
    }
}

/// A pixel of the original screen, if it is there.
fn dot(frame: &mut Frame, at: [f64; 2], color: u32) {
    if at.iter().zip(SCREEN).all(|(&at, side)| (0.0..side as f64).contains(&at)) {
        fill(frame, at.map(|at| at as usize), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_is_readable() {
        assert_eq!(clock(86_400 + 2 * 3600 + 3 * 60 + 4), "DAY 1  02:03:04");
    }
}
