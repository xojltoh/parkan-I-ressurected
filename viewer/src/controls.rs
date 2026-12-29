//! What can be clicked in the cockpit: the menu of the left display, icons,
//! the gauge of speed and the names on the panel. The places are those of
//! `446030` and `4462d0` in `PARKAN.EXE`.

use crate::hud::{GREEN, SCREEN, fill, paint, paint_at, sprite, text, width};
use crate::render::Frame;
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
    Damage,
    Hold,
    /// The next page of the display.
    Turn,
    GoInside,
    /// The mouse turns the ship again.
    Steer,
}

/// Left, top, right and bottom, inclusive.
type Area = [usize; 4];
type Button = (Area, &'static str, Order);

/// Clicks in the window steer.
const WINDOW: Area = [38, 61, 602, 299];
const DISPLAY: Area = [6, 311, 193, 460];
const GAUGE: Area = [1, 101, 37, 299];
const BARS: i32 = 41;
/// The speed at the top.
const FULL_SPEED: i32 = 30;
const GAUGE_BOTTOM: usize = 290;
const BAR: usize = 4;
const GAUGE_LEFT: usize = 23;
const HINT_HEIGHT: usize = 13;

const BUTTONS: [Button; 18] = [
    ([3, 7, 147, 59], "LAUNCH DRONE VS MARKED TARGET", Order::Press(KeyCode::KeyI)),
    ([152, 13, 180, 55], "RETURN DRONES", Order::Press(KeyCode::KeyO)),
    ([186, 9, 321, 58], "DAMAGE/REPAIR INDICATOR", Order::Damage),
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
    ([578, 264, 599, 285], "MESSAGES", Order::Press(KeyCode::KeyN)),
];

/// The menu, in the order of its pictures.
const MENU: [Button; 6] = [
    ([33, 332, 64, 364], "CONNECTION: PAY WHAT IS ASKED", Order::Press(KeyCode::KeyC)),
    ([72, 333, 103, 365], "INVENTORY", Order::Hold),
    ([133, 334, 164, 365], "NAVIGATION", Order::Press(KeyCode::KeyM)),
    ([130, 373, 161, 404], "PLANETS", Order::Press(KeyCode::KeyV)),
    ([81, 379, 112, 411], "DAMAGE", Order::Damage),
    ([41, 380, 72, 411], "TRACKING", Order::Press(KeyCode::KeyZ)),
];
const INSIDE: Button = ([65, 422, 124, 453], "GO INSIDE PARKAN", Order::GoInside);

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
    pub has_messages: bool,
}

pub struct Controls {
    /// Dark and lit.
    icons: Vec<[Sprite; 2]>,
    back: Sprite,
    /// For each frame, the entries of the menu.
    menu: Vec<Vec<Sprite>>,
}

fn holds([left, top, right, bottom]: Area, [x, y]: [usize; 2]) -> bool {
    (left..=right).contains(&x) && (top..=bottom).contains(&y)
}

fn buttons(has_menu: bool) -> impl Iterator<Item = Button> {
    let menu = if has_menu { &MENU[..] } else { &[] };
    BUTTONS.iter().chain(menu).copied().chain(has_menu.then_some(INSIDE))
}

/// What a click at a place of the screen does.
pub fn order(at: [usize; 2], has_menu: bool) -> Option<Order> {
    if holds(GAUGE, at) {
        let bar = GAUGE_BOTTOM.saturating_sub(at[1]).div_ceil(BAR);
        return Some(Order::Speed(i32::try_from(bar).unwrap_or(BARS).min(BARS)));
    }
    let button = buttons(has_menu).find(|&(area, ..)| holds(area, at));
    button.map(|(.., order)| order).or_else(|| match at {
        at if holds(WINDOW, at) => Some(Order::Steer),
        at if holds(DISPLAY, at) && !has_menu => Some(Order::Turn),
        _ => None,
    })
}

pub fn is_on_display(at: [usize; 2]) -> bool {
    holds(DISPLAY, at)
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
        signs.has_messages,
    ]
}

impl Controls {
    /// From `SPACE.LIB` and `PICTOS.LIB`.
    pub fn open(space: &Archive, menu: &Archive) -> Result<Self> {
        let icon = |i: usize| {
            let lit = sprite(space, &format!("PICT{:02}.NGB", i + 4))?;
            Ok([sprite(space, &format!("DPICT{:02}.NGB", i + 1))?, lit])
        };
        // The even ones are for the left display. The last one, 10, is the
        // sixth.
        let entry = |frame: usize, i: usize| sprite(menu, &format!("BMD{frame:02}{}.NGB", 2 * i));
        let entries = |frame| (0..MENU.len()).map(|i| entry(frame, i)).collect();
        Ok(Self {
            icons: (0..ICONS.len()).map(icon).collect::<Result<_>>()?,
            back: sprite(menu, "BMD0001.NGB")?,
            menu: (1..=FRAMES).map(entries).collect::<Result<_>>()?,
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
    ) {
        paint(frame, &self.back, palette);
        let step = usize::try_from(tick / 2).unwrap_or(0);
        for (i, (area, ..)) in MENU.iter().enumerate() {
            let is_chosen = pointer.is_some_and(|at| holds(*area, at));
            let picture =
                if is_chosen { WAITING + step % (FRAMES - WAITING) } else { step / 8 % WAITING };
            paint(frame, &self.menu[picture][i], palette);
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
pub fn hint(frame: &mut Frame, font: &Font, at: [usize; 2], has_menu: bool) {
    let button = buttons(has_menu).find(|&(area, ..)| holds(area, at));
    let (top, words) = match button {
        Some((area, words, _)) => (area[1], words),
        None if holds(GAUGE, at) => (at[1], "THE SPEED OF PARKAN"),
        None if holds(WINDOW, at) => (at[1], "CLICK TO STEER"),
        None => return,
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
        assert_eq!(order([330, 15], false), Some(Order::Press(KeyCode::KeyS)));
        assert_eq!(order([320, 180], false), Some(Order::Steer));
        // The icons lie in the window, but are above it.
        assert_eq!(order([80, 270], false), Some(Order::Press(KeyCode::KeyA)));
        assert_eq!(order([90, 440], true), Some(Order::GoInside));
        assert_eq!(order([90, 440], false), Some(Order::Turn));
        assert_eq!(order([320, 400], true), None, "the radar");
    }

    #[test]
    fn the_gauge_sets_the_speed() {
        let player = Player::default();
        let speed = |y| match order([20, y], false) {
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
        for words in buttons(true).map(|(_, words, _)| words).chain(others) {
            assert!(crate::russian::has(words), "{words}");
        }
    }
}
