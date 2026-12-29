//! Paletted images: `Texm` textures and `*.DIB` bitmaps.

use crate::archive::u32_at;
use anyhow::{Context, Result, ensure};
use std::io::Write;

const TEXTURE_MAGIC: &[u8] = b"Texm";
const TEXTURE_HEADER: usize = 32;
const BITMAP_TRAILER: usize = 32;
const MAX_SIDE: usize = 4096;

/// Eight-bit pixels, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Palette {
    rgb: Vec<u8>,
}

impl Palette {
    pub fn color(&self, index: u8) -> [u8; 3] {
        let at = usize::from(index) * 3;
        [self.rgb[at], self.rgb[at + 1], self.rgb[at + 2]]
    }

    /// Reads 256 blue-green-red-unused entries; `PAL.PAL` has more after them.
    pub fn parse(data: &[u8]) -> Result<Self> {
        let colors = data.get(..1024).context("truncated palette")?;
        let rgb = colors.as_chunks::<4>().0.iter().flat_map(|&[b, g, r, _]| [r, g, b]).collect();
        Ok(Self { rgb })
    }

    /// For textures whose pixels tell how much white to mix in, up to 32 as
    /// in `WATER.ALF`: how much, of 255.
    pub fn whiteness() -> Self {
        let share = |index: u8| u8::try_from(u16::from(index.min(32)) * 255 / 32).unwrap_or(255);
        Self { rgb: (0..=255).flat_map(|index| [share(index); 3]).collect() }
    }
}

impl Image {
    pub fn write_png(&self, palette: &Palette, out: impl Write) -> Result<()> {
        let (width, height) = (u32::try_from(self.width)?, u32::try_from(self.height)?);
        let mut encoder = png::Encoder::new(out, width, height);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_palette(palette.rgb.as_slice());
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.pixels)?;
        writer.finish()?;
        Ok(())
    }
}

pub fn is_texture(data: &[u8]) -> bool {
    data.starts_with(TEXTURE_MAGIC)
}

/// Reads a texture as mip levels, the largest first.
pub fn parse_texture(data: &[u8]) -> Result<Vec<Image>> {
    ensure!(is_texture(data) && data.len() >= TEXTURE_HEADER, "not a texture");
    let [width, height, levels] = [4, 8, 12].map(|at| u32_at(data, at) as usize);
    check_size(width, height)?;
    ensure!((1..=16).contains(&levels), "invalid number of mip levels: {levels}");
    let mut rest = &data[TEXTURE_HEADER..];
    let mut images = Vec::with_capacity(levels);
    for level in 0..levels {
        let (width, height) = ((width >> level).max(1), (height >> level).max(1));
        let (pixels, tail) = rest.split_at_checked(width * height).context("truncated texture")?;
        images.push(Image { width, height, pixels: pixels.to_vec() });
        rest = tail;
    }
    ensure!(rest.is_empty(), "{} unexpected bytes after the texture", rest.len());
    Ok(images)
}

/// Reads a `*.DIB`: bare pixels followed by a trailer with the size.
pub fn parse_bitmap(data: &[u8]) -> Result<Image> {
    let at = data.len().checked_sub(BITMAP_TRAILER).context("truncated bitmap")?;
    let (pixels, trailer) = data.split_at(at);
    let [width, height] = [8, 12].map(|at| u32_at(trailer, at) as usize);
    check_size(width, height)?;
    ensure!(pixels.len() == width * height, "bitmap size does not match {width}x{height}");
    Ok(Image { width, height, pixels: pixels.to_vec() })
}

fn check_size(width: usize, height: usize) -> Result<()> {
    let valid = 1..=MAX_SIDE;
    ensure!(valid.contains(&width) && valid.contains(&height), "invalid size {width}x{height}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn texture_levels() -> Result<()> {
        let mut data = TEXTURE_MAGIC.to_vec();
        data.extend(words(&[4, 2, 3, 0, 0, 0, 1]));
        data.extend([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
        let levels = parse_texture(&data)?;
        let sizes: Vec<_> = levels.iter().map(|i| (i.width, i.height, i.pixels[0])).collect();
        assert_eq!(sizes, [(4, 2, 1), (2, 1, 9), (1, 1, 11)]);
        assert!(parse_texture(&data[..data.len() - 1]).is_err());
        data.push(0);
        assert!(parse_texture(&data).is_err());
        Ok(())
    }

    #[test]
    fn bitmap_size_comes_from_trailer() -> Result<()> {
        let mut data = vec![7; 6];
        data.extend(words(&[0, 0, 3, 2, 0, 0, 0, 0]));
        let image = parse_bitmap(&data)?;
        assert_eq!((image.width, image.height, image.pixels), (3, 2, vec![7; 6]));
        assert!(parse_bitmap(&data[1..]).is_err());
        assert!(parse_bitmap(&[]).is_err());
        Ok(())
    }

    #[test]
    fn png_uses_the_palette() -> Result<()> {
        let mut colors = vec![0; 1024];
        colors[4..7].copy_from_slice(&[30, 20, 10]);
        let image = Image { width: 1, height: 1, pixels: vec![1] };
        let mut out = Vec::new();
        image.write_png(&Palette::parse(&colors)?, &mut out)?;
        let reader = png::Decoder::new(std::io::Cursor::new(out)).read_info()?;
        assert_eq!(reader.info().palette.as_deref().map(|p| &p[3..6]), Some(&[10, 20, 30][..]));
        assert!(Palette::parse(&colors[1..]).is_err());
        Ok(())
    }
}
