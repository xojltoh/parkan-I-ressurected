//! What the player learns for fuel or finds in computers, and how it changes
//! the galaxy.

use crate::campaign::{BACK_IN_TIME, Campaign, LARGE_JUMPER, SMALL_JUMPER};
use crate::flight::{EMBRYO, ITEMS, PIRATES};
use crate::names;
use parkan_formats::starmap::{StarMap, System};
use serde::{Deserialize, Serialize};
use std::ops::Range;

const DAY: u64 = 86_400;
/// Nobody knows anything new for so long after they told something.
const SILENCE: u64 = 36_000;
/// What is to be found in the order the player hears of it.
const FINDS: [usize; 11] = [13, 14, 17, 15, 16, 18, 19, 20, 23, 22, 25];
/// Steps after those above.
const HEGEMOUNT: u32 = 11;
const TELEPORT: u32 = 100;
/// The event of the system he waits in.
pub(crate) const HEGEMOUNT_HERE: usize = 4;
/// The first one that is in the hidden sector.
const FIRST_HIDDEN: u32 = 8;
const WANDERER_CLASS: u8 = 10;
const GUARDS: u8 = 6;
const NO_ACCESS: &str = "INFORMATION ACCESS DENIED!";
/// Clans at home in each sector.
const LOCALS: [u8; 6] = [3, 1, 0, 5, 4, 2];

const GUIDE: [&str; 21] = [
    "MARKED ENEMY SHIP CAN BE ATTACKED BY MISSILE (ENTER) OR DRONE (INS).",
    "MARKED FIGHTING DRONE CAN BE RETURNED ON BOARD (DEL).",
    "DOCKING TO EITHER SHIP IS POSSIBLE ONLY IN LOW GEAR.",
    "TO AVOID MISSILE YOU CAN TAKE A SPEED AND LAY MINE (SHIFT).",
    "FUEL IS THE COMMON MEANS OF PAYMENT IN LENTIS SYSTEM. YOU NEED FUEL ALSO TO JUMP BETWEEN STARS.",
    "ALL OPERATIONS WITH A PLANET CAN BE FULFILLED VIA COSMOPORT'S COMPUTER.",
    "MECHANICAL EMBRYO PLACED ON THE PLANET, STATION OR SHIP WILL TRANSFORM INTO WORKING ROBOT OR PILOT.",
    "TO COLONIZE AN EMPTY (WITHOUT MINERY OR PLANT) PLANET, YOU HAVE TO PLACE 2 MECHANICAL EMBRYOS ON IT. USE COMPUTER IN COSMOPORT.",
    "FUEL CAN BE PRODUCED AT MINERY.",
    "THE MINERY IS GROWING WITH QUANTITY OF ROBOTS WORKING THERE.",
    "TO UPGRADE STRUCTURE OF MINERY, ROBOTS NEED GEOLOG TRANSMOG.",
    "THE MOST EFFICIENT MINERIES ARE ON THE PLANETS WITH GOOD RESOURCES.",
    "ORBITAL STATIONS T-ORBITERS USUALLY SELL NEWEST INFORMATION. TO BUY INFORMATION YOU HAVE TO CONNECT THEM AND SEND THE REQUIRED AMOUNT OF FUEL.",
    "TRANSPORT SHIPS USUALLY TRADE DIRECTLY IN SPACE. TO BUY SOMETHING YOU HAVE TO CONNECT THEM AND SEND THE REQUIRED AMOUNT OF FUEL.",
    "THE PLANT CAN BE FOUNDED ON THE PLANET WITH ORGANIC.",
    "THE STRUCTURE OF PLANT DEPENDS ON QUANTITY OF ROBOTS THERE.",
    "TO UPGRADE STRUCTURE, PLANT NEEDS TECHNOLOG, ENGINEER AND SCIENTIST TRANSMOGS.",
    "YOU CAN REPAIR YOUR SHIP AT THE PLANT WITH AT LEAST ONE WORKSHOP.",
    "PLANT WITH TWO OR MORE WORKSHOPS CAN PRODUCE MISSILES.",
    "PLANT WITH FOUR OR MORE WORKSHOPS CAN PRODUCE BATTLE DRONES.",
    "PLANT WITH EIGHT WORKSHOPS CAN PRODUCE GUARD AND TRANSPORT SHIPS.",
];

pub const KOSTIN: &str = "THERE IS ONE MORE SECTOR (RED) IN LENTIS. FINALLY, WE'VE FOUND LARGE JUMPER TO REACH IT. \
    BUT HEGEMOUNT HAS DESTROYED OUR SHIP AND IS HUNTING US. TODAY WE LAUNCH OUR H-DEVICE, TO DISCLOSE OUR LOCATION. \
    PLEASE FIND LARGE JUMPER WE HIDE IN THE NUCLEAR REACTOR, AND CATCH HEGEMOUNT! \
    NOW I'M SURE: THERE IS A TRAITOR AT THE ARGUS BASE! CAPTAIN KOSTIN.";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Story {
    /// How much the player was told.
    pub step: u32,
    guide: usize,
    /// The system of the lost ship.
    pub wanderer: Option<usize>,
    wanderer_told: bool,
    /// The planet with the thing that opens shields.
    pub besieged: Option<usize>,
    /// The system Hegemount waits in, and until when.
    pub vanished: Option<usize>,
    pub deadline: u64,
    /// The planet with the time machine.
    pub time_machine: Option<usize>,
    /// The planet with the way to the base.
    pub teleport: Option<usize>,
    /// Whether the player went there.
    pub beyond: bool,
    pub finished: bool,
}

/// The clan at home around a star.
pub(crate) fn local(map: &StarMap, system: usize) -> u8 {
    let sector = map.systems.get(system).map(|system| usize::from(system.sector));
    sector.and_then(|sector| LOCALS.get(sector)).copied().unwrap_or(PIRATES)
}

impl Story {
    pub(crate) fn is_valid(&self, systems: usize, planets: usize) -> bool {
        [self.wanderer, self.vanished].iter().flatten().all(|&system| system < systems)
            && [self.besieged, self.time_machine, self.teleport]
                .iter()
                .flatten()
                .all(|&planet| planet < planets)
    }

    pub fn teleport_system(&self, map: &StarMap) -> Option<usize> {
        self.teleport.and_then(|planet| map.planets.get(planet)).map(|planet| planet.system)
    }

    pub(crate) fn wanderer_known(&self) -> bool {
        self.wanderer_told
    }

    pub(crate) fn learn_wanderer(&mut self) {
        self.wanderer_told = true;
    }

    /// Nothing of the old map is on the new one.
    pub(crate) fn beyond(&mut self) {
        *self = Self { step: self.step, guide: self.guide, beyond: true, ..Self::default() };
    }

    /// The planet of Hegemount is only there before its end.
    pub(crate) fn appear(&self, map: &mut StarMap, number: usize, now: u64) {
        if self.vanished == Some(number) {
            let there = now < self.deadline;
            let system = &mut map.systems[number];
            let first = system.planets.start;
            system.planets = first..first + usize::from(there);
            system.event = if there { HEGEMOUNT_HERE } else { 3 };
        }
    }
}

impl Campaign {
    fn hidden(&self) -> Range<usize> {
        let count = self.map.systems.len();
        count - self.map.hidden..count
    }

    fn open(&self) -> Range<usize> {
        0..self.map.systems.len() - self.map.hidden
    }

    /// A system for something, best one the player never saw.
    fn place_in(&mut self, systems: Range<usize>) -> Option<usize> {
        let free = |system: &System| {
            let mut planets = self.map.planets[system.planets.clone()].iter();
            !system.planets.is_empty() && planets.all(|planet| planet.item.is_none())
        };
        let all: Vec<_> =
            systems.filter(|&i| i != self.flight.system && free(&self.map.systems[i])).collect();
        let new: Vec<_> = all.iter().copied().filter(|&i| self.left[i] == 0).collect();
        let choice = if new.is_empty() { all } else { new };
        (!choice.is_empty()).then(|| choice[self.flight.random.below(choice.len())])
    }

    /// The planet where something is to be found, which is put there if it is
    /// nowhere yet.
    fn hide(&mut self, item: usize, systems: Range<usize>) -> Option<usize> {
        let known =
            self.map.planets.iter().position(|planet| planet.item.map(usize::from) == Some(item));
        if known.is_some() {
            return known;
        }
        let system =
            if item == SMALL_JUMPER { self.flight.system } else { self.place_in(systems)? };
        self.put(item, system)
    }

    fn put(&mut self, item: usize, system: usize) -> Option<usize> {
        let planets = self.map.systems[system].planets.clone();
        if planets.is_empty() {
            return None;
        }
        let planet = planets.start + self.flight.random.below(planets.len());
        self.map.planets[planet].item = u8::try_from(item).ok();
        self.stores[planet].stock[item] = 1.0;
        self.stores[planet].stolen = false;
        Some(planet)
    }

    /// The number of a planet and its system.
    fn address(&self, planet: usize) -> (String, String) {
        let planet = &self.map.planets[planet];
        ((planet.order + 1).to_string(), names::system(&self.map, planet.system))
    }

    pub(crate) fn has_news(&self) -> bool {
        self.informed[self.flight.system] < self.flight.time
            && self.story.step <= HEGEMOUNT
            && !self.story.beyond
    }

    /// The next part of the story, which costs nothing here.
    pub fn tell(&mut self) -> String {
        let text = self.next_news();
        self.learn(&text);
        text
    }

    /// The player knows the next part of the story now.
    pub(crate) fn learn(&mut self, text: &str) {
        self.informed[self.flight.system] = self.flight.time + SILENCE;
        if text == NO_ACCESS {
            return;
        }
        if self.story.step == HEGEMOUNT
            && let Some(machine) = self.story.time_machine
        {
            let (number, place) = self.address(machine);
            self.note(format!("THE TIME MACHINE: PLANET {number}, {place}."));
        }
        self.story.step += 1;
        self.note(text.to_owned());
    }

    /// Prepares the next part of the story. As long as nobody learned it, it
    /// stays the same.
    pub(crate) fn next_news(&mut self) -> String {
        let step = self.story.step;
        if step == FIRST_HIDDEN && self.flight.player.items[LARGE_JUMPER] == 0 {
            return NO_ACCESS.to_owned();
        }
        self.step(step).unwrap_or_else(|| NO_ACCESS.to_owned())
    }

    fn step(&mut self, step: u32) -> Option<String> {
        if step == HEGEMOUNT {
            return self.find_hegemount();
        }
        if step == TELEPORT {
            return self.find_teleport();
        }
        let item = *FINDS.get(usize::try_from(step).ok()?)?;
        if item == SMALL_JUMPER && self.flight.player.items[SMALL_JUMPER] > 0 {
            return Some(
                "USE YOUR JUMPER TO MOVE BETWEEN STARS. SWITCH TO STAR MAP FOR IT.".to_owned(),
            );
        }
        let systems = if step < FIRST_HIDDEN { self.open() } else { self.hidden() };
        let planet = self.hide(item, systems)?;
        let (number, system) = self.address(planet);
        let clan = local(&self.map, self.map.planets[planet].system);
        let clan = names::CLAN_NAMES[usize::from(clan)];
        Some(match item {
            SMALL_JUMPER => {
                format!(
                    "ORDER TO ALL HAMMER PILOTS IN SYSTEM: LOOKING FOR JUMPER ON PLANET {number}."
                )
            }
            14 => format!("THE RECOVERY UNIT PLACED ON PLANET {number} OF {system}."),
            15 => format!("SOMEONE SEEN THE UNKNOWN OBJECT ON PLANET {number} OF {system}."),
            16 => format!(
                "ORDER FOR CLAN {clan}: MOVE FOUNDED IN SYSTEM {system} ALIEN POWER GENERATOR TO PLANET {number}."
            ),
            17 => format!("TO UPGRADE GUN MOVE TO PLANET {number} OF {system}."),
            18 => format!(
                "ORDER FOR CLAN {clan}. CHECK THE UNKNOWN OBJECT IN SYSTEM {system}, PLANET {number}."
            ),
            19 => format!("POWERFUL WEAPON WAS DETECTED IN SYSTEM {system}."),
            20 => {
                self.lose_wanderer();
                format!("FROM TRANSPORT IN {system}: I'VE SEEN A PART OF ALIEN SHIP.")
            }
            22 => format!(
                "TRANSPORT REPORT FROM {system}, PLANET {number}: SUPER WEAPON - LASER GUN!"
            ),
            23 => format!("SYSTEM {system}, PLANET {number}. SUPER RADAR FOR SALE!"),
            _ => {
                self.besiege(planet);
                format!(
                    "HELP! OUR PLANET {number} IN {system} UNDER ASTRON'S SIEGE! THEY HAVE {GUARDS} SHIPS. \
                     THEY WANT OUR SHIELD PENETRATOR. PLEASE, SAVE OUR PLANET!"
                )
            }
        })
    }

    /// The lost ship drifts at a star without planets.
    fn lose_wanderer(&mut self) {
        if self.story.wanderer.is_some() {
            return;
        }
        let is_empty = |i: &usize| self.map.systems[*i].planets.is_empty();
        let is_new = |i: &usize| is_empty(i) && self.left[*i] == 0;
        // Any system is better than none.
        let mut systems: Vec<_> = self.open().filter(is_new).collect();
        if systems.is_empty() {
            systems = self.open().filter(is_empty).collect();
        }
        if systems.is_empty() {
            systems = self.open().filter(|&i| i != self.flight.system).collect();
        }
        let system = systems[self.flight.random.below(systems.len())];
        self.map.systems[system].clans = vec![2];
        self.story.wanderer = Some(system);
    }

    /// Where the lost ship is, for those who have its parts.
    pub(crate) fn locate_wanderer(&mut self) {
        if let Some(system) = self.story.wanderer {
            let text = format!(
                "THE PARTS OF THE WANDERER ANSWER A SIGNAL FROM {}.",
                names::system(&self.map, system)
            );
            self.story.learn_wanderer();
            self.say(text.clone());
            self.note(text);
        }
    }

    pub(crate) fn wanderer_class() -> usize {
        usize::from(WANDERER_CLASS)
    }

    /// A rich colony that belongs to pirates now.
    fn besiege(&mut self, number: usize) {
        let planet = &mut self.map.planets[number];
        (planet.pressure, planet.minerals, planet.organic) = (18, 18, 18);
        (planet.mine, planet.mine_robots) = (5, 10);
        (planet.plant, planet.plant_robots) = (8, 16);
        planet.guards = GUARDS.into();
        planet.clan = crate::flight::PIRATES;
        self.stores[number].updated = self.flight.time;
        self.story.besieged = Some(number);
    }

    fn find_hegemount(&mut self) -> Option<String> {
        if let Some(system) = self.story.vanished.filter(|_| self.story.time_machine.is_some()) {
            return Some(self.call_of_hegemount(system));
        }
        let special = self.map.systems.iter().position(|system| system.special == 1);
        // One without the planet of the time machine gets one.
        let system = special
            .or_else(|| self.hidden().rev().find(|&i| !self.map.systems[i].planets.is_empty()))?;
        let first = self.map.systems[system].planets.start;
        // Nothing else may be on the planet that vanishes.
        let planets = std::mem::replace(&mut self.map.systems[system].planets, first..first);
        let Some(machine) = self.place_in(self.hidden()) else {
            self.map.systems[system].planets = planets;
            return None;
        };
        let planets = self.map.systems[machine].planets.clone();
        let machine = planets.start + self.flight.random.below(planets.len());
        let planet = self.map.planets.get_mut(first)?;
        (planet.mine, planet.mine_robots, planet.plant, planet.plant_robots) = (0, 0, 0, 0);
        (planet.clan, planet.garrison, planet.defenders) = (8, 2, 25);
        (planet.guards, planet.item) = (0.0, None);
        let there = &mut self.map.systems[system];
        there.clans = vec![2, 6];
        (there.special, there.pirates, there.event, there.pirate_base) = (1, 0, 3, None);
        self.left[system] = 0;
        self.story.vanished = Some(system);
        self.story.time_machine = Some(machine);
        self.story.deadline = self.flight.time.saturating_sub(DAY).max(BACK_IN_TIME + 1);
        Some(self.call_of_hegemount(system))
    }

    fn call_of_hegemount(&self, system: usize) -> String {
        format!(
            "TO ALL ASTRON: 100000 TO WHOM DESTROY PARKAN AND BRING ME THE SHIELD PENETRATOR! I'LL WAIT UNTIL DAY {}, IN {}. HEGEMOUNT.",
            self.story.deadline / DAY,
            names::system(&self.map, system)
        )
    }

    fn find_teleport(&mut self) -> Option<String> {
        let system = self.place_in(self.hidden())?;
        let planets = self.map.systems[system].planets.clone();
        let planet = planets.start + self.flight.random.below(planets.len());
        self.story.teleport = Some(planet);
        self.map.planets[planet].mine = self.map.planets[planet].mine.max(1);
        Some(self.order_to_hegemount(planet))
    }

    fn order_to_hegemount(&self, teleport: usize) -> String {
        let (number, place) = self.address(teleport);
        format!(
            "TO HEGEMOUNT: DESTROY PARKAN IMMEDIATELY! ASAP, ELIMINATE SECRET TELEPORT ON PLANET {number} IN {place}! HIDER. ARGUS BASE."
        )
    }

    /// Whoever lands at Hegemount reads his orders before the fight
    /// (`416aff`).
    pub(crate) fn read_orders(&mut self) -> String {
        if let Some(planet) = self.story.teleport {
            return self.order_to_hegemount(planet);
        }
        self.story.step = self.story.step.max(TELEPORT);
        let text = self.tell();
        self.say(text.clone());
        text
    }

    /// The machine brings the player back to when Hegemount was there.
    pub fn go_back_in_time(&mut self) {
        let then = self.story.deadline.saturating_sub(BACK_IN_TIME);
        self.flight.time = then;
        for time in self.left.iter_mut().chain(&mut self.informed) {
            *time = (*time).min(then);
        }
        for store in &mut self.stores {
            store.updated = store.updated.min(then);
        }
        self.say("YOU ARE IN THE PAST. HEGEMOUNT STILL WAITS, FOR FIVE HOURS.");
    }

    /// Hegemount is beaten, and his planet breaks.
    pub fn end_hegemount(&mut self) {
        let Some(system) = self.story.vanished else { return };
        self.story.deadline = 0;
        self.story.appear(&mut self.map, system, self.flight.time);
        self.flight.lose_planets();
        self.trigger(crate::script::STATION, 0);
        self.trigger(crate::script::STATION, 1);
        // Who landed in a game saved long ago did not see them.
        if self.story.teleport.is_none() {
            self.read_orders();
        }
    }

    /// Where the player gets what, from the nearest system on.
    pub fn services(&mut self) -> String {
        let mut nearest: [Option<(u32, usize)>; 4] = [None; 4];
        let count = if self.flight.player.items[LARGE_JUMPER] > 0 {
            self.hidden().end
        } else {
            self.open().end
        };
        for i in 0..count {
            let system = &self.map.systems[i];
            let planets = &self.map.planets[system.planets.clone()];
            let plant = planets.iter().map(|planet| planet.plant).max().unwrap_or(0);
            let station = planets.iter().any(|planet| planet.governor == 9);
            let sells = station && planets.len() >= 3 && self.informed[i] < self.flight.time;
            let cost = self.jump_cost(i);
            let offers =
                [plant >= 1, plant >= 2, plant >= 4, sells && self.story.step <= HEGEMOUNT];
            for (nearest, offer) in nearest.iter_mut().zip(offers) {
                if offer && nearest.is_none_or(|(best, _)| cost < best) {
                    *nearest = Some((cost, i));
                }
            }
        }
        let names = ["REPAIR", "MISSILES", "DRONES", "INFORMATION"];
        let found = nearest.iter().zip(names).filter_map(|(nearest, name)| {
            nearest.map(|(_, system)| format!("{name}: {}", names::system(&self.map, system)))
        });
        let found: Vec<_> = found.collect();
        if found.is_empty() {
            NO_ACCESS.to_owned()
        } else {
            format!("NEAREST {}.", found.join("; "))
        }
    }

    /// One piece of advice after another.
    pub fn guide(&mut self) -> &'static str {
        let text = GUIDE[self.story.guide % GUIDE.len()];
        self.story.guide += 1;
        text
    }

    /// What the computer of a colony shows first.
    pub(crate) fn headline(&mut self, planet: usize) -> String {
        let store = &self.stores[planet];
        let raids = store.raids;
        let system = &self.map.systems[self.flight.system];
        let base = system
            .pirate_base
            .map(|moon| &self.map.satellites[moon])
            .filter(|moon| moon.pirates > 0);
        if self.story.teleport == Some(planet) {
            return "ORDER FROM HEGEMOUNT: DESTROY YOUR PLANETARY TELEPORT HALL IMMEDIATELY! DON'T PASS PARKAN'S PILOT TO ARGUS!".to_owned();
        }
        if self.story.time_machine == Some(planet) {
            return "ORDER FROM HEGEMOUNT: DEFEND YOUR PLANETARY TIME MACHINE FROM PARKAN'S PILOT! KILL HIM AND RETURN MY TIME MACHINE KEY!".to_owned();
        }
        if self.map.systems[self.flight.system].event == HEGEMOUNT_HERE {
            return self.read_orders();
        }
        if self.story.beyond {
            return "ATTENTION! ORDER FOR LANDING: IMPERIAL SECURITY PROBE FS-12. ATTN.: COLONEL HIDER. SIR! YOU MUST TURN OFF THE SHIELD AND DROP YOUR WEAPON IMMEDIATELY! GENERAL HOOKS.".to_owned();
        }
        let wanted = self.map.planets[planet].item.map(usize::from).filter(|&item| item < ITEMS);
        if let Some(item) =
            wanted.filter(|&item| store.stolen && self.flight.player.items[item] == 0)
        {
            return format!(
                "OUR {} IS STOLEN! THIEF IS ONE OF THE PILOTS IN OUR SYSTEM. FIND HIM!",
                names::ITEM_LIST[item].name
            );
        }
        if self.story.step == HEGEMOUNT {
            return "IMPORTANT NEWS: ALL ASTRON'S SHIPS HAVE RECEIVED TOP SECRET INFORMATION!"
                .to_owned();
        }
        if let Some(moon) = base.filter(|_| raids > 3) {
            return format!(
                "DANGEROUS. HIDDEN PIRATE'S BASE IN SYSTEM: SATELLITE {} OF PLANET {}. THEY REPROGRAM OUR ROBOTS AND USE THEM AS THE GUARDS!",
                moon.order + 1,
                self.map.planets[moon.planet].order + 1
            );
        }
        if raids >= 4 && self.map.planets[planet].mine_robots <= 1 {
            return "PLANET WAS ATTACKED BY PIRATES! THEY GRAB OUR FUEL AND DESTROY OUR ROBOTS!"
                .to_owned();
        }
        self.services()
    }

    /// What a colony asks for.
    pub fn wishes(&self, planet: usize) -> String {
        let needs = self.stores[planet].needs.iter().enumerate().filter(|(_, needs)| **needs);
        let needs: Vec<_> = needs
            .map(
                |(item, _)| {
                    if item == EMBRYO { "ROBOT EMBRYOS" } else { names::ITEM_LIST[item].name }
                },
            )
            .collect();
        if needs.is_empty() {
            "THE COLONY NEEDS NOTHING.".to_owned()
        } else {
            format!("THE COLONY NEEDS: {}.", needs.join(", "))
        }
    }
}
