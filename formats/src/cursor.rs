//! `CURSOR.CUR` and the cursors within `PARKAN.EXE`: pointers of the mouse,
//! Windows cursors of two colors.

use crate::archive::{u16_at, u32_at};
use anyhow::{Context, Result, bail, ensure};

const DIRECTORY: usize = 6;
const ENTRY: usize = 16;
const BITMAP_HEADER: usize = 40;
const COLORS: usize = 8;
const MOST: usize = 256;
/// Kinds of resources.
const CURSOR: u32 = 1;
const CURSOR_GROUP: u32 = 12;
/// The head of a group, and what it says about a cursor, its number last.
const GROUP: usize = 6;
const GROUP_ENTRY: usize = 14;
const SECTION: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    /// The pixel that points.
    pub tip: [usize; 2],
    pub width: usize,
    /// Top row first; transparent pixels are `None`.
    pub pixels: Vec<Option<[u8; 3]>>,
}

impl Cursor {
    pub fn parse(data: &[u8]) -> Result<Self> {
        ensure!(data.len() >= DIRECTORY + ENTRY, "too short");
        ensure!(u32_at(data, 0) == 0x0002_0000 && u16_at(data, 4) > 0, "not a cursor");
        let tip = [10, 12].map(|at| usize::from(u16_at(data, at)));
        let start = usize::try_from(u32_at(data, 18))?;
        Self::parse_bitmap(tip, data.get(start..).context("no picture")?)
    }

    /// One of the cursors of a program, by the number it is asked for with.
    pub fn from_program(program: &[u8], number: u32) -> Result<Self> {
        let group = resource(program, CURSOR_GROUP, number)?;
        ensure!(group.len() >= GROUP + GROUP_ENTRY, "an empty group");
        let data = resource(program, CURSOR, u16_at(group, GROUP + GROUP_ENTRY - 2).into())?;
        ensure!(data.len() >= 4, "too short");
        Self::parse_bitmap([0, 2].map(|at| usize::from(u16_at(data, at))), &data[4..])
    }

    fn parse_bitmap(tip: [usize; 2], bitmap: &[u8]) -> Result<Self> {
        let masks = bitmap.get(BITMAP_HEADER + COLORS..).context("no pixels")?;
        ensure!(u32_at(bitmap, 0) == 40 && u16_at(bitmap, 14) == 1, "not of two colors");
        // Two masks above each other.
        let [width, height] = [4, 8].map(|at| usize::try_from(u32_at(bitmap, at)));
        let (width, height) = (width?, height? / 2);
        ensure!((1..=MOST).contains(&width) && (1..=MOST).contains(&height), "invalid size");
        let row = width.div_ceil(32) * 4;
        let (colors, clear) = masks.split_at_checked(row * height).context("no pixels")?;
        ensure!(clear.len() >= row * height, "no mask");
        let palette = [0, 4].map(|at| {
            let color = &bitmap[BITMAP_HEADER + at..];
            [color[2], color[1], color[0]]
        });
        let mut pixels = Vec::new();
        for y in (0..height).rev() {
            for x in 0..width {
                let is_set = |mask: &[u8]| mask[y * row + x / 8] & 0x80 >> (x % 8) != 0;
                let color = palette[usize::from(is_set(colors))];
                pixels.push((!is_set(clear)).then_some(color));
            }
        }
        Ok(Self { tip, width, pixels })
    }
}

/// A part of a file, or an error if the file ends before.
fn part(data: &[u8], start: usize, length: usize) -> Result<&[u8]> {
    let end = start.checked_add(length).context("too far")?;
    data.get(start..end).context("the file ends too early")
}

fn number(data: &[u8], at: usize) -> Result<usize> {
    Ok(usize::try_from(u32_at(part(data, at, 4)?, 0))?)
}

/// A resource of a Windows program of 32 bits, in its first language.
fn resource(program: &[u8], kind: u32, name: u32) -> Result<&[u8]> {
    let head = number(program, 60)?;
    ensure!(part(program, head, 4)? == b"PE\0\0", "not a program");
    let sections = usize::from(u16_at(part(program, head + 6, 2)?, 0));
    let first = head + 24 + usize::from(u16_at(part(program, head + 20, 2)?, 0));
    // Where something in memory is in the file.
    let find = |address: usize| -> Result<usize> {
        for i in 0..sections {
            let section = part(program, first + i * SECTION, SECTION)?;
            let [start, length, place] = [12, 16, 20].map(|at| number(section, at));
            let (start, length, place) = (start?, length?, place?);
            if (start..start.saturating_add(length)).contains(&address) {
                return Ok(address - start + place);
            }
        }
        bail!("nothing at {address:x}")
    };
    let root = find(number(program, head + 24 + 112)?)?;
    let child = |at: usize, wanted: Option<u32>| -> Result<usize> {
        let counts = part(program, root + at + 12, 4)?;
        let count = usize::from(u16_at(counts, 0)) + usize::from(u16_at(counts, 2));
        for entry in part(program, root + at + 16, count * 8)?.as_chunks::<8>().0 {
            if wanted.is_none_or(|wanted| u32_at(entry, 0) == wanted) {
                // The highest bit tells folders from the rest.
                return Ok(usize::try_from(u32_at(entry, 4) & 0x7fff_ffff)?);
            }
        }
        bail!("no resource {wanted:?}")
    };
    let entry = root + child(child(child(0, Some(kind))?, Some(name))?, None)?;
    part(program, find(number(program, entry)?)?, number(program, entry + 4)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program with nothing but the arrow, as number 107.
    fn program() -> Vec<u8> {
        let mut data = vec![0; 64];
        data[60] = 64;
        data.extend(b"PE\0\0");
        data.extend([0, 0, 1, 0]);
        data.resize(64 + 24 + 116, 0);
        data[64 + 20] = 116;
        data[64 + 24 + 112..].copy_from_slice(&0x1000_u32.to_le_bytes());
        let mut section = [0; SECTION];
        let start = data.len() + SECTION;
        section[12..16].copy_from_slice(&0x1000_u32.to_le_bytes());
        section[16..20].copy_from_slice(&0x1000_u32.to_le_bytes());
        section[20..24].copy_from_slice(&u32::try_from(start).unwrap().to_le_bytes());
        data.extend(section);
        let folder = |entries: &[[u32; 2]]| {
            let mut folder = vec![0; 14];
            folder.extend([u8::try_from(entries.len()).unwrap(), 0]);
            folder.extend(entries.iter().flatten().flat_map(|number| number.to_le_bytes()));
            folder
        };
        let is_folder = 0x8000_0000;
        data.extend(folder(&[[CURSOR, 32 + is_folder], [CURSOR_GROUP, 80 + is_folder]]));
        data.extend(folder(&[[5, 56 + is_folder]]));
        data.extend(folder(&[[1033, 128]]));
        data.extend(folder(&[[107, 104 + is_folder]]));
        data.extend(folder(&[[1033, 144]]));
        let cursor = arrow().split_off(22);
        let length = u32::try_from(cursor.len()).unwrap() + 4;
        for number in [0x1000 + 160 + 20, length, 0, 0, 0x1000 + 160, 20, 0, 0] {
            data.extend(number.to_le_bytes());
        }
        data.extend([0; 18]);
        data.extend([5, 0]);
        data.extend([1, 0, 0, 0]);
        data.extend(cursor);
        data
    }

    #[test]
    fn reads_the_cursor_of_a_program() -> Result<()> {
        assert_eq!(Cursor::from_program(&program(), 107)?, Cursor::parse(&arrow())?);
        assert!(Cursor::from_program(&program(), 108).is_err());
        Ok(())
    }

    #[test]
    fn rejects_damaged_programs() {
        let data = program();
        for length in 0..data.len() {
            assert!(Cursor::from_program(&data[..length], 107).is_err(), "{length}");
        }
        for at in 0..data.len() {
            let mut data = data.clone();
            data[at] = 0xff;
            // Any answer will do.
            let _ = Cursor::from_program(&data, 107);
        }
    }

    /// Two pixels: black above white, with nothing to the right.
    fn arrow() -> Vec<u8> {
        let mut data = vec![0, 0, 2, 0, 1, 0, 32, 2, 0, 0, 1, 0, 0, 0, 64, 0, 0, 0, 22, 0, 0, 0];
        data.extend([40, 0, 0, 0, 32, 0, 0, 0, 4, 0, 0, 0, 1, 0, 1, 0]);
        data.extend([0; 24]);
        data.extend([0, 0, 0, 0, 255, 254, 253, 0]);
        data.extend([0x80, 0, 0, 0, 0, 0, 0, 0]);
        data.extend([0x7f, 255, 255, 255, 0x7f, 255, 255, 255]);
        data
    }

    #[test]
    fn reads_an_arrow() -> Result<()> {
        let cursor = Cursor::parse(&arrow())?;
        assert_eq!((cursor.tip, cursor.width, cursor.pixels.len()), ([1, 0], 32, 64));
        assert_eq!(cursor.pixels[0], Some([0; 3]));
        assert_eq!(cursor.pixels[32], Some([253, 254, 255]));
        assert_eq!(cursor.pixels.iter().flatten().count(), 2);
        Ok(())
    }

    #[test]
    fn rejects_damaged_cursors() {
        let data = arrow();
        for length in 0..data.len() {
            assert!(Cursor::parse(&data[..length]).is_err(), "{length}");
        }
        for at in [2, 22, 27, 29, 36] {
            let mut data = arrow();
            data[at] = 0xff;
            assert!(Cursor::parse(&data).is_err(), "{at}");
        }
    }
}
