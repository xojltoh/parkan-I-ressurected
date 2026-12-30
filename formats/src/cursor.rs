//! `CURSOR.CUR`: the pointer of the mouse, a Windows cursor of two colors.

use crate::archive::{u16_at, u32_at};
use anyhow::{Context, Result, ensure};

const DIRECTORY: usize = 6;
const ENTRY: usize = 16;
const BITMAP_HEADER: usize = 40;
const COLORS: usize = 8;
const MOST: usize = 256;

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
        let bitmap = data.get(start..).context("no picture")?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
