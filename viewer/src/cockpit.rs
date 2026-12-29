//! The instruments of the player's ship.

use crate::controls::{self, Controls, Signs};
use crate::display::{self, Screens};
use crate::hud::{GREEN, RED, WHITE, centered, dot, font, paint, sprite};
use crate::library::{Library, is_russian, open_archive};
use crate::render::Frame;
use anyhow::Result;
use parkan_formats::font::Font;
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use parkan_formats::starmap::StarMap;
use parkan_space::class::CLASSES;
use parkan_space::flight::{BodyKind, FUEL, Flight, HATE, Role, Target};
use parkan_space::names;
use parkan_space::player::Player;
use parkan_space::vector::{Vector, distance, length, scale, subtract};
use std::path::Path;

const AMBER: u32 = 0x00f0_b040;
const BLUE: u32 = 0x0070_90ff;
const MIDDLE: [f64; 2] = [320.0, 186.0];
/// Pixels at a distance of one.
const FOCAL: f64 = 320.0;
const RADAR: [f64; 2] = [320.0, 397.0];
const RADAR_RADIUS: f64 = 68.0;
/// How flat the plane of the ship looks in the radar.
const FLAT: f64 = 0.36;

pub struct Cockpit {
    cabin: Sprite,
    screens: Screens,
    controls: Controls,
    palette: Palette,
    small: Font,
    large: Font,
}

/// What the left display shows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Page {
    #[default]
    Flight,
    Damage,
    /// What can be chosen with the mouse.
    Menu,
    /// One of the lists of what is aboard.
    Hold(usize),
}

impl Page {
    pub fn next(self, player: &Player) -> Self {
        let next = match self {
            Self::Menu => return Self::Flight,
            Self::Flight => return Self::Damage,
            Self::Damage => 0,
            Self::Hold(page) => page + 1,
        };
        if next < display::hold_pages(player) { Self::Hold(next) } else { Self::Flight }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Displays {
    pub page: Page,
    pub signs: Signs,
    /// Nothing but space is seen.
    pub is_open: bool,
    /// Where the mouse is, while it does not turn the ship.
    pub pointer: Option<[usize; 2]>,
}

impl Cockpit {
    pub fn open(game: &Path, library: &Library, palette: &Palette) -> Result<Self> {
        let pictures = open_archive(game, "SPACE.LIB")?;
        Ok(Self {
            cabin: sprite(&pictures, "KABINA.NGB")?,
            screens: Screens::open(&pictures, is_russian(game)?)?,
            controls: Controls::open(&pictures, &open_archive(game, "PICTOS.LIB")?)?,
            palette: palette.clone(),
            small: font(&open_archive(game, "TOOLS.LIB")?, "SMALL.NFT")?,
            large: font(&library.system, "MEDIUM.NFT")?,
        })
    }

    pub fn draw(&self, frame: &mut Frame, map: &StarMap, flight: &Flight, displays: Displays) {
        if !displays.signs.looks_back {
            Self::mark_target(frame, flight);
        }
        if displays.is_open {
            return;
        }
        paint(frame, &self.cabin, &self.palette);
        let palette = &self.palette;
        self.screens.panel(frame, palette, &flight.player);
        self.screens.backs(frame, palette);
        Self::radar(frame, flight);
        match displays.page {
            Page::Flight => self.state(frame, map, flight),
            Page::Menu => self.controls.menu(frame, palette, flight.tick, displays.pointer),
            Page::Damage => self.screens.own_ship(frame, palette, &flight.player),
            Page::Hold(page) => display::hold(frame, &self.small, &flight.player, page),
        }
        self.target(frame, map, flight);
        self.controls.icons(frame, palette, flight, displays.signs);
        Controls::gauge(frame, palette, &flight.player);
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Says what the mouse points at.
    pub fn hint(&self, frame: &mut Frame, displays: Displays) {
        if let Some(at) = displays.pointer {
            controls::hint(frame, &self.small, at, displays.page == Page::Menu);
        }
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

    fn state(&self, frame: &mut Frame, map: &StarMap, flight: &Flight) {
        let player = &flight.player;
        let items = &player.items;
        let missile = names::ITEM_LIST[player.missile].name.trim_start_matches("MISSILE ");
        let mut lines = vec![
            (WHITE, names::system(map, flight.system)),
            (WHITE, clock(flight.time)),
            (GREEN, format!("SPEED {} OF {}", player.speed, player.throttle)),
            (GREEN, format!("FUEL {}", items[FUEL])),
            (GREEN, format!("{missile}: {}", items[player.missile])),
            (GREEN, format!("DRONES {}", player.drones())),
        ];
        if player.autopilot {
            lines.push((AMBER, "AUTOPILOT".to_owned()));
        }
        for (i, (color, line)) in lines.iter().enumerate() {
            display::left(frame, &self.small, i, *color, line);
        }
    }

    fn target(&self, frame: &mut Frame, map: &StarMap, flight: &Flight) {
        let say = |frame: &mut Frame, line, color, words: &str| {
            display::right(frame, &self.small, line, color, words);
        };
        match flight.player.target {
            Some(Target::Ship(id)) if flight.ships.contains_key(&id) => {
                let ship = &flight.ships[&id];
                self.screens.other_ship(frame, &self.palette, ship);
                let clan = names::CLAN_NAMES[usize::from(ship.clan)];
                let color = attitude(flight, ship.clan, ship.role);
                let away = distance(ship.position, flight.player.position);
                let words = format!("{clan} {} {away:.0}", CLASSES[ship.class].name);
                display::caption(frame, &self.small, color, &words);
            }
            Some(Target::Body(body)) if body < flight.bodies.len() => {
                let body = &flight.bodies[body];
                if let BodyKind::Planet(planet) = body.kind {
                    let planet = &map.planets[planet];
                    self.screens.planet(frame, &self.palette, planet);
                    let clan = names::CLAN_NAMES[usize::from(planet.clan)];
                    say(frame, 1, attitude(flight, planet.clan, Role::Guard), clan);
                    say(frame, 6, WHITE, &format!("MINE {}  PLANT {}", planet.mine, planet.plant));
                }
                say(frame, 0, GREEN, &names::body(map, body));
                let away = distance(body.position, flight.player.position);
                say(frame, display::LINES - 1, WHITE, &format!("DISTANCE {away:.0}"));
            }
            _ => say(frame, 0, WHITE, "NO TARGET"),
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
        let limits = [300.0, 110.0];
        // In the window, from the middle, if it is there.
        let find = |place: Vector| {
            let [right, down, ahead] = player.frame.see(subtract(place, player.position));
            let at = [right, down].map(|side| side / ahead.max(1.0) * FOCAL);
            let inside = ahead > 0.0 && at[0].abs() < limits[0] && at[1].abs() < limits[1];
            inside.then_some(at)
        };
        if let Some(at) = flight.aim().and_then(find) {
            for i in -3_i32..=3 {
                let (i, j) = (f64::from(i), f64::from(3 - i.abs()));
                for y in [-j, j] {
                    dot(frame, [MIDDLE[0] + at[0] + i, MIDDLE[1] + at[1] + y], AMBER);
                }
            }
        }
        let color = if matches!(target, Target::Body(_)) { BLUE } else { RED };
        if let Some(at) = find(place) {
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
        let [right, down, _] = player.frame.see(subtract(place, player.position));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_of_the_left_display() {
        let mut player = Player::default();
        // Five kinds of things.
        let pages = [Page::Damage, Page::Hold(0), Page::Flight];
        let mut page = Page::default();
        for expected in pages {
            page = page.next(&player);
            assert_eq!(page, expected);
        }
        player.items.fill(1);
        assert_eq!(Page::Hold(0).next(&player), Page::Hold(1));
        player.items.fill(0);
        assert_eq!(Page::Damage.next(&player), Page::Flight);
    }

    #[test]
    fn time_is_readable() {
        assert_eq!(clock(86_400 + 2 * 3600 + 3 * 60 + 4), "DAY 1  02:03:04");
    }
}
