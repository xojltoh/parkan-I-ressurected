//! Places and directions. The first axis points right, the second down and
//! the third ahead, as in the original.

pub type Vector = [f64; 3];

pub fn add(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|i| a[i] + b[i])
}

pub fn subtract(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|i| a[i] - b[i])
}

pub fn scale(a: Vector, factor: f64) -> Vector {
    a.map(|v| v * factor)
}

pub fn dot(a: Vector, b: Vector) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

pub fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn length(a: Vector) -> f64 {
    dot(a, a).sqrt()
}

pub fn distance(a: Vector, b: Vector) -> f64 {
    length(subtract(a, b))
}

/// Of length 1; straight ahead if there is no direction.
pub fn unit(a: Vector) -> Vector {
    let length = length(a);
    if length > 1e-9 { scale(a, 1.0 / length) } else { [0.0, 0.0, 1.0] }
}

/// The part of a vector that is at a right angle to a direction.
pub fn across(a: Vector, direction: Vector) -> Vector {
    subtract(a, scale(direction, dot(a, direction)))
}

/// Turns one direction towards another, by an angle at most.
pub fn turn(from: Vector, to: Vector, most: f64) -> Vector {
    let angle = dot(from, to).clamp(-1.0, 1.0).acos();
    if angle <= most {
        return to;
    }
    let mut side = across(to, from);
    if length(side) < 1e-6 {
        // Straight behind: any side will do.
        side = across(if from[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }, from);
    }
    unit(add(scale(from, most.cos()), scale(unit(side), most.sin())))
}

/// The length of a way along the axes only, as the original often measures.
pub fn across_corners(way: Vector) -> f64 {
    way.iter().map(|part| part.abs()).sum()
}

/// How near a way comes to a place.
pub fn passes(from: Vector, step: Vector, place: Vector) -> f64 {
    let away = subtract(place, from);
    let square = dot(step, step);
    let part = if square > 0.0 { (dot(away, step) / square).clamp(0.0, 1.0) } else { 0.0 };
    distance(add(from, scale(step, part)), place)
}

/// Which way somebody looks.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Frame {
    pub right: Vector,
    pub down: Vector,
    pub ahead: Vector,
}

impl Default for Frame {
    fn default() -> Self {
        Self { right: [1.0, 0.0, 0.0], down: [0.0, 1.0, 0.0], ahead: [0.0, 0.0, 1.0] }
    }
}

impl Frame {
    /// Turns to the right, down and clockwise.
    #[must_use]
    pub fn turned(self, [yaw, pitch, roll]: Vector) -> Self {
        let mix =
            |a: Vector, b: Vector, angle: f64| add(scale(a, angle.cos()), scale(b, angle.sin()));
        let ahead = mix(self.ahead, self.right, yaw);
        let right = mix(self.right, self.ahead, -yaw);
        let (ahead, down) = (mix(ahead, self.down, pitch), mix(self.down, ahead, -pitch));
        let (right, down) = (mix(right, down, roll), mix(down, right, -roll));
        Self { right, down, ahead }.squared()
    }

    /// With the given direction ahead, and the rest as before if possible.
    #[must_use]
    pub fn facing(self, ahead: Vector) -> Self {
        Self { ahead, ..self }.squared()
    }

    /// Small errors would add up otherwise.
    fn squared(self) -> Self {
        let ahead = unit(self.ahead);
        let mut down = across(self.down, ahead);
        if length(down) < 1e-6 {
            down = across(if ahead[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { self.right }, ahead);
        }
        let down = unit(down);
        Self { right: cross(down, ahead), down, ahead }
    }

    /// How a place looks from here.
    pub fn see(&self, away: Vector) -> Vector {
        [dot(away, self.right), dot(away, self.down), dot(away, self.ahead)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Vector, b: Vector) -> bool {
        distance(a, b) < 1e-9
    }

    #[test]
    fn turns_are_limited() {
        let (ahead, right) = ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        assert_eq!(turn(ahead, right, 2.0), right);
        let half = turn(ahead, right, std::f64::consts::FRAC_PI_4);
        assert!(near(half, unit([1.0, 0.0, 1.0])));
        let back = turn(ahead, [0.0, 0.0, -1.0], 0.1);
        assert!((dot(back, ahead) - 0.1_f64.cos()).abs() < 1e-9);
    }

    #[test]
    fn frames_stay_square() {
        let mut frame = Frame::default();
        let quarter = std::f64::consts::FRAC_PI_2;
        assert!(near(frame.turned([quarter, 0.0, 0.0]).ahead, frame.right));
        assert!(near(frame.turned([0.0, quarter, 0.0]).ahead, frame.down));
        assert!(near(frame.turned([0.0, 0.0, quarter]).right, frame.down));
        for _ in 0..10_000 {
            frame = frame.turned([0.03, -0.02, 0.05]);
        }
        assert!(near(cross(frame.down, frame.ahead), frame.right));
        assert!(dot(frame.down, frame.ahead).abs() < 1e-9);
    }

    #[test]
    fn ways_pass_places() {
        assert!((passes([0.0; 3], [10.0, 0.0, 0.0], [5.0, 3.0, 0.0]) - 3.0).abs() < 1e-9);
        assert!((passes([0.0; 3], [10.0, 0.0, 0.0], [14.0, 3.0, 0.0]) - 5.0).abs() < 1e-9);
    }
}
