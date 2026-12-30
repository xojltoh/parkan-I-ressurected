//! Classes of ships, from the tables at `448e48` in `PARKAN.EXE`.

/// Speeds are in units per tick, times in ticks.
pub struct Class {
    pub name: &'static str,
    pub cruise: i32,
    pub fastest: i32,
    /// How far it goes aside in a fight before it comes back.
    pub detour: f64,
    pub size: f64,
    pub hull: i32,
    pub missile: usize,
    pub gun: usize,
    pub reload: u64,
    /// Where the barrels are, as parts of the size to the right.
    pub barrels: &'static [f64],
}

const TWO: &[f64] = &[0.5, -0.5];
const PAIR: &[f64] = &[0.5, 0.41];
const THREE: &[f64] = &[1.0 / 3.0, -1.0 / 3.0, 0.0];
const FOUR: &[f64] = &[0.2, -0.2, 0.4, -0.4];
const FIVE: &[f64] = &[1.0 / 6.0, -1.0 / 6.0, 1.0 / 3.0, -1.0 / 3.0, 0.0];

type Row = (&'static str, [i32; 5], [usize; 2], u64, &'static [f64]);

const fn class((name, numbers, [missile, gun], reload, barrels): Row) -> Class {
    let [cruise, fastest, detour, size, hull] = numbers;
    let (detour, size) = (detour as f64, size as f64);
    Class { name, cruise, fastest, detour, size, hull, missile, gun, reload, barrels }
}

/// The first ones are the fighters of the clans, in the order of the clans.
pub const CLASSES: [Class; 15] = [
    class(("O-FIGHTER", [10, 28, 1800, 36, 16], [0, 1], 34, TWO)),
    class(("D-FIGHTER", [8, 20, 2300, 28, 12], [0, 0], 30, THREE)),
    class(("A-FIGHTER", [15, 34, 1500, 32, 24], [1, 1], 26, FOUR)),
    class(("H-FIGHTER", [6, 15, 2200, 35, 12], [0, 0], 31, TWO)),
    class(("M-FIGHTER", [12, 30, 1600, 37, 20], [1, 2], 28, TWO)),
    class(("X-FIGHTER", [11, 28, 1800, 34, 16], [0, 1], 28, TWO)),
    class(("PARKAN", [16, 41, 1900, 40, 24], [1, 2], 28, PAIR)),
    class(("T-CRUISER", [7, 7, 2800, 180, 36], [1, 1], 32, FIVE)),
    class(("T-CARGO", [8, 8, 2500, 100, 34], [1, 1], 34, FIVE)),
    class(("T-ORBITER", [5, 5, 3000, 60, 32], [0, 1], 36, FIVE)),
    class(("WANDERER", [0, 0, 2800, 180, 0], [1, 1], 3000, FIVE)),
    class(("SKAT", [9, 27, 2200, 20, 4], [0, 0], 36, TWO)),
    class(("FLEA", [11, 28, 2000, 20, 8], [0, 1], 34, TWO)),
    class(("LEAF", [13, 29, 1900, 22, 10], [1, 1], 32, TWO)),
    class(("CAKE", [15, 30, 1700, 24, 12], [1, 2], 30, TWO)),
];
/// Those of all clans.
/// The radar shows them to nobody without a super radar (`40ff40`).
pub const STEALTHY: usize = 2;
pub const CRUISER: usize = 7;
pub const CARGO: usize = 8;
pub const ORBITER: usize = 9;
pub const FIRST_DRONE: usize = 11;

/// What guns take away, by their kind: mass, nuclear, proton, laser.
pub const GUN_POWER: [i32; 4] = [1, 2, 3, 1];

pub struct Missile {
    pub speed: i32,
    pub power: i32,
    pub life: u64,
}

pub const MISSILES: [Missile; 2] =
    [Missile { speed: 45, power: 4, life: 70 }, Missile { speed: 40, power: 6, life: 200 }];
