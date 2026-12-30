//! The instruments of the player's ship.

use crate::bearings::{self, Bearings};
use crate::controls::{self, Controls, Signs};
use crate::display::{self, Goods, Screens, Side};
use crate::hud::{
    GREEN, RED, WHITE, YELLOW, centered, font, paint, paint_at, sprite, text, width, wrap,
};
use crate::library::{Library, is_russian, open_archive};
use crate::render::Frame;
use anyhow::Result;
use parkan_formats::font::Font;
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use parkan_formats::starmap::StarMap;
use parkan_space::class::{CLASSES, FIRST_DRONE};
use parkan_space::flight::{BodyKind, FUEL, Flight, HATE, Role, Ship, Target};
use parkan_space::names;
use parkan_space::player::Player;
use parkan_space::vector::{Vector, distance, length, scale, subtract};
use std::path::Path;

const BLUE: u32 = 0x0070_90ff;
/// The window, from its middle.
const WINDOW_SIDE: f64 = 280.0;
const WINDOW_ABOVE: f64 = 145.0;
const WINDOW_BELOW: f64 = 90.0;
const SMALLEST_BOX: f64 = 6.0;
const TITLES: usize = 84;
const SPEED: [usize; 2] = [19, 110];
/// Greek letters, where the fonts of the original have them.
const LETTERS: [char; 9] =
    ['\u{bc}', '\u{b1}', '\u{b2}', '\u{b3}', '\u{b4}', '\u{bb}', '\u{b6}', '\u{b7}', '\u{b9}'];
/// Where texts begin and how wide they may be.
const SAYINGS: [usize; 2] = [228, 332];
const LAST_LINE: usize = 273;
const LINE: usize = 10;
const MOST_LINES: usize = 8;
const DAY: u64 = 86_400;
const MONTHS: [u64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
/// Pixels at a distance of one.
const FOCAL: f64 = 320.0;
const MAGENTA: u32 = 0x00e0_20e0;
const RADAR: [f64; 2] = [320.0, 396.0];
/// What is further away than this is shown at the edge.
const RADAR_REACH: f64 = 2000.0;
const RADAR_SIZE: f64 = 68.0;
/// How high something ahead is seen, as the radar is looked at from above.
const RADAR_TILT: f64 = 28.0;
/// Four sizes of each kind.
const MARKERS: usize = 24;

pub struct Cockpit {
    cabin: Sprite,
    screens: Screens,
    controls: Controls,
    palette: Palette,
    small: Font,
    large: Font,
    goods: Goods,
    bearings: Bearings,
    markers: Vec<Sprite>,
}

/// What the left display shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Page {
    Damage,
    /// The ship that is the target.
    Target,
    /// What can be chosen with the mouse.
    Menu,
    /// One of the things aboard, by its number.
    Hold(usize),
}

impl Default for Page {
    fn default() -> Self {
        Self::Hold(FUEL)
    }
}

impl Page {
    pub fn next(self, player: &Player) -> Self {
        let first = match self {
            Self::Damage => return Self::Target,
            Self::Menu | Self::Target => 0,
            Self::Hold(item) => item + 1,
        };
        let next = (first..player.items.len()).find(|&item| player.items[item] > 0);
        next.map_or(Self::Damage, Self::Hold)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Displays {
    pub page: Page,
    pub signs: Signs,
    /// Nothing but space is seen.
    pub is_open: bool,
    /// A pilot is seen on the right display.
    pub is_called: bool,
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
            small: font(&pictures, "FONT1.NFT")?,
            large: font(&library.system, "MEDIUM.NFT")?,
            goods: Goods::open(&pictures)?,
            bearings: Bearings::open(&pictures)?,
            markers: (1..=MARKERS)
                .map(|i| sprite(&pictures, &format!("MARKER{i:02}.NGB")))
                .collect::<Result<_>>()?,
        })
    }

    pub fn draw(&self, frame: &mut Frame, map: &StarMap, flight: &Flight, displays: Displays) {
        if !displays.signs.looks_back {
            self.mark_target(frame, flight);
        }
        if displays.is_open {
            return;
        }
        paint(frame, &self.cabin, &self.palette);
        let palette = &self.palette;
        self.screens.panel(frame, palette, &flight.player);
        self.screens.backs(frame, palette);
        self.radar(frame, flight);
        match displays.page {
            Page::Menu => self.controls.menu(frame, palette, flight.tick, displays.pointer),
            Page::Damage => self.screens.own_ship(frame, palette, &flight.player),
            Page::Target => match flight.player.target {
                Some(Target::Ship(id)) if flight.ships.contains_key(&id) => {
                    self.ship(frame, flight, &flight.ships[&id], Side::Left);
                }
                _ => display::left(frame, &self.small, 0, WHITE, "NO TARGET"),
            },
            Page::Hold(item) => {
                self.goods.draw(frame, palette, &self.small, &flight.player, item);
            }
        }
        if !displays.is_called {
            self.target(frame, map, flight);
        }
        self.bearings.strips(frame, palette);
        self.titles(frame, map, flight);
        self.controls.icons(frame, palette, flight, displays.signs);
        Controls::gauge(frame, palette, &flight.player);
    }

    /// Must see every tick of the flight.
    pub fn follow(&mut self, flight: &Flight) {
        self.bearings.follow(flight);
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

    /// Between the buttons at the bottom of the window, the last text lowest.
    pub fn say(&self, frame: &mut Frame, texts: &[&str]) {
        let lines = texts.iter().flat_map(|text| wrap(&self.small, text, SAYINGS[1]));
        let lines: Vec<_> = lines.collect();
        for (i, line) in lines.iter().rev().take(MOST_LINES).enumerate() {
            let x = SAYINGS[0] + SAYINGS[1].saturating_sub(width(&self.small, line)) / 2;
            text(frame, &self.small, [x, LAST_LINE - i * LINE], GREEN, line);
        }
    }

    pub fn dead(&self, frame: &mut Frame) {
        centered(frame, &self.large, 150, RED, "YOUR SHIP IS LOST");
        centered(frame, &self.small, 190, WHITE, "F9: LOAD   ENTER: START AGAIN");
    }

    fn target(&self, frame: &mut Frame, map: &StarMap, flight: &Flight) {
        let say = |frame: &mut Frame, line, color, words: &str| {
            display::right(frame, &self.small, line, color, words);
        };
        match flight.player.target {
            Some(Target::Ship(id)) if flight.ships.contains_key(&id) => {
                let ship = &flight.ships[&id];
                self.ship(frame, flight, ship, Side::Right);
                let clan = names::CLAN_NAMES[usize::from(ship.clan)];
                let color = attitude(flight, ship.clan, ship.role);
                say(frame, 0, color, clan);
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
                say(frame, display::LINES - 1, WHITE, &format!("DISTANCE: {}", long(away)));
            }
            _ => say(frame, 0, WHITE, "NO TARGET"),
        }
    }

    fn ship(&self, frame: &mut Frame, flight: &Flight, ship: &Ship, side: Side) {
        self.screens.other_ship(frame, &self.palette, ship, side);
        let away = distance(ship.position, flight.player.position);
        let words = format!("DISTANCE: {}", long(away));
        display::caption(frame, &self.small, side, YELLOW, &words);
    }

    /// A box around the target, where to shoot, and the ring in the middle.
    fn mark_target(&self, frame: &mut Frame, flight: &Flight) {
        let player = &flight.player;
        let see = |place: Vector| player.frame.see(subtract(place, player.position));
        // In the window, from its middle, if it is there.
        let find = |place: Vector| {
            let [right, down, ahead] = see(place);
            let at = [right, down].map(|side| side / ahead.max(1.0) * FOCAL);
            let is_inside = ahead > 0.0
                && at[0].abs() < WINDOW_SIDE
                && (-WINDOW_ABOVE..WINDOW_BELOW).contains(&at[1]);
            is_inside.then_some(at)
        };
        let mut way = None;
        if let Some((target, place)) = player.target.and_then(|t| Some((t, flight.place(t)?))) {
            let [right, down, ahead] = see(place);
            way = Some(
                find(place).unwrap_or(
                    [right, down]
                        .map(|side| side / right.hypot(down).max(f64::MIN_POSITIVE) * WINDOW_SIDE),
                ),
            );
            let (size, color) = match target {
                Target::Ship(id) => flight.ships.get(&id).map_or((0.0, RED), |ship| {
                    (CLASSES[ship.class].size, attitude(flight, ship.clan, ship.role))
                }),
                Target::Body(body) => (flight.bodies[body].radius, BLUE),
                Target::Player => (0.0, WHITE),
            };
            let half = (size / ahead.max(1.0) * FOCAL).max(SMALLEST_BOX);
            if let Some(at) = find(place).filter(|_| half < WINDOW_ABOVE) {
                bearings::outline(frame, at, half, color);
            }
        }
        let aim = flight.aim().and_then(find);
        self.bearings.ring(frame, &self.palette, flight, aim, way);
    }

    /// What is written along the window.
    fn titles(&self, frame: &mut Frame, map: &StarMap, flight: &Flight) {
        let mut say = |x, words: &str| text(frame, &self.small, [x, TITLES], YELLOW, words);
        if let Some(Target::Ship(id)) = flight.player.target
            && let Some(ship) = flight.ships.get(&id)
        {
            let kind = if ship.class < FIRST_DRONE { "SHIP" } else { "DRONE" };
            say(95, &format!("{kind}: {}", CLASSES[ship.class].name));
        }
        // The number of the star is a Greek letter of its own in the font.
        let number = usize::from(map.systems[flight.system].number);
        let letter = LETTERS.get(number).copied().unwrap_or(' ');
        let mut x = 265;
        for part in ["STAR: ", &format!("{letter} "), &names::star(map, flight.system)] {
            say(x, part);
            x += width(&self.small, part);
        }
        say(435, &format!("DATE: {} TIME: {}", date(flight.time), time_of_day(flight.time)));
        let speed = format!("{:02}", flight.player.speed.abs());
        text(frame, &self.small, SPEED, YELLOW, &speed);
    }

    /// The target has the color of what it thinks of the player (`40ff40`).
    fn radar(&self, frame: &mut Frame, flight: &Flight) {
        let player = &flight.player;
        let mut places = Vec::new();
        let mut mark = |place: Vector, kind: usize| {
            let place = player.frame.see(subtract(place, player.position));
            let away = length(place);
            if away <= player.radar() {
                places.push((scale(place, (RADAR_REACH / away.max(1.0)).min(1.0)), kind));
            }
        };
        for (&id, ship) in &flight.ships {
            let kind = match attitude(flight, ship.clan, ship.role) {
                _ if player.target != Some(Target::Ship(id)) => 0,
                RED => 1,
                GREEN | BLUE => 4,
                _ => 5,
            };
            mark(ship.position, kind);
        }
        flight.missiles.iter().for_each(|missile| mark(missile.position, 2));
        flight.capsules.iter().for_each(|capsule| mark(capsule.position, 3));
        // The lowest are behind the others.
        places.sort_by(|(a, _), (b, _)| b[1].total_cmp(&a[1]));
        for ([right, down, ahead], kind) in places {
            let nearness = match ahead / RADAR_REACH {
                0.5.. => 0,
                0.0.. => 1,
                -0.5.. => 2,
                _ => 3,
            };
            let half = if kind == 2 || kind == 3 { 2.0 } else { 4.0 + nearness as f64 };
            let x = RADAR[0] + right * RADAR_SIZE / RADAR_REACH - half;
            let y = RADAR[1] + (down * RADAR_SIZE - ahead * RADAR_TILT) / RADAR_REACH - half;
            let marker = &self.markers[kind * 4 + nearness];
            paint_at(frame, marker, [x, y].map(|side| side as usize), &self.palette);
        }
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
        _ => MAGENTA,
    }
}

/// The original begins in 1997, and knows no leap years.
fn date(time: u64) -> String {
    let (year, mut day) = (97 + time / DAY / 365, time / DAY % 365);
    let mut month = 0;
    while day >= MONTHS[month] {
        day -= MONTHS[month];
        month += 1;
    }
    format!("{:02}.{:02}.{:02}", day + 1, month + 1, year % 100)
}

fn time_of_day(time: u64) -> String {
    let (minutes, hours) = (time / 60, time % DAY / 3600);
    format!("{hours:02}:{:02}:{:02}", minutes % 60, time % 60)
}

/// The day and the time, as saved games are listed.
pub fn clock(time: u64) -> String {
    format!("{} {}", date(time), time_of_day(time))
}

/// `01.234.567`
fn long(away: f64) -> String {
    let away = away as u64;
    format!("{:02}.{:03}.{:03}", away / 1_000_000, away / 1000 % 1000, away % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_of_the_left_display() {
        let mut player = Player::default();
        player.items.fill(0);
        (player.items[2], player.items[FUEL]) = (1, 250);
        let mut page = Page::Damage;
        for expected in [Page::Target, Page::Hold(2), Page::Hold(FUEL), Page::Damage] {
            page = page.next(&player);
            assert_eq!(page, expected);
        }
        player.items.fill(0);
        assert_eq!(Page::Menu.next(&player), Page::Damage);
    }

    #[test]
    fn time_is_readable() {
        assert_eq!(clock(86_400 + 3 * 60 + 28), "02.01.97 00:03:28");
        assert_eq!(date((31 + 28) * DAY), "01.03.97");
        assert_eq!(date(365 * DAY - 1), "31.12.97");
        assert_eq!(date(365 * DAY), "01.01.98");
        assert_eq!(date(u64::MAX).len(), 8);
        assert_eq!(long(1566.4), "00.001.566");
    }
}
