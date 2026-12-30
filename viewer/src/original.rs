//! Plays every level of an original installation without a window. Run with
//! `PARKAN="path/to/Parkan" cargo test -- --ignored`.

use crate::film::Projector;
use crate::game::Game;
use crate::hud::Hud;
use crate::library::Library;
use crate::options::Options;
use crate::render::{Camera, Frame, Point, dot, subtract};
use crate::save::Save;
use crate::scene::Scene;
use crate::session::{Controls, Session};
use crate::voyage::{INTRODUCTION, Voyage};
use crate::walk::{EYE_HEIGHT, floor_below, obstacle};
use anyhow::{Context, Result, bail, ensure};
use parkan_space::campaign::Campaign;
use parkan_space::visit::{Place, Robots, Works};
use std::collections::HashSet;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, thread};
use winit::keyboard::KeyCode;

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
            controls.fire = [true; 2];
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
        session.snapshot().write(folder.path(), 0)?;
        session.restart()?;
        session.load(Save::read(folder.path(), 0)?.context("no save")?)?;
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
            session.stop_blinking();
            views(session, &mut frames[..2]);
        }
        let step = if near { STEP / 60.0 } else { STEP / 4.0 };
        session.advance(Controls { ahead: 1.0, ..Controls::default() }, step)?;
        if session.take_arrival() {
            session.stop_blinking();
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
    use crate::cockpit::Cockpit;
    use crate::display::Side;
    use crate::face::Speaker;
    use crate::pages::{Displays, Page};
    use crate::sky::Sky;
    use parkan_space::campaign::Campaign;
    use parkan_space::contact::Mood;
    use parkan_space::flight::{BodyKind, Event, Flight, Target};
    use parkan_space::vector::{Frame as Axes, add, scale, unit};

    let folder = std::env::var_os("PARKAN").context("PARKAN is not set")?;
    let game = Path::new(&folder);
    let mut campaign = Campaign::new(5, Vec::new());
    let (map, mut flight) = (campaign.map.clone(), campaign.flight.clone());
    let mut sky = Sky::open(game)?;
    let mut cockpit = Cockpit::open(game, &Library::open(game)?, sky.palette())?;
    sky.enter(&map, &flight)?;
    let mut frame = Frame::new(960, 720);
    let stars = crate::starchart::Stars::open(game, sky.palette())?;
    let mut look =
        |name: &str, sky: &Sky, flight: &Flight, shown: ([Page; 2], u8)| -> Result<usize> {
            sky.draw(&mut frame, flight, false);
            let lit = frame.pixels.iter().filter(|&&pixel| pixel != 0).count();
            cockpit.follow(flight);
            let (pages, ticks) = shown;
            let mut displays = Displays::default();
            (0..20).for_each(|_| displays.advance(|_| true));
            for (side, page) in Side::BOTH.into_iter().zip(pages) {
                displays.show(side, page);
            }
            (0..ticks).for_each(|_| displays.advance(|_| true));
            let speaker = Speaker::new((flight.tick % 8) as u8, Mood::Calm, None);
            campaign.flight = flight.clone();
            let chart = crate::starchart::Chart::new(&campaign);
            cockpit.draw(&mut frame, &campaign, &displays, Some(&speaker), (&chart, &stars));
            cockpit.say(&mut frame, &[(name, 0x00ff_ffff)]);
            if flight.player.is_dead() {
                cockpit.dead(&mut frame);
            }
            if let Some(folder) = std::env::var_os("PICTURES") {
                crate::save(&frame, &Path::new(&folder).join(format!("{name}.png")))?;
            }
            Ok(lit)
        };
    look("start", &sky, &flight, ([Page::Menu; 2], 20))?;
    let pages = [Page::Damage, Page::Connection];
    for ticks in [1, 4, 7] {
        look(&format!("opening{ticks}"), &sky, &flight, (pages, ticks))?;
    }
    let bodies = flight.bodies.clone();
    for (i, body) in bodies.iter().enumerate() {
        let aside = if body.kind == BodyKind::Star { [0.0, 0.3, -1.0] } else { [0.5, 0.2, -1.0] };
        let way = unit(aside);
        flight.player.position = add(body.position, scale(way, body.radius * 5.0));
        flight.player.frame = Axes::default().facing(scale(way, -1.0));
        flight.player.planet = Some(i);
        assert!(
            look(&format!("body{i}"), &sky, &flight, ([Page::Planet; 2], 20))? > 20_000,
            "{:?}",
            body.kind
        );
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
    assert!(look("ships", &sky, &flight, ([Page::Hold, Page::Tracking], 20))? > 20_000);
    let all = flight.ships.clone();
    for (&id, ship) in &all {
        let mut ship = ship.clone();
        ship.frame = Axes::default().turned([0.35, 0.15, 0.0]);
        let away = parkan_space::class::CLASSES[ship.class].size * 2.6;
        ship.position = add(flight.player.position, [0.0, -10.0, away]);
        flight.ships = [(id, ship)].into();
        look(&format!("behind{id}"), &sky, &flight, ([Page::Menu; 2], 20))?;
    }
    flight.ships = all;
    flight.player.systems[2] = 0;
    for class in 0..parkan_space::class::CLASSES.len() as u32 {
        flight.player.target = Some(Target::Ship(class));
        let ship = flight.ships.get_mut(&class).context("no such ship")?;
        ship.damage = 1 << (class % 6);
        let other = [Page::Hold, Page::Damage, Page::Connection][class as usize % 3];
        let pages = if class % 2 == 0 { [Page::Tracking, other] } else { [other, Page::Tracking] };
        flight.tick += 1;
        look(&format!("class{class}"), &sky, &flight, (pages, 20))?;
    }
    Ok(())
}

fn picture(name: &str, frame: &Frame) -> Result<()> {
    match env::var_os("PICTURES") {
        Some(folder) => crate::save(frame, &Path::new(&folder).join(format!("{name}.png"))),
        None => Ok(()),
    }
}

/// Falls into each pool, looks around, and gets out again.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn pools_are_left_again() -> Result<()> {
    let pools = [
        ("I_STAN04", [3700.0, 600.0], -240.0),
        ("I_STAN04", [7000.0, 600.0], -32.0),
        ("NEWLAB", [2450.0, -1000.0], -111.0),
    ];
    for (i, (level, [x, y], surface)) in pools.into_iter().enumerate() {
        let mut session = session(level)?;
        session.game.remove_robots();
        let mut frame = Frame::new(640, 480);
        session.camera.position = [x, y, surface + EYE_HEIGHT + 20.0];
        session.camera.pitch = -0.6;
        session.stand_up();
        session.draw(&mut frame, 0.0);
        picture(&format!("pool-{i}-above"), &frame)?;
        for _ in 0..200 {
            session.advance(Controls::default(), STEP)?;
        }
        ensure!(session.scene.is_under_water(session.camera.position), "{level} {i}: not wet");
        session.camera.pitch = 0.2;
        session.draw(&mut frame, 0.0);
        picture(&format!("pool-{i}-below"), &frame)?;
        // Swims up, and out in some direction.
        let start = session.camera;
        let is_out = (0..8).any(|turn| {
            session.camera = Camera { yaw: turn as f32 * 0.785, ..start };
            session.stand_up();
            let controls = Controls { ahead: 1.0, up: 1.0, ..Controls::default() };
            (0..900).any(|_| {
                let _ = session.advance(controls, STEP);
                let [x, y, z] = session.camera.position;
                let floor = floor_below(&session.scene, [x, y, z]);
                floor.is_some_and(|floor| floor > surface && (z - floor - EYE_HEIGHT).abs() < 1.0)
            })
        });
        ensure!(is_out, "{level} {i}: no way out");
    }
    Ok(())
}

/// Looks at all that a computer shows.
fn use_computer(voyage: &mut Voyage, session: &mut Session, place: &str) -> Result<()> {
    let mut frame = Frame::new(640, 480);
    session.go_to_screen()?;
    voyage.press(session, KeyCode::KeyE)?;
    ensure!(voyage.has_page(), "no computer");
    let keys = [
        ("news", KeyCode::PageDown),
        ("guide", KeyCode::PageUp),
        ("special", KeyCode::Tab),
        ("mission", KeyCode::Tab),
        ("before", KeyCode::Enter),
        ("trade", KeyCode::ArrowDown),
        ("goods", KeyCode::ArrowRight),
        ("bought", KeyCode::Escape),
        ("after", KeyCode::Escape),
    ];
    for (name, key) in keys {
        session.draw(&mut frame, 0.0);
        voyage.draw_page(&mut frame, session);
        picture(&format!("{name}-{place}"), &frame)?;
        voyage.press(session, key)?;
        if !voyage.has_page() || voyage.is_in_space() {
            break;
        }
    }
    Ok(())
}

/// Flies straight at a planet or moon from nearby.
fn land(voyage: &mut Voyage, session: &mut Session, body: usize) -> Result<()> {
    use parkan_space::vector::{add, scale, unit};

    let flight = &mut voyage.state.campaign.flight;
    let there = flight.bodies[body].clone();
    let up = unit([1.0, 0.5, -0.3]);
    let player = &mut flight.player;
    player.systems = [15; 8];
    player.position = add(there.position, scale(up, there.radius * 1.3));
    player.frame = player.frame.facing(scale(up, -1.0));
    (player.speed, player.throttle) = (2, 2);
    player.planet = Some(body);
    for _ in 0..600 {
        voyage.advance(session, &HashSet::new(), 0.16)?;
        if !voyage.is_in_space() {
            return Ok(());
        }
    }
    bail!("no landing on body {body} of system {}", voyage.state.campaign.flight.system)
}

/// Saves the game and goes on with what was saved.
fn save_and_load(voyage: &mut Voyage, session: &mut Session) -> Result<()> {
    let folder = tempfile::tempdir()?;
    let mut save = session.snapshot();
    save.voyage = Some(voyage.state.clone());
    save.write(folder.path(), 0)?;
    let save = Save::read(folder.path(), 0)?.context("no save")?;
    voyage.load(save.voyage.clone().context("no voyage")?)?;
    session.load(save)
}

/// The three machines of the story are started at their computers.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_story_ends_at_its_computers() -> Result<()> {
    use parkan_space::campaign::{KEY, LARGE_JUMPER, SMALL_JUMPER};
    use parkan_space::flight::{BodyKind, FUEL, PENETRATOR};

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let campaign = &mut voyage.state.campaign;
    let items = &mut campaign.flight.player.items;
    (items[SMALL_JUMPER], items[FUEL]) = (1, 1_000_000);
    for _ in 0..8 {
        campaign.tell();
    }
    campaign.flight.player.items[LARGE_JUMPER] = 1;
    campaign.flight.player.items[KEY] = 1;
    for _ in 0..4 {
        campaign.tell();
    }
    ensure!(campaign.story.step == 12, "step {}", campaign.story.step);
    let hegemount = campaign.story.vanished.context("no Hegemount")?;
    ensure!(campaign.jump(hegemount).is_ok(), "no way to Hegemount");
    let planets = |voyage: &Voyage, wanted: Option<usize>| {
        let mut bodies = voyage.state.campaign.flight.bodies.iter();
        bodies.position(|body| match body.kind {
            BodyKind::Planet(planet) => wanted.is_none_or(|wanted| wanted == planet),
            _ => false,
        })
    };

    for world in ["TIME", "TELE", "ARGUS"] {
        let campaign = &mut voyage.state.campaign;
        let wanted = match world {
            "TIME" => campaign.story.time_machine,
            "TELE" => campaign.story.teleport,
            _ => None,
        };
        ensure!(wanted.is_some() || world == "ARGUS", "nobody knows where {world} is");
        if let Some(planet) = wanted {
            let system = campaign.map.planets[planet].system;
            ensure!(system == campaign.flight.system || campaign.jump(system).is_ok(), "{world}");
            voyage.load(voyage.state.clone())?;
        }
        // For the shields of Hegemount and Argus.
        voyage.state.campaign.flight.player.items[PENETRATOR] = 1;
        let body = planets(&voyage, wanted).with_context(|| format!("no planet: {world}"))?;
        land(&mut voyage, &mut session, body)?;
        let stay = voyage.state.stay.clone().context("nowhere")?;
        ensure!(stay.world == world, "{} instead of {world}", stay.world);
        save_and_load(&mut voyage, &mut session)?;
        session.go_to_screen()?;
        let before = voyage.state.campaign.flight.time;
        // Guards that are left keep it locked.
        ensure!(!session.game.deeds().cleared, "nobody guards {world}");
        for cleared in [false, true] {
            if cleared {
                session.game.remove_crew();
            }
            voyage.press(&mut session, KeyCode::KeyE)?;
            ensure!(voyage.has_page(), "no computer in {world}");
            voyage.press(&mut session, KeyCode::Enter)?;
            let campaign = &voyage.state.campaign;
            let is_used = match world {
                "TIME" => campaign.flight.time != before,
                "TELE" => voyage.is_in_space(),
                _ => campaign.story.finished,
            };
            ensure!(is_used == cleared, "{world}: {is_used} with robots gone: {cleared}");
            while voyage.has_page() && !cleared {
                voyage.press(&mut session, KeyCode::Escape)?;
            }
        }
        if world == "TIME" {
            save_and_load(&mut voyage, &mut session)?;
            session.return_to_ship()?;
            voyage.press(&mut session, KeyCode::KeyE)?;
            voyage.press(&mut session, KeyCode::Enter)?;
            ensure!(voyage.is_in_space(), "no way back from the time machine");
            let campaign = &mut voyage.state.campaign;
            ensure!(campaign.jump(hegemount).is_ok(), "no way back to Hegemount");
            ensure!(planets(&voyage, None).is_some(), "Hegemount is not there");
            voyage.state.campaign.end_hegemount();
        }
        if world != "ARGUS" {
            voyage.films.stop();
        }
    }
    ensure!(voyage.films.is_showing(), "no film of the end");
    Ok(())
}

/// Lands everywhere in some systems, uses each computer, goes through a gate
/// if there is one, saves and loads, and flies on.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_space_game_can_be_played() -> Result<()> {
    use crate::pages::Page;
    use parkan_space::flight::{BodyKind, FUEL};

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let mut frame = Frame::new(640, 480);
    let keys = HashSet::new();
    voyage.draw_space(&mut frame);
    let mut worlds = HashSet::new();
    let mut landings = 0;
    for step in 0..12 {
        let system = voyage.state.campaign.flight.system;
        for body in 1..voyage.state.campaign.flight.bodies.len() {
            if voyage.state.campaign.flight.bodies[body].kind == BodyKind::Star {
                continue;
            }
            land(&mut voyage, &mut session, body)?;
            ensure!(voyage.films.is_showing(), "no film for body {body} of system {system}");
            voyage.films.stop();
            landings += 1;
            let stay = voyage.state.stay.clone().context("nowhere")?;
            worlds.insert(stay.world.clone());
            // One room at least, then the computer.
            play(&mut session, 1.0)?;
            session.draw(&mut frame, 0.0);
            session.game.remove_robots();
            use_computer(&mut voyage, &mut session, &format!("{step}-{body}"))
                .with_context(|| stay.world.clone())?;
            save_and_load(&mut voyage, &mut session)?;
            while !voyage.is_in_space() {
                // Back where the visit began.
                session.return_to_ship()?;
                voyage.press(&mut session, KeyCode::KeyE)?;
                voyage.press(&mut session, KeyCode::Enter)?;
                ensure!(voyage.is_in_space(), "no way back from {}", stay.world);
                voyage.films.stop();
            }
        }
        for _ in 0..20 {
            voyage.advance(&mut session, &keys, 0.16)?;
            if !voyage.is_in_space() {
                break;
            }
        }
        voyage.draw_space(&mut frame);
        picture(&format!("space-{step}"), &frame)?;
        voyage.press(&mut session, KeyCode::KeyM)?;
        for _ in 0..5 {
            voyage.advance(&mut session, &keys, 0.16)?;
        }
        voyage.draw_space(&mut frame);
        picture(&format!("map-{step}"), &frame)?;
        // A pilot who calls takes its display.
        let shown = [Page::Map, Page::Connection].map(|page| voyage.displays.find(page));
        ensure!(shown.iter().any(Option::is_some), "no map");
        voyage.press(&mut session, KeyCode::F7)?;
        let campaign = &mut voyage.state.campaign;
        campaign.flight.player.items[FUEL] = 100_000;
        campaign.flight.player.items[parkan_space::campaign::SMALL_JUMPER] = 1;
        let count = campaign.map.systems.len() - campaign.map.hidden;
        // Every run has another galaxy, and many stars have no planets.
        let next = (0..count)
            .map(|i| (system * 5 + step + 1 + i) % count)
            .find(|&next| next != system && !campaign.map.systems[next].planets.is_empty())
            .context("no planets")?;
        if campaign.jump(next).is_ok() {
            voyage.load(voyage.state.clone())?;
        }
    }
    println!("{landings} landings in {worlds:?}");

    ensure!(landings > 10, "only {landings} landings");
    Ok(())
}

#[test]
#[ignore = "needs an original installation in PARKAN"]
fn every_place_of_the_space_game_exists() -> Result<()> {
    use parkan_space::flight::BodyKind;
    use parkan_space::visit::Secret;

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let ship = *voyage.state.campaign.flight.ships.keys().next().context("no ships")?;
    let stay = voyage.state.campaign.board(ship).context("no ship")?;
    for world in session.library.world_names() {
        let mut stay = stay.clone();
        (stay.world, stay.robots, stay.finds) = (world.clone(), Robots::guards(9), vec![(13, 1)]);
        voyage.go_aboard(&mut session, stay).with_context(|| world.clone())?;
        voyage.films.stop();
        play(&mut session, 0.5).with_context(|| world.clone())?;
        voyage.state.stay = None;
    }
    // The end of the story is on the other map.
    voyage.teleport()?;
    let campaign = &mut voyage.state.campaign;
    let base = campaign.flight.bodies.iter().position(|b| matches!(b.kind, BodyKind::Planet(_)));
    let stay = campaign.land(base.context("no planet")?).context("no base")?;
    ensure!(stay.world == "ARGUS" && stay.secret == Some(Secret::Shield), "{stay:?}");
    Ok(())
}

/// Starts, flies to a planet, lands, looks at the computer, takes off, and
/// looks at a ship, with nothing but keys.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn keys_are_enough_to_land_and_fly_on() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let mut frame = Frame::new(640, 480);
    let none = HashSet::new();
    for landing in 0..3 {
        voyage.press(&mut session, KeyCode::KeyV)?;
        voyage.press(&mut session, KeyCode::KeyA)?;
        let mut ticks = 0;
        while voyage.is_in_space() {
            // Nobody at the keys fights back.
            voyage.state.campaign.flight.ships.clear();
            voyage.advance(&mut session, &none, 0.04)?;
            ticks += 1;
            if ticks == 50 {
                voyage.draw_space(&mut frame);
                picture(&format!("keys-{landing}-way"), &frame)?;
            }
            ensure!(!voyage.is_over(), "died on the way");
            ensure!(ticks < 25 * 180, "landing {landing} takes more than three minutes");
        }
        println!("landed after {} seconds", ticks / 25);
        voyage.films.stop();
        session.game.remove_robots();
        session.draw(&mut frame, 0.0);
        picture(&format!("keys-{landing}-aboard"), &frame)?;
        voyage.press(&mut session, KeyCode::KeyE)?;
        // The last line leads back to the ship.
        voyage.press(&mut session, KeyCode::ArrowUp)?;
        voyage.press(&mut session, KeyCode::Enter)?;
        ensure!(voyage.is_in_space(), "no way back from landing {landing}");
        voyage.films.stop();
        voyage.draw_space(&mut frame);
        picture(&format!("keys-{landing}-off"), &frame)?;
    }
    let start = std::time::Instant::now();
    for _ in 0..100 {
        voyage.draw_space(&mut frame);
    }
    println!("space: {:?} a picture", start.elapsed() / 100);
    Ok(())
}

#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_menu_is_drawn() -> Result<()> {
    use crate::keys::{Keys, Place};
    use crate::menu::{Choice, Menu};

    let mut menu = Menu::open(&PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?))?;
    menu.titles = (0..10).map(|i| format!("ALIOTH {i}, 01.02.97")).collect();
    let mut frame = Frame::new(640, 480);
    menu.draw(&mut frame, &Keys::default());
    picture("menu", &frame)?;
    menu.point([320, 165]);
    ensure!(menu.click([320, 165]) == Some(Choice::ShowSlots));
    menu.press(KeyCode::ArrowDown);
    menu.draw(&mut frame, &Keys::default());
    picture("slots", &frame)?;
    menu.point([320, 270]);
    ensure!(menu.click([320, 270]) == Some(Choice::Save(9)));
    ensure!(menu.press(KeyCode::Escape).is_none());
    ensure!(menu.press(KeyCode::Escape) == Some(Choice::Continue));
    ensure!(menu.click([400, 290]) == Some(Choice::ShowOptions));
    menu.titles = Options::default().titles();
    menu.draw(&mut frame, &Keys::default());
    picture("options", &frame)?;
    menu.press(KeyCode::ArrowDown);
    ensure!(menu.press(KeyCode::Enter) == Some(Choice::Change(1)));
    ensure!(menu.press(KeyCode::Escape).is_none());
    ensure!(menu.press(KeyCode::ArrowUp).is_none());
    ensure!(menu.press(KeyCode::Enter) == Some(Choice::Quit));
    for (name, place) in [("keys-space", Place::Space), ("keys-foot", Place::Foot)] {
        menu.show_keys(place);
        menu.draw(&mut frame, &Keys::default());
        picture(name, &frame)?;
    }
    Ok(())
}

/// The helmet and the bars without it, unhurt and hurt.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_helmet_shows_how_the_player_is() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let hud = Hud::open(&game, &session.library)?;
    let mut frame = Frame::new(640, 480);
    let mut seen = Vec::new();
    for (i, (health, ammo)) in
        [(100, [2000, 20, 10, 5]), (55, [900, 7, 3, 2]), (3, [0, 40, 0, 1])].into_iter().enumerate()
    {
        (session.game.player.health, session.game.player.ammo) = (health, ammo);
        session.game.choose_weapon(i + 1);
        for helmet in [true, false] {
            session.draw(&mut frame, 0.0);
            hud.draw(
                &mut frame,
                &session.game,
                &session.glass,
                &Options { helmet, ..Options::default() },
            );
            picture(&format!("helmet-{i}-{helmet}"), &frame)?;
            ensure!(!seen.contains(&frame.pixels), "{i} {helmet} looks like another one");
            seen.push(frame.pixels.clone());
        }
    }
    Ok(())
}

/// Broken robots vanish, and what can be picked up lies there instead.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn robots_leave_remains() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    // Away from the door the game starts at.
    session.camera.yaw += std::f32::consts::PI;
    let mut frame = Frame::new(640, 480);
    let mut after = |kind: usize| {
        session.break_robot(kind)?;
        for _ in 0..200 {
            session.advance(Controls::default(), 0.1)?;
        }
        session.stop_blinking();
        session.draw(&mut frame, 0.0);
        picture(&format!("remains-{kind}"), &frame)?;
        anyhow::Ok(frame.pixels.clone())
    };
    // Nothing is left of the one that flies.
    let empty = after(crate::robot::SMALLEST)?;
    for kind in 0..crate::robot::KINDS.len() {
        let is_empty = after(kind)? == empty;
        ensure!(is_empty == [2, 3].contains(&kind), "{kind} leaves nothing: {is_empty}");
    }
    Ok(())
}

/// Films end by the keys meant for it only, one or all of them.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn films_are_skipped() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    voyage.introduce();
    ensure!(voyage.films.take_sound().is_some(), "no introduction");
    for key in [KeyCode::SuperLeft, KeyCode::Tab, KeyCode::ShiftLeft] {
        voyage.press(&mut session, key)?;
        ensure!(voyage.films.is_showing() && voyage.films.take_sound().is_none(), "{key:?}");
    }
    voyage.press(&mut session, KeyCode::Space)?;
    ensure!(voyage.films.is_showing() && voyage.films.take_sound().is_some(), "no second film");
    voyage.press(&mut session, KeyCode::Escape)?;
    ensure!(!voyage.films.is_showing(), "the films go on");
    Ok(())
}

/// All five films that tell how the story begins are shown to their end.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_introduction_is_shown_to_its_end() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let mut frame = Frame::new(640, 480);
    voyage.introduce();
    let mut lengths = Vec::new();
    let mut tenths = 0;
    while voyage.films.is_showing() {
        if let Some(sound) = voyage.films.take_sound() {
            let seconds =
                sound.samples.len() as f32 / f32::from(sound.channels) / sound.rate as f32;
            let loudest = sound.samples.iter().fold(0.0_f32, |most, sample| most.max(sample.abs()));
            lengths.push((seconds, 0.0_f32, loudest));
        }
        if tenths % 50 == 0 {
            voyage.draw_film(&mut frame);
            picture(&format!("intro-{}-{tenths:04}", lengths.len()), &frame)?;
        }
        voyage.advance(&mut session, &HashSet::new(), 0.1)?;
        tenths += 1;
        lengths.last_mut().context("a film without sound")?.1 += 0.1;
        ensure!(tenths < 10_000, "no end");
    }
    println!("sound, shown, loudest: {lengths:.1?}");
    ensure!(lengths.len() == 5, "{lengths:?}");
    for (sound, shown, _) in lengths {
        ensure!((sound - shown).abs() < 2.0, "{sound} seconds of sound, {shown} of pictures");
    }
    Ok(())
}

/// A game begins with a transport that is chased, calls the player, and has
/// the first news of the story for those who come aboard.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn a_game_begins_with_a_call_for_help() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let mut frame = Frame::new(640, 480);
    // Pirates may be faster than the player.
    for _ in 0..5 {
        for seconds in 1..=50 {
            for _ in 0..10 {
                voyage.advance(&mut session, &HashSet::new(), 0.1)?;
            }
            if [9, 16, 32, 45, 50].contains(&seconds) {
                voyage.draw_space(&mut frame);
                picture(&format!("begin-{seconds}"), &frame)?;
            }
            if seconds == 9 {
                // The caller is the target; the arrows choose others and come back.
                let target = |voyage: &Voyage| voyage.state.campaign.flight.player.target;
                let caller = voyage.state.campaign.contact.clone().context("nobody calls")?;
                let first = Some(parkan_space::flight::Target::Ship(caller.ship));
                ensure!(target(&voyage) == first, "{caller:?} is not {:?}", target(&voyage));
                let class = voyage.state.campaign.flight.ships[&caller.ship].class;
                ensure!(
                    [parkan_space::class::CRUISER, parkan_space::class::CARGO].contains(&class),
                    "a transport of class {class}"
                );
                voyage.press(&mut session, KeyCode::ArrowRight)?;
                voyage.press(&mut session, KeyCode::ArrowLeft)?;
                ensure!(target(&voyage) == first, "{:?} after {caller:?}", target(&voyage));
            }
        }
        if voyage.state.campaign.contact.is_some() {
            break;
        }
        voyage.restart(&mut session)?;
    }
    let campaign = &mut voyage.state.campaign;
    let caller = campaign.contact.clone().context("nobody calls")?;
    let ship = &campaign.flight.ships[&caller.ship];
    ensure!(ship.role == parkan_space::flight::Role::Transport, "{caller:?}");
    let stay = campaign.board(caller.ship).context("not aboard")?;
    ensure!(stay.news.contains("LOOKING FOR JUMPER"), "{}", stay.news);
    Ok(())
}

/// Robots of every clan have something to say, and complain when hit.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn robots_speak() -> Result<()> {
    use crate::speech::{Feeling, Speech};
    use parkan_formats::dialogue::Topic;
    use parkan_space::random::Random;

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut random = Random::new(7);
    for clan in 0..9 {
        for topics in [None, Some([Topic::Mission, Topic::Repair].as_slice())] {
            for feeling in [Feeling::Bad, Feeling::Neutral, Feeling::Good] {
                let mut speech = Speech::open(&game, clan, topics)?;
                speech.wait(60.0);
                speech.greet(feeling, &mut random).context("silence")?;
                speech.wait(60.0);
                speech.complain(feeling, &mut random).context("no complaint")?;
            }
        }
    }
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let campaign = &mut voyage.state.campaign;
    let ship = *campaign.flight.ships.keys().next().context("no ships")?;
    let mut stay = campaign.board(ship).context("no ship")?;
    (stay.world, stay.robots) = ("LAB1".to_owned(), Robots::guards(50));
    voyage.go_aboard(&mut session, stay)?;
    voyage.films.stop();
    // Where one lands nobody is.
    let mut speech = session.game.speech.clone();
    speech.wait(60.0);
    ensure!(speech.greet(Feeling::Neutral, &mut random).is_some(), "no lines for the visit");
    let mut tries = 0;
    while session.game.robot_places().is_empty() {
        session.change_level(false)?;
        tries += 1;
        ensure!(tries < 100, "no robots");
    }
    session.game.speech = speech;
    let mut frame = Frame::new(640, 480);
    let robot = session.game.robot_places()[0];
    session.camera.position = [robot[0], robot[1], robot[2] + 160.0];
    let arrival = session.game.message().map(str::to_owned);
    for _ in 0..25 * 20 {
        session.advance(Controls::default(), 0.04)?;
        let message = session.game.message().map(str::to_owned);
        if message.is_some() && message != arrival {
            println!("{message:?}");
            session.draw(&mut frame, 0.0);
            return picture("robot-speaks", &frame);
        }
    }
    anyhow::bail!("nobody speaks")
}

/// The map is on a display: clicks turn it, show more or less of it, choose a
/// star, and jump there.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_mouse_jumps_to_a_star() -> Result<()> {
    use crate::pages::Page;
    use parkan_space::flight::FUEL;

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let mut frame = Frame::new(640, 480);
    let mut wait = |voyage: &mut Voyage, session: &mut Session, name: &str| -> Result<()> {
        for _ in 0..12 {
            voyage.advance(session, &HashSet::new(), 0.08)?;
            voyage.films.stop();
        }
        voyage.draw_space(&mut frame);
        picture(name, &frame)
    };
    // Whoever is near would be shown instead.
    voyage.state.campaign.flight.ships.clear();
    voyage.press(&mut session, KeyCode::F3)?;
    wait(&mut voyage, &mut session, "map-planets")?;
    ensure!(voyage.displays.pages() == [Page::Map, Page::Planet], "{:?}", voyage.displays.pages());
    let click = |voyage: &mut Voyage, session: &mut Session, at| {
        voyage.point(at);
        voyage.click(session)
    };
    click(&mut voyage, &mut session, [20, 330])?;
    ensure!(voyage.displays.pages() == [Page::Map, Page::Planet], "there is no jumper yet");
    let campaign = &mut voyage.state.campaign;
    campaign.flight.player.items[FUEL] = 100_000;
    campaign.flight.player.items[parkan_space::campaign::SMALL_JUMPER] = 1;
    let here = campaign.flight.system;
    for name in ["map-stars", "map-groups", "map-sectors"] {
        click(&mut voyage, &mut session, [20, 330])?;
        voyage.point([100, 390]);
        wait(&mut voyage, &mut session, name)?;
        ensure!(voyage.displays.pages() == [Page::Map, Page::Star]);
    }
    // Another sector, a group there, and a star of that.
    let mut choose = |voyage: &mut Voyage, session: &mut Session, name: &str| -> Result<()> {
        let before = voyage.chart_star();
        let places = (349..434).step_by(5).flat_map(|y| (47..154).step_by(5).map(move |x| [x, y]));
        for place in places {
            click(voyage, session, place)?;
            if voyage.chart_star() != before {
                return wait(voyage, session, name);
            }
        }
        anyhow::bail!("nothing else to choose: {name}")
    };
    choose(&mut voyage, &mut session, "map-other-sector")?;
    for name in ["map-other-group", "map-other-star"] {
        voyage.point([170, 440]);
        voyage.click(&mut session)?;
        choose(&mut voyage, &mut session, name)?;
    }
    // While the button is held.
    voyage.point([20, 390]);
    voyage.click(&mut session)?;
    for _ in 0..6 {
        voyage.advance(&mut session, &HashSet::new(), 0.04)?;
    }
    voyage.release();
    let star = voyage.chart_star();
    voyage.point([540, 440]);
    voyage.click(&mut session)?;
    let system = voyage.state.campaign.flight.system;
    ensure!(system == star && system != here, "no jump to {star}");
    let mut frame = Frame::new(640, 480);
    for step in 0..9 {
        voyage.advance(&mut session, &HashSet::new(), 0.08)?;
        voyage.films.stop();
        voyage.draw_space(&mut frame);
        if step % 4 == 0 {
            picture(&format!("jump-{step}"), &frame)?;
        }
    }
    Ok(())
}

/// Shift is the spyglass of those who stand, and speed for those who walk; the
/// view goes along with a shot; and whoever is stuck gets back to the entrance.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_view_is_near_and_follows_shots() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    session.game.remove_robots();
    let hud = crate::hud::Hud::open(&game, &session.library)?;
    let mut frame = Frame::new(640, 480);
    let start = session.camera;
    // The view may still settle by a hair.
    let is_at_start = |session: &Session| {
        let [x, y, z] = subtract(session.camera.position, start.position);
        x.hypot(y).hypot(z) < 5.0
    };
    let looks = Controls { fast: true, ahead: 0.0, ..Controls::default() };
    let mut show = |session: &Session, name: &str| {
        session.draw(&mut frame, 0.3);
        hud.draw(&mut frame, &session.game, &session.glass, &Options::default());
        picture(name, &frame)
    };
    for step in 0..40 {
        session.advance(looks, 0.05)?;
        if step == 7 || step == 39 {
            show(&session, &format!("spyglass-{step}"))?;
        }
    }
    ensure!(session.glass.zoom() > 4.0 && is_at_start(&session));
    session.advance(Controls { ahead: 1.0, ..looks }, 0.05)?;
    ensure!(is_at_start(&session), "nobody walks with it");
    for _ in 0..20 {
        session.advance(Controls { ahead: 1.0, ..Controls::default() }, 0.05)?;
        session.advance(Controls { ahead: 1.0, ..looks }, 0.05)?;
    }
    ensure!(session.glass.zoom() < 1.01 && !is_at_start(&session));

    session.game.follows_shots = true;
    session.advance(Controls { fire: [false, true], ..Controls::default() }, 0.01)?;
    ensure!(session.game.followed().is_some(), "nothing was shot");
    show(&session, "with-the-shot")?;
    ensure!(session.get_free() && is_at_start(&session));
    Ok(())
}

/// What happens on landing is told there, and not when back in space.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn old_messages_do_not_come_back() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    voyage.say("PICKED UP: 27 FUEL");
    voyage.state.campaign.messages.push("NEWS".to_owned());
    let stay = voyage.state.campaign.go_inside();
    voyage.go_aboard(&mut session, stay)?;
    ensure!(session.game.message() == Some("NEWS"), "{:?}", session.game.message());
    ensure!(voyage.message_count() == 0 && voyage.state.campaign.messages.is_empty());
    Ok(())
}

/// Every clan has a face that speaks.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn pilots_are_seen_when_they_speak() -> Result<()> {
    use parkan_space::contact::{Contact, Mood};

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let mut frame = Frame::new(640, 480);
    let id = *voyage.state.campaign.flight.ships.keys().next().context("no ships")?;
    let moods = [Mood::Calm, Mood::Friendly, Mood::Alarmed, Mood::Angry];
    for (clan, mood) in (0..8).zip(moods.into_iter().cycle()) {
        let campaign = &mut voyage.state.campaign;
        let ship = campaign.flight.ships.get_mut(&id).context("the ship is gone")?;
        ship.clan = clan;
        campaign.flight.player.target = Some(parkan_space::flight::Target::Ship(id));
        let text = format!("I AM OF CLAN {clan}");
        campaign.contact = Some(Contact { ship: id, text, mood, offer: None });
        voyage.draw_space(&mut frame);
        let before = frame.pixels.clone();
        for _ in 0..10 {
            voyage.advance(&mut session, &HashSet::new(), 0.06)?;
        }
        voyage.draw_space(&mut frame);
        picture(&format!("face-{clan}"), &frame)?;
        let changes = |row: usize| {
            let display = row * 640 + 30..row * 640 + 170;
            frame.pixels[display.clone()] != before[display]
        };
        ensure!((320..450).any(changes), "no face of clan {clan}");
    }
    Ok(())
}

/// The mouse works a computer: a deal that is cancelled leaves no trace.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn a_trade_can_be_cancelled_or_made() -> Result<()> {
    use parkan_space::flight::{BodyKind, FUEL};

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let campaign = &mut voyage.state.campaign;
    campaign.flight.player.items[FUEL] = 5000;
    let planet =
        campaign.flight.bodies.iter().position(|body| matches!(body.kind, BodyKind::Planet(_)));
    campaign.stores.iter_mut().for_each(|store| store.stock[0] = 5.0);
    let stay = campaign.land(planet.context("no planet")?).context("no landing")?;
    voyage.go_aboard(&mut session, stay)?;
    voyage.films.stop();
    session.go_to_screen()?;
    voyage.press(&mut session, KeyCode::KeyE)?;
    let mut click = |voyage: &mut Voyage, x, y| {
        voyage.point([x, y]);
        voyage.click(&mut session)
    };
    let missiles = |voyage: &Voyage| voyage.state.campaign.flight.player.items[0];
    let old = missiles(&voyage);
    // To the trade, buy one, and cancel; then again, and accomplish it.
    for (end, bought) in [([516, 95], 0), ([236, 327], 1)] {
        click(&mut voyage, 240, 326)?;
        click(&mut voyage, 380, 248)?;
        ensure!(missiles(&voyage) == old + 1, "nothing was bought");
        click(&mut voyage, end[0], end[1])?;
        ensure!(missiles(&voyage) == old + bought, "the end is wrong");
    }
    click(&mut voyage, 516, 95)?;
    ensure!(!voyage.has_page(), "the computer is still on");
    Ok(())
}

/// Films come with landings, docking and death, and a key leaves them out.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn films_are_shown_on_the_way() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let mut frame = Frame::new(640, 480);
    let none = HashSet::new();
    let mut watch = |voyage: &mut Voyage, session: &mut Session, name: &str| -> Result<u32> {
        let mut tenths = 0;
        while voyage.films.is_showing() {
            voyage.advance(session, &none, 0.1)?;
            tenths += 1;
            if tenths % 50 == 0 {
                voyage.draw_film(&mut frame);
                picture(&format!("film-{name}-{tenths:03}"), &frame)?;
            }
            ensure!(tenths < 3000, "{name} has no end");
        }
        Ok(tenths)
    };
    // Some systems have two suns, which come first.
    let mut bodies = 0..voyage.state.campaign.flight.bodies.len();
    let stay = bodies.find_map(|body| voyage.state.campaign.land(body)).context("no planet")?;
    voyage.go_aboard(&mut session, stay)?;
    let sound = voyage.films.take_sound().context("no sound")?;
    ensure!(sound.samples.len() > 22050 && voyage.films.is_in_cockpit());
    // The landing itself and the way through the hatch.
    ensure!(watch(&mut voyage, &mut session, "landing")? > 100);
    session.game.remove_robots();
    for key in [KeyCode::KeyE, KeyCode::ArrowUp, KeyCode::Enter] {
        voyage.press(&mut session, key)?;
    }
    ensure!(voyage.is_in_space() && voyage.films.is_showing());
    ensure!(watch(&mut voyage, &mut session, "start")? > 70);

    let ship = *voyage.state.campaign.flight.ships.keys().next().context("no ships")?;
    let stay = voyage.state.campaign.board(ship).context("no ship")?;
    voyage.go_aboard(&mut session, stay)?;
    ensure!(voyage.films.is_in_cockpit(), "no film of docking");
    voyage.press(&mut session, KeyCode::Escape)?;
    ensure!(!voyage.films.is_showing(), "a key does not end films");
    voyage.state.stay = None;

    voyage.state.campaign.flight.player.systems = [0; 8];
    voyage.advance(&mut session, &none, 0.04)?;
    ensure!(voyage.films.is_showing() && !voyage.films.is_in_cockpit(), "no film of death");
    watch(&mut voyage, &mut session, "death")?;
    voyage.advance(&mut session, &none, 0.04)?;
    ensure!(!voyage.films.is_showing(), "death is shown twice");
    Ok(())
}

/// All five films of the introduction, one after another.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_introduction_is_shown() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut films = Projector::new(&game);
    films.show(INTRODUCTION.map(str::to_owned));
    let mut frame = Frame::new(640, 480);
    let (mut sounds, mut tenths) = (0, 0);
    while films.is_showing() {
        sounds += usize::from(films.take_sound().is_some());
        if tenths % 200 == 100 {
            films.draw(&mut frame);
            picture(&format!("introduction-{tenths:04}"), &frame)?;
        }
        films.advance(0.1);
        tenths += 1;
        ensure!(tenths < 3000, "the introduction has no end");
    }
    ensure!(sounds == INTRODUCTION.len(), "only {sounds} films were shown");
    ensure!(tenths > 1400, "the introduction ends after {tenths} tenths");
    Ok(())
}

/// How far it is to the nearest wall around a place, up to `most`.
fn room_around(scene: &Scene, [x, y, z]: Point, most: f32) -> f32 {
    let distance = |i: u8| {
        let (sin, cos) = (f32::from(i) * std::f32::consts::TAU / 24.0).sin_cos();
        let wall = obstacle(scene, [x, y, z], [x + cos * most, y + sin * most, z]);
        wall.map_or(most, |part| part * most)
    };
    (0..24).map(distance).fold(most, f32::min)
}

/// Robots walk around for some seconds without getting stuck in walls.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn robots_keep_away_from_walls() -> Result<()> {
    let names = session("LAB1")?.library.level_names();
    let (next, names) = (AtomicUsize::new(0), &names);
    // Moments of robots: all of them, and those too near to a wall.
    let watch = || -> Result<[usize; 2]> {
        let mut moments = [0; 2];
        while let Some(name) = names.get(next.fetch_add(4, Ordering::Relaxed)) {
            let mut session = session(name)?;
            for _ in 0..200 {
                session.advance(Controls::default(), 0.05)?;
                for [x, y, z] in session.game.robot_places() {
                    let room = room_around(&session.scene, [x, y, z + 100.0], 60.0);
                    moments[0] += 1;
                    moments[1] += usize::from(room < 40.0);
                }
            }
        }
        Ok(moments)
    };
    let [all, near] = thread::scope(|scope| {
        let threads: Vec<_> = (0..THREADS).map(|_| scope.spawn(watch)).collect();
        let join = |thread: thread::ScopedJoinHandle<_>| thread.join().expect("a test panicked");
        threads.into_iter().map(join).try_fold([0, 0], |sum: [usize; 2], moments| {
            let moments: [usize; 2] = moments?;
            Ok::<_, anyhow::Error>([sum[0] + moments[0], sum[1] + moments[1]])
        })
    })?;
    println!("{near} of {all} moments near a wall");
    ensure!(all > 1000 && near * 10 < all, "robots are at walls: {near} of {all} moments");
    Ok(())
}

/// The player flies on by walking into the cockpit of the ship, where nothing
/// heals away from the place for it.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn walking_into_the_cockpit_leads_back_to_space() -> Result<()> {
    use parkan_space::flight::BodyKind;

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let campaign = &mut voyage.state.campaign;
    let bodies = &campaign.flight.bodies;
    let planet = bodies.iter().position(|body| matches!(body.kind, BodyKind::Planet(_)));
    let planet = campaign.land(planet.context("no planet")?).context("no landing")?;
    let own_ship = campaign.go_inside();
    let mut frame = Frame::new(640, 480);
    for (i, stay) in [planet, own_ship].into_iter().enumerate() {
        voyage.go_aboard(&mut session, stay)?;
        voyage.films.stop();
        session.game.remove_robots();
        session.game.player.health = 20;
        for _ in 0..40 {
            session.advance(Controls::default(), 0.04)?;
        }
        ensure!(session.game.player.health == 20, "healed at the door");
        voyage.advance(&mut session, &HashSet::new(), 0.04)?;
        ensure!(!voyage.is_in_space(), "one begins outside of the cockpit");
        for _ in 0..25 {
            session.advance(Controls { ahead: 1.0, ..Controls::default() }, 0.04)?;
        }
        ensure!(!session.is_in_cockpit(), "the first steps lead back into space");
        session.turn(PI - session.camera.yaw, -session.camera.pitch);
        session.draw(&mut frame, 0.0);
        picture(&format!("cockpit-door-{i}"), &frame)?;
        for _ in 0..100 {
            session.advance(Controls { ahead: 1.0, ..Controls::default() }, 0.04)?;
            voyage.advance(&mut session, &HashSet::new(), 0.04)?;
            if voyage.is_in_space() {
                break;
            }
        }
        ensure!(voyage.is_in_space() && voyage.films.is_showing(), "visit {i} does not end");
        voyage.films.stop();
    }
    Ok(())
}

/// Dangerous rooms and walls that heal are known in all levels, and work.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn rooms_are_dangerous_and_walls_heal() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let library = Library::open(&game)?;
    let (mut dangers, mut healers) = (Vec::new(), Vec::new());
    for name in library.level_names() {
        let (scene, _) = library.load(&name, None)?;
        dangers.extend(scene.rooms.iter().filter_map(|room| room.danger));
        healers.extend(scene.healers.iter().map(|&place| (name.clone(), place)));
        for (corners, room) in &scene.grounds {
            ensure!(usize::from(*room) < scene.rooms.len(), "{name}: {corners:?}");
        }
    }
    ensure!((dangers.len(), healers.len()) == (73, 4), "{} {}", dangers.len(), healers.len());
    for (name, place) in healers {
        let mut session = Session::open(&game, &name)?;
        session.game.remove_robots();
        session.game.player.health = 1;
        let [x, y, z] = place;
        // One side of it is outside of the level.
        let sides = [80.0, -80.0].map(|away| [x, y + away, z]);
        let inside = |side: &Point| crate::walk::room_at(&session.scene, *side).is_some();
        let [x, y, z] = sides.into_iter().find(inside).context("no room before it")?;
        let floor = floor_below(&session.scene, [x, y, z]).context("no floor")?;
        session.camera.position = [x, y, floor + EYE_HEIGHT];
        session.stand_up();
        session.turn(if y > place[1] { -PI / 2.0 } else { PI / 2.0 } - session.camera.yaw, 0.0);
        let mut frame = Frame::new(640, 480);
        session.draw(&mut frame, 0.0);
        picture(&format!("healer-{name}"), &frame)?;
        session.advance(Controls::default(), 0.5)?;
        ensure!(session.game.player.health > 10, "{name} does not heal");
    }
    Ok(())
}

fn click(voyage: &mut Voyage, session: &mut Session, at: [usize; 2]) -> Result<()> {
    voyage.point(at);
    voyage.click(session)?;
    Ok(())
}

/// Everything in the cockpit can be clicked, and the way inside leads back.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_cockpit_is_clicked() -> Result<()> {
    use crate::controls::Shape;
    use crate::display::Side;
    use crate::pages::Page;
    use crate::starchart::Way;

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let mut frame = Frame::new(960, 720);
    ensure!(!voyage.is_pointing());
    voyage.click_right();
    ensure!(voyage.is_pointing() && voyage.displays.pages() == [Page::Menu; 2]);
    for (i, at) in [[88, 395], [88, 350], [150, 350], [330, 15], [55, 275]].into_iter().enumerate()
    {
        voyage.point(at);
        voyage.draw_space(&mut frame);
        picture(&format!("cockpit-{i}"), &frame)?;
    }
    click(&mut voyage, &mut session, [600, 15])?;
    ensure!(voyage.state.campaign.flight.player.shares.0 == [0, 1, 0, 0], "no energy for the gun");
    click(&mut voyage, &mut session, [150, 270])?;
    ensure!(voyage.state.campaign.flight.player.missile == 1);
    click(&mut voyage, &mut session, [20, 295])?;
    ensure!(voyage.state.campaign.flight.player.throttle == 0);
    click(&mut voyage, &mut session, [88, 350])?;
    ensure!(voyage.displays.page(Side::Left) == Page::Hold);
    voyage.click_right();
    ensure!(voyage.displays.page(Side::Left) == Page::Menu, "no way back to the menu");
    click(&mut voyage, &mut session, [150, 350])?;
    ensure!(voyage.displays.pages() == [Page::Map, Page::Planet], "no star map");
    for (at, way) in [([500, 390], Way::Left), ([580, 390], Way::Right)] {
        let before = voyage.state.campaign.flight.player.planet;
        click(&mut voyage, &mut session, at)?;
        ensure!(voyage.shape() == Shape::To(way));
        ensure!(voyage.state.campaign.flight.player.planet != before, "the same planet");
    }
    for _ in 0..25 {
        voyage.advance(&mut session, &HashSet::new(), 0.04)?;
    }
    voyage.draw_space(&mut frame);
    picture("cockpit-planet", &frame)?;
    voyage.point([88, 350]);
    voyage.click_right();
    ensure!(voyage.displays.page(Side::Left) == Page::Menu);

    let before = voyage.state.campaign.flight.player.clone();
    voyage.point([90, 440]);
    voyage.click(&mut session)?;
    ensure!(!voyage.is_in_space(), "not inside");
    voyage.films.stop();
    for i in 0..4_u8 {
        session.draw(&mut frame, 0.0);
        picture(&format!("inside-{i}"), &frame)?;
        session.turn(std::f32::consts::FRAC_PI_2, 0.0);
    }
    voyage.press(&mut session, KeyCode::KeyE)?;
    voyage.draw_page(&mut frame, &session);
    picture("inside-computer", &frame)?;
    voyage.press(&mut session, KeyCode::Enter)?;
    ensure!(voyage.is_in_space(), "no way back");
    ensure!(voyage.state.campaign.flight.player.items == before.items);
    voyage.films.stop();
    for key in [KeyCode::KeyX, KeyCode::Digit8] {
        voyage.state.campaign.flight.player.speed = 0;
        voyage.press(&mut session, key)?;
        for _ in 0..30 {
            voyage.advance(&mut session, &HashSet::from([key]), 0.04)?;
        }
        let player = &voyage.state.campaign.flight.player;
        ensure!(player.speed > player.cruise(), "{key:?} is no boost: {}", player.speed);
    }
    click(&mut voyage, &mut session, [210, 350])?;
    ensure!(!voyage.is_pointing(), "the mouse does not steer again");
    Ok(())
}

/// Who comes near is seen on both displays; others are chosen with the mouse or
/// the arrows without moving them, and when all are gone, menus come back.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn displays_follow_the_ships_nearby() -> Result<()> {
    use crate::pages::Page;
    use parkan_space::flight::{Role, Target};
    use parkan_space::vector::{add, scale};

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    let mut frame = Frame::new(960, 720);
    let mut wait = |voyage: &mut Voyage, session: &mut Session, name: &str| -> Result<()> {
        for _ in 0..30 {
            voyage.advance(session, &HashSet::new(), 0.04)?;
        }
        voyage.draw_space(&mut frame);
        picture(&format!("near-{name}"), &frame)
    };
    let campaign = &mut voyage.state.campaign;
    campaign.map.systems[campaign.flight.system].event = 0;
    let flight = &mut campaign.flight;
    let (frame_of_player, start) = (flight.player.frame, flight.player.position);
    let mut ship = flight.ships.values().next().context("no ships")?.clone();
    ship.role = Role::Transport;
    (ship.speed, ship.damage) = (0, 0);
    flight.ships.clear();
    for (id, aside) in [(1, -400.0), (2, 400.0)] {
        let way = add(scale(frame_of_player.ahead, 1500.0), scale(frame_of_player.right, aside));
        ship.position = add(start, way);
        ship.clan = id;
        flight.ships.insert(id.into(), ship.clone());
    }
    let target = |voyage: &Voyage| voyage.state.campaign.flight.player.target;
    wait(&mut voyage, &mut session, "call")?;
    ensure!(target(&voyage) == Some(Target::Ship(1)), "nobody is looked at");
    let pages = voyage.displays.pages();
    ensure!(pages[0] == Page::Connection && pages[1] != Page::Menu, "{pages:?}");
    voyage.click_right();
    click(&mut voyage, &mut session, [500, 200])?;
    ensure!(target(&voyage) == Some(Target::Ship(2)), "the click does not mark");
    wait(&mut voyage, &mut session, "other")?;
    ensure!(voyage.displays.page(crate::display::Side::Left) == Page::Connection);
    voyage.press(&mut session, KeyCode::ArrowRight)?;
    ensure!(target(&voyage) == Some(Target::Ship(1)), "the arrow does not");
    // The other one, on the radar.
    click(&mut voyage, &mut session, [330, 376])?;
    ensure!(target(&voyage) == Some(Target::Ship(2)), "nor does the radar");
    voyage.state.campaign.flight.ships.clear();
    wait(&mut voyage, &mut session, "silent")?;
    ensure!(target(&voyage).is_none());
    wait(&mut voyage, &mut session, "nobody")?;
    let pages = voyage.displays.pages();
    ensure!(!pages.contains(&Page::Connection) && !pages.contains(&Page::Tracking), "{pages:?}");
    voyage.state.campaign.notes = vec!["A NOTE".to_owned(), "ANOTHER ONE".to_owned()];
    click(&mut voyage, &mut session, [588, 268])?;
    wait(&mut voyage, &mut session, "note")
}

/// A ship that is marked is shot at with the next click, also when the
/// autopilot flies; and a silent gun has a reason.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_left_button_shoots() -> Result<()> {
    use parkan_space::player::Shares;

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let mut session = Session::open(&game, "LAB1")?;
    let mut voyage = Voyage::open(&game, &session)?;
    voyage.state.campaign.flight.ships.clear();
    let shoot = |voyage: &mut Voyage, session: &mut Session| -> Result<bool> {
        voyage.is_firing = true;
        voyage.state.campaign.flight.player.charge = 5;
        let mut has_shot = false;
        // Longer than the pause between shots.
        for _ in 0..20 {
            voyage.advance(session, &HashSet::new(), 0.04)?;
            has_shot |= voyage.state.campaign.flight.player.charge < 5;
        }
        Ok(has_shot)
    };
    voyage.click_right();
    voyage.point([300, 150]);
    ensure!(voyage.is_pointing() && voyage.click(&mut session)?, "the click does not shoot");
    ensure!(!voyage.is_pointing() && shoot(&mut voyage, &mut session)?, "nothing is shot");
    voyage.press(&mut session, KeyCode::KeyV)?;
    voyage.press(&mut session, KeyCode::KeyA)?;
    ensure!(voyage.state.campaign.flight.player.autopilot);
    ensure!(shoot(&mut voyage, &mut session)?, "the autopilot keeps the gun silent");
    voyage.state.campaign.flight.player.shares = Shares([0, 0, 0, 1]);
    let before = voyage.message_count();
    shoot(&mut voyage, &mut session)?;
    ensure!(voyage.state.campaign.flight.player.charge == 0);
    ensure!(voyage.message_count() == before + 1, "nobody knows why the gun is silent");
    Ok(())
}

/// The first ship of the story mostly holds out against the pirates until they
/// leave. Nothing protects it in the original, so that it may be lost.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn the_first_transport_holds_out() -> Result<()> {
    use parkan_space::campaign::Campaign;
    use parkan_space::player::Controls;

    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let scenes = crate::voyage::read_scenes(&game)?;
    let mut lost = Vec::new();
    for seed in 0..200 {
        let mut campaign = Campaign::new(seed, scenes.clone());
        let mut fly = |seconds: u64| {
            for _ in 0..seconds * parkan_space::flight::TICKS_PER_SECOND {
                campaign.advance(&Controls::default());
            }
            campaign.contact.as_ref().map(|contact| contact.ship)
        };
        let transport = fly(9).context("nobody calls")?;
        fly(51);
        match campaign.flight.ships.get(&transport) {
            Some(ship) => println!("{seed}: class {} hull {}", ship.class, ship.hull),
            None => lost.push(seed),
        }
    }
    println!("lost: {lost:?}");
    ensure!(lost.len() <= 10, "{} of 200 lost: {lost:?}", lost.len());
    Ok(())
}

/// Whoever goes everywhere in a small colony finds what is rare there, unless
/// it is where only larger ones have a way, and most of the guards.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn rare_things_are_found() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let library = Library::open(&game)?;
    let mut assets = crate::assets::Assets::open(&game, &library)?;
    let works = Works { shafts: 1, shops: 1 };
    let mut stay = Campaign::new(1, Vec::new()).go_inside();
    (stay.own, stay.free, stay.works) = (false, false, Some(works));
    stay.place = Place::Planet(0, 0);
    stay.robots = Robots { guards: 8, miners: 2, workers: 2 };
    stay.finds = vec![(7, 3), (24, 1)];
    for name in library.world_names() {
        let is_story = ["JUMPER", "TIME", "TELE", "PRICH"].contains(&name.as_str());
        if !is_story && !name.starts_with("LAB") {
            continue;
        }
        let world = library.world(&name)?.context("no world")?;
        let extent = library.survey(&world, stay.works)?;
        let levels = world.zones.iter().map(|zone| library.raw_level(&zone.level));
        let levels: Vec<_> = levels.collect::<Result<_>>()?;
        let there = crate::works::reachable(&world, &levels, stay.works);
        let zones = world.zones.iter().zip(there).filter_map(|(zone, there)| there.then_some(zone));
        let scenes = zones.map(|zone| Ok(library.load(&zone.level, stay.works)?.0));
        let scenes: Vec<_> = scenes.collect::<Result<_>>()?;
        let (mut rare, mut robots, mut usual) = (0, 0, 0);
        for seed in 0..50 {
            let mut game = Game::visit(seed, extent, &stay, 0, None);
            for (i, scene) in scenes.iter().enumerate() {
                game.prepare(&i.to_string(), scene, [0.0; 3], &mut assets, &library.palette)?;
            }
            let (items, there) = game.inventory();
            rare += items.iter().filter(|&&item| item == 24).count();
            usual += items.iter().filter(|&&item| item == 7).count();
            robots += there;
        }
        println!("{name}: {extent:?} rare {rare} usual {usual} robots {robots}");
        ensure!(rare > 30, "{name}: only {rare} of 50 rare things");
        ensure!(name.starts_with("LAB") || rare == 50, "{name}: the story needs it");
        ensure!(usual > 100 && robots > 300, "{name}: {usual} things and {robots} robots");
    }
    Ok(())
}

/// Whatever a planet lacks, what is rare there can be found, and what is closed
/// shows it.
#[test]
#[ignore = "needs an original installation in PARKAN"]
fn mines_and_plants_are_as_large_as_those_of_the_planet() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let library = Library::open(&game)?;
    for name in library.world_names() {
        let world = library.world(&name)?.context("no world")?;
        let extent = |shafts, shops| library.survey(&world, Some(Works { shafts, shops }));
        let (none, some, all) = (extent(0, 0)?, extent(2, 1)?, library.survey(&world, None)?);
        println!("{name}: {none:?} {some:?} {all:?}");
        ensure!(all.levels == all.zones, "{name}: only {} levels", all.levels);
        if name.starts_with("LAB") {
            ensure!(none.levels < some.levels && some.levels < all.levels, "{name}: {some:?}");
        }
        let levels = world.zones.iter().map(|zone| library.raw_level(&zone.level));
        let levels: Vec<_> = levels.collect::<Result<_>>()?;
        let works = Some(Works { shafts: 0, shops: 0 });
        let there = crate::works::reachable(&world, &levels, works);
        let mut secrets = levels.iter().zip(there).filter(|(level, is_there)| {
            let is_open = |zone: u8| crate::works::is_open(level.rooms[usize::from(zone)], works);
            *is_there
                && level
                    .objects
                    .iter()
                    .any(|o| o.kind == crate::library::SECRETS && is_open(o.zone))
        });
        ensure!(none.with_secrets == 0 || secrets.next().is_some(), "{name}: secrets out of reach");
        for zone in &world.zones {
            library.load(&zone.level, works)?;
        }
    }
    Ok(())
}
