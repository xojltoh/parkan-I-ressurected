//! The pilots of other ships on the displays of the cockpit. From `4119e0` in
//! `PARKAN.EXE`.

use crate::display::Side;
use crate::hud::{YELLOW, paint, paint_at, sprite, text};
use crate::library::open_archive;
use crate::render::Frame;
use anyhow::Result;
use parkan_formats::font::Font;
use parkan_formats::image::Palette;
use parkan_formats::sprite::Sprite;
use parkan_space::contact::Mood;
use parkan_space::names;
use std::path::Path;

const TICKS_PER_SECOND: f32 = 25.0;
/// Eyes keep each picture as many ticks.
const BLINK: usize = 3;
/// How many ticks the mouth moves.
const SPEECH: usize = 36;
/// For each display.
const CORNERS: [[usize; 2]; 2] = [[29, 322], [468, 322]];
/// The emblem of the clan is as far to the left of that.
const EMBLEM: usize = 4;

/// Where everything is, for each clan.
struct Head {
    name: &'static str,
    face: [usize; 2],
    /// From the corner of the face, like the others.
    eyes: [usize; 2],
    mouth: [[usize; 2]; 2],
    title: [i32; 2],
}

const fn head(
    name: &'static str,
    face: [usize; 2],
    eyes: [usize; 2],
    mouth: [[usize; 2]; 2],
    title: [i32; 2],
) -> Head {
    Head { name, face, eyes, mouth, title }
}

/// In the order of the clans.
const HEADS: [Head; 8] = [
    head("OBERON", [25, 5], [10, 13], [[79, 24], [37, 81]], [80, 0]),
    head("DAGGER", [0, 2], [8, 28], [[48, 54], [83, 54]], [110, 3]),
    head("ASTRON", [32, 2], [16, 39], [[22, 68], [37, 81]], [73, 3]),
    head("HAMMER", [20, 20], [0, 10], [[38, 56], [37, 81]], [87, -15]),
    head("MATUBO", [15, 20], [22, 10], [[41, 38], [37, 81]], [90, -15]),
    head("XENORD", [25, 5], [24, 9], [[25, 30], [63, 29]], [80, 0]),
    head("HUMAN", [15, 10], [10, 13], [[39, 48], [37, 81]], [90, -5]),
    head("PARKAN", [20, 9], [10, 10], [[62, 83], [47, 83]], [85, -4]),
];
const PICTURES: usize = 14;

/// The pictures of the eyes for a mood, one after the other.
fn eyes(mood: Mood) -> &'static [usize] {
    match mood {
        Mood::Calm => &[5],
        Mood::Friendly => &[5, 6, 7],
        Mood::Alarmed => &[5, 8, 9, 10],
        Mood::Angry => &[5, 11, 12, 13],
    }
}

pub struct Faces {
    backs: [Sprite; 2],
    emblems: Vec<Sprite>,
    heads: Vec<Vec<Sprite>>,
}

/// A pilot who speaks.
#[derive(Clone, Copy)]
pub struct Speaker {
    clan: usize,
    mood: Mood,
    before: Mood,
    age: f32,
}

impl Speaker {
    /// The same pilot as before changes the mood, another one starts calm.
    pub fn new(clan: u8, mood: Mood, last: Option<&Self>) -> Self {
        let clan = usize::from(clan).min(HEADS.len() - 1);
        let last = last.filter(|last| last.clan == clan);
        Self { clan, mood, before: last.map_or(Mood::Calm, |last| last.mood), age: 0.0 }
    }

    pub fn advance(&mut self, seconds: f32) {
        self.age += seconds;
    }

    /// The eyes go back from the old mood, then to the new one.
    fn eyes(&self, tick: usize) -> usize {
        let way: Vec<_> = eyes(self.before).iter().rev().chain(eyes(self.mood)).collect();
        *way[(tick / BLINK).min(way.len() - 1)]
    }

    /// Both parts of the mouth.
    fn mouth(tick: usize) -> [usize; 2] {
        if tick < SPEECH && tick % 2 == 1 { [3, 4] } else { [1, 2] }
    }
}

impl Faces {
    pub fn open(game: &Path) -> Result<Self> {
        let archive = open_archive(game, "CONNECT.LIB")?;
        let faces = |head: &Head| {
            let picture = |i| sprite(&archive, &format!("{}{i}.NGB", head.name));
            (0..PICTURES).map(picture).collect()
        };
        Ok(Self {
            backs: [sprite(&archive, "CONDISP0.NGB")?, sprite(&archive, "CONDISP1.NGB")?],
            emblems: (0..HEADS.len())
                .map(|clan| sprite(&archive, &format!("CLANSP{clan}.NGB")))
                .collect::<Result<_>>()?,
            heads: HEADS.iter().map(faces).collect::<Result<_>>()?,
        })
    }

    pub fn draw(
        &self,
        frame: &mut Frame,
        speaker: &Speaker,
        font: &Font,
        palette: &Palette,
        side: Side,
    ) {
        paint(frame, &self.backs[side as usize], palette);
        let place = CORNERS[side as usize];
        let (head, pictures) = (&HEADS[speaker.clan], &self.heads[speaker.clan]);
        let corner = [0, 1].map(|i| place[i] + head.face[i]);
        let mut show = |picture: usize, at: [usize; 2]| {
            // Parts that a face does not have are single points.
            let sprite = &pictures[picture];
            if sprite.width * sprite.height > 1 {
                paint_at(frame, sprite, [corner[0] + at[0], corner[1] + at[1]], palette);
            }
        };
        let tick = (speaker.age * TICKS_PER_SECOND) as usize;
        show(0, [0, 0]);
        show(speaker.eyes(tick), head.eyes);
        for (picture, at) in Speaker::mouth(tick).into_iter().zip(head.mouth) {
            show(picture, at);
        }
        let emblem = [place[0] - EMBLEM, place[1]];
        paint_at(frame, &self.emblems[speaker.clan], emblem, palette);
        let place = [0, 1].map(|i| corner[i].saturating_add_signed(head.title[i] as isize));
        text(frame, font, place, YELLOW, names::CLAN_NAMES[speaker.clan]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moods_pass_into_each_other() {
        let friendly = Speaker::new(2, Mood::Friendly, None);
        let angry = Speaker::new(2, Mood::Angry, Some(&friendly));
        let seen: Vec<_> = (0..9).map(|step| angry.eyes(step * BLINK)).collect();
        assert_eq!(seen, [7, 6, 5, 5, 11, 12, 13, 13, 13]);
        // Another pilot was never friendly.
        assert_eq!(Speaker::new(3, Mood::Angry, Some(&friendly)).eyes(0), 5);
    }
}
