//! The instruments of the player's ship.

use crate::bearings::{self, Bearings};
use crate::controls::{self, Controls, Order};
use crate::display::{self, Goods, Screens, Side};
use crate::face::{Faces, Speaker};
use crate::hud::{
    GREEN, RED, SCREEN, WHITE, YELLOW, centered, fill, font, paint, paint_at, scaled, sprite, text,
    width, wrap,
};
use crate::library::{Library, is_russian, open_archive};
use crate::pages::{Displays, Opening, Page};
use crate::render::Frame;
use crate::starchart::{Chart, Stars};
use anyhow::Result;
use parkan_formats::font::Font;
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use parkan_formats::starmap::StarMap;
use parkan_space::campaign::Campaign;
use parkan_space::class::{CLASSES, FIRST_DRONE};
use parkan_space::flight::{BodyKind, Flight, HATE, Role, Ship, ShipId, Target};
use parkan_space::names;
use parkan_space::vector::{Vector, distance, length, scale, subtract};
use std::ops::Range;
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
/// Where a display says that it has nothing to show.
const NOTHING: usize = 400;
const MOST_LINES: usize = 8;
/// Seconds after which it is said what the mouse points at, and no more
/// (`407905`).
const HINT_TIME: Range<f32> = 1.0..3.0;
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
/// The edge of a page that opens, from outside.
const EDGES: [u8; 4] = [22, 17, 12, 7];

pub struct Cockpit {
    cabin: Sprite,
    screens: Screens,
    controls: Controls,
    palette: Palette,
    small: Font,
    large: Font,
    goods: Goods,
    faces: Faces,
    bearings: Bearings,
    markers: Vec<Sprite>,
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
            faces: Faces::open(game)?,
            bearings: Bearings::open(&pictures)?,
            markers: (1..=MARKERS)
                .map(|i| sprite(&pictures, &format!("MARKER{i:02}.NGB")))
                .collect::<Result<_>>()?,
        })
    }

    pub fn draw(
        &self,
        frame: &mut Frame,
        campaign: &Campaign,
        displays: &Displays,
        speaker: Option<&Speaker>,
        (chart, stars): (&Chart, &Stars),
    ) {
        let (map, flight) = (&campaign.map, &campaign.flight);
        if !displays.signs.looks_back {
            self.mark_target(frame, flight);
        }
        if displays.is_open {
            return;
        }
        paint(frame, &self.cabin, &self.palette);
        let palette = &self.palette;
        self.screens.panel(frame, palette, &flight.player);
        self.screens.lamps(frame, palette, displays.active);
        self.radar(frame, flight);
        for side in Side::BOTH {
            let draw = |frame: &mut Frame, page| match page {
                Page::Connection => {
                    self.connection(frame, speaker, side);
                    if displays.is_silent {
                        self.nothing(frame, side, "NO OPPONENT AVAILABLE");
                    }
                }
                Page::Planet => self.planet(frame, map, flight, side),
                Page::Map => {
                    let place = (side, displays.pointer);
                    chart.draw(frame, &self.small, (stars, palette), campaign, place);
                }
                Page::Star => {
                    self.screens.back(frame, palette, side);
                    chart.describe(frame, &self.small, campaign, side);
                }
                page => self.page(frame, flight, displays, (side, page)),
            };
            match displays.opening(side) {
                Some(opening) => {
                    let under = Patch::take(frame, side);
                    draw(frame, opening.before);
                    let before = Patch::take(frame, side);
                    under.put(frame, |_| true);
                    draw(frame, displays.page(side));
                    self.open_page(frame, side, &opening, &before);
                }
                None => draw(frame, displays.page(side)),
            }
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
    pub fn hint(&self, frame: &mut Frame, flight: &Flight, displays: &Displays) {
        let Some(at) = displays.pointer else { return };
        let id = match controls::order(at, displays.pages()) {
            Some(Order::Pick) => on_radar(flight, at),
            Some(Order::Mark) => near_in_window(flight, at),
            _ => None,
        };
        let ship = id.and_then(|id| flight.ships.get(&id)).map(|ship| {
            let clan = names::CLAN_NAMES[usize::from(ship.clan)];
            format!("SHIP OF CLAN {clan}: {}", CLASSES[ship.class].name)
        });
        if ship.is_some() || HINT_TIME.contains(&displays.rest) {
            controls::hint(frame, &self.small, at, displays.pages(), ship.as_deref());
        }
    }

    /// Between the buttons at the bottom of the window, the last text lowest.
    pub fn say(&self, frame: &mut Frame, texts: &[(&str, u32)]) {
        let lines = texts.iter().flat_map(|&(text, color)| {
            wrap(&self.small, text, SAYINGS[1]).into_iter().map(move |line| (line, color))
        });
        let lines: Vec<_> = lines.collect();
        for (i, (line, color)) in lines.iter().rev().take(MOST_LINES).enumerate() {
            let x = SAYINGS[0] + SAYINGS[1].saturating_sub(width(&self.small, line)) / 2;
            text(frame, &self.small, [x, LAST_LINE - i * LINE], *color, line);
        }
    }

    pub fn dead(&self, frame: &mut Frame) {
        centered(frame, &self.large, 150, RED, "YOUR SHIP IS LOST");
        centered(frame, &self.small, 190, WHITE, "F9: LOAD   ENTER: START AGAIN");
    }

    /// A page of a display that is about the player's ship or the target.
    fn page(
        &self,
        frame: &mut Frame,
        flight: &Flight,
        displays: &Displays,
        (side, page): (Side, Page),
    ) {
        let (palette, player) = (&self.palette, &flight.player);
        self.screens.back(frame, palette, side);
        match page {
            Page::Menu => {
                self.controls.menu(frame, palette, flight.tick, displays.pointer, side);
                display::button(frame, &self.small, side, "WALK");
            }
            Page::Damage => self.screens.own_ship(frame, palette, player, side),
            Page::Hold if player.items[displays.item] > 0 => {
                self.goods.draw(frame, palette, &self.small, player, displays.item, side);
                if displays.may_send {
                    display::button(frame, &self.small, side, "SEND");
                }
            }
            Page::Hold => self.nothing(frame, side, "NO ITEMS AVAILABLE"),
            _ => match player.target {
                Some(Target::Ship(id)) if flight.ships.contains_key(&id) => {
                    self.ship(frame, flight, &flight.ships[&id], side);
                }
                _ => self.nothing(frame, side, "NO SHIP SELECTED"),
            },
        }
    }

    fn nothing(&self, frame: &mut Frame, side: Side, words: &str) {
        let [middle, _] = side.middle();
        let x = middle - width(&self.small, words) / 2;
        text(frame, &self.small, [x, NOTHING], YELLOW, words);
    }

    fn connection(&self, frame: &mut Frame, speaker: Option<&Speaker>, side: Side) {
        if let Some(speaker) = speaker {
            self.faces.draw(frame, speaker, &self.small, &self.palette, side);
        } else {
            self.screens.back(frame, &self.palette, side);
        }
    }

    fn planet(&self, frame: &mut Frame, map: &StarMap, flight: &Flight, side: Side) {
        self.screens.back(frame, &self.palette, side);
        let say = |frame: &mut Frame, line, words: &str| {
            display::say(frame, &self.small, side, line, YELLOW, words);
        };
        let Some(body) = flight.player.planet.and_then(|body| flight.bodies.get(body)) else {
            self.nothing(frame, side, "NO PLANET SELECTED");
            return;
        };
        if let BodyKind::Planet(planet) = body.kind {
            let planet = &map.planets[planet];
            self.screens.planet(frame, &self.palette, planet, side);
            let clan = names::CLAN_NAMES[usize::from(planet.clan)];
            say(frame, 1, &format!("CLAN: {clan}"));
            let orbit = length(body.position) as u64;
            let moons = planet.satellites.len();
            say(frame, 6, &format!("ORBIT: {orbit:06}; SATELLITES: {moons}"));
            say(frame, 7, "MINERY:");
            say(frame, 8, "PLANT:");
        }
        let name = match body.kind {
            BodyKind::Planet(planet) => format!("PLANET: {:02}", map.planets[planet].order + 1),
            _ => names::body(map, body),
        };
        say(frame, 0, &name);
        let away = distance(body.position, flight.player.position);
        say(frame, display::LINES - 1, &format!("DISTANCE: {}", long(away)));
    }

    fn ship(&self, frame: &mut Frame, flight: &Flight, ship: &Ship, side: Side) {
        self.screens.other_ship(frame, &self.palette, ship, side);
        let away = distance(ship.position, flight.player.position);
        let words = format!("DISTANCE: {}", long(away));
        display::caption(frame, &self.small, side, YELLOW, &words);
    }

    /// Leaves the page before around the part that is open, with an edge.
    fn open_page(&self, frame: &mut Frame, side: Side, opening: &Opening, before: &Patch) {
        let window = opening.window();
        let depth = |[x, y]: [usize; 2]| {
            let [x, y] = [x, y].map(|at| i32::try_from(at).unwrap_or(0));
            let [left, top, right, bottom] = window;
            (x - left).min(y - top).min(right - x).min(bottom - y)
        };
        before.put(frame, |at| depth(at) < 0);
        let [left, top, right, bottom] = side.area();
        for at in (top..=bottom).flat_map(|y| (left..=right).map(move |x| [x, y])) {
            let edge = usize::try_from(depth(at)).ok().and_then(|depth| EDGES.get(depth));
            if let Some(&edge) = edge.filter(|_| self.screens.covers(side, at)) {
                let [r, g, b] = self.palette.color(edge);
                fill(frame, at, u32::from_be_bytes([0, r, g, b]));
            }
        }
    }

    /// A box around the target, where to shoot, and the ring in the middle.
    fn mark_target(&self, frame: &mut Frame, flight: &Flight) {
        let player = &flight.player;
        let find = |place: Vector| seen(flight, place);
        let mut way = None;
        let marked = [player.planet.map(Target::Body), player.target];
        for target in marked.into_iter().flatten() {
            let Some(place) = flight.place(target) else { continue };
            let [right, down, ahead] = player.frame.see(subtract(place, player.position));
            // To the ship, if there is one.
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
            places.extend(Blip::of(flight, place).map(|blip| (blip, kind)));
        };
        for (&id, ship) in flight.ships.iter().filter(|(_, ship)| flight.detects(ship)) {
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
        places.sort_by(|(a, _), (b, _)| b.down.total_cmp(&a.down));
        for (blip, kind) in places {
            let half = if kind == 2 || kind == 3 { 2.0 } else { blip.half() };
            let marker = &self.markers[kind * 4 + blip.nearness];
            let corner = blip.at.map(|side| (side - half) as usize);
            paint_at(frame, marker, corner, &self.palette);
        }
    }
}

/// Something on the radar.
struct Blip {
    /// The middle, on the screen.
    at: [f64; 2],
    /// How far below the player.
    down: f64,
    /// Those behind are nearer to the eye, and larger.
    nearness: usize,
}

impl Blip {
    /// Nothing for what is out of reach.
    fn of(flight: &Flight, place: Vector) -> Option<Self> {
        let player = &flight.player;
        let place = player.frame.see(subtract(place, player.position));
        let away = length(place);
        if away > player.radar() {
            return None;
        }
        let [right, down, ahead] = scale(place, (RADAR_REACH / away.max(1.0)).min(1.0));
        let nearness = match ahead / RADAR_REACH {
            0.5.. => 0,
            0.0.. => 1,
            -0.5.. => 2,
            _ => 3,
        };
        let at = [
            RADAR[0] + right * RADAR_SIZE / RADAR_REACH,
            RADAR[1] + (down * RADAR_SIZE - ahead * RADAR_TILT) / RADAR_REACH,
        ];
        Some(Self { at, down, nearness })
    }

    /// Of a ship.
    fn half(&self) -> f64 {
        4.0 + self.nearness as f64
    }
}

/// How far two places on the screen are apart, as the original counts.
fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs()
}

/// The ship on the radar at a place of the screen (`40ff40`).
pub fn on_radar(flight: &Flight, at: [usize; 2]) -> Option<ShipId> {
    let at = at.map(|side| side as f64);
    let ships = flight.ships.iter().filter(|(_, ship)| flight.detects(ship));
    let blips = ships.filter_map(|(&id, ship)| {
        let blip = Blip::of(flight, ship.position)?;
        let is_hit = [0, 1].iter().all(|&i| (blip.at[i] - at[i]).abs() < blip.half());
        is_hit.then(|| (id, apart(blip.at, at)))
    });
    blips.min_by(|(_, a), (_, b)| a.total_cmp(b)).map(|(id, _)| id)
}

/// The ship in the window that is nearest to a place of the screen, if the
/// radar reaches it (`403eef`).
pub fn near_in_window(flight: &Flight, at: [usize; 2]) -> Option<ShipId> {
    let at = [0, 1].map(|i| at[i] as f64 - bearings::MIDDLE[i]);
    let ships = flight.ships.iter().filter(|(_, ship)| flight.detects(ship));
    let ships = ships.filter_map(|(&id, ship)| Some((id, apart(seen(flight, ship.position)?, at))));
    ships.min_by(|(_, a), (_, b)| a.total_cmp(b)).map(|(id, _)| id)
}

/// Where something is in the window, from its middle, if it is there.
fn seen(flight: &Flight, place: Vector) -> Option<[f64; 2]> {
    let player = &flight.player;
    let [right, down, ahead] = player.frame.see(subtract(place, player.position));
    let at = [right, down].map(|side| side / ahead.max(1.0) * FOCAL);
    let is_inside =
        ahead > 0.0 && at[0].abs() < WINDOW_SIDE && (-WINDOW_ABOVE..WINDOW_BELOW).contains(&at[1]);
    is_inside.then_some(at)
}

/// What was seen where a display is.
struct Patch {
    /// Rows and columns of the frame.
    rows: Range<usize>,
    columns: Range<usize>,
    pixels: Vec<u32>,
}

impl Patch {
    fn take(frame: &Frame, side: Side) -> Self {
        let [left, top, right, bottom] = side.area();
        let columns = scaled(left, frame.width, 0).start..scaled(right, frame.width, 0).end;
        let rows = scaled(top, frame.height, 1).start..scaled(bottom, frame.height, 1).end;
        let row = |y: usize| frame.pixels[y * frame.width..][columns.clone()].iter().copied();
        let pixels = rows.clone().flat_map(row).collect();
        Self { rows, columns, pixels }
    }

    /// Puts back what belongs to some places of the original screen.
    fn put(&self, frame: &mut Frame, belongs: impl Fn([usize; 2]) -> bool) {
        let (width, height) = (frame.width, frame.height);
        let places = self.rows.clone().flat_map(|y| self.columns.clone().map(move |x| (x, y)));
        for ((x, y), &pixel) in places.zip(&self.pixels) {
            if belongs([x * SCREEN[0] / width, y * SCREEN[1] / height]) {
                frame.pixels[y * width + x] = pixel;
            }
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
    fn ships_are_picked_where_they_are_drawn() {
        let mut map = parkan_space::galaxy::create(&mut parkan_space::random::Random::new(5));
        let mut flight = Flight::new(&mut map, 5);
        let ship = flight.ships.values().next().unwrap().clone();
        flight.ships.clear();
        let player = flight.player.position;
        let frame = flight.player.frame;
        for (id, [right, ahead]) in
            [[-300.0, 1000.0], [300.0, 1000.0], [0.0, -1500.0]].into_iter().enumerate()
        {
            let mut ship = ship.clone();
            let aside = scale(frame.right, right);
            let away = parkan_space::vector::add(aside, scale(frame.ahead, ahead));
            ship.position = parkan_space::vector::add(player, away);
            flight.ships.insert(u32::try_from(id).unwrap(), ship);
        }
        assert_eq!(near_in_window(&flight, [200, 200]), Some(0));
        assert_eq!(near_in_window(&flight, [400, 200]), Some(1));
        for (&id, ship) in &flight.ships {
            let blip = Blip::of(&flight, ship.position).unwrap();
            assert_eq!(on_radar(&flight, blip.at.map(|side| side as usize)), Some(id));
        }
        assert_eq!(on_radar(&flight, [320, 330]), None);
        flight.player.position[0] += 1e6;
        assert_eq!(near_in_window(&flight, [200, 200]), None);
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
