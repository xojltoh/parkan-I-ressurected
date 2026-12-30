//! What ships say when the player connects them, and what they sell.

use crate::campaign::Campaign;
use crate::flight::{Capsule, EMBRYO, FUEL, HATE, Role, ShipId, Target, damage};
use crate::names::ITEM_LIST;
use crate::player::system;
use crate::vector::{add, scale};
use serde::{Deserialize, Serialize};

/// The computer has to work this well for a contact.
const WORKS: i32 = 5;
const FRIEND: i32 = 5;
pub(crate) const LAST_NEWS: u32 = 11;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Offer {
    Item(usize),
    News,
    /// To be left alone.
    Peace,
}

/// How a pilot looks while speaking.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Mood {
    #[default]
    Calm,
    Friendly,
    Alarmed,
    Angry,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Contact {
    pub ship: ShipId,
    pub text: String,
    #[serde(default)]
    pub mood: Mood,
    pub offer: Option<(Offer, u32)>,
}

const GREETING: [&str; 4] = [
    "WELCOME TO OUR PLANET, HUMAN!",
    "HI! NICE TO SEE YOU! BE CAREFUL!",
    "HOW DO YOU DO? BE CAREFUL WITH MINEFIELD.",
    "HOPE, YOU'LL AVOID THE MINEFIELD.",
];
const FORBIDDEN: [&str; 4] = [
    "THE LANDING IS FORBIDDEN! GO AWAY!",
    "GET OUT FROM OUR PLANET! WE'LL KILL YOU!",
    "DON'T YOU WISH SOME TROUBLES? YOU'LL GET!",
    "YOU ARE NOT ALLOWED TO LANDING! FIGHT!",
];
const NOTHING: [&str; 4] = [
    "KEEP YOUR OWN WAY.",
    "I HAVE NOTHING FOR YOU.",
    "CONNECTION IS OVER. NOTHING SPECIAL.",
    "I HAVEN'T TIME FOR YOU. BYE.",
];
const THREAT: [&str; 4] = [
    "IT'S BAD TIME FOR YOU, FIGHT AND DIE!",
    "YOU ARE DEAD, PIECE OF MEAT!",
    "OUR PATIENCE IS OVER, HUMAN!",
    "PREPARE FOR REINSTALLATION, PARKAN!",
];
const UNDER_FIRE: [&str; 4] = [
    "HEY, BOY! WATCH YOUR TARGET!",
    "TO PARKAN'S PILOT - DON'T SHOOT ME!",
    "OH-H! YOU CAN KILL ME!",
    "WHAT THE HELL ARE YOU DOING?!",
];
const ANGRY: [&str; 4] = [
    "PREPARE TO DIE, ANIMAL!",
    "TO ALL FIGHTERS: PARKAN'S ARMED ATTACK!",
    "I'D LIKE TO KILL YOU!",
    "PRAY FOR YOUR LIFE, GUY!",
];
const SENT: [&str; 4] = [
    "OK, CATCH MY CAPSULE, BOY! GOOD LUCK!",
    "WELL, GET MY CAPSULE AND ENJOY!",
    "THANKS FOR BUSINESS! MEET YOU AGAIN!",
    "CATCH A CAPSULE AND BE HAPPY, BYE!",
];
const NOTICED: [&str; 4] = [
    "TO ALL: I SEE THE IMPERIAL FIGHTER PARKAN.",
    "INFORMATION REQUEST: PARKAN, ARGUS BASE.",
    "HEY, HUMAN! IT'S A PRIVATE SPACE, BE CAREFUL!",
    "IMPERIAL FIGHTER? SOMETHING STRANGE HERE...",
];
const ALLIES: [&str; 4] = [
    "HEY, LET'S GO TO SHOOT PIRATES!",
    "PLEASE, HELP US!",
    "WOULD YOU FIGHT FOR US?",
    "IT'S DIFFICULT TASK FOR ME. WOULD YOU HELP?",
];
const RESCUE: [&str; 4] = [
    "PLEASE, HELP ME! PIRATE'S ATTACK!",
    "TO ALL SHIPS: AGGRESSIVE PIRATES! HELP!",
    "SOS. SOS. THEY'LL KILL ME!",
    "PARKAN! I NEED YOUR ASSISTANCE!",
];

fn sale(item: &str, price: u32, way: usize) -> String {
    match way {
        0 => format!("HEY, GUY! I HAVE {item} FOR ONLY {price} FUEL UNITS!"),
        1 => format!("HI, I CAN SELL YOU {item} FOR {price} FUEL UNITS."),
        2 => format!("HELLO! WOULD YOU BUY {item} FOR {price} FUEL UNITS?"),
        _ => format!("TO GET MY {item}, PLEASE, SEND ME {price} OF FUEL!"),
    }
}

fn ransom(price: u32, way: usize) -> String {
    match way {
        0 => format!("SEND ME {price} FUEL UNITS, AND WE'LL BE FRIENDS!"),
        1 => format!("HI! I NEED {price} FUEL UNITS, CAN YOU HELP ME?"),
        2 => format!("I WANT {price} FUEL UNITS AND DON'T AFRAID ME!"),
        _ => format!("I'LL BE YOUR BODYGUARD FOR ONLY {price} FUEL UNITS!"),
    }
}

fn news(price: u32, way: usize) -> String {
    match way {
        0 => format!("HI, I HAVE INFORMATION FOR YOU. COST {price} F.U."),
        1 => format!("SOME NEWS AVAILABLE FOR ONLY {price} FUEL UNITS."),
        2 => format!("HEY! PAY ME {price} F.U. AND YOU'LL KNOW MORE!"),
        _ => format!("SEND ME {price} OF FUEL AND I'LL INFORM YOU!"),
    }
}

impl Campaign {
    /// Connects the ship that is the target.
    pub fn meet_target(&mut self) {
        let Some(Target::Ship(id)) = self.flight.player.target else {
            self.contact = None;
            return;
        };
        if self.contact.as_ref().is_none_or(|contact| contact.ship != id) {
            self.contact = self.meet(id);
            if let Some(contact) = &self.contact {
                self.say(contact.text.clone());
            }
        }
    }

    fn meet(&mut self, id: ShipId) -> Option<Contact> {
        let ship = self.flight.ships.get(&id)?;
        let mute = ship.damage & damage::CREW != 0
            || ship.cargo[EMBRYO] == 0
            || ship.role == Role::Drone
            || self.flight.player.systems[system::COMPUTER] < WORKS;
        if mute {
            return None;
        }
        let role = ship.role;
        // The most precious thing.
        let goods = (0..ITEM_LIST.len()).rev();
        let goods = goods.into_iter().find(|&i| ship.cargo[i] > 0 && i != EMBRYO && i != FUEL);
        let relation = self.flight.relations[usize::from(ship.clan)];
        let way = self.flight.random.below(4);
        let quiet = |lines: [&str; 4]| (lines[way].to_owned(), None);
        let (text, offer) = if self.wants_ransom(id) {
            let price = self.fuel() / 2;
            let text = format!("SEND US HALF OF YOUR FUEL, {price} UNITS, AND WE'LL LEAVE YOU.");
            (text, Some((Offer::Peace, price)))
        } else if let Some(line) = self.scripted_line(id) {
            (line, None)
        } else if self.is_escort(id) {
            quiet(match role {
                Role::Transport => RESCUE,
                Role::Pirate => THREAT,
                _ => ALLIES,
            })
        } else if relation < HATE {
            quiet(match role {
                Role::Guard | Role::Orbiter => FORBIDDEN,
                Role::Pirate => THREAT,
                _ => NOTHING,
            })
        } else {
            match role {
                Role::Guard if relation > FRIEND => quiet(GREETING),
                Role::Guard => quiet(NOTICED),
                Role::Pirate => {
                    let price = [25, 50, 75, 100][way];
                    (ransom(price, way), Some((Offer::Peace, price)))
                }
                Role::Orbiter if self.has_news() && self.story.step < LAST_NEWS => {
                    let price = (100 - relation) * self.story.step.cast_signed();
                    let price = price.max(5).unsigned_abs();
                    (news(price, way), Some((Offer::News, price)))
                }
                _ => match goods {
                    Some(item) if role == Role::Transport => {
                        let crate::names::Item { name, price } = &ITEM_LIST[item];
                        (sale(name, *price, way), Some((Offer::Item(item), *price)))
                    }
                    _ => quiet(NOTHING),
                },
            }
        };
        let mood = match relation {
            ..HATE => Mood::Angry,
            _ if relation > FRIEND => Mood::Friendly,
            _ => Mood::Calm,
        };
        Some(Contact { ship: id, text, mood, offer })
    }

    /// Pays for what the ship offers. Returns whether it was possible.
    pub fn accept(&mut self) -> bool {
        let Some(Contact { ship: id, offer: Some((offer, price)), .. }) = self.contact.clone()
        else {
            return false;
        };
        if self.fuel() < price || !self.flight.ships.contains_key(&id) {
            return false;
        }
        let ransom = self.wants_ransom(id);
        let way = self.flight.random.below(4);
        let Some(ship) = self.flight.ships.get_mut(&id) else { return false };
        ship.cargo[FUEL] += price;
        let clan = usize::from(ship.clan);
        self.flight.player.items[FUEL] -= price;
        self.flight.relations[clan] += 2;
        let text = match offer {
            Offer::Item(item) => {
                ship.cargo[item] = ship.cargo[item].saturating_sub(1);
                let (place, ahead) = (self.flight.player.position, self.flight.player.frame.ahead);
                let position = add(place, scale(ahead, 500.0));
                self.flight.capsules.push(Capsule { item, count: 1, position, goal: [0.0; 3] });
                SENT[way].to_owned()
            }
            Offer::News => self.tell(),
            Offer::Peace => {
                self.flight.relations[clan] = self.flight.relations[clan].max(0);
                ship.attacking = false;
                if ransom {
                    self.trigger(crate::script::ROBBERS, 1);
                    self.trigger(crate::script::ROBBERS, 2);
                }
                "THANKS FOR BUSINESS! MEET YOU AGAIN!".to_owned()
            }
        };
        self.say(text.clone());
        self.contact = Some(Contact { ship: id, text, mood: Mood::Friendly, offer: None });
        true
    }

    /// A ship was hit by the player.
    pub(crate) fn protest(&mut self, id: ShipId) {
        let Some(ship) = self.flight.ships.get(&id) else { return };
        let hates = self.flight.relations[usize::from(ship.clan)] < HATE;
        let way = self.flight.random.below(4);
        let text = (if hates { ANGRY } else { UNDER_FIRE })[way];
        let connected = self.contact.as_ref().is_some_and(|contact| contact.ship == id);
        // Not with every shot.
        if !connected || self.flight.random.once_in(4) {
            self.say(text);
            let mood = if hates { Mood::Angry } else { Mood::Alarmed };
            self.contact = Some(Contact { ship: id, text: text.to_owned(), mood, offer: None });
        }
    }
}
