//! `PARKAN.SCT` in `TOOLS.LIB`: animations, objects and sounds of the indoor
//! game, as commented text.

use anyhow::{Context, Result, ensure};
use std::str::FromStr;

const MAX_ROWS: usize = 4096;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Script {
    pub sequences: Vec<Sequence>,
    pub prototypes: Vec<Prototype>,
    /// Entries of `WSOUND.LIB`; not all numbers are in use.
    pub sounds: Vec<Option<String>>,
}

/// Pictures that follow each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Sequence {
    /// 0 if the game does not use it.
    pub length: usize,
    pub library: String,
    pub first: String,
}

/// Something that can be put into a level.
#[derive(Clone, Debug, PartialEq)]
pub struct Prototype {
    pub frames: usize,
    /// Width of the picture in the units of the level.
    pub size: f32,
    pub mirrored: bool,
    /// Index of its sequence, if it can be seen.
    pub sequence: Option<usize>,
}

impl Script {
    pub fn parse(data: &[u8]) -> Result<Self> {
        // Comments may be in any encoding.
        let text = String::from_utf8_lossy(data);
        let mut rows = text
            .lines()
            .map(|line| line.split("//").next().unwrap_or_default())
            .map(|line| line.split_whitespace().collect::<Vec<_>>())
            .filter(|row| !row.is_empty());
        let sequences = table(&mut rows, "sequence", |row| {
            Ok(Sequence {
                length: number(row, 1)?,
                library: word(row, 2)?.to_owned(),
                first: word(row, 3)?.to_owned(),
            })
        })?;
        let prototypes = table(&mut rows, "prototype", |row| {
            let scale: f32 = number(row, 5)?;
            Ok(Prototype {
                frames: number(row, 1)?,
                size: number::<f32>(row, 3)? * scale.abs(),
                mirrored: scale < 0.0,
                sequence: usize::try_from(number::<i32>(row, 10)?).ok(),
            })
        })?;
        let sounds = table(&mut rows, "sound", |row| {
            let name = word(row, 2)?;
            Ok((name != "-").then(|| name.to_owned()))
        })?;
        Ok(Self { sequences, prototypes, sounds })
    }
}

impl Sequence {
    /// The names of its pictures: numbers at the end of the name count up.
    pub fn names(&self) -> Result<Vec<String>> {
        let (stem, extension) = self.first.rsplit_once('.').context("no extension")?;
        let digits = stem.bytes().rev().take_while(u8::is_ascii_digit).count();
        ensure!((1..=4).contains(&digits), "{} is not numbered", self.first);
        let (base, start) = stem.split_at(stem.len() - digits);
        let start: usize = start.parse()?;
        Ok((start..start + self.length)
            .map(|number| format!("{base}{number:0digits$}.{extension}"))
            .collect())
    }
}

/// Reads the number of rows, then the rows, which are numbered from 0.
fn table<'a, T>(
    rows: &mut impl Iterator<Item = Vec<&'a str>>,
    what: &str,
    read: impl Fn(&[&str]) -> Result<T>,
) -> Result<Vec<T>> {
    let row = rows.next().with_context(|| format!("no {what} count"))?;
    let count: usize = number(&row, 0).with_context(|| format!("{what} count"))?;
    ensure!(count <= MAX_ROWS, "too many rows: {count}");
    (0..count)
        .map(|i| {
            let row = rows.next().with_context(|| format!("no {what} {i}"))?;
            ensure!(number::<usize>(&row, 0)? == i, "{what} {i} has another number");
            read(&row).with_context(|| format!("{what} {i}"))
        })
        .collect()
}

fn word<'a>(row: &[&'a str], column: usize) -> Result<&'a str> {
    row.get(column).copied().with_context(|| format!("no column {column}"))
}

fn number<T: FromStr>(row: &[&str], column: usize) -> Result<T> {
    let word = word(row, column)?;
    word.parse().ok().with_context(|| format!("invalid number: {word}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = "// Seqnum\r\n 2\r\n// N Num Lib Name\r\n\
        0 3 sys.lib EXPL_L09.NGB 1 Laser\r\n1 0 robot.lib w10.NGB 0 -\r\n\
        2\r\n0 0 1 0 0 1 0 1 0 0 0 10 -1 0 SOUND\r\n\
        1 4 1 256 256 -.5 2 0 0 1 1 3 102 0 Robot\r\n\
        2\r\n0 w.lib - 0 ---\r\n1 w.lib DOOR.WAV 2 OPEN\r\n";

    #[test]
    fn reads_all_tables() -> Result<()> {
        let script = Script::parse(SCRIPT.as_bytes())?;
        assert_eq!(script.sequences[0].names()?, ["EXPL_L09.NGB", "EXPL_L10.NGB", "EXPL_L11.NGB"]);
        assert_eq!(script.sequences[1].names()?.len(), 0);
        let robot = Prototype { frames: 4, size: 128.0, mirrored: true, sequence: Some(1) };
        assert_eq!(script.prototypes[1], robot);
        assert_eq!(script.sounds, [None, Some("DOOR.WAV".to_owned())]);
        Ok(())
    }

    #[test]
    fn rejects_damaged_scripts() {
        for (from, to) in [("1 4 1", "7 4 1"), ("256 256", "x 256"), ("// Seqnum\r\n 2", "3")] {
            assert!(Script::parse(SCRIPT.replace(from, to).as_bytes()).is_err());
        }
        assert!(Script::parse(b"").is_err());
        let unnumbered =
            Sequence { length: 1, library: String::new(), first: "TREE.NGB".to_owned() };
        assert!(unnumbered.names().is_err());
    }
}
