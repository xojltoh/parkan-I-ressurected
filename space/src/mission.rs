//! Work that colonies pay for.

use crate::campaign::Campaign;
use crate::class::CLASSES;
use crate::flight::{BodyKind, EMBRYO, Event, FUEL, HATE, Maneuver, Role, ShipId, Target, damage};
use crate::names;
use crate::vector::{add, distance, scale};
use serde::{Deserialize, Serialize};

/// How long an offer holds, in seconds.
const TIME: u64 = 28_800;
/// A colony with less fuel cannot pay.
const POOR: u32 = 500;
const MOST_PAY: u32 = 2000;
const HUNTERS_AWAY: f64 = 16_000.0;
const FRIENDS_AWAY: f64 = 8000.0;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Task {
    Hunt,
    Defend,
    Escort,
    /// A transport lost its pilot.
    GivePilot,
    /// A transport cannot come home alone.
    BringHome,
    TakePilots,
    Colonize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Mission {
    pub task: Task,
    /// The body it is about.
    pub body: usize,
    /// Of whom gave it.
    clan: u8,
    pub pay: u32,
    pub text: String,
    hunters: usize,
    end: u64,
    /// The ship to be saved and those that hunt it, once the player is there.
    pub transport: Option<ShipId>,
    hunting: Vec<ShipId>,
    pub started: bool,
}

impl Task {
    const ALL: [Self; 7] = [
        Self::Hunt,
        Self::Defend,
        Self::Escort,
        Self::GivePilot,
        Self::BringHome,
        Self::TakePilots,
        Self::Colonize,
    ];

    fn needs_transport(self) -> bool {
        matches!(self, Self::Escort | Self::GivePilot | Self::BringHome | Self::TakePilots)
    }

    /// Those at the planet that gave the work start when the player is this
    /// far away from it, and others when as near.
    fn distance(self) -> f64 {
        match self {
            Self::Defend | Self::Escort => 10_000.0,
            Self::Hunt | Self::BringHome => 50_000.0,
            Self::GivePilot => 70_000.0,
            Self::TakePilots => 80_000.0,
            Self::Colonize => 40_000.0,
        }
    }
}

impl Campaign {
    /// What the colony the player is on pays for.
    pub(crate) fn offer_mission(&mut self, body: usize, planet: usize) -> Option<Mission> {
        let clan = self.map.planets[planet].clan;
        let relation = *self.flight.relations.get(usize::from(clan))?;
        let fuel = self.stores[planet].count(FUEL);
        if self.mission.is_some() || clan >= 6 || relation < HATE || fuel < POOR {
            return None;
        }
        let count =
            |role: Role| self.flight.ships.values().filter(|ship| ship.role == role).count();
        let (pirates, transports) = (count(Role::Pirate), count(Role::Transport));
        let others = self.flight.bodies.iter().enumerate();
        let others: Vec<_> = others
            .filter(|&(i, other)| i != body && matches!(other.kind, BodyKind::Planet(_)))
            .map(|(i, _)| i)
            .collect();
        if pirates == 0 || others.is_empty() {
            return None;
        }
        let random = &mut self.flight.random;
        // Strangers get less work.
        let tries = if relation > 5 { relation / 5 } else { 1 };
        let part = if relation > 5 { (f64::from(relation) / 200.0).min(0.25) } else { 0.01 } / 4.0;
        let task = (0..tries)
            .map(|_| Task::ALL[random.below(Task::ALL.len())])
            .find(|task| !(task.needs_transport() && transports == 0))?;
        let hunters = (random.below(4) + 1).min(pirates);
        let goal = match task {
            Task::Defend | Task::Escort => body,
            Task::Colonize => {
                others.into_iter().find(|&other| match self.flight.bodies[other].kind {
                    BodyKind::Planet(planet) => {
                        let planet = &self.map.planets[planet];
                        planet.minerals > 7 && planet.mine == 0 && planet.plant == 0
                    }
                    _ => false,
                })?
            }
            _ => others[random.below(others.len())],
        };
        let hunted = f64::from(u8::try_from(hunters).unwrap_or(1));
        let pay = crate::player::whole_number(f64::from(fuel) * part * hunted).unsigned_abs();
        let pay = pay.clamp(5, MOST_PAY);
        let place = names::body(&self.map, &self.flight.bodies[goal]);
        let text = match task {
            Task::Hunt => format!("PAYMENT {pay}: ELIMINATE HUNTERS NEAR {place}."),
            Task::Defend => {
                format!("PAYMENT {pay}: DEFEND OUR PLANET FROM HUNTERS. ORBIT: 11.000.")
            }
            Task::Escort => format!("AWARD {pay}: DEFEND ARRIVING TRANSPORT. ORBIT: 10.000."),
            Task::GivePilot => format!(
                "AWARD {pay}: YOU HAVE TO TRANSFER YOUR 1 MECHANICAL EMBRYO TO DAMAGED TRANSPORT, {place}. ELIMINATE ALL PIRATES."
            ),
            Task::BringHome => {
                format!("PAYMENT {pay}: MOVE THE DAMAGED TRANSPORT TO ORBIT, {place}.")
            }
            Task::TakePilots => format!(
                "AWARD {pay}: PICK UP PILOTS FROM DAMAGED TRANSPORT. DEFEND TRANSPORT FROM HUNTERS. {place}."
            ),
            Task::Colonize => {
                format!(
                    "PAYMENT {pay}: ORGANIZE COLONY (PLACE 2 OF YOUR MECHANICAL EMBRYOS) ON {place}."
                )
            }
        };
        Some(Mission {
            task,
            body: goal,
            clan,
            pay,
            text,
            hunters,
            end: self.flight.time + TIME,
            transport: None,
            hunting: Vec::new(),
            started: false,
        })
    }

    pub(crate) fn is_escort(&self, id: ShipId) -> bool {
        let part =
            |mission: &Mission| mission.transport == Some(id) || mission.hunting.contains(&id);
        self.mission.as_ref().is_some_and(part)
    }

    pub(crate) fn follow_mission(&mut self) {
        let Some(mut mission) = self.mission.take() else { return };
        let Some(goal) = self.flight.bodies.get(mission.body).map(|body| body.position) else {
            return;
        };
        let away = distance(goal, self.flight.player.position);
        if !mission.started {
            let outward = matches!(mission.task, Task::Defend | Task::Escort);
            if (away > mission.task.distance()) == outward {
                self.start_mission(&mut mission);
            } else if self.flight.time > mission.end {
                self.end_mission(&mission, false);
                return;
            }
            self.mission = Some(mission);
            return;
        }
        let hunted = mission.hunting.iter().any(|id| self.flight.ships.contains_key(id));
        let transport = mission.transport.map(|id| self.flight.ships.get(&id));
        let result = match (mission.task, transport) {
            // The ship is lost, or nobody is left to be saved.
            (_, Some(None)) => Some(false),
            (Task::TakePilots, Some(Some(ship))) if ship.damage & damage::CREW != 0 => {
                Some(!hunted && ship.cargo[EMBRYO] == 0 && ship.cargo[crate::economy::CORPSE] == 0)
            }
            (Task::TakePilots, Some(Some(ship))) => {
                (ship.cargo[EMBRYO] == 0 && !hunted).then_some(true)
            }
            (Task::GivePilot, Some(Some(ship))) => {
                (ship.cargo[EMBRYO] > 0 && !hunted).then_some(true)
            }
            (Task::Escort, Some(Some(ship))) => {
                let there =
                    distance(ship.position, goal) < self.flight.bodies[mission.body].radius * 2.0;
                (there || !hunted).then_some(true)
            }
            (Task::BringHome, Some(Some(ship))) => {
                let away = distance(ship.position, goal);
                (away < 10_000.0 || away < 30_000.0 && !hunted).then_some(true)
            }
            (Task::Colonize, _) => match self.flight.bodies[mission.body].kind {
                BodyKind::Planet(planet) => {
                    (self.map.planets[planet].mine_robots >= 2).then_some(true)
                }
                _ => Some(false),
            },
            _ => (!hunted).then_some(true),
        };
        match result {
            Some(success) => self.end_mission(&mission, success),
            None => self.mission = Some(mission),
        }
    }

    /// Brings the ships it is about to where the player is.
    fn start_mission(&mut self, mission: &mut Mission) {
        mission.started = true;
        let player = self.flight.player.position;
        let frame = self.flight.player.frame;
        let goal = Target::Body(mission.body);
        let mut place = |away: f64| {
            let mut aside = || f64::from(self.flight.random.below_i32(4000) - 2000);
            let side = add(scale(frame.right, aside()), scale(frame.down, aside()));
            add(player, add(scale(frame.ahead, away), side))
        };
        let hunters_away =
            if mission.task == Task::BringHome { HUNTERS_AWAY * 3.0 } else { HUNTERS_AWAY };
        let places: Vec<_> = (0..mission.hunters).map(|_| place(hunters_away)).collect();
        let friend = place(FRIENDS_AWAY);
        let mut flashes = Vec::new();
        if mission.task.needs_transport() {
            let transport =
                self.flight.ships.iter_mut().find(|(_, ship)| ship.role == Role::Transport);
            if let Some((&id, ship)) = transport {
                (ship.position, ship.target, ship.home) = (friend, Some(goal), mission.body);
                ship.maneuver = Maneuver::Free;
                match mission.task {
                    Task::GivePilot => {
                        (ship.speed, ship.damage) = (0, damage::CREW);
                        ship.cargo[EMBRYO] = 0;
                    }
                    Task::BringHome => {
                        ship.speed = 0;
                        ship.damage = damage::GUNS;
                    }
                    Task::TakePilots => {
                        ship.damage = damage::GUNS | damage::REPAIR | damage::ENGINE;
                        ship.speed = 2;
                        ship.cargo[EMBRYO] = 2;
                    }
                    _ => ship.speed = CLASSES[ship.class].cruise,
                }
                flashes.push(Event::Flash(friend, CLASSES[ship.class].size * 3.0));
                mission.transport = Some(id);
            }
        }
        let victim = mission.transport.map_or(Target::Player, Target::Ship);
        let pirates = self.flight.ships.iter_mut().filter(|(_, ship)| ship.role == Role::Pirate);
        for ((&id, ship), place) in pirates.zip(places) {
            (ship.position, ship.target, ship.attacking) = (place, Some(victim), true);
            ship.maneuver = Maneuver::Free;
            ship.speed = CLASSES[ship.class].cruise;
            mission.hunting.push(id);
            flashes.push(Event::Flash(place, CLASSES[ship.class].size * 3.0));
        }
        self.flight.events.extend(flashes);
        self.say("THE HUNTERS ARE HERE!");
    }

    fn end_mission(&mut self, mission: &Mission, success: bool) {
        self.flight.events.push(Event::MissionOver(success));
        let relation = &mut self.flight.relations[usize::from(mission.clan)];
        if success {
            *relation += 10;
            self.flight.player.items[FUEL] += mission.pay;
            self.say(format!("MISSION SUCCESSFUL! YOU GET {} FUEL UNITS.", mission.pay));
        } else {
            *relation -= 5;
            self.say("YOUR MISSION FAILED.");
        }
        let hates = self.flight.relations[2] < HATE;
        for id in &mission.hunting {
            if let Some(ship) = self.flight.ships.get_mut(id).filter(|_| !hates) {
                ship.attacking = false;
                ship.target = Some(Target::Body(ship.home));
            }
        }
    }

    pub(crate) fn fail_mission(&mut self) {
        if let Some(mission) = self.mission.take() {
            self.end_mission(&mission, false);
        }
    }
}
