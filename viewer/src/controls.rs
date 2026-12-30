//! What can be clicked in the cockpit: the displays, icons,
//! the gauge of speed and the names on the panel. The places are those of
//! `446030` and `4462d0` in `PARKAN.EXE`.

use crate::display::Side;
use crate::hud::{GREEN, SCREEN, fill, paint, paint_at, sprite, text, width};
use crate::pages::Page;
use crate::render::Frame;
use crate::starchart::{MapOrder, Way};
use anyhow::Result;
use parkan_formats::archive::Archive;
use parkan_formats::font::Font;
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use parkan_space::flight::{BodyKind, Flight, Target};
use parkan_space::player::Player;
use parkan_space::vector::distance;
use winit::keyboard::KeyCode;

/// What a click does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Order {
    /// The same as a key.
    Press(KeyCode),
    Missile(usize),
    /// How high on the gauge, of its bars.
    Speed(i32),
    /// Something else on the active display.
    Show(Page),
    /// The next thing or planet, or the one before.
    Turn(bool),
    Map(MapOrder),
    /// Pays what the other ship asks for.
    Send,
    GoInside,
    /// The next note in the window, or the one before.
    Note(bool),
    /// Makes the ship the target that is nearest to the mouse in the window.
    Mark,
    /// The same on the radar, if there is one.
    Pick,
    /// The mouse turns the ship again.
    Steer,
}

/// Left, top, right and bottom, inclusive.
type Area = [usize; 4];
type Button = (Area, &'static str, Order);

const WINDOW: Area = [38, 61, 602, 299];
const RADAR: Area = [240, 318, 398, 476];
/// Beside the radar.
const HATCHES: [Area; 2] = [[194, 324, 239, 377], [399, 324, 450, 377]];
const GAUGE: Area = [1, 101, 37, 299];
const BARS: i32 = 41;
/// The speed at the top.
const FULL_SPEED: i32 = 30;
const GAUGE_BOTTOM: usize = 290;
const BAR: usize = 4;
const GAUGE_LEFT: usize = 23;
const HINT_HEIGHT: usize = 13;

const BUTTONS: [Button; 19] = [
    ([3, 7, 147, 59], "LAUNCH DRONE VS MARKED TARGET", Order::Press(KeyCode::KeyI)),
    ([152, 13, 180, 55], "RETURN THE MARKED DRONE", Order::Press(KeyCode::KeyO)),
    ([186, 9, 321, 58], "DAMAGE/REPAIR INDICATOR", Order::Show(Page::Damage)),
    ([327, 11, 466, 28], "ENERGY ON SHIELD", Order::Press(KeyCode::KeyS)),
    ([467, 11, 489, 28], "ENERGY ON SHIELD + GUN", Order::Press(KeyCode::KeyB)),
    ([490, 11, 627, 28], "ENERGY ON GUN", Order::Press(KeyCode::KeyG)),
    ([327, 29, 466, 39], "ENERGY ON SHIELD + ENGINE", Order::Press(KeyCode::KeyF)),
    ([327, 40, 466, 57], "ENERGY ON ENGINE", Order::Press(KeyCode::KeyE)),
    ([467, 40, 489, 57], "ENERGY ON ENGINE + RADAR", Order::Press(KeyCode::KeyP)),
    ([490, 40, 627, 57], "ENERGY ON RADAR", Order::Press(KeyCode::KeyR)),
    ([490, 29, 627, 39], "ENERGY ON RADAR + GUN", Order::Press(KeyCode::KeyH)),
    ([467, 29, 489, 39], "ENERGY DISTRIBUTOR", Order::Press(KeyCode::Digit0)),
    ([44, 264, 65, 285], "BACK/FRONT VIEW", Order::Press(KeyCode::Backspace)),
    ([70, 264, 91, 285], "AUTOPILOT ON/OFF", Order::Press(KeyCode::KeyA)),
    ([122, 264, 143, 285], "MISSILE SWITCH: RM1004", Order::Missile(0)),
    ([148, 264, 169, 285], "MISSILE SWITCH: RM1606", Order::Missile(1)),
    ([174, 264, 195, 285], "DOCKING", Order::Press(KeyCode::KeyD)),
    ([578, 264, 599, 274], "NOTEBOOK: THE ONE BEFORE", Order::Note(false)),
    ([578, 275, 599, 285], "NOTEBOOK: THE NEXT ONE", Order::Note(true)),
];

/// The menu, in the order of its pictures.
const MENU: [(&str, Order); 6] = [
    ("CONNECTION", Order::Show(Page::Connection)),
    ("INVENTORY", Order::Show(Page::Hold)),
    ("NAVIGATION", Order::Show(Page::Map)),
    ("PLANETS", Order::Show(Page::Planet)),
    ("DAMAGE", Order::Show(Page::Damage)),
    ("TRACKING", Order::Show(Page::Tracking)),
];
/// Where that is on each display.
const ENTRIES: [[Area; MENU.len()]; 2] = [
    [
        [33, 332, 64, 364],
        [72, 333, 103, 365],
        [133, 334, 164, 365],
        [130, 373, 161, 404],
        [81, 379, 112, 411],
        [41, 380, 72, 411],
    ],
    [
        [575, 332, 606, 364],
        [536, 333, 567, 365],
        [475, 334, 506, 365],
        [478, 373, 509, 404],
        [527, 379, 558, 411],
        [567, 380, 598, 411],
    ],
];
/// The words on the last line.
const LAST_LINES: [Area; 2] = [[65, 422, 124, 453], [514, 422, 577, 453]];
/// Halves that lead to the one before and the next one.
const HALVES: [[Area; 2]; 2] =
    [[[22, 316, 100, 453], [101, 316, 176, 453]], [[467, 316, 537, 453], [538, 316, 616, 453]]];

/// On the map: its four edges, the stars, and the buttons for other maps. The
/// stars come after what lies above them.
const MAP: [(&str, MapOrder); 7] = [
    ("MAP LEVEL UP (NEEDS JUMPER)", MapOrder::Widen),
    ("MAP LEVEL DOWN", MapOrder::Narrow),
    ("TURN THE MAP", MapOrder::Turn(Way::Left)),
    ("TURN THE MAP", MapOrder::Turn(Way::Up)),
    ("TURN THE MAP", MapOrder::Turn(Way::Right)),
    ("TURN THE MAP", MapOrder::Turn(Way::Down)),
    ("", MapOrder::Pick),
];
const MAP_AREAS: [[Area; MAP.len()]; 2] = [
    [
        [8, 317, 45, 347],
        [155, 426, 187, 456],
        [8, 347, 41, 436],
        [45, 317, 160, 337],
        [160, 337, 187, 426],
        [41, 436, 155, 456],
        [41, 337, 160, 436],
    ],
    [
        [594, 317, 633, 347],
        [453, 426, 491, 456],
        [453, 337, 479, 426],
        [479, 317, 594, 337],
        [599, 337, 633, 426],
        [491, 436, 599, 456],
        [479, 337, 599, 436],
    ],
];

/// Left edges of the icons, the last ones to the right of the window.
const ICONS: [usize; 8] = [44, 70, 96, 122, 148, 174, 200, 578];
const ICONS_TOP: usize = 264;
/// So near a sun is dangerous.
const HOT: f64 = 260_000.0;
/// Pictures of the menu: two for those that wait, then those of the one that
/// is pointed at.
const WAITING: usize = 2;
const FRAMES: usize = 18;

/// What is known only outside of the flight.
#[derive(Clone, Copy, Default)]
pub struct Signs {
    pub looks_back: bool,
    pub may_dock: bool,
    pub shows_note: bool,
}

pub struct Controls {
    /// Dark and lit.
    icons: Vec<[Sprite; 2]>,
    /// For each display, its back and for each frame the entries.
    menus: [(Sprite, Vec<Vec<Sprite>>); 2],
}

fn holds([left, top, right, bottom]: Area, [x, y]: [usize; 2]) -> bool {
    (left..=right).contains(&x) && (top..=bottom).contains(&y)
}

/// What can be clicked on a display.
fn buttons_of(side: Side, page: Page) -> Vec<Button> {
    let last = LAST_LINES[side as usize];
    let [before, next] = HALVES[side as usize];
    let halves =
        [(before, "THE ONE BEFORE", Order::Turn(false)), (next, "THE NEXT ONE", Order::Turn(true))];
    let send = (last, "SEND WHAT IS ASKED FOR", Order::Send);
    match page {
        Page::Menu => {
            let entries = ENTRIES[side as usize].into_iter().zip(MENU);
            let entries = entries.map(|(area, (words, order))| (area, words, order));
            entries.chain([(last, "GO INSIDE PARKAN", Order::GoInside)]).collect()
        }
        Page::Connection => vec![send],
        Page::Hold => [send].into_iter().chain(halves).collect(),
        Page::Planet => halves.to_vec(),
        Page::Map => {
            let places = MAP_AREAS[side as usize].into_iter().zip(MAP);
            places.map(|(area, (words, order))| (area, words, Order::Map(order))).collect()
        }
        Page::Star => vec![(last, "JUMP TO MARKED STAR", Order::Map(MapOrder::Jump))],
        Page::Damage | Page::Tracking => Vec::new(),
    }
}

fn buttons(pages: [Page; 2]) -> impl Iterator<Item = Button> {
    let displays = Side::BOTH.into_iter().zip(pages);
    BUTTONS.into_iter().chain(displays.flat_map(|(side, page)| buttons_of(side, page)))
}

/// What a click at a place of the screen does.
pub fn order(at: [usize; 2], pages: [Page; 2]) -> Option<Order> {
    if holds(GAUGE, at) {
        let bar = GAUGE_BOTTOM.saturating_sub(at[1]).div_ceil(BAR);
        return Some(Order::Speed(i32::try_from(bar).unwrap_or(BARS).min(BARS)));
    }
    let button = buttons(pages).find(|&(area, ..)| holds(area, at));
    let place = || match at {
        at if holds(WINDOW, at) => Some(Order::Mark),
        at if holds(RADAR, at) => Some(Order::Pick),
        at if HATCHES.iter().any(|&hatch| holds(hatch, at)) => Some(Order::Steer),
        _ => None,
    };
    button.map(|(.., order)| order).or_else(place)
}

/// How the mouse looks: an arrow, or two to one side where a click leads there
/// (`4051d0`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Shape {
    #[default]
    Arrow,
    To(Way),
}

pub fn shape(at: [usize; 2], pages: [Page; 2]) -> Shape {
    match order(at, pages) {
        Some(Order::Turn(false)) => Shape::To(Way::Left),
        Some(Order::Turn(true)) => Shape::To(Way::Right),
        Some(Order::Map(MapOrder::Turn(way))) => Shape::To(way),
        _ => Shape::Arrow,
    }
}

/// The speed for a height on the gauge.
pub fn throttle(bar: i32, player: &Player) -> i32 {
    (bar * FULL_SPEED / BARS).min(player.cruise())
}

/// Whether each icon is lit.
fn lights(flight: &Flight, signs: Signs) -> [bool; ICONS.len()] {
    let player = &flight.player;
    let is_aimed_at = flight.missiles.iter().any(|m| m.target == Some(Target::Player));
    let is_hot = flight
        .bodies
        .iter()
        .any(|body| body.kind == BodyKind::Star && distance(body.position, player.position) < HOT);
    [
        signs.looks_back,
        player.autopilot,
        is_aimed_at,
        player.missile == 0,
        player.missile == 1,
        signs.may_dock,
        is_hot,
        signs.shows_note,
    ]
}

impl Controls {
    /// From `SPACE.LIB` and `PICTOS.LIB`.
    pub fn open(space: &Archive, menu: &Archive) -> Result<Self> {
        let icon = |i: usize| {
            let lit = sprite(space, &format!("PICT{:02}.NGB", i + 4))?;
            Ok([sprite(space, &format!("DPICT{:02}.NGB", i + 1))?, lit])
        };
        // The even ones are for the left display, the others for the right one.
        let entries = |side: Side, frame: usize| {
            let name = |i| format!("BMD{frame:02}{}.NGB", 2 * i + side as usize);
            (0..MENU.len()).map(|i| sprite(menu, &name(i))).collect()
        };
        let entries = |side| (1..=FRAMES).map(|frame| entries(side, frame)).collect::<Result<_>>();
        Ok(Self {
            icons: (0..ICONS.len()).map(icon).collect::<Result<_>>()?,
            menus: [
                (sprite(menu, "BMD0001.NGB")?, entries(Side::Left)?),
                (sprite(menu, "BMD0002.NGB")?, entries(Side::Right)?),
            ],
        })
    }

    pub fn icons(&self, frame: &mut Frame, palette: &Palette, flight: &Flight, signs: Signs) {
        let lights = lights(flight, signs);
        for ((icon, x), is_lit) in self.icons.iter().zip(ICONS).zip(lights) {
            paint_at(frame, &icon[usize::from(is_lit)], [x, ICONS_TOP], palette);
        }
    }

    pub fn menu(
        &self,
        frame: &mut Frame,
        palette: &Palette,
        tick: u64,
        pointer: Option<[usize; 2]>,
        side: Side,
    ) {
        let (back, entries) = &self.menus[side as usize];
        paint(frame, back, palette);
        let step = usize::try_from(tick / 2).unwrap_or(0);
        for (i, area) in ENTRIES[side as usize].iter().enumerate() {
            let is_chosen = pointer.is_some_and(|at| holds(*area, at));
            let picture =
                if is_chosen { WAITING + step % (FRAMES - WAITING) } else { step / 8 % WAITING };
            paint(frame, &entries[picture][i], palette);
        }
    }

    pub fn gauge(frame: &mut Frame, palette: &Palette, player: &Player) {
        let full = player.speed.abs() * BARS / FULL_SPEED;
        for bar in 0..BARS {
            let [r, g, b] = palette.color(if bar < full { 253 } else { 246 });
            let color = u32::from_be_bytes([0, r, g, b]);
            let y = GAUGE_BOTTOM - BAR * (bar.unsigned_abs() as usize + 1);
            for i in 0..9 {
                fill(frame, [GAUGE_LEFT + i % 3, y + i / 3], color);
            }
        }
    }
}

/// Says what is below the mouse, on a dark ground as it covers other texts.
/// `ship` is the one that a click would mark.
pub fn hint(frame: &mut Frame, font: &Font, at: [usize; 2], pages: [Page; 2], ship: Option<&str>) {
    let button = buttons(pages).find(|&(area, ..)| holds(area, at));
    let (top, words) = match button {
        // What it is stands there already.
        Some((_, "", _)) => return,
        Some((area, words, _)) => (area[1], words),
        None if holds(GAUGE, at) => (at[1], "THE SPEED OF PARKAN"),
        None if HATCHES.iter().any(|&hatch| holds(hatch, at)) => (at[1], "CLICK TO STEER"),
        None => match ship {
            Some(ship) => (at[1], ship),
            None => return,
        },
    };
    // Below the panel, but above everything else.
    let y = if at[1] < WINDOW[1] { WINDOW[1] + 2 } else { top - HINT_HEIGHT };
    let width = width(font, words) + 6;
    let x = (at[0] + 8).min(SCREEN[0].saturating_sub(width));
    for (x, y) in (x..x + width).flat_map(|x| (y..y + HINT_HEIGHT).map(move |y| (x, y))) {
        fill(frame, [x, y], 0);
    }
    text(frame, font, [x + 3, y + 2], GREEN, words);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_have_orders() {
        let menus = [Page::Menu; 2];
        assert_eq!(order([330, 15], menus), Some(Order::Press(KeyCode::KeyS)));
        assert_eq!(order([320, 180], menus), Some(Order::Mark));
        // The icons lie in the window, but are above it.
        assert_eq!(order([80, 270], menus), Some(Order::Press(KeyCode::KeyA)));
        assert_eq!(order([320, 400], menus), Some(Order::Pick), "the radar");
        assert_eq!(order([210, 350], menus), Some(Order::Steer));
        let pages = [Page::Menu, Page::Hold];
        assert_eq!(order([90, 440], pages), Some(Order::GoInside));
        assert_eq!(order([540, 440], pages), Some(Order::Send));
        assert_eq!(order([500, 380], pages), Some(Order::Turn(false)));
        assert_eq!(order([580, 380], pages), Some(Order::Turn(true)));
        assert_eq!(order([580, 373], menus), None, "between two entries");
        assert_eq!(order([580, 350], menus), Some(Order::Show(Page::Connection)));
        assert_eq!(order([90, 440], [Page::Damage; 2]), None);
        let pages = [Page::Map, Page::Star];
        assert_eq!(order([20, 330], pages), Some(Order::Map(MapOrder::Widen)));
        assert_eq!(order([100, 390], pages), Some(Order::Map(MapOrder::Pick)));
        assert_eq!(order([20, 390], pages), Some(Order::Map(MapOrder::Turn(Way::Left))));
        assert_eq!(order([540, 440], pages), Some(Order::Map(MapOrder::Jump)));
        let pages = [Page::Map, Page::Planet];
        assert_eq!(shape([500, 380], pages), Shape::To(Way::Left));
        assert_eq!(shape([580, 380], pages), Shape::To(Way::Right));
        assert_eq!(shape([100, 330], pages), Shape::To(Way::Up));
        assert_eq!(shape([100, 390], pages), Shape::Arrow);
    }

    #[test]
    fn the_gauge_sets_the_speed() {
        let player = Player::default();
        let speed = |y| match order([20, y], [Page::Menu; 2]) {
            Some(Order::Speed(bar)) => throttle(bar, &player),
            other => panic!("{other:?}"),
        };
        assert_eq!(speed(295), 0);
        assert_eq!(speed(101), player.cruise());
        assert!((1..player.cruise()).contains(&speed(270)));
    }

    #[test]
    fn icons_warn() {
        let mut map = parkan_space::galaxy::create(&mut parkan_space::random::Random::new(5));
        let mut flight = Flight::new(&mut map, 5);
        let warnings = |flight: &Flight| {
            let lights = lights(flight, Signs::default());
            [lights[2], lights[6]]
        };
        assert_eq!(warnings(&flight), [false, false]);
        let sun = flight.bodies.iter().find(|body| body.kind == BodyKind::Star).unwrap();
        flight.player.position = sun.position;
        assert_eq!(warnings(&flight), [false, true]);
        flight.missiles.push(parkan_space::flight::Missile {
            kind: 0,
            owner: parkan_space::flight::Owner::Player,
            target: Some(Target::Player),
            position: [0.0; 3],
            ahead: [0.0, 0.0, 1.0],
            speed: 0,
            end: 0,
        });
        assert_eq!(warnings(&flight), [true, true]);
    }

    #[test]
    fn hints_are_translated() {
        let others = ["THE SPEED OF PARKAN", "CLICK TO STEER"];
        let pages =
            [[Page::Menu, Page::Hold], [Page::Connection, Page::Planet], [Page::Map, Page::Star]];
        let words = pages.into_iter().flat_map(buttons).map(|(_, words, _)| words);
        for words in words.chain(others).filter(|words| !words.is_empty()) {
            assert!(crate::russian::has(words), "{words}");
        }
    }
}
