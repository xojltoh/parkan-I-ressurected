//! The two displays below the window and the panel above it. From `4098a0` and
//! `410ba0` in `PARKAN.EXE`.

use crate::hud::{GREEN, YELLOW, dot, paint, paint_at, sprite, text, width};
use crate::render::Frame;
use anyhow::{Context, Result, ensure};
use parkan_formats::archive::Archive;
use parkan_formats::font::Font;
use parkan_formats::image::{self, Palette};
use parkan_formats::sprite::Sprite;
use parkan_formats::starmap::Planet;
use parkan_space::flight::{ITEMS, Ship};
use parkan_space::names::ITEM_LIST;
use parkan_space::player::{FAILING, MAX_DRONES, Player, system};

/// Lines of text on a display.
pub const LINES: usize = 10;
const LEFT: usize = 29;
const RIGHT: usize = 463;
const TOP: usize = 322;
const LINE: usize = 13;
/// Of pictures from the text on the right display.
const INDENT: usize = 5;
/// Ships are a bit higher on the right display, for the distance.
const RAISED: usize = 7;
/// A ship, and seven systems which are drawn over it when they are broken.
const PARTS: usize = 8;
const FULL_GAUGE: i32 = 9;
/// Which system each picture shows.
const PARTS_OF_PLAYER: [usize; PARTS - 1] = [
    system::GUN,
    system::SHIELD,
    system::ENGINE,
    system::GYRO,
    system::LIFE,
    system::COMPUTER,
    system::RADAR,
];
/// The largest value of what a planet is like.
const SCALE: usize = 17;
/// A planet this large would have a radius of 40 pixels.
const LARGEST_PLANET: f32 = 3700.0;
const MERIDIANS: i32 = 6;
/// Where the shafts and shops are, after their name.
const WORKS_LEFT: usize = 36;
const WORKS_STEP: isize = 5;
/// Pictures of things are squares.
const GOODS_SIZE: usize = 128;
/// What the pictures of things show, in their order.
const PICTURED: [usize; ITEMS] =
    [6, 7, 8, 9, 10, 11, 12, 24, 21, 15, 18, 20, 16, 17, 19, 23, 13, 14, 22, 0, 2, 3, 4, 5, 1, 25];

/// Names of pictures, their place and that of the gauge on them.
struct Look {
    first: &'static str,
    place: [i32; 2],
    gauge: [i32; 2],
}

const fn look(first: &'static str, place: [i32; 2], gauge: [i32; 2]) -> Look {
    Look { first, place, gauge }
}

/// In the order of the classes, then the ship of the player.
const LOOKS: [Look; 16] = [
    look("100", [10, 12], [69, 18]),
    look("200", [2, 9], [89, 19]),
    look("300", [2, 8], [80, 22]),
    look("700", [0, 15], [19, -2]),
    look("M01", [0, 15], [86, 17]),
    look("X01", [3, 30], [27, -19]),
    look("P01", [10, 7], [48, 14]),
    look("400", [0, 8], [50, 73]),
    look("500", [1, 15], [50, 49]),
    look("600", [3, 10], [77, 4]),
    look("408", [3, 5], [76, 26]),
    look("800", [-3, 10], [94, 30]),
    look("808", [12, 10], [28, 73]),
    look("816", [2, 10], [82, 20]),
    look("824", [12, 6], [67, 30]),
    look("900", [10, 5], [48, 14]),
];
const OWN: usize = LOOKS.len() - 1;

pub struct Screens {
    backs: [Sprite; 2],
    /// For each display, dark and lit.
    lamps: [[Sprite; 2]; 2],
    ships: Vec<Vec<Sprite>>,
    gauge: Vec<Sprite>,
    scanners: [Sprite; 2],
    /// What a planet is like, for each display.
    columns: [Vec<Sprite>; 2],
    panel: Panel,
}

struct Panel {
    back: Sprite,
    repair: Sprite,
    energy: Sprite,
    unit: Sprite,
    /// Good, worn, failing.
    states: [Sprite; 3],
}

/// The pictures of a ship follow each other: `DAMEN100` to `DAMEN107`.
fn ship(archive: &Archive, letter: char, first: &str) -> Result<Vec<Sprite>> {
    let number = first.trim_start_matches(|letter: char| letter.is_ascii_alphabetic());
    let group = &first[..first.len() - number.len()];
    let (start, digits) = (number.parse::<usize>()?, number.len());
    (start..start + PARTS)
        .map(|i| sprite(archive, &format!("DAME{letter}{group}{i:0digits$}.NGB")))
        .collect()
}

impl Screens {
    pub fn open(archive: &Archive, is_russian: bool) -> Result<Self> {
        let picture = |name: &str| sprite(archive, &format!("{name}.NGB"));
        let letter = if is_russian { 'R' } else { 'N' };
        let columns = |first: usize| {
            (first..first + 4).map(|i| picture(&format!("LDELEM{i:02}"))).collect::<Result<_>>()
        };
        Ok(Self {
            backs: [picture("DISP1")?, picture("DISP2")?],
            ships: LOOKS
                .iter()
                .map(|look| ship(archive, letter, look.first))
                .collect::<Result<_>>()?,
            lamps: [
                [picture("KABEX6")?, picture("KABEX8")?],
                [picture("KABEX7")?, picture("KABEX9")?],
            ],
            gauge: (0..=FULL_GAUGE)
                .map(|i| picture(&format!("DEFEN{i:02}")))
                .collect::<Result<_>>()?,
            scanners: if is_russian {
                [picture("LDELER01")?, picture("LDELER02")?]
            } else {
                [picture("LDELEM01")?, picture("LDELEM02")?]
            },
            columns: [columns(3)?, columns(7)?],
            panel: Panel {
                back: picture(if is_russian { "UPPANR01" } else { "UPPAN01" })?,
                repair: picture("UPPAN02")?,
                energy: picture("UPPAN03")?,
                unit: picture("UPPAN04")?,
                states: [picture("UPPAN06")?, picture("UPPAN07")?, picture("UPPAN08")?],
            },
        })
    }

    /// The lamp of the display that keys are about is lit.
    pub fn lamps(&self, frame: &mut Frame, palette: &Palette, active: Side) {
        for side in Side::BOTH {
            let lamp = &self.lamps[side as usize][usize::from(side == active)];
            paint(frame, lamp, palette);
        }
    }

    pub fn back(&self, frame: &mut Frame, palette: &Palette, side: Side) {
        paint(frame, &self.backs[side as usize], palette);
    }

    /// Whether a place is on the glass of a display.
    pub fn covers(&self, side: Side, [x, y]: [usize; 2]) -> bool {
        let back = &self.backs[side as usize];
        let corner = [back.left, back.top].map(|edge| usize::try_from(edge).unwrap_or(0));
        let (x, y) = (x.wrapping_sub(corner[0]), y.wrapping_sub(corner[1]));
        x < back.width && y < back.height && back.pixels[y * back.width + x].is_some()
    }

    pub fn own_ship(&self, frame: &mut Frame, palette: &Palette, player: &Player, side: Side) {
        let is_broken = |part: usize| player.systems[PARTS_OF_PLAYER[part]] <= FAILING;
        self.ship(frame, palette, OWN, [side.left(), TOP], player.shield, is_broken);
    }

    pub fn other_ship(&self, frame: &mut Frame, palette: &Palette, ship: &Ship, side: Side) {
        // The reactor has no picture.
        let is_broken = |part: usize| ship.damage & 2 << part != 0;
        let corner = [side.left(), TOP - RAISED];
        self.ship(frame, palette, ship.class, corner, ship.hull, is_broken);
    }

    fn ship(
        &self,
        frame: &mut Frame,
        palette: &Palette,
        look: usize,
        corner: [usize; 2],
        strength: i32,
        is_broken: impl Fn(usize) -> bool,
    ) {
        let (parts, look) = (&self.ships[look], &LOOKS[look]);
        let from = |corner: [usize; 2], offset: [i32; 2]| {
            [0, 1].map(|i| corner[i].saturating_add_signed(offset[i] as isize))
        };
        let place = from(corner, look.place);
        paint_at(frame, &parts[0], place, palette);
        let step = usize::try_from((strength / 4).clamp(0, FULL_GAUGE)).unwrap_or(0);
        paint_at(frame, &self.gauge[step], from(place, look.gauge), palette);
        for (part, picture) in parts[1..].iter().enumerate() {
            if is_broken(part) {
                paint_at(frame, picture, place, palette);
            }
        }
    }

    /// What a planet is like, and its size.
    pub fn planet(&self, frame: &mut Frame, palette: &Palette, planet: &Planet, side: Side) {
        let (corner, columns) = match side {
            Side::Left => ([22, 344], [33, 50, 67, 85]),
            Side::Right => ([458, 344], [469, 486, 503, 521]),
        };
        paint_at(frame, &self.scanners[side as usize], corner, palette);
        let values = [planet.temperature, planet.pressure, planet.organic, planet.minerals];
        for ((column, value), x) in self.columns[side as usize].iter().zip(values).zip(columns) {
            for i in 0..usize::from(value).min(SCALE) {
                paint_at(frame, column, [x, TOP + 61 - 2 * i], palette);
            }
        }
        let radius = (planet.radius / LARGEST_PLANET * 40.0) as i32 / MERIDIANS * MERIDIANS;
        globe(frame, [(side.left() + 111) as f64, 360.0], radius.min(36));
        for (line, count) in [(7, planet.mine), (8, planet.plant)] {
            let left = line_start(side, line) + WORKS_LEFT;
            let top = TOP + line * LINE + 4;
            row(frame, palette, &self.panel.states[1], [left, top], count.into(), WORKS_STEP);
        }
    }

    pub fn panel(&self, frame: &mut Frame, palette: &Palette, player: &Player) {
        let panel = &self.panel;
        paint(frame, &panel.back, palette);
        paint_at(frame, &panel.repair, [161, 28], palette);
        let shares = player.shares.0.map(i32::from);
        let [shield, gun, radar, engine] = shares;
        let sum = shares.iter().sum::<i32>().max(1);
        // Towards the names of what gets the energy.
        let aside = (gun + radar - shield - engine) * 12 / sum;
        let down = (radar + engine - shield - gun) * 8 / sum;
        let place = [472_usize, 28].into_iter().zip([aside, down]);
        let place: Vec<_> = place.map(|(at, by)| at.saturating_add_signed(by as isize)).collect();
        paint_at(frame, &panel.energy, [place[0], place[1]], palette);
        let [_, _, radar, engine] = player.energy();
        for (value, [x, y], step) in [
            (player.shield, [457, 21], -4),
            (player.charge, [495, 21], 4),
            (engine, [457, 40], -4),
            (radar, [495, 40], 4),
        ] {
            row(frame, palette, &panel.unit, [x, y], value * 33 / 41, step);
        }
        let shown = [
            system::SHIELD,
            system::GUN,
            system::RADAR,
            system::ENGINE,
            system::LIFE,
            system::HULL,
        ];
        for (i, system) in shown.into_iter().enumerate() {
            let value = player.systems[system];
            row(frame, palette, panel.state(value), [275, 14 + i * 7], value, -4);
        }
        // Drones in the hold are whole: their hull and eight systems.
        for (i, class) in player.drones_held().take(MAX_DRONES as usize).enumerate() {
            let value = class.hull + 8;
            row(frame, palette, panel.state(value), [55, 14 + i * 7], value.min(21), 4);
        }
    }
}

impl Panel {
    fn state(&self, value: i32) -> &Sprite {
        &self.states[match value {
            10.. => 0,
            5..=9 => 1,
            _ => 2,
        }]
    }
}

/// The same picture again and again, to one side.
fn row(
    frame: &mut Frame,
    palette: &Palette,
    unit: &Sprite,
    [x, y]: [usize; 2],
    count: i32,
    step: isize,
) {
    for i in 0..isize::try_from(count).unwrap_or(0) {
        paint_at(frame, unit, [x.saturating_add_signed(step * i + 1), y], palette);
    }
}

/// Circles through the poles, and circles around the axis lying down.
fn globe(frame: &mut Frame, [x, y]: [f64; 2], radius: i32) {
    for narrow in (0..=radius).step_by(MERIDIANS as usize) {
        for step in 0..180 {
            let (sin, cos) = (f64::from(step) * 2.0).to_radians().sin_cos();
            let (wide, narrow) = (f64::from(radius), f64::from(narrow));
            dot(frame, [x + narrow * cos, y + wide * sin], GREEN);
            dot(frame, [x + wide * cos, y + narrow * sin], GREEN);
        }
    }
}

/// One of the two displays.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub const BOTH: [Self; 2] = [Self::Left, Self::Right];

    pub fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// Where the mouse belongs to the display: left, top, right and bottom.
    pub fn area(self) -> [usize; 4] {
        match self {
            Self::Left => [6, 311, 193, 460],
            Self::Right => [451, 311, 636, 460],
        }
    }

    pub fn holds(self, [x, y]: [usize; 2]) -> bool {
        let [left, top, right, bottom] = self.area();
        (left..=right).contains(&x) && (top..=bottom).contains(&y)
    }

    /// Where pictures begin.
    fn left(self) -> usize {
        match self {
            Self::Left => LEFT,
            Self::Right => RIGHT + INDENT,
        }
    }

    pub fn middle(self) -> [usize; 2] {
        [self.left() + 70, TOP + 65]
    }
}

/// Pictures of what is aboard: 13 files, with two things side by side in each.
pub struct Goods {
    pictures: Vec<Sprite>,
}

impl Goods {
    pub fn open(archive: &Archive) -> Result<Self> {
        let mut pictures: Vec<Option<Sprite>> = vec![None; ITEMS];
        for (i, item) in PICTURED.into_iter().enumerate() {
            let name = format!("INVENT{:02}.DIB", i / 2 + 1);
            let entry = archive.find(&name).with_context(|| format!("no picture {name}"))?;
            let image = image::parse_bitmap(&archive.read(entry)?).with_context(|| name.clone())?;
            ensure!(image.width == 2 * GOODS_SIZE, "{name} has the wrong size");
            let rows = image.pixels.chunks_exact(image.width);
            let half = |row: &[u8]| row[i % 2 * GOODS_SIZE..][..GOODS_SIZE].to_vec();
            let pixels: Vec<_> =
                rows.flat_map(half).map(|color| (color != 0).then_some(color)).collect();
            let height = pixels.len() / GOODS_SIZE;
            pictures[item] = Some(Sprite { left: 0, top: 0, width: GOODS_SIZE, height, pixels });
        }
        let pictures = pictures.into_iter().collect::<Option<_>>().context("a thing twice")?;
        Ok(Self { pictures })
    }

    pub fn draw(
        &self,
        frame: &mut Frame,
        palette: &Palette,
        font: &Font,
        player: &Player,
        item: usize,
        side: Side,
    ) {
        paint_at(frame, &self.pictures[item], [side.left() + 10, TOP - 13], palette);
        say(frame, font, side, 0, YELLOW, ITEM_LIST[item].name);
        let count = format!("{:02}", player.items[item]);
        let left = if side == Side::Left { LEFT } else { RIGHT };
        text(frame, font, [left + 150 - 6 * count.len(), TOP], YELLOW, &count);
    }
}

/// The left display leans to the left, the right one to the right.
fn line_start(side: Side, line: usize) -> usize {
    if side == Side::Left { LEFT - line } else { RIGHT + line }
}

/// Text on a display.
pub fn say(frame: &mut Frame, font: &Font, side: Side, line: usize, color: u32, words: &str) {
    text(frame, font, [line_start(side, line), TOP + line * LINE], color, words);
}

/// What a click on the last line does, at both of its ends.
pub fn button(frame: &mut Frame, font: &Font, side: Side, words: &str) {
    let line = LINES - 1;
    let left = line_start(side, line);
    for x in [left + 6, left + 150 - width(font, words)] {
        text(frame, font, [x, TOP + line * LINE], YELLOW, words);
    }
}

/// Below a ship, whose picture reaches down to the last line.
pub fn caption(frame: &mut Frame, font: &Font, side: Side, color: u32, words: &str) {
    let left = if side == Side::Left { LEFT + 1 - LINES } else { RIGHT + LINES - 1 };
    text(frame, font, [left, TOP + (LINES - 1) * LINE + 6], color, words);
}
