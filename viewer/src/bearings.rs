//! Where things are: strips along the window for the marked ship, the star
//! and the marked planet, and a ring in its middle with an arrow to the
//! target. From `425cc0` and `431bb0` in `PARKAN.EXE`.

use crate::hud::{dot, fill, glow_at, paint_at, sprite};
use crate::render::Frame;
use anyhow::Result;
use parkan_formats::archive::Archive;
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use parkan_space::flight::{BodyKind, Flight, Target};
use parkan_space::vector::{Vector, subtract};
use std::f64::consts::TAU;

/// The middle of the window.
pub const MIDDLE: [f64; 2] = [320.0, 210.0];
const RING: [usize; 2] = [272, 171];
/// Pictures of arrows are for a window that is lower by this.
const RAISED: usize = 30;
const ARROWS: usize = 32;
/// Those so near to the middle need no arrow.
const NEAR: f64 = 60.0;
/// The ring is lit when the gun would hit.
const HIT: f64 = 15.0;
const MARKS: usize = 41;
const MARK: usize = 4;

/// Where a strip is, and its colors: dark, and the first of those that fade.
struct Look {
    icon: (&'static str, [usize; 2]),
    /// The left end of the lying strip.
    lying: usize,
    /// The place of the standing strip and its lower end.
    standing: [usize; 2],
    colors: [u8; 2],
}

const LYING_TOP: usize = 75;
const LOOKS: [Look; 3] = [
    Look { icon: ("PICT01", [39, 71]), lying: 53, standing: [43, 252], colors: [165, 174] },
    Look { icon: ("PICT02", [228, 71]), lying: 244, standing: [614, 290], colors: [16, 27] },
    Look { icon: ("PICT03", [588, 73]), lying: 417, standing: [594, 252], colors: [41, 55] },
];

/// Marks from the left to the right and from below: behind, beside, ahead,
/// beside, behind.
type Strip = [[u8; MARKS]; 2];

pub struct Bearings {
    icons: Vec<Sprite>,
    /// Dark, and lit.
    ring: [Sprite; 2],
    /// The gun and the missile are ready.
    ready: [Sprite; 2],
    arrows: Vec<Sprite>,
    aim: Sprite,
    strips: [Strip; 3],
    /// The last ship and the last planet that were chosen, in this system.
    marked: [Option<Target>; 2],
    system: Option<usize>,
}

impl Bearings {
    pub fn open(archive: &Archive) -> Result<Self> {
        let picture = |name: &str| sprite(archive, &format!("{name}.NGB"));
        Ok(Self {
            icons: LOOKS.iter().map(|look| picture(look.icon.0)).collect::<Result<_>>()?,
            ring: [picture("CROSS01")?, picture("CROSS04")?],
            ready: [picture("CROSS02")?, picture("CROSS03")?],
            arrows: (0..ARROWS)
                .map(|i| picture(&format!("CROSS{:02}", i + 5)))
                .collect::<Result<_>>()?,
            aim: picture("PICT3A")?,
            strips: LOOKS.map(|look| [[look.colors[0]; MARKS]; 2]),
            marked: [None; 2],
            system: None,
        })
    }

    /// Looks where everything is, once in each tick. What was lit fades.
    pub fn follow(&mut self, flight: &Flight) {
        if self.system != Some(flight.system) {
            (self.system, self.marked) = (Some(flight.system), [None; 2]);
        }
        match flight.player.target {
            Some(target @ Target::Ship(_)) => self.marked[0] = Some(target),
            Some(target @ Target::Body(_)) => self.marked[1] = Some(target),
            _ => {}
        }
        let star = flight.bodies.iter().find(|body| body.kind == BodyKind::Star);
        let [ship, planet] = self.marked.map(|target| target.and_then(|t| flight.place(t)));
        let places = [ship, star.map(|star| star.position), planet];
        for ((strip, look), place) in self.strips.iter_mut().zip(&LOOKS).zip(places) {
            let [dark, bright] = look.colors;
            for mark in strip.iter_mut().flatten() {
                *mark = mark.saturating_sub(1).max(dark);
            }
            if let Some(place) = place {
                let player = &flight.player;
                let marks = marks(player.frame.see(subtract(place, player.position)));
                for (row, mark) in strip.iter_mut().zip(marks) {
                    row[mark] = bright;
                }
            }
        }
    }

    pub fn strips(&self, frame: &mut Frame, palette: &Palette) {
        for ((strip, look), icon) in self.strips.iter().zip(&LOOKS).zip(&self.icons) {
            paint_at(frame, icon, look.icon.1, palette);
            let [lying, standing] = strip;
            for (i, &color) in lying.iter().enumerate() {
                let corner = [look.lying + MARK * (i + 1), LYING_TOP];
                // They point away from the middle.
                arrow(frame, palette, color, i, |along, across| {
                    [corner[0] + 2 - along, corner[1] + across]
                });
            }
            for (i, &color) in standing.iter().enumerate() {
                let [left, bottom] = look.standing;
                let top = bottom - MARK * (i + 1);
                // And these to the middle.
                arrow(frame, palette, color, i, |along, across| [left + across, top + 2 - along]);
            }
        }
    }

    /// `aim` is where to shoot, and `target` where the target is seen, both
    /// from the middle. `way` leads to a target outside of the window.
    pub fn ring(
        &self,
        frame: &mut Frame,
        palette: &Palette,
        flight: &Flight,
        aim: Option<[f64; 2]>,
        way: Option<[f64; 2]>,
    ) {
        let is_hit = aim.is_some_and(|aim| aim.iter().all(|side| side.abs() < HIT));
        glow_at(frame, &self.ring[usize::from(is_hit)], RING, palette);
        if let Some(way) = way.filter(|way| aim.is_none() && way[0].hypot(way[1]) >= NEAR) {
            let arrow = &self.arrows[direction(way)];
            let [left, top] =
                [arrow.left, arrow.top].map(|side| usize::try_from(side).unwrap_or(0));
            glow_at(frame, arrow, [left, top.saturating_sub(RAISED)], palette);
        }
        let player = &flight.player;
        let ready = [player.can_shoot(flight.tick), player.can_launch(flight.tick)];
        for (picture, _) in self.ready.iter().zip(ready).filter(|(_, is_ready)| *is_ready) {
            crate::hud::paint(frame, picture, palette);
        }
        if let Some(aim) = aim {
            let place = [0, 1].map(|i| (MIDDLE[i] + aim[i] - 6.0).max(0.0) as usize);
            paint_at(frame, &self.aim, place, palette);
        }
    }
}

/// The marks for something in the view: to the right, down, ahead.
fn marks([right, down, ahead]: Vector) -> [usize; 2] {
    [right, -down].map(|side| {
        let around = side.atan2(ahead) / TAU + 0.5;
        ((around * MARKS as f64) as usize).min(MARKS - 1)
    })
}

/// Which arrow points there; the first one is up, and they go clockwise.
fn direction([right, down]: [f64; 2]) -> usize {
    let around = (right.atan2(-down) / TAU).rem_euclid(1.0);
    ((around * ARROWS as f64) as usize).min(ARROWS - 1)
}

/// A mark of a strip: a point, three and five dots, or a block in the middle.
/// `place` takes how far a dot is along the strip and across it.
fn arrow(
    frame: &mut Frame,
    palette: &Palette,
    color: u8,
    number: usize,
    place: impl Fn(usize, usize) -> [usize; 2],
) {
    let [r, g, b] = palette.color(color);
    let color = u32::from_be_bytes([0, r, g, b]);
    for (i, along) in (0..3).flat_map(|i| (0..3).map(move |along| (i, along))) {
        // Half as wide as the arrow is here.
        let half = match number.cmp(&(MARKS / 2)) {
            std::cmp::Ordering::Less => 2 - along,
            std::cmp::Ordering::Equal => 1,
            std::cmp::Ordering::Greater => along,
        };
        if i <= half {
            fill(frame, place(along, 2 - i), color);
            fill(frame, place(along, 2 + i), color);
        }
    }
}

/// A box around something, by its middle in the window and half its size.
pub fn outline(frame: &mut Frame, [x, y]: [f64; 2], half: f64, color: u32) {
    let half = half.round() as i32;
    for i in (-half..=half).map(f64::from) {
        let half = f64::from(half);
        for (aside, down) in [(i, -half), (i, half), (-half, i), (half, i)] {
            let at = [MIDDLE[0] + x + aside, MIDDLE[1] + y + down];
            // The panel and the displays are drawn over the rest.
            dot(frame, at, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_show_all_directions() {
        assert_eq!(marks([0.0, 0.0, 5.0]), [20, 20], "ahead");
        assert_eq!(marks([5.0, 0.0, 0.0])[0], 30, "to the right");
        assert_eq!(marks([-5.0, 0.0, 0.0])[0], 10, "to the left");
        assert_eq!(marks([0.0, -5.0, 0.0])[1], 30, "above");
        assert_eq!(marks([0.0, 0.0, -5.0])[0], 40, "behind");
        assert_eq!(marks([-0.01, 0.0, -5.0])[0], 0, "behind, a bit to the left");
        assert!(marks([0.0; 3]).iter().all(|&mark| mark < MARKS));
    }

    #[test]
    fn arrows_go_around() {
        let ways = [[0.0, -9.0], [9.0, 0.0], [0.0, 9.0], [-9.0, 0.0]];
        assert_eq!(ways.map(direction), [0, 8, 16, 24]);
        assert_eq!(direction([-0.01, -9.0]), 31);
    }
}
