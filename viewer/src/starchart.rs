//! The map of stars on a display of the cockpit, where the player chooses the
//! next one. From `40eca0`, `40f640` and `4098a0` in `PARKAN.EXE`.

use crate::display::{self, Side};
use crate::hud::{GREEN, SCREEN, WHITE, paint, paint_at, sprite, text, width};
use crate::library::open_archive;
use crate::render::Frame;
use anyhow::Result;
use parkan_formats::font::Font;
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use parkan_space::campaign::{Campaign, LARGE_JUMPER, SMALL_JUMPER};
use parkan_space::flight::{BodyKind, Target};
use parkan_space::galaxy::PARKAN;
use parkan_space::names;
use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

/// `STARMA0` and so on: six sectors in four sizes, the largest first. Those
/// of whole sectors and groups follow in the same order.
const SECTORS: usize = 6;
const SIZES: usize = 4;
const GROUPS: usize = 24;
const WHOLE_SECTORS: usize = 56;
/// Rings for all sizes: around the star where one is, and the chosen one.
const HERE: usize = 48;
const CHOSEN: usize = 52;
/// Planets in two sizes, and the ring around the chosen one.
const PLANETS: usize = 80;
const CHOSEN_PLANET: usize = 82;
/// The player's ship blinks.
const SHIP: usize = 84;
const BLINKS: u64 = 3;
const PICTURES: usize = 88;
/// The middle of a picture, and how far from it the mouse may be.
const MIDDLE: usize = 7;
/// Half of the map in pixels.
const HALF: f64 = 50.0;
/// How far from its middle each map reaches, in its own units.
const REACHES: [f64; 3] = [3000.0, 960.0, 320.0];
/// The least for planets, whose places have another unit.
const SMALLEST_SYSTEM: f64 = 520.0;
const PLANET_UNIT: f64 = 1000.0;
/// How much what is far away is higher on the display.
const TILT: f64 = 20.0;
const TILT_OF_PLANETS: f64 = 36.0;
/// The map turns by so much in a tick.
const TURN: f64 = 5.0;
/// Lines about a star that are left for things to be found there.
const FINDS: usize = 2;
/// How long a picture of the flash is seen.
const FLASH_STEP: f32 = 0.08;
const FLASHES: usize = 10;

/// From `STARMAP.LIB`.
pub struct Stars {
    /// For each display.
    backs: [Sprite; 2],
    /// Where sectors and stars are, seen from aside.
    planes: [Sprite; 2],
    /// The buttons for the level, for each display.
    arrows: [[Sprite; 2]; 2],
    marks: Vec<Sprite>,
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
        let button = |name: &str| sprite(&archive, &format!("NAVD{name}.NGB"));
        Ok(Self {
            backs: [button("020")?, button("021")?],
            planes: [button("010")?, button("011")?],
            arrows: [[button("060")?, button("062")?], [button("061")?, button("063")?]],
            marks: (0..PICTURES).map(star).collect::<Result<_>>()?,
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

/// What one place on the map stands for, from the whole down.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Level {
    Sectors,
    Groups,
    Stars,
    Planets,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mark {
    /// Also stands for its group or sector if it is the first there.
    System(usize),
    /// In the flight.
    Body(usize),
    Parkan,
}

/// Something on the map: where it is from the middle of the display, and how
/// far away.
#[derive(Clone, Copy, Debug)]
struct Dot {
    mark: Mark,
    at: [f64; 2],
    depth: f64,
}

/// Where the map turns, as one sees it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// What the player does with the map.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MapOrder {
    Turn(Way),
    Pick,
    /// To a map of more, or of less.
    Widen,
    Narrow,
    Jump,
}

pub struct Chart {
    level: Level,
    /// The chosen system. Its group and sector are the chosen ones.
    pub star: usize,
    /// Where the axes of the map are now.
    axes: [[f64; 3]; 3],
    /// As long as the button of the mouse is held.
    turning: Option<Way>,
}

impl Chart {
    pub fn new(campaign: &Campaign) -> Self {
        Self {
            level: if has_jumper(campaign) { Level::Stars } else { Level::Planets },
            star: campaign.flight.system,
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            turning: None,
        }
    }

    /// Whether planets are shown instead of stars.
    pub fn is_near(&self) -> bool {
        self.level == Level::Planets
    }

    /// Returns whether there is such a map.
    pub fn widen(&mut self, campaign: &Campaign) -> bool {
        self.level = match self.level {
            _ if !has_jumper(campaign) => return false,
            Level::Planets => Level::Stars,
            Level::Stars => Level::Groups,
            Level::Groups => Level::Sectors,
            Level::Sectors => return false,
        };
        true
    }

    /// Planets are known only here.
    pub fn narrow(&mut self, campaign: &Campaign) -> bool {
        self.level = match self.level {
            Level::Sectors => Level::Groups,
            Level::Groups => Level::Stars,
            Level::Stars if self.star == campaign.flight.system => Level::Planets,
            Level::Stars | Level::Planets => return false,
        };
        true
    }

    pub fn start(&mut self, way: Way) {
        self.turning = Some(way);
    }

    pub fn stop(&mut self) {
        self.turning = None;
    }

    /// Lets a tick pass.
    pub fn advance(&mut self) {
        let Some(way) = self.turning else { return };
        let (sin, cos) = TURN.to_radians().sin_cos();
        let (axis, sin) = match way {
            Way::Left => (0, sin),
            Way::Right => (0, -sin),
            Way::Up => (1, sin),
            Way::Down => (1, -sin),
        };
        for point in &mut self.axes {
            let (aside, depth) = (point[axis], point[2]);
            (point[axis], point[2]) = (aside * cos + depth * sin, depth * cos - aside * sin);
        }
    }

    /// The systems of the map; one of them stands for each group or sector.
    fn systems<'a>(&'a self, campaign: &'a Campaign) -> impl Iterator<Item = usize> + 'a {
        let systems = &campaign.map.systems;
        let known = systems.len() - campaign.map.hidden;
        let sees_all = campaign.flight.player.items[LARGE_JUMPER] > 0;
        let chosen = &systems[self.star];
        let is_shown = move |i: usize| {
            let system = &systems[i];
            let is_first = i == 0
                || systems[i - 1].sector != system.sector
                || self.level == Level::Groups && systems[i - 1].group != system.group;
            match self.level {
                Level::Sectors => is_first,
                Level::Groups => is_first && system.sector == chosen.sector,
                Level::Stars => (system.sector, system.group) == (chosen.sector, chosen.group),
                Level::Planets => false,
            }
        };
        (0..systems.len()).filter(move |&i| is_shown(i)).filter(move |&i| {
            i < known || sees_all || i == campaign.flight.system || campaign.can_jump(i).is_ok()
        })
    }

    /// The systems that belong to a place on the map.
    fn members(&self, campaign: &Campaign, star: usize) -> Range<usize> {
        let systems = &campaign.map.systems;
        let is_same = |i: &usize| {
            let (one, other) = (&systems[*i], &systems[star]);
            match self.level {
                Level::Sectors => one.sector == other.sector,
                Level::Groups => (one.sector, one.group) == (other.sector, other.group),
                Level::Stars | Level::Planets => *i == star,
            }
        };
        let first = (0..=star).rev().take_while(is_same).last().unwrap_or(star);
        let count = (star..systems.len()).take_while(is_same).count();
        first..star + count
    }

    /// Everything on the map, the farthest first.
    fn dots(&self, campaign: &Campaign) -> Vec<Dot> {
        let mut places: Vec<_> = if self.is_near() {
            let place = |place: [f64; 3]| place.map(|side| side / PLANET_UNIT);
            let bodies = campaign.flight.bodies.iter().enumerate();
            let bodies = bodies.filter(|(_, b)| !matches!(b.kind, BodyKind::Satellite(_)));
            let bodies = bodies.map(|(i, body)| (Mark::Body(i), place(body.position)));
            bodies.chain([(Mark::Parkan, place(campaign.flight.player.position))]).collect()
        } else {
            let place = |i: usize| campaign.map.systems[i].position.map(f64::from);
            self.systems(campaign).map(|i| (Mark::System(i), place(i))).collect()
        };
        let reach = match self.level {
            Level::Planets => {
                let bodies = places.iter().filter(|(mark, _)| *mark != Mark::Parkan);
                bodies.map(|(_, [x, _, z])| x.hypot(*z)).fold(SMALLEST_SYSTEM, f64::max)
            }
            level => {
                let bound = |axis: usize| {
                    let sides = places.iter().map(|(_, place)| place[axis]);
                    let low = sides.clone().fold(f64::INFINITY, f64::min);
                    f64::midpoint(low, sides.fold(f64::NEG_INFINITY, f64::max))
                };
                let middle = [0, 1, 2].map(bound);
                for (_, place) in &mut places {
                    *place = [0, 1, 2].map(|axis| place[axis] - middle[axis]);
                }
                REACHES[level as usize]
            }
        };
        let tilt = if self.is_near() { TILT_OF_PLANETS } else { TILT };
        let mut dots: Vec<_> = places
            .into_iter()
            .map(|(mark, place)| {
                let turned = |to: usize| (0..3).map(|i| place[i] * self.axes[i][to]).sum::<f64>();
                let [x, y, z] = [0, 1, 2].map(|to| turned(to) / reach);
                Dot { mark, at: [x * HALF, y * HALF - z * tilt], depth: z }
            })
            .collect();
        dots.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        dots
    }

    /// What is at a place of the screen.
    fn find(&self, campaign: &Campaign, side: Side, mouse: [usize; 2]) -> Option<Mark> {
        let middle = side.middle();
        let away = |dot: &Dot| {
            let away = |axis: usize| middle[axis] as f64 + dot.at[axis] - mouse[axis] as f64;
            let (x, y) = (away(0).abs(), away(1).abs());
            (x.max(y) < MIDDLE as f64).then_some(x.hypot(y))
        };
        let near = self.dots(campaign).into_iter().filter_map(|dot| Some((away(&dot)?, dot.mark)));
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, mark)| mark)
    }

    /// Chooses what is at a place of the screen. Returns whether that is
    /// something.
    pub fn pick(&mut self, campaign: &mut Campaign, side: Side, mouse: [usize; 2]) -> bool {
        match self.find(campaign, side, mouse) {
            // Where one is, the star itself is chosen.
            Some(Mark::System(star)) => {
                let here = campaign.flight.system;
                let is_here = self.members(campaign, star).contains(&here);
                self.star = if is_here { here } else { star };
            }
            Some(Mark::Body(body)) if campaign.flight.bodies[body].kind != BodyKind::Star => {
                campaign.head_for(body);
            }
            _ => return false,
        }
        true
    }

    pub fn draw(
        &self,
        frame: &mut Frame,
        font: &Font,
        (stars, palette): (&Stars, &Palette),
        campaign: &Campaign,
        (side, pointer): (Side, Option<[usize; 2]>),
    ) {
        paint(frame, &stars.backs[side as usize], palette);
        for arrow in &stars.arrows[side as usize] {
            paint(frame, arrow, palette);
        }
        let middle = side.middle();
        let mut has_plane = self.is_near();
        for dot in self.dots(campaign) {
            if !has_plane && dot.depth <= 0.0 {
                paint(frame, &stars.planes[side as usize], palette);
                has_plane = true;
            }
            let at = [0, 1].map(|axis| middle[axis] as f64 + dot.at[axis] - MIDDLE as f64);
            // Where the ship is may be far from all planets.
            let [left, top, right, bottom] = side.area().map(|edge| edge as f64);
            let whole = 2.0 * MIDDLE as f64;
            if at[0] < left || at[1] < top || at[0] > right - whole || at[1] > bottom - whole {
                continue;
            }
            let (picture, ring) = self.pictures(campaign, &dot);
            for picture in [Some(picture), ring].into_iter().flatten() {
                paint_at(frame, &stars.marks[picture], at.map(|side| side as usize), palette);
            }
        }
        if !has_plane {
            paint(frame, &stars.planes[side as usize], palette);
        }
        let named = pointer.filter(|&at| side.holds(at));
        let named = named.and_then(|at| Some((at, self.find(campaign, side, at)?)));
        if let Some(([x, y], mark)) = named {
            let name = self.name(campaign, mark);
            let x = if x < middle[0] { x + 4 } else { x.saturating_sub(width(font, &name)) };
            let x = x.min(SCREEN[0].saturating_sub(width(font, &name)));
            text(frame, font, [x, y.saturating_sub(10)], WHITE, &name);
        }
    }

    /// The picture of something, and the ring around it.
    fn pictures(&self, campaign: &Campaign, dot: &Dot) -> (usize, Option<usize>) {
        let sector = |i: usize| usize::from(campaign.map.systems[i].sector) % SECTORS * SIZES;
        let Mark::System(star) = dot.mark else {
            let size = usize::from(dot.depth > 0.0);
            let is_target = |body| campaign.flight.player.target == Some(Target::Body(body));
            return match dot.mark {
                Mark::Body(body) if campaign.flight.bodies[body].kind != BodyKind::Star => {
                    (PLANETS + size, is_target(body).then_some(CHOSEN_PLANET + size))
                }
                Mark::Parkan => {
                    (SHIP + usize::try_from(campaign.flight.tick / 2 % BLINKS).unwrap_or(0), None)
                }
                _ => (sector(campaign.flight.system) + size, None),
            };
        };
        // The less there is in one place, the smaller it is.
        let (first, sizes) = match self.level {
            Level::Sectors => (WHOLE_SECTORS, [0, 0, 1, 1]),
            Level::Groups => (GROUPS, [0, 1, 1, 2]),
            Level::Stars | Level::Planets => (0, [0, 1, 2, 3]),
        };
        let size = sizes[match dot.depth {
            0.5.. => 3,
            0.0.. => 2,
            -0.5.. => 1,
            _ => 0,
        }];
        let members = self.members(campaign, star);
        let ring = if members.contains(&campaign.flight.system) {
            Some(HERE + size)
        } else {
            members.contains(&self.star).then_some(CHOSEN + size)
        };
        (first + sector(star) + size, ring)
    }

    fn name(&self, campaign: &Campaign, mark: Mark) -> String {
        match mark {
            Mark::System(star) => match self.level {
                Level::Sectors => sector_name(campaign, star).to_owned(),
                Level::Groups => names::group(&campaign.map, star).to_owned(),
                Level::Stars | Level::Planets => names::system(&campaign.map, star),
            },
            Mark::Body(body) => names::body(&campaign.map, &campaign.flight.bodies[body]),
            Mark::Parkan => "PARKAN".to_owned(),
        }
    }

    /// What the other display tells about the chosen place.
    pub fn describe(&self, frame: &mut Frame, font: &Font, campaign: &Campaign, side: Side) {
        for (line, words) in self.information(campaign).iter().enumerate() {
            let color = if line == 0 { WHITE } else { GREEN };
            display::say(frame, font, side, line, color, words);
        }
        if self.may_jump(campaign) {
            display::button(frame, font, side, "JUMP");
        }
    }

    /// Only a star is a place to go to.
    pub fn may_jump(&self, campaign: &Campaign) -> bool {
        self.level == Level::Stars && campaign.can_jump(self.star).is_ok()
    }

    fn information(&self, campaign: &Campaign) -> Vec<String> {
        let (map, star) = (&campaign.map, self.star);
        if matches!(self.level, Level::Stars | Level::Planets) {
            return about_star(campaign, star);
        }
        let systems = &map.systems[self.members(campaign, star)];
        let planets = systems.iter().map(|system| system.planets.len()).sum::<usize>();
        let title = if self.level == Level::Sectors {
            format!("SECTOR: {}", sector_name(campaign, star))
        } else {
            format!("GROUP: {}", names::group(map, star))
        };
        let clans = systems.iter().flat_map(|system| system.clans.iter().copied());
        let mut lines = vec![
            title,
            format!("STARS: {}", systems.len()),
            format!("PLANETS: {planets}"),
            "CLANS:".to_owned(),
        ];
        lines.extend(clan_names(clans));
        lines.truncate(display::LINES);
        lines
    }
}

fn has_jumper(campaign: &Campaign) -> bool {
    let items = &campaign.flight.player.items;
    items[SMALL_JUMPER] > 0 || items[LARGE_JUMPER] > 0
}

fn sector_name(campaign: &Campaign, star: usize) -> &'static str {
    names::SECTORS[usize::from(campaign.map.systems[star].sector) % names::SECTORS.len()]
}

fn clan_names(clans: impl Iterator<Item = u8>) -> impl Iterator<Item = String> {
    let clans: BTreeSet<_> = clans.filter(|&clan| clan < PARKAN).collect();
    clans.into_iter().map(|clan| names::CLAN_NAMES[usize::from(clan)].to_owned())
}

/// Numbers of the planets of which something is true.
fn numbers(planets: impl Iterator<Item = (usize, bool)>) -> String {
    let numbers: Vec<_> =
        planets.filter(|(_, is_one)| *is_one).map(|(i, _)| (i + 1).to_string()).collect();
    if numbers.is_empty() { "-".to_owned() } else { numbers.join(", ") }
}

fn about_star(campaign: &Campaign, star: usize) -> Vec<String> {
    let (map, system) = (&campaign.map, &campaign.map.systems[star]);
    let mut lines = vec![
        format!("STAR: {}", names::system(map, star)),
        format!("PLANETS: {}", system.planets.len()),
        format!("AVAILABLE FUEL: {}", campaign.fuel()),
        format!("REQUIRED FUEL: {}", campaign.jump_cost(star)),
    ];
    let is_known = star == campaign.flight.system || campaign.left[star] > 0;
    if system.planets.is_empty() || !is_known {
        lines.push("INFORMATION IS NOT AVAILABLE".to_owned());
        return lines;
    }
    let planets = || map.planets[system.planets.clone()].iter().enumerate();
    let clans = planets()
        .filter(|(_, planet)| planet.mine_robots > 0 || planet.plant_robots > 0)
        .map(|(_, planet)| planet.clan);
    let clans: Vec<_> = clan_names(clans).take(FINDS).collect();
    if clans.is_empty() {
        lines.push("NO INHABITANTS DETECTED".to_owned());
    } else {
        lines.push("CLANS:".to_owned());
        lines.extend(clans);
    }
    lines.push(format!("MINES: {}", numbers(planets().map(|(i, p)| (i, p.mine > 0)))));
    lines.push(format!("PLANTS: {}", numbers(planets().map(|(i, p)| (i, p.plant > 0)))));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use parkan_space::flight::FUEL;

    fn campaign() -> Campaign {
        let mut campaign = Campaign::new(3, Vec::new());
        campaign.flight.player.items[FUEL] = 100_000;
        campaign
    }

    /// Where on the right display something is.
    fn place(chart: &Chart, campaign: &Campaign, mark: Mark) -> [usize; 2] {
        let dots = chart.dots(campaign);
        let dot = dots.iter().find(|dot| dot.mark == mark).expect("it is on the map");
        let middle = Side::Right.middle();
        [0, 1].map(|axis| (middle[axis] as f64 + dot.at[axis]).round() as usize)
    }

    #[test]
    fn the_map_is_wider_only_with_a_jumper() {
        let mut campaign = campaign();
        let mut chart = Chart::new(&campaign);
        assert!(chart.is_near() && !chart.widen(&campaign));
        campaign.flight.player.items[SMALL_JUMPER] = 1;
        assert!((0..3).all(|_| chart.widen(&campaign)) && !chart.widen(&campaign));
        assert_eq!(chart.systems(&campaign).count(), 5, "the red sector is a secret");
        campaign.flight.player.items[LARGE_JUMPER] = 1;
        assert_eq!(chart.systems(&campaign).count(), 6);
        assert!((0..3).all(|_| chart.narrow(&campaign)) && !chart.narrow(&campaign));
        chart.widen(&campaign);
        chart.star += 1;
        assert!(!chart.narrow(&campaign), "its planets are not known");
    }

    #[test]
    fn all_stars_are_reached_from_sector_to_group_to_star() {
        let mut campaign = campaign();
        campaign.flight.player.items[LARGE_JUMPER] = 1;
        let mut found = BTreeSet::new();
        let mut chart = Chart::new(&campaign);
        chart.widen(&campaign);
        chart.widen(&campaign);
        for sector in chart.systems(&campaign).collect::<Vec<_>>() {
            (chart.level, chart.star) = (Level::Groups, sector);
            for group in chart.systems(&campaign).collect::<Vec<_>>() {
                (chart.level, chart.star) = (Level::Stars, group);
                found.extend(chart.systems(&campaign));
                chart.level = Level::Groups;
            }
        }
        assert_eq!(found.len(), campaign.map.systems.len());
    }

    #[test]
    fn a_click_chooses_a_star() {
        let mut campaign = campaign();
        campaign.flight.player.items[SMALL_JUMPER] = 1;
        let mut chart = Chart::new(&campaign);
        assert!(!chart.may_jump(&campaign), "it is here");
        let here = campaign.flight.system;
        let other = chart.systems(&campaign).find(|&star| star != here).unwrap();
        let at = place(&chart, &campaign, Mark::System(other));
        assert!(chart.pick(&mut campaign, Side::Right, at));
        assert_eq!(chart.star, other);
        assert!(chart.may_jump(&campaign));
        assert!(!chart.pick(&mut campaign, Side::Left, at), "that is the other display");
        // The sector where one is has the star itself.
        (0..2).for_each(|_| assert!(chart.widen(&campaign)));
        let first = chart.members(&campaign, here).start;
        let at = place(&chart, &campaign, Mark::System(first));
        assert!(chart.pick(&mut campaign, Side::Right, at));
        assert_eq!(chart.star, here);
        assert!(!chart.may_jump(&campaign));
    }

    #[test]
    fn a_click_chooses_a_planet() {
        let mut campaign = campaign();
        let mut chart = Chart::new(&campaign);
        let is_planet = |i: &usize| matches!(campaign.flight.bodies[*i].kind, BodyKind::Planet(_));
        let planet = (0..campaign.flight.bodies.len()).rfind(is_planet).unwrap();
        let at = place(&chart, &campaign, Mark::Body(planet));
        // The ship may be before it.
        campaign.flight.player.position = [0.0; 3];
        assert!(chart.pick(&mut campaign, Side::Right, at));
        assert_eq!(campaign.flight.player.target, Some(Target::Body(planet)));
    }

    #[test]
    fn the_map_turns_while_the_button_is_held() {
        let campaign = campaign();
        let mut chart = Chart::new(&campaign);
        let near = |chart: &Chart| *chart.dots(&campaign).last().unwrap();
        let before = near(&chart);
        chart.start(Way::Left);
        chart.advance();
        let after = chart.dots(&campaign).into_iter().find(|dot| dot.mark == before.mark).unwrap();
        assert!(after.at[0] < before.at[0], "{before:?} {after:?}");
        (1..72).for_each(|_| chart.advance());
        let around = near(&chart);
        assert!((0..2).all(|i| (around.at[i] - before.at[i]).abs() < 0.01), "{around:?}");
        chart.stop();
        chart.advance();
        assert!((near(&chart).at[0] - around.at[0]).abs() < f64::EPSILON);
    }
}
