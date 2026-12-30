//! Whole flights.

use crate::class::{CLASSES, CRUISER};
use crate::flight::{
    BodyKind, EMBRYO, Event, Flight, HATE, Maneuver, Owner, PIRATES, Role, Ship, Target, damage,
};
use crate::galaxy;
use crate::player::{Choice, Controls, WHOLE, system};
use crate::random::Random;
use crate::vector::{Frame, Vector, add, distance, length, subtract, unit};
use parkan_formats::starmap::StarMap;

fn start(seed: u64) -> (StarMap, Flight) {
    let mut map = galaxy::create(&mut Random::new(seed));
    let flight = Flight::new(&mut map, seed);
    (map, flight)
}

/// Alone in space with one ship ahead, which is an enemy.
fn duel(class: usize, role: Role, away: f64) -> (StarMap, Flight) {
    let (map, mut flight) = start(3);
    flight.ships.clear();
    flight.player.position = [3e6, 3e6, 3e6];
    flight.player.frame = Frame::default();
    flight.relations[2] = -10;
    let ship = Ship {
        class,
        clan: PIRATES,
        role,
        attacking: true,
        is_from_meeting: false,
        position: add(flight.player.position, [0.0, 0.0, away]),
        frame: Frame::default().facing([0.0, 0.0, -1.0]),
        speed: 5,
        target: Some(Target::Player),
        home: 1,
        hull: CLASSES[class].hull,
        damage: 0,
        maneuver: Maneuver::Free,
        ready: 0,
        orbit: 0.0,
        cargo: std::array::from_fn(|item| u32::from(item == 0 || item == EMBRYO)),
    };
    flight.add_ship(ship);
    (map, flight)
}

fn run(map: &mut StarMap, flight: &mut Flight, controls: Controls, ticks: usize) -> Vec<Event> {
    flight.events.clear();
    for _ in 0..ticks {
        flight.advance(map, &controls);
    }
    std::mem::take(&mut flight.events)
}

fn fire() -> Controls {
    Controls { fire: true, ..Controls::default() }
}

#[test]
fn a_new_game_faces_the_third_planet() {
    let (map, flight) = start(1);
    let planet = map.systems[0].planets.start + 2;
    let body = flight.bodies.iter().find(|b| b.kind == BodyKind::Planet(planet)).unwrap();
    let way = subtract(body.position, flight.player.position);
    assert!(distance(unit(way), flight.player.frame.ahead) < 1e-6);
    assert!((distance(body.position, flight.player.position) - 20_000.0).abs() < 1.0);
    assert_eq!(flight.ships.values().filter(|ship| ship.role == Role::Pirate).count(), 16);
}

#[test]
fn guns_wear_ships_down_and_leave_cargo() {
    let (mut map, mut flight) = duel(3, Role::Guard, 600.0);
    let id = *flight.ships.keys().next().unwrap();
    flight.ships.get_mut(&id).unwrap().speed = 0;
    flight.ships.get_mut(&id).unwrap().damage = damage::GUNS;
    flight.player.shares = crate::player::Shares([0, 1, 0, 0]);
    let mut events = Vec::new();
    for _ in 0..2000 {
        // Keeps it in the sights.
        if let Some(ship) = flight.ships.get(&id) {
            let ahead = unit(subtract(ship.position, flight.player.position));
            flight.player.frame = flight.player.frame.facing(ahead);
        }
        events.extend(run(&mut map, &mut flight, fire(), 1));
    }
    assert!(events.iter().any(|event| matches!(event, Event::Explosion(..))), "{events:?}");
    assert!(flight.ships.is_empty());
    assert_eq!(flight.capsules.len(), 2, "a missile and what is left of the robot");
}

#[test]
fn the_computer_aims_ahead_of_a_ship() {
    let (_, mut flight) = duel(3, Role::Guard, 2000.0);
    let id = *flight.ships.keys().next().unwrap();
    let ship = flight.ships.get_mut(&id).unwrap();
    // Sideways, seen from the player.
    ship.frame.ahead = flight.player.frame.down;
    ship.speed = 10;
    let place = ship.position;
    assert_eq!(flight.aim(), None, "no target");
    flight.player.target = Some(Target::Ship(id));
    let aim = flight.aim().unwrap();
    // Shots fly 100 a tick and need 20 ticks; the ship flies 200 meanwhile.
    assert!((distance(aim, place) - 200.0).abs() < 1.0, "{}", distance(aim, place));
    flight.player.systems[system::COMPUTER] = crate::player::FAILING;
    assert_eq!(flight.aim(), None, "broken");
}

#[test]
fn enemies_shoot_the_player_to_death() {
    let (mut map, mut flight) = duel(2, Role::Guard, 2000.0);
    let events = run(&mut map, &mut flight, Controls::default(), 25 * 300);
    assert!(events.contains(&Event::Hit));
    assert!(events.contains(&Event::Died));
    assert!(flight.player.is_dead());
}

#[test]
fn neutral_ships_become_enemies_when_shot() {
    let (_, mut flight) = duel(2, Role::Guard, 1000.0);
    flight.relations[2] = 0;
    let id = *flight.ships.keys().next().unwrap();
    let ship = flight.ships.get_mut(&id).unwrap();
    (ship.attacking, ship.target) = (false, None);
    flight.hurt_ship(id, 1, Some(Owner::Player));
    assert!(!flight.ships[&id].attacking);
    flight.hurt_ship(id, 1, Some(Owner::Player));
    assert!(flight.relations[2] < HATE && flight.ships[&id].attacking);
    assert_eq!(flight.ships[&id].target, Some(Target::Player));
}

#[test]
fn missiles_follow_their_target() {
    let (mut map, mut flight) = duel(5, Role::Guard, 1500.0);
    let id = *flight.ships.keys().next().unwrap();
    flight.choose_target(Choice::Ahead);
    assert_eq!(flight.player.target, Some(Target::Ship(id)));
    flight.ships.get_mut(&id).unwrap().damage = damage::GUNS;
    let before = flight.ships[&id].hull;
    let shot = Controls { missile: true, ..Controls::default() };
    run(&mut map, &mut flight, shot, 1);
    assert_eq!((flight.missiles.len(), flight.player.items[0]), (1, 3));
    run(&mut map, &mut flight, Controls::default(), 60);
    assert_eq!(flight.ships[&id].hull, before - 4);
}

#[test]
fn mines_stop_missiles() {
    let (mut map, mut flight) = duel(2, Role::Guard, 5000.0);
    flight.ships.clear();
    let place = flight.player.position;
    let from = add(place, [0.0, 0.0, -1500.0]);
    let start = (from, [0.0, 0.0, 1.0], 0);
    flight.fire_missile(Owner::Ship(99), 0, Some(Target::Player), start);
    let events = run(&mut map, &mut flight, Controls { mine: true, ..Controls::default() }, 40);
    assert!(events.contains(&Event::MineLaid) && !events.contains(&Event::Hit), "{events:?}");
}

#[test]
fn slow_ships_dock_and_fast_ones_crash() {
    let (mut map, mut flight) = duel(CRUISER, Role::Transport, 190.0);
    flight.relations[2] = 0;
    let id = *flight.ships.keys().next().unwrap();
    let ship = flight.ships.get_mut(&id).unwrap();
    (ship.attacking, ship.speed, ship.target) = (false, 0, None);
    let events = run(&mut map, &mut flight, Controls::default(), 2);
    assert!(events.contains(&Event::MayDock(id)));
    let dock = Controls { dock: true, ..Controls::default() };
    let away = add(flight.ships[&id].position, [0.0, 0.0, -190.0]);
    flight.player.position = away;
    assert!(run(&mut map, &mut flight, dock, 1).contains(&Event::Docked(id)));
    flight.player.position = away;
    (flight.player.speed, flight.player.throttle) = (30, 30);
    assert!(run(&mut map, &mut flight, dock, 1).contains(&Event::Crash));
    assert!(flight.ships.is_empty());
}

#[test]
fn drones_fight_and_come_back() {
    let (mut map, mut flight) = duel(3, Role::Guard, 1500.0);
    let id = *flight.ships.keys().next().unwrap();
    flight.ships.get_mut(&id).unwrap().hull = 1;
    flight.player.target = Some(Target::Ship(id));
    let far = flight.ships[&id].position;
    flight.ships.get_mut(&id).unwrap().position = add(flight.player.position, [0.0, 0.0, 400.0]);
    flight.launch_drone();
    assert_eq!(flight.player.drones(), 1, "too near");
    flight.ships.get_mut(&id).unwrap().position = far;
    flight.launch_drone();
    assert_eq!(flight.player.drones(), 0);
    // Only the one that is looked at comes back, if one is.
    flight.player.items[2] = 1;
    flight.launch_drone();
    let drones: Vec<_> =
        flight.ships.iter().filter(|(_, s)| s.role == Role::Drone).map(|(&id, _)| id).collect();
    flight.player.target = Some(Target::Ship(drones[0]));
    flight.recall_drones();
    let returns = |id| flight.ships[&id].maneuver == Maneuver::Return;
    assert!(returns(drones[0]) && !returns(drones[1]));
    flight.ships.remove(&drones[1]);
    let events = run(&mut map, &mut flight, Controls::default(), 400);
    assert!(events.contains(&Event::DroneBack));
    assert_eq!(flight.player.drones(), 1);
}

#[test]
fn planets_are_reached_guarded_and_left() {
    let (mut map, mut flight) = start(2);
    let body = flight.bodies.iter().position(|b| matches!(b.kind, BodyKind::Planet(_))).unwrap();
    flight.player.target = Some(Target::Body(body));
    flight.player.autopilot = true;
    let before = flight.time;
    let events = run(&mut map, &mut flight, Controls::default(), 25 * 60);
    assert!(!flight.player.autopilot, "it has arrived");
    assert!(flight.time > before + 60, "time passes faster");
    assert!(events.contains(&Event::Landed(body)));
    flight.take_off(body);
    let events = run(&mut map, &mut flight, Controls::default(), 50);
    assert!(!events.contains(&Event::Landed(body)));
}

#[test]
fn the_autopilot_flies_around_the_sun() {
    let (mut map, mut flight) = start(2);
    let body = flight.bodies.iter().position(|b| matches!(b.kind, BodyKind::Planet(_))).unwrap();
    let sun = flight.bodies[0].position;
    let away = subtract(sun, flight.bodies[body].position);
    // Exactly behind the sun, and a little beside that.
    for aside in [0.0, 500.0, -30_000.0] {
        flight.ships.clear();
        flight.player.position = add(add(sun, away), [0.0, aside, 0.0]);
        flight.player.target = Some(Target::Body(body));
        flight.player.autopilot = true;
        let mut landed = false;
        for _ in 0..25 * 120 {
            let events = run(&mut map, &mut flight, Controls::default(), 1);
            assert!(!flight.player.is_dead(), "burnt, {aside} aside");
            flight.ships.clear();
            landed = events.contains(&Event::Landed(body));
            if landed {
                break;
            }
        }
        assert!(landed, "not there, {aside} aside");
        assert!(!flight.player.autopilot);
    }
}

#[test]
fn the_autopilot_stops_before_the_sun() {
    let (mut map, mut flight) = start(2);
    let sun = &flight.bodies[0];
    let (place, radius) = (sun.position, sun.radius);
    flight.ships.clear();
    flight.player.position = add(place, [0.0, 0.0, radius * 6.0]);
    flight.player.target = Some(Target::Body(0));
    flight.player.autopilot = true;
    for _ in 0..25 * 20 {
        run(&mut map, &mut flight, Controls::default(), 1);
        if !flight.player.autopilot {
            break;
        }
    }
    assert!(!flight.player.autopilot, "it has arrived");
    assert!(distance(flight.player.position, place) > radius * 3.0);
}

#[test]
fn landing_ends_the_autopilot() {
    let (mut map, mut flight) = start(2);
    let body = flight.bodies.iter().position(|b| matches!(b.kind, BodyKind::Planet(_))).unwrap();
    let place = flight.bodies[body].position;
    flight.player.position = add(place, [0.0, 0.0, flight.bodies[body].radius]);
    flight.player.frame = flight.player.frame.facing([0.0, 0.0, -1.0]);
    // The way to the sun leads over the planet.
    flight.player.target = Some(Target::Body(0));
    flight.player.autopilot = true;
    let events = run(&mut map, &mut flight, Controls::default(), 1);
    assert!(events.contains(&Event::Landed(body)) && !flight.player.autopilot);
}

#[test]
fn energy_and_shield_recover() {
    let (mut map, mut flight) = duel(2, Role::Guard, 5000.0);
    flight.ships.clear();
    flight.player.shield = 0;
    run(&mut map, &mut flight, Controls::default(), 1000);
    assert_eq!((flight.player.shield, flight.player.charge), (5, 5));
    flight.player.systems[system::GUN] = 10;
    run(&mut map, &mut flight, Controls::default(), 2000);
    assert_eq!(flight.player.systems[system::GUN], 10, "nothing repairs it");
    flight.player.items[14] = 1;
    run(&mut map, &mut flight, Controls::default(), 2000);
    assert_eq!(flight.player.systems[system::GUN], WHOLE);
}

#[test]
fn long_flights_stay_sane() {
    for seed in 1..20 {
        let (mut map, mut flight) = start(seed);
        flight.relations[..6].fill(-20);
        let mut random = Random::new(seed);
        for i in 0..200 {
            let turn: Vector = [(); 3].map(|()| f64::from(random.below_i32(3) - 1));
            let controls = Controls {
                turn,
                faster: 1,
                fire: i % 2 == 0,
                missile: true,
                ..Controls::default()
            };
            run(&mut map, &mut flight, controls, 25);
            flight.choose_target(Choice::Next);
            if i % 40 == 0 {
                let next = random.below(map.systems.len());
                flight.enter(&mut map, next);
            }
            let places = flight.ships.values().map(|ship| ship.position);
            let places = places.chain([flight.player.position]).flatten();
            assert!(places.into_iter().all(f64::is_finite));
            assert!(flight.shots.len() < 2000 && flight.missiles.len() < 100);
        }
        assert!((length(flight.player.frame.ahead) - 1.0).abs() < 1e-6);
    }
}

#[test]
fn targets_go_around_both_ways() {
    let (_, mut flight) = start(3);
    let ship = flight.ships.values().next().unwrap().clone();
    flight.ships.clear();
    for i in 0..3 {
        let position = add(flight.player.position, [0.0, 0.0, 900.0 - 200.0 * f64::from(i)]);
        flight.ships.insert(i, Ship { position, ..ship.clone() });
    }
    let mut choose = |choice| {
        flight.choose_target(choice);
        flight.player.target
    };
    for (choice, expected) in [
        (Choice::Next, 0),
        (Choice::Next, 1),
        (Choice::Previous, 0),
        (Choice::Previous, 2),
        (Choice::Next, 0),
    ] {
        assert_eq!(choose(choice), Some(Target::Ship(expected)));
    }
}

#[test]
fn the_autopilot_keeps_its_course() {
    let (mut map, mut flight) = start(3);
    let place = |flight: &Flight, body: usize| flight.bodies[body].position;
    let planet = flight.bodies.len() - 1;
    flight.player.target = Some(Target::Body(planet));
    assert!(flight.start_autopilot());
    let before = distance(flight.player.position, place(&flight, planet));
    // A ship calls on the way.
    let id = *flight.ships.keys().next().unwrap();
    flight.player.target = Some(Target::Ship(id));
    for _ in 0..200 {
        flight.advance(&mut map, &Controls::default());
    }
    let after = distance(flight.player.position, place(&flight, planet));
    assert!(after < before, "{before} {after}");
}

#[test]
fn without_other_ships_the_target_stays() {
    let (_, mut flight) = start(3);
    flight.ships.clear();
    flight.player.target = Some(Target::Body(1));
    for choice in [Choice::Next, Choice::Previous] {
        assert!(!flight.choose_target(choice));
        assert_eq!(flight.player.target, Some(Target::Body(1)));
    }
}

#[test]
fn ships_that_are_attacked_shoot_back() {
    let (mut map, mut flight) = duel(8, Role::Guard, 1500.0);
    flight.player.position = [-3e6; 3];
    let pirate = *flight.ships.keys().next().unwrap();
    let place = flight.ships[&pirate].position;
    let victim = Ship {
        class: 7,
        clan: 3,
        role: Role::Transport,
        attacking: false,
        position: add(place, [0.0, 0.0, -1500.0]),
        hull: CLASSES[7].hull,
        target: None,
        ..flight.ships[&pirate].clone()
    };
    let victim = flight.add_ship(victim);
    flight.ships.get_mut(&pirate).unwrap().target = Some(Target::Ship(victim));
    let hull = flight.ships[&pirate].hull;
    for _ in 0..20 {
        run(&mut map, &mut flight, Controls::default(), 25);
        if flight.ships.get(&pirate).is_none_or(|ship| ship.hull < hull) {
            return;
        }
    }
    panic!("the pirate has all of its hull");
}

#[test]
fn the_boost_is_faster_and_leaves_the_ship_at_full_speed() {
    let (mut map, mut flight) = start(3);
    flight.ships.clear();
    // Away from everything one could fly into.
    flight.player.position = [1e6; 3];
    flight.player.target = None;
    let boost = Controls { boost: true, ..Controls::default() };
    let (cruise, fastest) = (flight.player.cruise(), flight.player.fastest());
    run(&mut map, &mut flight, boost, 30);
    let speed = flight.player.speed;
    assert!(speed > cruise && speed >= fastest - 1, "{speed} of {fastest}");
    run(&mut map, &mut flight, Controls::default(), 60);
    assert_eq!(flight.player.speed, cruise, "as fast as without");
    run(&mut map, &mut flight, boost, 1100);
    assert_eq!(flight.player.speed, cruise, "nothing is left of the boost");
    run(&mut map, &mut flight, Controls::default(), 300);
    run(&mut map, &mut flight, boost, 30);
    assert!(flight.player.speed > cruise, "it has rested");
}
