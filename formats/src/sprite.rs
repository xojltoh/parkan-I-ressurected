//! `NGB` and `INV` sprites: images with transparent pixels and a place on
//! the screen.

use crate::archive::{u16_at, u32_at};
use crate::image::Palette;
use anyhow::{Context, Result, ensure};
use std::io::Write;

const RUNS_MAGIC: u32 = 0x01ef_cdab;
const PLAIN_MAGIC: u32 = 0x01f0_cdab;
const HEADER: usize = 16;
const END_OF_ROW: usize = 0xffff;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    /// Where the top left corner belongs on a 640x480 screen.
    pub left: i16,
    pub top: i16,
    pub width: usize,
    pub height: usize,
    /// Top row first; transparent pixels are `None`.
    pub pixels: Vec<Option<u8>>,
}

/// Some `NGB` files are textures or bitmaps instead.
pub fn is_sprite(data: &[u8]) -> bool {
    data.len() >= HEADER && matches!(u32_at(data, 12), RUNS_MAGIC | PLAIN_MAGIC)
}

impl Sprite {
    pub fn parse(data: &[u8]) -> Result<Self> {
        ensure!(is_sprite(data), "not a sprite");
        let [left, top, right, bottom] = [0, 2, 4, 6].map(|at| u16_at(data, at).cast_signed());
        let side = |from: i16, to: i16| {
            usize::try_from(i32::from(to) - i32::from(from) + 1)
                .ok()
                .filter(|side| (1..=4096).contains(side))
                .context("invalid sprite size")
        };
        let (width, height) = (side(left, right)?, side(top, bottom)?);
        let pixels = if u32_at(data, 12) == PLAIN_MAGIC {
            let pixels = &data[HEADER..];
            ensure!(pixels.len() == width * height, "sprite size does not match {width}x{height}");
            pixels.iter().map(|&pixel| (pixel != data[8]).then_some(pixel)).collect()
        } else {
            let mut pixels = vec![None; width * height];
            for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
                read_row(data, y, row).with_context(|| format!("row {y}"))?;
            }
            pixels
        };
        Ok(Self { left, top, width, height, pixels })
    }

    pub fn write_png(&self, palette: &Palette, out: impl Write) -> Result<()> {
        let (width, height) = (u32::try_from(self.width)?, u32::try_from(self.height)?);
        let mut encoder = png::Encoder::new(out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        let rgba = |pixel: &Option<u8>| {
            pixel.map_or([0; 4], |index| {
                let [r, g, b] = palette.color(index);
                [r, g, b, 255]
            })
        };
        let bytes: Vec<_> = self.pixels.iter().flat_map(rgba).collect();
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&bytes)?;
        writer.finish()?;
        Ok(())
    }
}

/// A row is a series of: pixels to skip, pixels to draw, their colors.
fn read_row(data: &[u8], y: usize, row: &mut [Option<u8>]) -> Result<()> {
    let take = |at: usize, size: usize| data.get(at..at + size).context("truncated sprite");
    let mut at = u32_at(take(HEADER + 4 * y, 4)?, 0) as usize;
    let mut x = 0;
    loop {
        let skip = usize::from(u16_at(take(at, 2)?, 0));
        if skip == END_OF_ROW {
            return Ok(());
        }
        let count = usize::from(u16_at(take(at + 2, 2)?, 0));
        x += skip;
        let target = row.get_mut(x..x + count).context("run is too long")?;
        for (pixel, &color) in target.iter_mut().zip(take(at + 4, count)?) {
            *pixel = Some(color);
        }
        x += count;
        at += 4 + count;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(magic: u32, transparent: u32) -> Vec<u8> {
        let mut data: Vec<u8> = [10_i16, 20, 13, 21].iter().flat_map(|v| v.to_le_bytes()).collect();
        data.extend(transparent.to_le_bytes());
        data.extend(magic.to_le_bytes());
        data
    }

    #[test]
    fn runs() -> Result<()> {
        let mut data = header(RUNS_MAGIC, 0);
        data.extend([24_u32, 37].iter().flat_map(|v| v.to_le_bytes()));
        data.extend([1, 0, 1, 0, 7, 1, 0, 1, 0, 0, 0xff, 0xff, 0]);
        data.extend([0xff, 0xff]);
        let sprite = Sprite::parse(&data)?;
        assert_eq!((sprite.left, sprite.top, sprite.width, sprite.height), (10, 20, 4, 2));
        assert_eq!(sprite.pixels[..4], [None, Some(7), None, Some(0)]);
        assert_eq!(sprite.pixels[4..], [None; 4]);
        for end in 0..data.len() {
            assert!(Sprite::parse(&data[..end]).is_err(), "{end}");
        }
        data[24] = 4;
        assert!(Sprite::parse(&data).is_err());
        Ok(())
    }

    #[test]
    fn plain() -> Result<()> {
        let mut data = header(PLAIN_MAGIC, 0x105);
        data.extend([1, 2, 3, 4, 5, 6, 7, 8]);
        let pixels = Sprite::parse(&data)?.pixels;
        assert_eq!(pixels[3..6], [Some(4), None, Some(6)]);
        assert!(Sprite::parse(&data[..23]).is_err());
        Ok(())
    }
}
