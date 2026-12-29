//! What robots say to the player.

use crate::library::{is_russian, open_archive};
use anyhow::{Context, Result};
use parkan_formats::dialogue::{Dialogue, Topic};
use parkan_space::random::Random;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// How long nobody speaks after a line, at least, and how much longer at most.
const PAUSE: f32 = 7.0;
const LONGER: usize = 10;
/// Pain makes them speak sooner.
const PAIN: f32 = 2.5;
const CLANS: u8 = 9;

/// How a clan feels about the player, from the relation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Feeling {
    Bad,
    Neutral,
    Good,
}

impl Feeling {
    pub fn new(relation: i32) -> Self {
        match relation {
            ..-5 => Self::Bad,
            6.. => Self::Good,
            _ => Self::Neutral,
        }
    }
}

/// The lines for one visit, each list for all feelings.
#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Speech {
    under_fire: [Vec<String>; 3],
    quiet: [Vec<String>; 3],
    /// Seconds until somebody may speak.
    #[serde(skip)]
    pause: f32,
}

impl Speech {
    /// The lines of a clan. Without topics, the place is a ship.
    pub fn open(game: &Path, clan: u8, topics: Option<&[Topic]>) -> Result<Self> {
        let archive = open_archive(game, "SPDIALOG.LIB")?;
        let language = if is_russian(game)? { 'R' } else { 'E' };
        let name = format!("DIAL{language}{:02}.ROB", clan.min(CLANS - 1));
        let entry = archive.find(&name).with_context(|| format!("no dialogue {name}"))?;
        let dialogue = Dialogue::parse(&archive.read(entry)?).with_context(|| name)?;
        Ok(Self::new(dialogue, topics))
    }

    fn new(dialogue: Dialogue, topics: Option<&[Topic]>) -> Self {
        let Dialogue { under_fire, on_ship, enemy_on_planet, on_planet } = dialogue;
        let quiet = topics.map_or(on_ship, |topics| {
            let about = |feeling: usize| {
                let topics = topics.iter().chain([&Topic::Nothing]);
                topics.flat_map(|&topic| on_planet[topic as usize][feeling].clone()).collect()
            };
            [enemy_on_planet, about(0), about(1)]
        });
        Self { under_fire, quiet, pause: 1.0 }
    }

    pub fn wait(&mut self, seconds: f32) {
        self.pause = (self.pause - seconds).max(0.0);
    }

    pub fn may_speak(&self) -> bool {
        self.pause <= 0.0
    }

    /// A line for somebody who sees the player.
    pub fn greet(&mut self, feeling: Feeling, random: &mut Random) -> Option<String> {
        if !self.may_speak() {
            return None;
        }
        let line = choose(&self.quiet[feeling as usize], random)?;
        self.pause = PAUSE + small(random.below(LONGER));
        Some(line)
    }

    /// A line for somebody who was hit.
    pub fn complain(&mut self, feeling: Feeling, random: &mut Random) -> Option<String> {
        if self.pause > PAUSE - PAIN {
            return None;
        }
        let line = choose(&self.under_fire[feeling as usize], random)?;
        self.pause = PAUSE;
        Some(line)
    }
}

fn choose(lines: &[String], random: &mut Random) -> Option<String> {
    (!lines.is_empty()).then(|| lines[random.below(lines.len())].clone())
}

fn small(number: usize) -> f32 {
    f32::from(u8::try_from(number).unwrap_or(u8::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialogue() -> Dialogue {
        let line = |name: &str| vec![name.to_owned()];
        let three = |name: &str| ["bad", "neutral", "good"].map(|f| line(&format!("{name} {f}")));
        Dialogue {
            under_fire: three("fire"),
            on_ship: three("ship"),
            enemy_on_planet: line("planet bad"),
            on_planet: std::array::from_fn(|i| {
                ["neutral", "good"].map(|f| line(&format!("topic {i} {f}")))
            }),
        }
    }

    #[test]
    fn lines_fit_the_place() {
        let ship = Speech::new(dialogue(), None);
        assert_eq!(ship.quiet[2], ["ship good"]);
        let planet = Speech::new(dialogue(), Some(&[Topic::Mission, Topic::Drones]));
        assert_eq!(planet.quiet[0], ["planet bad"]);
        assert_eq!(planet.quiet[1], ["topic 1 neutral", "topic 4 neutral", "topic 6 neutral"]);
    }

    #[test]
    fn robots_do_not_talk_all_the_time() {
        let mut speech = Speech::new(dialogue(), None);
        let random = &mut Random::new(1);
        assert_eq!(speech.greet(Feeling::Good, random), None, "just arrived");
        speech.wait(1.0);
        assert_eq!(speech.greet(Feeling::Good, random).as_deref(), Some("ship good"));
        assert_eq!(speech.greet(Feeling::Good, random), None);
        speech.wait(60.0);
        assert_eq!(speech.complain(Feeling::Bad, random).as_deref(), Some("fire bad"));
        assert_eq!(speech.complain(Feeling::Bad, random), None);
        speech.wait(PAIN);
        assert!(speech.complain(Feeling::Bad, random).is_some(), "pain is sooner");
        // Older saved games have no lines.
        assert_eq!(Speech::default().greet(Feeling::Good, random), None);
    }
}
