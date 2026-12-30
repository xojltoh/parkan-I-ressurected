//! How ships fly and when they shoot.

use crate::class::CLASSES;
use crate::flight::{Event, Flight, HATE, Maneuver, Owner, Role, Ship, ShipId, Target, damage};
use crate::vector::{
    Vector, across, across_corners, add, distance, dot, length, scale, subtract, turn, unit,
};

// How far ships turn in a tick.
const TURN: f64 = 0.044_7;
const FIGHT_TURN: f64 = 0.402_7;
const DRIFT_TURN: f64 = 0.014_1;
/// Within these, ships turn aside, go full speed, and shoot.
const CLOSE: f64 = 500.0;
const CHASE: f64 = 2100.0;
const GUN_RANGE: std::ops::RangeInclusive<f64> = 100.0..=2400.0;
/// Where the shots of all barrels of a ship meet (`42dc27`).
const BARRELS_MEET: f64 = 3000.0;
/// How exactly they aim.
const AIM: f64 = 40.0;
/// Fights without a shot for so long are left for a while.
const BORED: u64 = 150;
const ESCAPE: u64 = 60;
/// Guards and pirates give up, and pirates come, at these distances.
const GUARDS_LEAVE: f64 = 30_000.0;
const PIRATES_COME: f64 = 30_000.0;
const PIRATES_LEAVE: f64 = 50_000.0;
/// How often a missile is shot instead of the gun: once in so many times.
const MISSILE_CHANCE: usize = 25;

/// Moves a ship for a tick; returns whether it is still there.
pub(crate) fn fly(flight: &mut Flight, id: ShipId, ship: &mut Ship) -> bool {
    decide(flight, ship);
    if ship.speed == 0 {
        return true;
    }
    if let Some(Target::Body(body)) = ship.target {
        let Some(goal) = flight.bodies.get(body) else { return true };
        if distance(goal.position, ship.position) < goal.radius && !flight.arrive(id, ship, body) {
            return false;
        }
    }
    let place = ship.target.and_then(|target| flight.place(target));
    if ship.maneuver == Maneuver::Return {
        let way = subtract(flight.player.position, ship.position);
        if length(way) < f64::from(ship.speed) + 60.0 {
            // Back in the hold.
            flight.player.stow(ship.class - crate::class::FIRST_DRONE + 2, 1);
            flight.events.push(Event::DroneBack);
            return false;
        }
    }
    let ahead = heading(flight, ship, place);
    ship.frame = ship.frame.facing(ahead);
    ship.position = add(ship.position, scale(ahead, ship.speed.into()));
    if let Some(place) = place {
        shoot(flight, id, ship, place);
    }
    true
}

/// Whether to fight, and whom.
fn decide(flight: &Flight, ship: &mut Ship) {
    let hates = flight.relations[usize::from(ship.clan)] < HATE;
    let away = distance(ship.position, flight.player.position);
    let cruise = CLASSES[ship.class].cruise;
    let drifts = ship.maneuver == Maneuver::Drift;
    match ship.role {
        Role::Guard | Role::Pirate => {
            let sees = ship.role == Role::Guard || away < flight.player.radar();
            if hates && !ship.attacking && sees {
                ship.attacking = true;
            } else if !hates && ship.target == Some(Target::Player) {
                ship.attacking = false;
            }
        }
        Role::Transport | Role::Orbiter => {
            ship.attacking &= hates || matches!(ship.target, Some(Target::Ship(_)));
        }
        Role::Drone => {
            if ship.target.is_none() && ship.maneuver == Maneuver::Free {
                ship.maneuver = Maneuver::Return;
            }
            return;
        }
    }
    if drifts || !ship.attacking {
        return;
    }
    let near = if ship.role == Role::Pirate { PIRATES_COME } else { 8000.0 };
    let far = if ship.role == Role::Pirate { PIRATES_LEAVE } else { GUARDS_LEAVE };
    if !matches!(ship.role, Role::Guard | Role::Pirate) {
        return;
    }
    let follows_body = matches!(ship.target, Some(Target::Body(_)) | None);
    if away < near && follows_body {
        ship.target = Some(Target::Player);
        ship.speed = ship.speed.max(1);
    } else if away > far && ship.target == Some(Target::Player) {
        ship.target = Some(Target::Body(ship.home));
        ship.speed = cruise;
    }
}

/// The new direction; also changes the speed.
fn heading(flight: &Flight, ship: &mut Ship, place: Option<Vector>) -> Vector {
    let class = &CLASSES[ship.class];
    let ahead = ship.frame.ahead;
    if ship.damage & damage::AIM != 0 || ship.maneuver == Maneuver::Drift {
        return turn(ahead, ship.frame.down, DRIFT_TURN);
    }
    let change = |ship: &mut Ship, goal: i32| ship.speed += (goal - ship.speed).clamp(-1, 2);
    match ship.maneuver {
        Maneuver::Orbit => {
            let Some(home) = flight.bodies.get(ship.home) else { return ahead };
            let away = subtract(ship.position, home.position);
            let along = unit(across(ahead, unit(away)));
            let goal = add(home.position, scale(unit(add(away, scale(along, 10.0))), ship.orbit));
            unit(subtract(goal, ship.position))
        }
        Maneuver::Escape(end) => {
            if flight.tick >= end {
                ship.maneuver = Maneuver::Free;
            }
            change(ship, class.fastest);
            ahead
        }
        Maneuver::Straight => ahead,
        Maneuver::Return => {
            change(ship, class.fastest);
            turn(ahead, unit(subtract(flight.player.position, ship.position)), 2.0 * TURN)
        }
        Maneuver::Free | Maneuver::Drift => {
            let Some(place) = place else {
                change(ship, class.cruise);
                return ahead;
            };
            let way = subtract(place, ship.position);
            let away = length(way);
            let fights = matches!(ship.target, Some(Target::Player | Target::Ship(_)));
            if !fights || across_corners(way) >= CLOSE {
                change(ship, if fights && away < CHASE { class.cruise } else { class.fastest });
                if !fights {
                    ship.speed = ship.speed.min(class.cruise);
                }
                return turn(ahead, unit(way), TURN);
            }
            if flight.tick.saturating_sub(ship.ready) > BORED {
                ship.maneuver = Maneuver::Escape(flight.tick + ESCAPE);
            }
            change(ship, class.cruise);
            // Past the other ship, on the side it is on already.
            let mut side = across(scale(way, -1.0), ahead);
            if length(side) < 1.0 {
                side = ship.frame.right;
            }
            let goal = add(place, scale(unit(side), class.detour));
            turn(ahead, unit(subtract(goal, ship.position)), FIGHT_TURN)
        }
    }
}

fn shoot(flight: &mut Flight, id: ShipId, ship: &mut Ship, place: Vector) {
    let fights = matches!(ship.target, Some(Target::Player | Target::Ship(_)));
    let broken = ship.damage & (damage::GUNS | damage::CREW) != 0;
    if !fights || !ship.attacking || broken || flight.tick < ship.ready {
        return;
    }
    let way = subtract(place, ship.position);
    let away = length(way);
    // Large ships have turrets.
    let turrets = matches!(ship.role, Role::Transport | Role::Orbiter);
    let off = length(across(way, ship.frame.ahead));
    let aims = turrets || off < AIM && dot(way, ship.frame.ahead) > 0.0;
    if !GUN_RANGE.contains(&away) || !aims {
        return;
    }
    let class = &CLASSES[ship.class];
    let ahead = unit(way);
    if flight.random.once_in(MISSILE_CHANCE) {
        let start = (ship.position, ahead, ship.speed);
        flight.fire_missile(Owner::Ship(id), class.missile, ship.target, start);
    } else {
        let meeting = add(ship.position, scale(ahead, BARRELS_MEET));
        for part in class.barrels {
            let from = add(ship.position, scale(ship.frame.right, part * class.size));
            let ahead = unit(subtract(meeting, from));
            flight.shoot(Owner::Ship(id), class.gun, from, ahead, ship.speed);
        }
        flight.events.push(Event::Gun(ship.position));
    }
    ship.ready = flight.tick + class.reload;
}

/// What a ship does when its target is gone.
pub(crate) fn lose_target(ship: &mut Ship, hates: bool) {
    ship.target = None;
    match ship.role {
        Role::Drone => {
            ship.attacking = false;
            ship.maneuver = Maneuver::Return;
        }
        Role::Guard if !hates => {
            ship.attacking = false;
            ship.speed = 0;
        }
        Role::Pirate | Role::Transport if !hates => {
            ship.attacking = false;
            ship.target = Some(Target::Body(ship.home));
        }
        _ => ship.target = hates.then_some(Target::Player),
    }
}
