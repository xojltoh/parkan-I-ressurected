//! Worlds: `*.WLD` text files that join levels into a station or ship.

use anyhow::{Context, Result, ensure};
use std::str::FromStr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct World {
    pub zones: Vec<Zone>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    /// Name of a level without extension, in any case.
    pub level: String,
    /// Where each of the level's gates leads.
    pub gates: Vec<Link>,
}

/// A gate of a zone; both are numbers in their list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub zone: usize,
    pub gate: usize,
}

impl World {
    /// Reads the number of zones, then a line for each: its number, level,
    /// number of gates and a pair of numbers for each gate. Comments follow.
    pub fn parse(data: &[u8]) -> Result<Self> {
        let text = String::from_utf8_lossy(data);
        let mut lines = text.lines();
        let count: usize = number(lines.next().unwrap_or_default().split_whitespace().next())?;
        ensure!(count <= 1000, "too many zones: {count}");
        let zones = (0..count)
            .map(|i| Zone::parse(i, lines.next()).with_context(|| format!("zone {i} of {count}")))
            .collect::<Result<_>>()?;
        Ok(Self { zones })
    }
}

impl Zone {
    fn parse(index: usize, line: Option<&str>) -> Result<Self> {
        let mut words = line.context("missing")?.split_whitespace();
        ensure!(number::<usize>(words.next())? == index, "out of order");
        let level = words.next().context("no level")?.to_owned();
        let count: usize = number(words.next())?;
        let mut gates = Vec::new();
        // `LAB19.WLD` promises more gates than it lists.
        while gates.len() < count
            && let Ok(zone) = number(words.next())
        {
            gates.push(Link { zone, gate: number(words.next())? });
        }
        Ok(Self { level, gates })
    }
}

fn number<T: FromStr<Err: std::error::Error + Send + Sync + 'static>>(
    word: Option<&str>,
) -> Result<T> {
    let word = word.context("missing number")?;
    word.parse().with_context(|| format!("invalid number {word:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_and_gates() -> Result<()> {
        let world = World::parse(b"2  - Zones\r\n0 ship 1  1 0 \r\n1 hall 3 0 0  1 2 - \xff\r\n#")?;
        assert_eq!(world.zones[0].gates, [Link { zone: 1, gate: 0 }]);
        assert_eq!((world.zones[1].level.as_str(), world.zones[1].gates.len()), ("hall", 2));
        for bad in ["", "x", "1", "1\n1 ship 0", "1\n0 ship", "1\n0 ship 1 0", "1\n0 ship 1 0 x"] {
            assert!(World::parse(bad.as_bytes()).is_err(), "{bad}");
        }
        Ok(())
    }
}
