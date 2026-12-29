//! Pictures of runs of the same color (Microsoft RLE), which texts in films use.

use anyhow::{Context, Result, ensure};

const MAX_SIDE: usize = 1024;

pub struct Decoder {
    width: usize,
    /// Indices of colors; the lowest line comes first.
    pixels: Vec<u8>,
    palette: Vec<[u8; 3]>,
}

impl Decoder {
    pub fn new(width: usize, height: usize, palette: Vec<[u8; 3]>) -> Result<Self> {
        let good = |side| (1..=MAX_SIDE).contains(&side);
        ensure!(good(width) && good(height), "pictures of {width} by {height} are unknown");
        ensure!(palette.len() == 256, "a palette has {} colors", palette.len());
        Ok(Self { width, pixels: vec![0; width * height], palette })
    }

    /// Changes the picture before, unless there are no bytes.
    pub fn decode(&mut self, data: &[u8]) -> Result<()> {
        let mut bytes = data.iter().copied();
        let mut next = || bytes.next().context("a picture has no end");
        let (mut x, mut y) = (0, 0);
        while !data.is_empty() {
            match [next()?, next()?] {
                [0, 0] => (x, y) = (0, y + 1),
                [0, 1] => break,
                [0, 2] => (x, y) = (x + usize::from(next()?), y + usize::from(next()?)),
                [0, count] => {
                    let count = usize::from(count);
                    for pixel in self.line(x, y, count)? {
                        *pixel = next()?;
                    }
                    if count % 2 == 1 {
                        next()?;
                    }
                    x += count;
                }
                [count, color] => {
                    self.line(x, y, count.into())?.fill(color);
                    x += usize::from(count);
                }
            }
        }
        Ok(())
    }

    fn line(&mut self, x: usize, y: usize, count: usize) -> Result<&mut [u8]> {
        ensure!(x + count <= self.width, "a line is too long");
        let start = y * self.width + x;
        self.pixels.get_mut(start..start + count).context("a picture has too many lines")
    }

    /// The pixels from the top: red, green and blue.
    pub fn colors(&self) -> Vec<[u8; 3]> {
        let lines = self.pixels.chunks_exact(self.width).rev().flatten();
        lines.map(|&index| self.palette[usize::from(index)]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoder() -> Result<Decoder> {
        Decoder::new(4, 2, (0..=255).map(|i| [i, 0, 0]).collect())
    }

    fn reds(decoder: &Decoder) -> Vec<u8> {
        decoder.colors().iter().map(|color| color[0]).collect()
    }

    #[test]
    fn runs_and_single_pixels_are_read_from_below() -> Result<()> {
        let mut decoder = decoder()?;
        decoder.decode(&[4, 9, 0, 0, 1, 8, 0, 3, 1, 2, 3, 0, 0, 1])?;
        assert_eq!(reds(&decoder), [8, 1, 2, 3, 9, 9, 9, 9]);
        // The next one leaves out what stays.
        decoder.decode(&[0, 2, 2, 1, 2, 5, 0, 1])?;
        decoder.decode(&[])?;
        assert_eq!(reds(&decoder), [8, 1, 5, 5, 9, 9, 9, 9]);
        Ok(())
    }

    #[test]
    fn damaged_pictures_are_errors() -> Result<()> {
        for bad in [&[5, 1][..], &[1], &[0, 0, 0, 0, 1, 1], &[0, 2, 255, 255, 1, 1], &[0, 3, 1]] {
            assert!(decoder()?.decode(bad).is_err(), "{bad:?}");
        }
        assert!(Decoder::new(4, 2, vec![[0; 3]; 16]).is_err());
        Ok(())
    }
}
