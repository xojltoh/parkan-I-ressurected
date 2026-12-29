//! Meetings in space: `*.EVE` in `SPSCENAR.LIB`, which are text.

use anyhow::{Context, Result, bail, ensure};

const SHIP: i32 = 2;
const CAPSULE: i32 = 12;
const MAX_ITEMS: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// What starts the event; several events may share it.
    pub trigger: usize,
    pub active: bool,
    /// In seconds.
    pub delay: u32,
    pub ships: Vec<Newcomer>,
    /// Numbers of ships, in the order they came, that fly home.
    pub leaving: Vec<usize>,
    /// Numbers of ships that vanish.
    pub vanishing: Vec<usize>,
    /// In the encoding of the game.
    pub lines: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Newcomer {
    /// Whether it is a capsule with the item asked for instead of a ship.
    pub capsule: bool,
    /// Which of the clans of the system its ship is built by.
    pub builder: usize,
    /// Whose it is, if not the builder's.
    pub clan: Option<u8>,
    /// From the player.
    pub position: [i32; 3],
    pub target: Target,
    /// For a capsule, the number of the item; for a ship, 10 is an attack, and
    /// the rest is its role.
    pub role: u32,
    /// The size of the flash it comes with, or 0.
    pub flash: f32,
    /// The number of the line it says, from 1; 0 for none.
    pub line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Player,
    /// A planet, where it also comes from.
    Planet,
    /// The number of a ship, in the order they came.
    Ship(usize),
}

/// Reads all events of a file.
pub fn parse(data: &[u8]) -> Result<Vec<Event>> {
    let mut lines = data.split(|&b| b == b'\n').map(<[u8]>::trim_ascii);
    let events = count(&mut lines).context("number of events")?;
    (0..events).map(|i| event(&mut lines).with_context(|| format!("event {i}"))).collect()
}

fn event<'a>(lines: &mut impl Iterator<Item = &'a [u8]>) -> Result<Event> {
    let trigger = count(lines).context("trigger")?;
    let active = first(lines)? != 0;
    let delay = u32::try_from(first(lines)?).context("delay")?;
    let ships = count(lines).context("number of ships")?;
    line(lines)?; // The names of the columns.
    let ships = (0..ships)
        .map(|i| newcomer(line(lines)?).with_context(|| format!("ship {i}")))
        .collect::<Result<_>>()?;
    let flies = first(lines)? != 0;
    let going = count(lines).context("number of leaving ships")?;
    let going: Vec<_> = (0..going).map(|_| count(lines)).collect::<Result<_>>()?;
    let (leaving, vanishing) = if flies { (going, Vec::new()) } else { (Vec::new(), going) };
    let texts = count(lines).context("number of lines")?;
    let texts = (0..texts)
        .map(|_| lines.next().map(<[u8]>::to_vec).context("file ends early"))
        .collect::<Result<_>>()?;
    Ok(Event { trigger, active, delay, ships, leaving, vanishing, lines: texts })
}

/// The next line that is not empty.
fn line<'a>(lines: &mut impl Iterator<Item = &'a [u8]>) -> Result<&'a [u8]> {
    lines.find(|line| !line.is_empty()).context("file ends early")
}

/// The number a line starts with.
fn first<'a>(lines: &mut impl Iterator<Item = &'a [u8]>) -> Result<i32> {
    let line = line(lines)?;
    let word = line.split(u8::is_ascii_whitespace).next().unwrap_or_default();
    number(word)
}

fn count<'a>(lines: &mut impl Iterator<Item = &'a [u8]>) -> Result<usize> {
    let count = usize::try_from(first(lines)?).context("negative number")?;
    ensure!(count <= MAX_ITEMS, "too large: {count}");
    Ok(count)
}

fn number(word: &[u8]) -> Result<i32> {
    let text = String::from_utf8_lossy(word);
    text.parse().ok().with_context(|| format!("invalid number: {text:?}"))
}

fn newcomer(line: &[u8]) -> Result<Newcomer> {
    let words = line.split(u8::is_ascii_whitespace).filter(|word| !word.is_empty());
    let row = words.map(number).collect::<Result<Vec<_>>>()?;
    let [kind, builder, clan, x, y, z, target, role, flash, text] = row[..] else {
        bail!("{} columns instead of 10", row.len());
    };
    ensure!(kind == SHIP || kind == CAPSULE, "unknown kind {kind}");
    Ok(Newcomer {
        capsule: kind == CAPSULE,
        builder: usize::try_from(builder).ok().filter(|&builder| builder < 2).context("builder")?,
        clan: u8::try_from(clan).ok(),
        position: [x, y, z],
        target: match target {
            -1 => Target::Player,
            -2 => Target::Planet,
            ship => Target::Ship(usize::try_from(ship).context("target")?),
        },
        role: u32::try_from(role).context("role")?,
        flash: f32::from(u16::try_from(flash).context("flash")?),
        line: usize::try_from(text).context("line")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEETING: &str = "2 Events num\r\n\r\n0 Permindex\r\n1 Permission\r\n5 Delay\r\n\
        2 Objects\r\ntip tipkind\r\n2 0 -1 200 -500 4000 -1 12 120 1\r\n\
        12 0 0 0 0 2000 -2 24 0 0\r\n0 Go home\r\n0 Objects\r\n1 A\r\nHello.\r\n\r\n\
        1 Permindex\r\n0 Permission\r\n2 Delay\r\n0 Objects\r\ntip\r\n\
        1 Go home\r\n1 Objects\r\n0 \r\n0 A\r\n";

    #[test]
    fn reads_events() -> Result<()> {
        let events = parse(MEETING.as_bytes())?;
        assert_eq!(events.len(), 2);
        assert!(events[0].active && !events[1].active);
        let ship = &events[0].ships[0];
        assert_eq!((ship.position, ship.target), ([200, -500, 4000], Target::Player));
        assert_eq!((ship.role, ship.clan, ship.line), (12, None, 1));
        assert!(events[0].ships[1].capsule);
        assert_eq!(events[0].lines, [b"Hello."]);
        assert_eq!((&events[1].leaving[..], events[1].delay), (&[0][..], 2));
        Ok(())
    }

    #[test]
    fn rejects_damaged_events() {
        for (from, to) in [
            ("2 Events", "3 Events"),
            ("2 Events", "two"),
            ("2 Events", "-1"),
            ("2 0 -1 200", "3 0 -1 200"),
            ("2 0 -1 200", "2 0 -1"),
            ("1 A\r\nHello.", "999999 A"),
        ] {
            assert!(parse(MEETING.replace(from, to).as_bytes()).is_err(), "{to}");
        }
    }
}
