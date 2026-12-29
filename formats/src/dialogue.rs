//! What a clan says: `*.ROB` in `SPDIALOG.LIB`, which are text.

use anyhow::{Context, Result, ensure};

const MAX_LINES: usize = 100;

/// Lines to choose from, in the encoding of the game.
pub type Lines = Vec<Vec<u8>>;

/// Lists of three are for enemies, neutrals and friends.
#[derive(Clone, Debug, PartialEq)]
pub struct Dialogue {
    pub under_fire: [Lines; 3],
    pub on_ship: [Lines; 3],
    pub enemy_on_planet: Lines,
    /// For neutrals and friends, by topic.
    pub on_planet: [[Lines; 2]; Topic::COUNT],
}

/// What a planet has to talk about, in the order of the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Topic {
    WantsRobots,
    Mission,
    Repair,
    Missiles,
    Drones,
    Information,
    Nothing,
}

impl Topic {
    pub const COUNT: usize = 7;
}

impl Dialogue {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut lines = data.split(|&b| b == b'\n').map(<[u8]>::trim_ascii);
        let mut next = || section(&mut lines);
        Ok(Self {
            under_fire: [next()?, next()?, next()?],
            on_ship: [next()?, next()?, next()?],
            enemy_on_planet: next()?,
            on_planet: {
                let mut topics: [[Lines; 2]; Topic::COUNT] = Default::default();
                for topic in &mut topics {
                    *topic = [next()?, next()?];
                }
                topics
            },
        })
    }
}

/// The number of lines, a name, the lines.
fn section<'a>(lines: &mut impl Iterator<Item = &'a [u8]>) -> Result<Lines> {
    let head = lines.find(|line| !line.is_empty()).context("file ends early")?;
    let name = String::from_utf8_lossy(head);
    let count = name.split_whitespace().next().and_then(|word| word.parse::<usize>().ok());
    let count = count.with_context(|| format!("no number of lines: {name:?}"))?;
    ensure!((1..=MAX_LINES).contains(&count), "{count} lines in {name:?}");
    (0..count)
        .map(|_| lines.next().map(<[u8]>::to_vec).with_context(|| format!("{name:?} ends early")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text() -> String {
        let section = |i| format!("2 LAB_{i} (BAD)\r\nfirst {i}\r\nsecond {i}\r\n");
        (0..21).map(section).collect::<Vec<_>>().concat()
    }

    #[test]
    fn reads_lines_by_topic() -> Result<()> {
        let dialogue = Dialogue::parse(text().as_bytes())?;
        assert_eq!(dialogue.under_fire[2][1], b"second 2");
        assert_eq!(dialogue.on_ship[0][0], b"first 3");
        assert_eq!(dialogue.on_planet[Topic::Mission as usize][1][0], b"first 10");
        assert_eq!(dialogue.on_planet[Topic::Nothing as usize][1][0], b"first 20");
        Ok(())
    }

    #[test]
    fn rejects_damaged_dialogue() {
        for (from, to) in [("2 LAB_5", "LAB_5"), ("2 LAB_20", "5 LAB_20"), ("2 LAB_5", "0 LAB_5")] {
            assert!(Dialogue::parse(text().replace(from, to).as_bytes()).is_err(), "{to}");
        }
    }
}
