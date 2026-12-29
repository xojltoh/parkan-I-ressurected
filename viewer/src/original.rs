//! Plays every level of an original installation without a window. Run with
//! `PARKAN="path/to/Parkan" cargo test -- --ignored`.

use crate::render::{Camera, Frame, dot, subtract};
use crate::session::{Controls, Session};
use crate::walk::{floor_below, obstacle};
use anyhow::{Context, Result, ensure};
use std::collections::HashSet;
use std::path::PathBuf;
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

/// Walks until the level changes; returns how long that took.
fn leave(session: &mut Session, ahead: f32) -> Result<Option<f32>> {
    session.take_arrival();
    for i in 0..60_u8 {
        session.advance(Controls { ahead, ..Controls::default() }, STEP)?;
        if session.take_arrival() {
            return Ok(Some(f32::from(i) * STEP));
        }
    }
    Ok(None)
}

fn pass_gates(next: &AtomicUsize, gates: &[(String, usize, usize)]) -> Result<usize> {
    let mut session = session("LAB1")?;
    let mut count = 0;
    while let Some((station, zone, gate)) = gates.get(next.fetch_add(1, Ordering::Relaxed)) {
        let name = || format!("gate {gate} of level {zone} in {station}");
        session.face_gate(station, *zone, *gate).with_context(name)?;
        let time = leave(&mut session, 1.0)?.with_context(name)?;
        ensure!(time > 0.4, "{} did not open visibly", name());
        // Backwards, and on: the player must not end up in the gate again.
        leave(&mut session, -1.0)?.with_context(|| format!("no way back through {}", name()))?;
        ensure!(session.zone() == Some(*zone), "{} leads back elsewhere", name());
        ensure!(leave(&mut session, -1.0)?.is_none(), "thrown back at {}", name());
        count += 1;
    }
    Ok(count)
}

#[test]
#[ignore = "needs an original installation"]
fn gates_open_and_lead_both_ways() -> Result<()> {
    let gates = gates(&session("LAB1")?)?;
    let next = AtomicUsize::new(0);
    let counts = thread::scope(|scope| {
        let threads: Vec<_> =
            (0..THREADS).map(|_| scope.spawn(|| pass_gates(&next, &gates))).collect();
        let join = |thread: thread::ScopedJoinHandle<_>| thread.join().expect("a test panicked");
        threads.into_iter().map(join).collect::<Result<Vec<_>>>()
    })?;
    println!("{} gates", gates.len());
    assert_eq!(counts.iter().sum::<usize>(), gates.len());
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
