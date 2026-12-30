//! Whole campaigns, played by a program that gets nothing for free: it buys
//! news, takes fuel from colonies, and finds what the story needs. It only
//! flies and fights better than anybody.

use crate::library::{find_file, is_russian};
use crate::voyage::read_scenes;
use anyhow::{Context, Result, bail, ensure};
use parkan_formats::starmap::StarMap;
use parkan_space::campaign::{Campaign, KEY, LARGE_JUMPER, SMALL_JUMPER};
use parkan_space::contact::Offer;
use parkan_space::economy::CORPSE;
use parkan_space::flight::{BodyKind, Event, FUEL, Owner, Role, ShipId, Target};
use parkan_space::player::{Controls, WHOLE};
use parkan_space::vector::Frame;
use parkan_space::visit::{Deeds, Place, Robots, Secret, Stay};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::{env, fs};

const PARTS: [usize; 3] = [15, 18, 20];
const TANK: u32 = 15_000;
/// Enough for most ways between two stars.
const RETURN: u32 = 5000;

struct Player {
    campaign: Campaign,
    log: Vec<String>,
    jumps: usize,
    landings: usize,
    paid: u32,
    stolen: usize,
    waited: usize,
    travels: usize,
    lost: Vec<usize>,
    /// Everything the game said.
    texts: BTreeSet<String>,
}

impl Player {
    fn note(&mut self, text: impl Into<String>) {
        let c = &self.campaign;
        self.log.push(format!(
            "t{} sys{} step{} fuel{}: {}",
            c.flight.time,
            c.flight.system,
            c.story.step,
            c.fuel(),
            text.into()
        ));
    }

    fn tick(&mut self, controls: &Controls) -> Vec<Event> {
        self.campaign.flight.player.systems = [WHOLE; 8];
        self.campaign.flight.player.shield = 100;
        self.campaign.advance(controls);
        for message in std::mem::take(&mut self.campaign.messages) {
            self.note(format!("[{message}]"));
            self.texts.insert(message);
        }
        self.texts.extend(self.campaign.contact.iter().map(|contact| contact.text.clone()));
        self.campaign.flight.events.clone()
    }

    /// What the computer there tells.
    fn read(&mut self, stay: &Stay) {
        for name in ["PLANET 3", "MOON 2 OF PLANET 4", "SHIP OF CLAN HAMMER", "PARKAN"] {
            for text in [&stay.news, "THE COMPUTER IS NEAR", "THE COMPUTER IS FURTHER INSIDE"] {
                self.texts.insert(format!("{name}. {text}"));
            }
        }
        self.texts.extend(stay.mission.iter().map(|mission| mission.text.clone()));
        if let Place::Planet(_, planet) = stay.place {
            self.texts.insert(self.campaign.wishes(planet));
        }
        self.texts.extend(self.campaign.notes.iter().cloned());
    }

    fn items(&self, item: usize) -> u32 {
        self.campaign.flight.player.items[item]
    }

    /// Flies beside a ship and docks.
    fn board(&mut self, id: ShipId) -> Option<Stay> {
        for _ in 0..50 {
            let ship = self.campaign.flight.ships.get(&id)?.clone();
            let player = &mut self.campaign.flight.player;
            (player.position, player.frame) = (ship.position, ship.frame);
            (player.speed, player.throttle, player.autopilot) = (ship.speed, ship.speed, false);
            let events = self.tick(&Controls { dock: true, ..Controls::default() });
            if events.contains(&Event::Docked(id)) {
                let mut stay = self.campaign.board(id)?;
                self.campaign.read_news(&mut stay);
                self.read(&stay);
                return Some(stay);
            }
        }
        None
    }

    /// Flies down, past the guards.
    fn land(&mut self, body: usize) -> Result<Stay> {
        for _ in 0..200 {
            let there = self.campaign.flight.bodies.get(body).context("no body")?.clone();
            let player = &mut self.campaign.flight.player;
            player.position = there.position;
            player.position[2] -= there.radius * 1.61;
            player.frame = Frame::default();
            (player.speed, player.throttle, player.autopilot) = (15, 15, false);
            for _ in 0..20 {
                let events = self.tick(&Controls::default());
                ensure!(!events.contains(&Event::Shielded), "the planet has a shield");
                if events.contains(&Event::Landed(body)) {
                    let stay = self.campaign.land(body).context("no landing")?;
                    self.read(&stay);
                    return Ok(stay);
                }
                let guards = self.campaign.flight.ships.iter();
                let guards =
                    guards.filter(|(_, ship)| ship.role == Role::Guard && ship.home == body);
                let guards: Vec<_> = guards.map(|(&id, _)| id).collect();
                for id in guards {
                    self.campaign.flight.hurt_ship(id, 1000, Some(Owner::Player));
                }
            }
        }
        bail!("cannot land on {body}")
    }

    /// Beats everybody and takes everything.
    fn conquer(&mut self, stay: &Stay) {
        let relation = self.campaign.flight.relations[usize::from(stay.clan)];
        let relation = if stay.robots != Robots::default() && !stay.own {
            relation.min(0) - 20
        } else {
            relation
        };
        let (broken, mut taken) = (stay.robots.all(), stay.finds.clone());
        // With what is left of the robots.
        match taken.iter_mut().find(|(item, _)| *item == CORPSE) {
            Some((_, count)) => *count += broken,
            None => taken.push((CORPSE, broken)),
        }
        let deeds = Deeds { broken: stay.robots, remains: broken, cleared: true, relation, taken };
        self.campaign.leave(stay, &deeds);
        self.landings += 1;
        self.note(format!("took {:?} from {:?} {}", stay.finds, stay.place, stay.world));
    }

    fn planets(&self) -> Vec<(usize, usize)> {
        let bodies = self.campaign.flight.bodies.iter().enumerate();
        bodies
            .filter_map(|(body, there)| match there.kind {
                BodyKind::Planet(planet) => Some((body, planet)),
                _ => None,
            })
            .collect()
    }

    /// Takes the richest colony here and all its fuel.
    fn refuel(&mut self) -> bool {
        let before = self.campaign.fuel();
        let stores = &self.campaign.stores;
        let mut planets = self.planets();
        planets.retain(|&(_, planet)| Some(planet) != self.campaign.story.time_machine);
        planets.sort_by_key(|&(_, planet)| std::cmp::Reverse(stores[planet].count(FUEL)));
        for (body, planet) in planets {
            if self.campaign.fuel() > TANK || self.campaign.stores[planet].count(FUEL) < 100 {
                break;
            }
            for _ in 0..2 {
                let Ok(stay) = self.land(body) else { return false };
                if stay.own {
                    while self.campaign.fuel() < 3 * TANK && self.campaign.buy(&stay, FUEL).is_ok()
                    {
                    }
                }
                self.conquer(&stay);
            }
        }
        // Ships have some, too.
        let ships = self.campaign.flight.ships.iter();
        let ships: Vec<_> =
            ships.filter(|(_, ship)| ship.cargo[FUEL] > 0).map(|(&id, _)| id).collect();
        for id in ships {
            if self.campaign.fuel() > TANK {
                break;
            }
            if let Some(stay) = self.board(id) {
                self.conquer(&stay);
            }
        }
        self.campaign.fuel() > before
    }

    /// Looks for a thing on the ships here.
    fn search_ships(&mut self, item: usize) -> bool {
        let ships = &self.campaign.flight.ships;
        let Some((&id, _)) = ships.iter().find(|(_, ship)| ship.cargo[item] > 0) else {
            return false;
        };
        self.stolen += 1;
        if let Some(stay) = self.board(id) {
            self.conquer(&stay);
        }
        self.items(item) > 0
    }

    fn jump(&mut self, system: usize) -> bool {
        if system == self.campaign.flight.system {
            return true;
        }
        match self.campaign.jump(system) {
            Ok(()) => {
                self.jumps += 1;
                self.note("arrived");
                true
            }
            Err(error) => {
                self.note(format!("no jump to {system}: {error:?}"));
                false
            }
        }
    }

    /// Goes there, over colonies with fuel if it is too far.
    fn travel(&mut self, system: usize) -> Result<()> {
        // Nobody sells fuel at a star without planets.
        let is_dry = self.campaign.map.systems[system].planets.is_empty();
        for step in 0..60 {
            if self.campaign.fuel() < TANK {
                self.refuel();
            }
            let cost = self.campaign.can_jump(system).unwrap_or(0);
            let is_ready = !is_dry || step > 10 || self.campaign.fuel() >= cost + RETURN;
            if system == self.campaign.flight.system || is_ready && self.jump(system) {
                return Ok(());
            }
            let count = self.campaign.map.systems.len();
            let near = (0..count).filter(|&i| {
                !self.campaign.map.systems[i].planets.is_empty()
                    && self.campaign.can_jump(i).is_ok()
            });
            // The one with most fuel.
            let rich = near.max_by_key(|&i| {
                let planets = self.campaign.map.systems[i].planets.clone();
                let mines: u32 =
                    planets.map(|p| u32::from(self.campaign.map.planets[p].mine_robots)).sum();
                (u32::from(self.campaign.left[i] == 0), mines)
            });
            let Some(next) = rich else {
                // The mines here work on.
                ensure!(!self.planets().is_empty(), "stranded without fuel or planets");
                ensure!(self.waited < 100, "stranded without fuel");
                self.waited += 1;
                self.campaign.flight.time += 3600;
                self.refuel();
                continue;
            };
            ensure!(self.jump(next), "no way to {next}");
        }
        bail!("cannot reach {system}")
    }

    /// Buys what a ship here knows. Returns whether there was something new.
    fn buy_news(&mut self) -> bool {
        let step = self.campaign.story.step;
        let ids: Vec<_> = self.campaign.flight.ships.keys().copied().collect();
        for id in ids {
            self.campaign.flight.player.target = Some(Target::Ship(id));
            self.campaign.meet_target();
            let offer = self.campaign.contact.as_ref().and_then(|contact| contact.offer);
            if let Some((Offer::News, price)) = offer {
                let paid = self.campaign.accept();
                self.note(format!("news for {price}: {paid}"));
                self.paid += if paid { price } else { 0 };
                if self.campaign.story.step > step {
                    return true;
                }
            }
        }
        // Whoever is asked aboard may know something as well.
        if self.campaign.story.step == 11 {
            let astron = self.campaign.flight.ships.iter().find(|(_, ship)| ship.clan == 2);
            if let Some((&id, _)) = astron
                && let Some(stay) = self.board(id)
            {
                self.note(format!("Astron: {}", stay.news));
                self.conquer(&stay);
            }
        }
        self.campaign.story.step > step
    }

    /// Asks around until the player was told so many parts of the story.
    fn learn(&mut self, step: u32) -> Result<()> {
        let mut tried = Vec::new();
        for _ in 0..80 {
            if self.campaign.story.step >= step || self.buy_news() {
                return Ok(());
            }
            let c = &self.campaign;
            let here = c.flight.system;
            tried.push(here);
            let count = c.map.systems.len();
            let knows = |&i: &usize| {
                let mut planets = c.map.planets[c.map.systems[i].planets.clone()].iter();
                i != here
                    && !tried.contains(&i)
                    && c.informed[i] < c.flight.time
                    && if c.story.step == 11 {
                        c.map.systems[i].pirates > 0 && c.map.systems[i].planets.len() > 1
                    } else {
                        planets.any(|planet| planet.governor == 9)
                    }
            };
            let hidden = self.items(LARGE_JUMPER) == 0;
            let count = if hidden { count - c.map.hidden } else { count };
            let next = (0..count).filter(knows).min_by_key(|&i| c.jump_cost(i));
            self.travel(next.context("nobody knows anything")?)?;
        }
        bail!("nobody tells step {}", self.campaign.story.step)
    }

    /// Gets a thing from the planet where it is, or from who took it.
    fn fetch(&mut self, item: usize) -> Result<()> {
        if self.items(item) > 0 {
            return Ok(());
        }
        let planets = &self.campaign.map.planets;
        let planet = planets.iter().position(|planet| planet.item == u8::try_from(item).ok());
        let planet = planet.with_context(|| format!("item {item} is nowhere"))?;
        let system = self.campaign.map.planets[planet].system;
        self.travel(system)?;
        if !self.search_ships(item) {
            let body = self.planets().into_iter().find(|&(_, there)| there == planet);
            let (body, _) = body.context("the planet is gone")?;
            let stay = self.land(body)?;
            self.conquer(&stay);
        }
        if self.items(item) == 0 {
            self.lost.push(item);
            let left = self.campaign.stores[planet].count(item);
            bail!(
                "item {item} is lost, {left} left, stolen {}",
                self.campaign.stores[planet].stolen
            );
        }
        Ok(())
    }

    fn play(&mut self, beyond: &StarMap) -> Result<()> {
        // The caller tells where the first jumper is.
        for _ in 0..25 * 43 {
            self.tick(&Controls::default());
        }
        // Pirates may have been faster; then others help.
        let ships = self.campaign.flight.ships.iter().rev();
        let mut ships = ships.filter(|(_, ship)| ship.role == Role::Transport);
        let caller = *ships.next().context("no transports")?.0;
        let stay = self.board(caller).context("no way aboard the caller")?;
        ensure!(self.campaign.story.step == 1, "{}", stay.news);
        self.conquer(&stay);
        self.fetch(SMALL_JUMPER)?;
        let finds = [14, 17, 15, 16, 18, 19, 20];
        for (item, step) in finds.into_iter().zip(2..) {
            self.learn(step)?;
            if PARTS.contains(&item) {
                self.fetch(item)?;
            } else if let Err(error) = self.fetch(item) {
                self.note(format!("without {item}: {error}"));
            }
        }
        let known = self.campaign.notes.iter().any(|note| note.contains("ANSWER A SIGNAL"));
        ensure!(known, "nothing tells where the lost ship is");
        self.travel(self.campaign.story.wanderer.context("no lost ship")?)?;
        ensure!(self.search_ships(LARGE_JUMPER), "no large jumper");
        for (item, step) in [23, 22, 25].into_iter().zip(9..) {
            self.learn(step)?;
            if let Err(error) = self.fetch(item) {
                self.note(format!("without {item}: {error}"));
            }
        }
        self.learn(12)?;
        self.hegemount()?;
        self.argus(beyond)
    }

    fn hegemount(&mut self) -> Result<()> {
        let system = self.campaign.story.vanished.context("no Hegemount")?;
        self.travel(system)?;
        ensure!(self.planets().is_empty(), "Hegemount is still there");
        for _ in 0..25 * 60 {
            if let Some(capsule) = self.campaign.flight.capsules.first() {
                self.campaign.flight.player.position = capsule.position;
            }
            self.tick(&Controls::default());
        }
        ensure!(self.items(KEY) > 0, "no key");
        let machine = self.campaign.story.time_machine.context("no time machine")?;
        while self.planets().is_empty() || self.campaign.flight.system != system {
            // Who comes too late goes back again.
            ensure!(self.travels < 10, "always too late");
            self.travels += 1;
            self.travel(self.campaign.map.planets[machine].system)?;
            let body = self.planets().into_iter().find(|&(_, planet)| planet == machine);
            let (body, _) = body.context("the planet of the time machine is gone")?;
            let mut stay = self.land(body)?;
            ensure!(stay.secret == Some(Secret::TimeMachine), "{stay:?}");
            self.campaign.go_back_in_time();
            stay.secret = None;
            self.conquer(&stay);
            self.travel(system)?;
        }
        let (body, _) = *self.planets().first().context("Hegemount is not there")?;
        let stay = self.land(body)?;
        ensure!(stay.secret == Some(Secret::Hegemount), "{stay:?}");
        self.conquer(&stay);
        ensure!(self.planets().is_empty(), "his planet is still there");
        for _ in 0..25 * 30 {
            self.tick(&Controls::default());
        }
        Ok(())
    }

    fn argus(&mut self, beyond: &StarMap) -> Result<()> {
        let teleport = self.campaign.story.teleport.context("no teleport")?;
        self.travel(self.campaign.map.planets[teleport].system)?;
        let body = self.planets().into_iter().find(|&(_, planet)| planet == teleport);
        let stay = self.land(body.context("no planet")?.0)?;
        ensure!(stay.secret == Some(Secret::Teleport), "{stay:?}");
        self.conquer(&stay);
        self.campaign.teleport(beyond.clone());
        for _ in 0..25 * 100 {
            self.tick(&Controls::default());
        }
        let (body, _) = *self.planets().first().context("no base")?;
        let stay = self.land(body)?;
        ensure!(stay.secret == Some(Secret::Shield), "{stay:?}");
        ensure!(self.campaign.is_valid(), "damaged");
        Ok(())
    }
}

#[test]
#[ignore = "needs an original installation in PARKAN"]
fn campaigns_can_be_won() -> Result<()> {
    let game = PathBuf::from(env::var_os("PARKAN").context("PARKAN is not set")?);
    let scenes = read_scenes(&game)?;
    let path = find_file(&game, "STARSEC1.DBN")?.context("no second map")?;
    let beyond = StarMap::parse(&fs::read(path)?)?;
    for system in beyond.systems.iter().filter(|system| system.event > 0 || system.special > 0) {
        println!("beyond: special {}, event {}", system.special, system.event);
    }
    let seeds: u64 = env::var("SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(40);
    let is_russian = is_russian(&game)?;
    let (mut failures, mut texts) = (Vec::new(), BTreeSet::new());
    for seed in (0..seeds).map(|i| 2 * i + 1) {
        let mut player = Player {
            campaign: Campaign::new(seed, scenes.clone()),
            log: Vec::new(),
            jumps: 0,
            landings: 0,
            paid: 0,
            stolen: 0,
            waited: 0,
            travels: 0,
            lost: Vec::new(),
            texts: BTreeSet::new(),
        };
        let result = player.play(&beyond);
        let (step, day) = (player.campaign.story.step, player.campaign.flight.time / 86_400);
        println!(
            "seed {seed}: step {step}, day {day}, {} jumps, {} landings, {} paid, {} stolen, {} hours waited, {} times back, lost {:?}: {}",
            player.jumps,
            player.landings,
            player.paid,
            player.stolen,
            player.waited,
            player.travels,
            player.lost,
            result.as_ref().map_or_else(|error| format!("{error:#}"), |()| "won".to_owned())
        );
        texts.append(&mut player.texts);
        if result.is_err() {
            failures.push(seed);
        }
        if let Some(folder) = env::var_os("LOGS") {
            fs::write(PathBuf::from(folder).join(format!("{seed}.txt")), player.log.join("\n"))?;
        }
    }
    ensure!(failures.is_empty(), "lost: {failures:?}");
    // The other edition brings some texts in English.
    texts.retain(|text| is_russian && crate::russian::is_missing(text));
    ensure!(texts.is_empty(), "not in Russian: {texts:#?}");
    Ok(())
}
