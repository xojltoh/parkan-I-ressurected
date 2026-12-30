//! An open gate and the level behind it, which is seen, heard and shot into
//! before the player goes there.

use crate::render::{Camera, Point, subtract};
use crate::scene::{Gate, Scene};
use crate::walk::Solid;
use anyhow::{Context, Result};
use std::f32::consts::PI;

/// How much of the next level can be walked on from this one.
const OVERLAP: f32 = 200.0;
/// The player is less wide than this.
const ASIDE: f32 = 60.0;

pub struct Passage {
    /// The number of the gate here, and there.
    pub gate: usize,
    pub back: usize,
    /// The number of the level in the station.
    pub zone: usize,
    /// The name the game knows the level by.
    pub level: String,
    pub scene: Scene,
    here: Point,
    there: Point,
    /// Sine and cosine of the angle between directions here and there.
    turn: [f32; 2],
    yaw: f32,
}

impl Passage {
    /// Puts a level where its gate `back` is on the same place as `gate`.
    pub fn new(
        (here, gate): (&Scene, usize),
        (scene, back): (Scene, usize),
        zone: usize,
        level: String,
    ) -> Result<Self> {
        let missing = || format!("no gate to {level}");
        let (from, to) = (here.gate(gate).with_context(missing)?, scene.gate(back));
        let to = to.with_context(missing)?;
        // What leads out here leads in there.
        let yaw = to.yaw() - from.yaw() - PI;
        let (sin, cos) = yaw.sin_cos();
        let (here, there) = (from.center, to.center);
        Ok(Self { gate, back, zone, level, here, there, turn: [sin, cos], yaw, scene })
    }

    /// The same passage seen from the other side, for a player who went
    /// through. Returns the level the player is in now as well.
    pub fn reverse(self, scene: Scene, zone: usize, level: String) -> (Scene, Self) {
        let [sin, cos] = self.turn;
        let passage = Self {
            gate: self.back,
            back: self.gate,
            zone,
            level,
            scene,
            here: self.there,
            there: self.here,
            turn: [-sin, cos],
            yaw: -self.yaw,
        };
        (self.scene, passage)
    }

    fn turned([x, y, z]: Point, [sin, cos]: [f32; 2]) -> Point {
        [x * cos - y * sin, x * sin + y * cos, z]
    }

    /// The coordinates a place here has there.
    pub fn inward(&self, place: Point) -> Point {
        let [x, y, z] = Self::turned(subtract(place, self.here), self.turn);
        [self.there[0] + x, self.there[1] + y, self.there[2] + z]
    }

    /// The coordinates a place there has here.
    pub fn outward(&self, place: Point) -> Point {
        let [sin, cos] = self.turn;
        let [x, y, z] = Self::turned(subtract(place, self.there), [-sin, cos]);
        [self.here[0] + x, self.here[1] + y, self.here[2] + z]
    }

    pub fn direction_inward(&self, direction: Point) -> Point {
        Self::turned(direction, self.turn)
    }

    pub fn direction_outward(&self, direction: Point) -> Point {
        let [sin, cos] = self.turn;
        Self::turned(direction, [-sin, cos])
    }

    pub fn camera(&self, camera: &Camera) -> Camera {
        Camera { position: self.inward(camera.position), yaw: camera.yaw + self.yaw, ..*camera }
    }

    /// The gate on the other side.
    pub fn far_gate(&self) -> Option<&Gate> {
        self.scene.gate(self.back)
    }

    /// Walls and floors behind the gate, with their places here, so that
    /// nobody falls or gets stuck on the way.
    pub fn threshold(&self) -> Vec<Solid> {
        let Some(gate) = self.far_gate() else { return Vec::new() };
        let corners = gate.space(OVERLAP, ASIDE);
        let near =
            self.scene.solids.iter().filter(|solid| {
                self.scene.rivals.has(solid.rooms) && solid.is_fixed_near(&corners)
            });
        near.map(|solid| Solid::new(solid.corners.map(|corner| self.outward(corner)), None))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A level with one gate, whose lower edge has its middle at a place.
    fn level(number: usize, center: Point, yaw: f32) -> Scene {
        let (sin, cos) = yaw.sin_cos();
        let at = |aside: f32, up: f32| {
            [center[0] - sin * aside, center[1] + cos * aside, center[2] + up]
        };
        let corners = [at(-90.0, 0.0), at(90.0, 0.0), at(90.0, 250.0), at(-90.0, 250.0)];
        Scene { gates: vec![Gate::new(number, corners, None)], ..Scene::default() }
    }

    fn near(a: Point, b: Point) -> bool {
        subtract(a, b).iter().all(|away| away.abs() < 0.01)
    }

    #[test]
    fn places_are_the_same_from_both_sides() {
        let (a, b) = (level(1, [100.0, 0.0, 50.0], PI), level(4, [0.0, 700.0, -20.0], -PI / 2.0));
        let passage = Passage::new((&a, 1), (b, 4), 3, "B".to_owned()).unwrap();
        // Ten before the gate here is ten behind it there.
        let (place, seen) = ([90.0, 30.0, 60.0], [30.0, 710.0, -10.0]);
        assert!(near(passage.inward(place), seen), "{:?}", passage.inward(place));
        assert!(near(passage.outward(seen), place));
        assert!(near(passage.direction_inward([1.0, 0.0, 0.5]), [0.0, -1.0, 0.5]));
        let camera = Camera { position: place, yaw: 0.0, pitch: 0.3 };
        let there = passage.camera(&camera);
        assert!(near(there.forward(), passage.direction_inward(camera.forward())));

        let (_, back) = passage.reverse(a, 0, "A".to_owned());
        assert_eq!((back.gate, back.back, back.zone), (4, 1, 0));
        assert!(near(back.inward(seen), place));
        assert!(near(back.camera(&there).forward(), camera.forward()));
    }
}
