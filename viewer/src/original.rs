//! Plays every level of an original installation without a window. Run with
//! `PARKAN="path/to/Parkan" cargo test -- --ignored`.

use crate::library::Library;
use crate::render::{Camera, Frame, dot, subtract};
use crate::session::{Controls, Session};
use crate::walk::{floor_below, obstacle};
use anyhow::{Context, Result, ensure};
use std::collections::HashSet;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, thread};

const STEP: f32 = 1.0 / 30.0;
const THREADS: usize = 5;

/// What happened in some levels.
#[derive(Default)]
struct Tally {
    levels: usize,
    robots: usize,
    broken: usize,
    deaths: usize,
}

fn session(level: &str) -> Result<Session> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    Session::open(&game, level)
}

/// Walks on, turning at walls, and shoots at every robot in sight.
fn play(session: &mut Session, seconds: f32) -> Result<()> {
    let mut old = session.camera.position;
    for _ in 0..(seconds / STEP) as usize {
        let eye = session.camera.position;
        let robots = session.game.robot_places().into_iter();
        let targets = robots
            .map(|[x, y, z]| [x, y, z + 120.0])
            .filter(|&target| obstacle(&session.scene, eye, target).is_none())
            .map(|target| subtract(target, eye));
        let target = targets.min_by(|a, b| dot(*a, *a).total_cmp(&dot(*b, *b)));
        let Camera { yaw, pitch, .. } = session.camera;
        let mut controls = Controls::default();
        if let Some([x, y, z]) = target {
            session.turn(y.atan2(x) - yaw, z.atan2(x.hypot(y)) - pitch);
            controls.fire = true;
        } else {
            let stuck = (eye[0] - old[0]).hypot(eye[1] - old[1]) < 7.0;
            session.turn(if stuck { 2.3 } else { 0.0 }, -pitch);
            controls.ahead = 1.0;
        }
        old = eye;
        session.advance(controls, STEP)?;
        let [x, y, z] = session.camera.position;
        ensure!(floor_below(&session.scene, [x, y, z]).is_some(), "the player fell out");
        for [x, y, z] in session.game.robot_places() {
            let floor = floor_below(&session.scene, [x, y, z + 50.0]);
            ensure!(floor.is_some(), "a robot fell out");
        }
    }
    Ok(())
}

fn play_levels(next: &AtomicUsize, names: &[String]) -> Result<Tally> {
    let mut tally = Tally::default();
    let mut frame = Frame::new(320, 240);
    let folder = tempfile::tempdir()?;
    while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
        let mut session = session(name)?;
        // Not through gates, so that the robots of one level are counted.
        session.leave_station()?;
        let robots = session.game.robots_left();
        play(&mut session, 20.0).with_context(|| name.clone())?;
        session.draw(&mut frame, 1.0);
        ensure!(frame.pixels.iter().any(|&pixel| pixel != 0), "{name} is black");
        tally.levels += 1;
        tally.robots += robots;
        tally.broken += robots - session.game.robots_left();
        tally.deaths += usize::from(session.game.is_over());

        let (place, left) = (session.camera, session.game.robots_left());
        session.save(folder.path())?;
        session.restart()?;
        ensure!(session.restore(folder.path())?, "{name} was not saved");
        ensure!(session.camera == place && session.game.robots_left() == left, "{name} changed");
    }
    Ok(tally)
}

/// Every gate between two levels, once: its station, level and number there.
fn gates(session: &Session) -> Result<Vec<(String, usize, usize)>> {
    let mut known = HashSet::new();
    let mut gates = Vec::new();
    for name in session.library.world_names() {
        let world = session.library.world(&name)?.context("no world")?;
        for (i, zone) in world.zones.iter().enumerate() {
            for (gate, link) in zone.gates.iter().enumerate() {
                let next = world.zones.get(link.zone).context("a gate leads nowhere")?;
                if known.insert((zone.level.clone(), gate, next.level.clone(), link.gate)) {
                    gates.push((name.clone(), i, gate));
                }
            }
        }
    }
    Ok(gates)
}

/// Whether something is between the player and a gate.
fn is_blocked(session: &Session, gate: usize) -> Result<bool> {
    let gate = session.scene.gate(gate).context("no gate")?;
    let eye = session.camera.position;
    let way = gate.ahead(eye) + 1.0;
    let behind = std::array::from_fn(|i| eye[i] - gate.normal[i] * way);
    Ok(obstacle(&session.scene, eye, behind).is_some())
}

/// Walks for two seconds; returns whether the player left the level.
fn leave(session: &mut Session, ahead: f32) -> Result<bool> {
    session.take_arrival();
    for _ in 0..60 {
        session.advance(Controls { ahead, ..Controls::default() }, STEP)?;
        if session.take_arrival() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// How different two pictures are, from 0 to 255.
fn difference(a: &Frame, b: &Frame) -> f32 {
    let away = a.pixels.iter().zip(&b.pixels).map(|(a, b)| {
        let pairs = a.to_be_bytes().into_iter().zip(b.to_be_bytes());
        pairs.map(|(a, b)| u32::from(a.abs_diff(b))).sum::<u32>()
    });
    away.sum::<u32>() as f32 / a.pixels.len() as f32 / 3.0
}

/// Goes through a gate and looks right before and after. Returns how different
/// that is, ahead and back.
fn look_through(session: &mut Session, gate: usize, name: &str) -> Result<[f32; 2]> {
    let mut frames = [(); 4].map(|()| Frame::new(320, 240));
    let mut place = session.camera;
    let views = |session: &mut Session, frames: &mut [Frame]| {
        for (frame, turn) in frames.iter_mut().zip([0.3, PI + 0.3]) {
            session.turn(turn, 0.0);
            session.draw(frame, 0.2);
            session.turn(-turn, 0.0);
        }
    };
    // The door opens; then on in steps too small to be seen.
    for i in 0..40 {
        session.advance(Controls::default(), STEP)?;
        if let Some(folder) = env::var_os("PICTURES").filter(|_| i == 10 || i == 39) {
            let mut frame = Frame::new(480, 360);
            session.draw(&mut frame, 0.2);
            crate::save(&frame, &Path::new(&folder).join(format!("{name}-{i}.png")))?;
        }
    }
    ensure!(!is_blocked(session, gate)?, "something is left in the open gate");
    session.take_arrival();
    for _ in 0..500 {
        let gate = session.scene.gate(gate).context("no gate")?;
        let near = gate.ahead(session.camera.position) < 5.0;
        if near {
            views(session, &mut frames[..2]);
        }
        let step = if near { STEP / 60.0 } else { STEP / 4.0 };
        session.advance(Controls { ahead: 1.0, ..Controls::default() }, step)?;
        if session.take_arrival() {
            views(session, &mut frames[2..]);
            let [a, b, c, d] = &frames;
            if let Some(folder) = env::var_os("PICTURES").filter(|_| difference(a, c) > 3.0) {
                for (i, frame) in frames.iter().enumerate() {
                    let file = format!("{name}-jump{i}.png");
                    crate::save(frame, &Path::new(&folder).join(file))?;
                }
            }
            return Ok([difference(a, c), difference(b, d)]);
        }
        place = session.camera;
    }
    anyhow::bail!("no way through {name}, stopped at {:?}", place.position)
}

/// Goes through a gate and back; returns what is wrong with it.
fn pass_gate(session: &mut Session, station: &str, zone: usize, gate: usize) -> Result<()> {
    session.face_gate(station, zone, gate)?;
    ensure!(is_blocked(session, gate)?, "it looks open when it is closed");
    ensure!(leave(session, 1.0)?, "no way through");
    // Backwards, and on: the player must not end up in the gate again.
    ensure!(leave(session, -1.0)?, "no way back");
    ensure!(session.zone() == Some(zone), "it leads back elsewhere");
    ensure!(!leave(session, -1.0)?, "thrown back");

    session.face_gate(station, zone, gate)?;
    session.game.remove_robots();
    let [ahead, back] = look_through(session, gate, &format!("{station}-{zone}-{gate}"))?;
    ensure!(ahead < 6.0, "the view ahead jumps: {ahead}");
    // In one corner of the game are two gates; the other one closes at once.
    let corner = station == "TIME" && zone == 1 && gate == 1;
    ensure!(back < 6.0 || corner, "the view back jumps: {back}");
    Ok(())
}

fn pass_gates(next: &AtomicUsize, gates: &[(String, usize, usize)]) -> Result<Vec<String>> {
    let mut session = session("LAB1")?;
    let mut wrong = Vec::new();
    while let Some((station, zone, gate)) = gates.get(next.fetch_add(1, Ordering::Relaxed)) {
        if let Err(error) = pass_gate(&mut session, station, *zone, *gate) {
            wrong.push(format!("gate {gate} of level {zone} in {station}: {error:#}"));
        }
    }
    Ok(wrong)
}

#[test]
#[ignore = "needs an original installation"]
fn gates_open_and_lead_both_ways() -> Result<()> {
    let gates = gates(&session("LAB1")?)?;
    let next = AtomicUsize::new(0);
    let wrong = thread::scope(|scope| {
        let threads: Vec<_> =
            (0..THREADS).map(|_| scope.spawn(|| pass_gates(&next, &gates))).collect();
        let join = |thread: thread::ScopedJoinHandle<_>| thread.join().expect("a test panicked");
        threads.into_iter().map(join).collect::<Result<Vec<_>>>()
    })?;
    let wrong = wrong.concat();
    println!("{} gates", gates.len());
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n"));
    Ok(())
}

#[test]
#[ignore = "needs an original installation"]
fn all_levels_can_be_played_and_saved() -> Result<()> {
    let names = session("LAB1")?.library.level_names();
    let next = AtomicUsize::new(0);
    let tallies = thread::scope(|scope| {
        let threads: Vec<_> =
            (0..THREADS).map(|_| scope.spawn(|| play_levels(&next, &names))).collect();
        let join = |thread: thread::ScopedJoinHandle<_>| thread.join().expect("a test panicked");
        threads.into_iter().map(join).collect::<Result<Vec<_>>>()
    })?;
    let sum = |value: fn(&Tally) -> usize| tallies.iter().map(value).sum::<usize>();
    let (robots, broken) = (sum(|t| t.robots), sum(|t| t.broken));
    println!("{robots} robots, {broken} broken, {} deaths", sum(|t| t.deaths));
    assert_eq!(sum(|t| t.levels), names.len());
    assert!(broken * 10 > robots, "fights do not work");
    Ok(())
}

/// Saves pictures of space into the folder `PICTURES`, if it is set.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn space_is_seen() -> Result<()> {
    use crate::cockpit::{Cockpit, Displays};
    use crate::sky::Sky;
    use parkan_space::flight::{BodyKind, Event, Flight, Target};
    use parkan_space::random::Random;
    use parkan_space::vector::{Frame as Axes, add, scale, unit};

    let folder = std::env::var_os("PARKAN").context("PARKAN is not set")?;
    let game = Path::new(&folder);
    let mut map = parkan_space::galaxy::create(&mut Random::new(5));
    let mut flight = Flight::new(&mut map, 5);
    let mut sky = Sky::open(game)?;
    let cockpit = Cockpit::open(game, &Library::open(game)?, sky.palette())?;
    sky.enter(&map, &flight)?;
    let mut frame = Frame::new(960, 720);
    let mut look = |name: &str, sky: &Sky, flight: &Flight| -> Result<usize> {
        sky.draw(&mut frame, flight, false);
        let lit = frame.pixels.iter().filter(|&&pixel| pixel != 0).count();
        cockpit.draw(&mut frame, &map, flight, Displays::default());
        cockpit.say(&mut frame, &[name]);
        if flight.player.is_dead() {
            cockpit.dead(&mut frame);
        }
        if let Some(folder) = std::env::var_os("PICTURES") {
            crate::save(&frame, &Path::new(&folder).join(format!("{name}.png")))?;
        }
        Ok(lit)
    };
    look("start", &sky, &flight)?;
    let bodies = flight.bodies.clone();
    for (i, body) in bodies.iter().enumerate() {
        let aside = if body.kind == BodyKind::Star { [0.0, 0.3, -1.0] } else { [0.5, 0.2, -1.0] };
        let way = unit(aside);
        flight.player.position = add(body.position, scale(way, body.radius * 5.0));
        flight.player.frame = Axes::default().facing(scale(way, -1.0));
        flight.player.target = Some(Target::Body(i));
        assert!(look(&format!("body{i}"), &sky, &flight)? > 20_000, "{:?}", body.kind);
    }
    let ship = flight.ships.values().next().context("no ships")?.clone();
    flight.ships.clear();
    flight.player.position = [2e6, 1e6, -2e6];
    flight.player.frame = Axes::default();
    for class in 0..parkan_space::class::CLASSES.len() {
        let mut ship = ship.clone();
        ship.class = class;
        let (column, row) = ((class % 5) as f64, (class / 5) as f64);
        ship.position =
            add(flight.player.position, [column * 80.0 - 160.0, row * 60.0 - 60.0, 230.0]);
        ship.frame = Axes::default().turned([-0.9, 0.3, 0.0]);
        flight.ships.insert(class as u32, ship);
    }
    let place = add(flight.player.position, [-60.0, 0.0, 200.0]);
    flight.events = vec![Event::Explosion(place, 30.0, 3)];
    sky.follow(&flight);
    flight.tick += 6;
    assert!(look("ships", &sky, &flight)? > 20_000);
    Ok(())
}
