//! Meetings that wait for the player in some systems.

use crate::campaign::Campaign;
use crate::class::{CLASSES, CRUISER};
use crate::contact::{Contact, Mood};
use crate::flight::{
    BodyKind, Capsule, Event, Flight, ITEMS, Maneuver, Role, Ship, ShipId, Target,
};
use crate::galaxy::{EMPTY, SECTOR_CLANS, UNKNOWN};
use crate::vector::{Frame, Vector, add, distance, scale, subtract, unit};
use parkan_formats::font::decode;
use parkan_formats::scenario::{self, Newcomer};
use serde::{Deserialize, Serialize};

/// Robbers want half of the fuel.
pub const ROBBERS: usize = 1;
/// The transport with the first news of the story, where a game starts.
pub const RESCUE: usize = 2;
pub const STATION: usize = 4;
/// Roles from here on attack.
const ATTACK: u32 = 10;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Script {
    /// From 1.
    pub number: usize,
    /// When what the events wait for happened.
    started: Vec<Option<u64>>,
    done: Vec<bool>,
    /// Those that came, in order. Capsules are nothing.
    ships: Vec<Option<ShipId>>,
    /// Which line of an event each of them says, from 1.
    #[serde(default)]
    lines: Vec<usize>,
    /// The last event that happened, whose lines are said.
    #[serde(default)]
    current: Option<usize>,
}

impl Script {
    pub fn new(number: usize, events: &[scenario::Event], now: u64) -> Self {
        Self {
            number,
            started: events.iter().map(|event| event.active.then_some(now)).collect(),
            done: vec![false; events.len()],
            ships: Vec::new(),
            lines: Vec::new(),
            current: None,
        }
    }

    fn start(&mut self, trigger: usize, now: u64) {
        if let Some(started) = self.started.get_mut(trigger) {
            started.get_or_insert(now);
        }
    }
}

fn place(flight: &Flight, [right, down, ahead]: [i32; 3]) -> Vector {
    let Frame { right: x, down: y, ahead: z } = flight.player.frame;
    let place = add(scale(x, right.into()), scale(y, down.into()));
    add(flight.player.position, add(place, scale(z, ahead.into())))
}

impl Campaign {
    /// Lets something happen that events of the meeting wait for.
    pub(crate) fn trigger(&mut self, script: usize, trigger: usize) {
        let now = self.flight.time;
        if let Some(running) = self.script.as_mut().filter(|running| running.number == script) {
            running.start(trigger, now);
        }
    }

    /// Whether robbers of a meeting wait for fuel.
    pub(crate) fn wants_ransom(&self, id: ShipId) -> bool {
        self.script.as_ref().is_some_and(|script| {
            script.number == ROBBERS
                && script.started.get(1) == Some(&None)
                && script.ships.contains(&Some(id))
        })
    }

    pub(crate) fn is_from_script(&self, id: ShipId) -> bool {
        self.script.as_ref().is_some_and(|script| script.ships.contains(&Some(id)))
    }

    pub(crate) fn run_script(&mut self) {
        let Some(mut script) = self.script.take() else { return };
        let events =
            script.number.checked_sub(1).and_then(|number| self.scenes.get(number)).cloned();
        for (i, event) in events.iter().flatten().enumerate() {
            let started = script.started.get(event.trigger).copied().flatten();
            let due =
                started.is_some_and(|started| started + u64::from(event.delay) <= self.flight.time);
            if !due || script.done.get(i).copied().unwrap_or(true) {
                continue;
            }
            script.done[i] = true;
            script.current = Some(i);
            for newcomer in &event.ships {
                let ship = self.bring(&script, newcomer);
                script.ships.push(ship);
                script.lines.push(newcomer.line);
                if let Some(id) = ship {
                    self.speak(&script, id);
                }
            }
            let known = |numbers: &[usize]| -> Vec<ShipId> {
                numbers.iter().filter_map(|&i| script.ships.get(i).copied().flatten()).collect()
            };
            for id in known(&event.leaving) {
                self.speak(&script, id);
                if let Some(ship) = self.flight.ships.get_mut(&id) {
                    ship.attacking = false;
                    ship.target = Some(Target::Body(ship.home));
                    ship.speed = CLASSES[ship.class].cruise;
                }
            }
            for id in known(&event.vanishing) {
                if let Some(ship) = self.flight.ships.remove(&id) {
                    self.flight
                        .events
                        .push(Event::Flash(ship.position, CLASSES[ship.class].size * 3.0));
                    self.flight.forget(id);
                }
            }
        }
        self.script = Some(script);
    }

    /// What a ship of a meeting says now.
    fn line(&self, script: &Script, id: ShipId) -> Option<String> {
        let ship = script.ships.iter().position(|&ship| ship == Some(id))?;
        let line = script.lines.get(ship)?.checked_sub(1)?;
        let events = self.scenes.get(script.number.checked_sub(1)?)?;
        events.get(script.current?)?.lines.get(line).map(|line| decode(line))
    }

    pub(crate) fn scripted_line(&self, id: ShipId) -> Option<String> {
        self.line(self.script.as_ref()?, id)
    }

    /// Lets a ship of a meeting that is near call the player, who looks at it.
    fn speak(&mut self, script: &Script, id: ShipId) {
        let Flight { ships, player, .. } = &self.flight;
        let away = ships.get(&id).map(|ship| distance(ship.position, player.position));
        if away.is_some_and(|away| away < player.radar())
            && let Some(text) = self.line(script, id)
        {
            self.flight.player.target = Some(Target::Ship(id));
            self.say(text.clone());
            self.contact = Some(Contact { ship: id, text, mood: Mood::Calm, offer: None });
            self.flight.events.push(Event::Called(id));
        }
    }

    fn bring(&mut self, script: &Script, newcomer: &Newcomer) -> Option<ShipId> {
        let position = place(&self.flight, newcomer.position);
        if newcomer.capsule {
            let item = usize::try_from(newcomer.role).ok().filter(|&item| item < ITEMS)?;
            self.flight.capsules.push(Capsule { item, count: 1, position, goal: [0.0; 3] });
            return None;
        }
        let system = &self.map.systems[self.flight.system];
        let natives = SECTOR_CLANS[usize::from(system.sector) % SECTOR_CLANS.len()];
        let class =
            system.clans.get(newcomer.builder).copied().map_or(
                if newcomer.builder == 0 { usize::from(natives) } else { CRUISER },
                |class| usize::from(class).min(CLASSES.len() - 1),
            );
        let home = self.some_planet();
        let owner = match self.flight.bodies.get(home).map(|body| body.kind) {
            Some(BodyKind::Planet(planet)) => self.map.planets[planet].clan,
            _ => EMPTY,
        };
        let clan = newcomer.clan.unwrap_or(match newcomer.role % ATTACK {
            2 => crate::flight::PIRATES,
            _ if owner < UNKNOWN => owner,
            _ => natives,
        });
        let target = match newcomer.target {
            scenario::Target::Player => Some(Target::Player),
            scenario::Target::Planet => Some(Target::Body(home)),
            scenario::Target::Ship(ship) => {
                script.ships.get(ship).copied().flatten().map(Target::Ship)
            }
        };
        let goal = target.and_then(|target| self.flight.place(target)).unwrap_or_default();
        let mut cargo = [0; ITEMS];
        cargo[crate::flight::EMBRYO] = 1;
        if newcomer.flash > 0.0 {
            self.flight.events.push(Event::Flash(position, newcomer.flash.into()));
        }
        let role = match newcomer.role % ATTACK {
            1 => Role::Transport,
            2 => Role::Pirate,
            _ => Role::Guard,
        };
        Some(self.flight.add_ship(Ship {
            class,
            clan,
            role,
            attacking: newcomer.role >= ATTACK,
            is_from_meeting: true,
            position,
            frame: Frame::default().facing(unit(subtract(goal, position))),
            speed: CLASSES[class].fastest,
            target,
            home,
            hull: CLASSES[class].hull,
            damage: 0,
            // Transports do not turn from their course (`421696`).
            maneuver: if role == Role::Transport { Maneuver::Straight } else { Maneuver::Free },
            ready: self.flight.tick,
            orbit: 0.0,
            cargo,
        }))
    }

    /// One with an owner, if there is any, or the star.
    fn some_planet(&mut self) -> usize {
        let planet = |body: &crate::flight::Body| match body.kind {
            BodyKind::Planet(planet) => Some(&self.map.planets[planet]),
            _ => None,
        };
        let bodies = self.flight.bodies.iter().enumerate();
        let owned = bodies.clone().filter(|(_, body)| planet(body).is_some_and(|p| p.clan < EMPTY));
        let owned: Vec<_> = owned.map(|(i, _)| i).collect();
        if owned.is_empty() {
            return bodies.rev().find(|(_, body)| planet(body).is_some()).map_or(0, |(i, _)| i);
        }
        owned[self.flight.random.below(owned.len())]
    }
}
