//! The view through a spyglass, from `1002d402`, `1001ae20` and `1000fcd0` in
//! `WALK3D.DLL`.

use crate::hud::{GREEN, SCREEN, WHITE, area, text, width};
use crate::render::Frame;
use parkan_formats::font::Font;

/// How many radians are seen from the left to the right.
const WHOLE: f32 = std::f32::consts::FRAC_PI_2;
const LEAST: f32 = 0.4;
/// How much less in each step, and how much more afterwards.
const NARROWER: f32 = 0.15;
const WIDER: f32 = 0.3;
/// How long a step takes, which is a guess.
const STEP: f32 = 1.0 / 15.0;
/// The frame grows for so many steps, and leaves out this part of the screen.
const GROWTH: usize = 10;
const EDGE: f32 = 0.05;
const DARK: u32 = 0x0018_201c;
/// The size of what the label is on.
const LABEL: [usize; 2] = [38, 15];

/// How near things seem.
#[derive(Clone, Copy)]
pub struct Spyglass {
    angle: f32,
    clock: f32,
    /// Steps since it is used.
    age: usize,
    is_used: bool,
}

impl Default for Spyglass {
    fn default() -> Self {
        Self { angle: WHOLE, clock: 0.0, age: 0, is_used: false }
    }
}

impl Spyglass {
    /// Whoever walks cannot begin to look through it.
    pub fn advance(&mut self, is_wanted: bool, walks: bool, seconds: f32) {
        self.is_used = is_wanted && (self.is_used || !walks);
        if !self.is_used {
            self.age = 0;
        }
        self.clock += seconds;
        while self.clock >= STEP {
            self.clock -= STEP;
            if !self.is_used {
                self.angle = (self.angle + WIDER).min(WHOLE);
                continue;
            }
            self.age += 1;
            if self.angle > LEAST {
                self.angle -= NARROWER;
            }
        }
    }

    /// The player stands still.
    pub fn is_used(&self) -> bool {
        self.is_used
    }

    /// How much larger everything is.
    pub fn zoom(&self) -> f32 {
        1.0 / (self.angle / 2.0).tan()
    }

    fn label(&self) -> String {
        format!("Z x {}", (WHOLE / self.angle).round())
    }

    pub fn draw(&self, frame: &mut Frame, font: &Font) {
        if !self.is_used {
            return;
        }
        let part = self.age.min(GROWTH) as f32 / GROWTH as f32 * (1.0 - EDGE);
        let [left, top] = SCREEN.map(|side| (side as f32 * (1.0 - part) / 2.0) as usize);
        let [right, bottom] = [SCREEN[0] - left, SCREEN[1] - top];
        if self.age < GROWTH {
            for y in [top, bottom - 1] {
                area(frame, [left, y], [right - left, 1], GREEN);
            }
            for x in [left, right - 1] {
                area(frame, [x, top], [1, bottom - top], GREEN);
            }
            return;
        }
        area(frame, [0, 0], [SCREEN[0], top], DARK);
        area(frame, [0, bottom], [SCREEN[0], top], DARK);
        area(frame, [0, top], [left, bottom - top], DARK);
        area(frame, [right, top], [left, bottom - top], DARK);
        let corner = [right - LABEL[0], top];
        area(frame, corner, LABEL, DARK);
        let label = self.label();
        let x = corner[0] + LABEL[0].saturating_sub(width(font, &label)) / 2;
        text(frame, font, [x, corner[1] + 3], WHITE, &label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(glass: &mut Spyglass, is_wanted: bool, walks: bool) {
        (0..60).for_each(|_| glass.advance(is_wanted, walks, STEP / 2.0));
    }

    #[test]
    fn things_come_near_and_go_away_again() {
        let mut glass = Spyglass::default();
        assert!((glass.zoom() - 1.0).abs() < 0.001);
        wait(&mut glass, true, false);
        assert!((4.0..6.0).contains(&glass.zoom()), "{}", glass.zoom());
        assert_eq!(glass.label(), "Z x 4");
        wait(&mut glass, true, true);
        assert!(glass.is_used(), "who looks does not walk");
        wait(&mut glass, false, false);
        assert!((glass.zoom() - 1.0).abs() < 0.001);
    }

    #[test]
    fn nobody_looks_while_walking() {
        let mut glass = Spyglass::default();
        wait(&mut glass, true, true);
        assert!(!glass.is_used() && glass.zoom() < 1.001);
        wait(&mut glass, true, false);
        assert!(glass.is_used());
    }
}
