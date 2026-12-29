//! Fonts: `*.NFT`. The glyphs are run-length encoded like in BMP files.

use crate::archive::u32_at;
use anyhow::{Context, Result, ensure};

const MAGIC: &[u8] = b"Nft";
const HEADER: usize = 32;
const GLYPHS: usize = 256;
const MAX_SIDE: u32 = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font {
    pub height: usize,
    /// One for each byte of a text in Windows-1251.
    pub glyphs: Vec<Glyph>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Glyph {
    /// How far the next one is.
    pub advance: usize,
    pub dots: Vec<Dot>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dot {
    pub x: usize,
    /// From the top.
    pub y: usize,
    pub color: u8,
}

/// Text of the game's files, which is in Windows-1251. What is no letter
/// there becomes a control character, so that `encode` finds it again.
pub fn decode(text: &[u8]) -> String {
    let letter = |&byte: &u8| match byte {
        0xa8 => 'Ё',
        0xb8 => 'ё',
        0xc0.. => char::from_u32(0x410 + u32::from(byte - 0xc0)).unwrap_or('?'),
        _ => char::from(byte),
    };
    text.iter().map(letter).collect()
}

/// The number of the glyph for a letter.
pub fn encode(letter: char) -> u8 {
    match letter {
        'Ё' => 0xa8,
        'ё' => 0xb8,
        'А'..='я' => u8::try_from(u32::from(letter) - 0x410 + 0xc0).unwrap_or(b'?'),
        _ => u8::try_from(letter).unwrap_or(b'?'),
    }
}

impl Font {
    pub fn parse(data: &[u8]) -> Result<Self> {
        ensure!(data.len() >= HEADER + GLYPHS * 8, "truncated font");
        ensure!(data[16..].starts_with(MAGIC), "not a font");
        let height = u32_at(data, 8);
        ensure!((1..=MAX_SIDE).contains(&height), "invalid height: {height}");
        let height = height as usize;
        let mut glyphs = (0..GLYPHS)
            .map(|i| {
                let [offset, advance] = [0, 4].map(|at| u32_at(data, HEADER + i * 8 + at));
                ensure!(advance <= MAX_SIDE, "glyph {i} is too wide");
                let runs = data
                    .get(offset as usize..)
                    .with_context(|| format!("glyph {i} is outside of the file"))?;
                let dots = read_dots(runs, height).with_context(|| format!("glyph {i}"))?;
                Ok(Glyph { advance: advance as usize, dots })
            })
            .collect::<Result<Vec<_>>>()?;
        reorder(&mut glyphs);
        Ok(Self { height, glyphs })
    }
}

/// Some fonts have their Cyrillic letters where DOS had them (code page 866).
fn reorder(glyphs: &mut [Glyph]) {
    let has = |letters: std::ops::Range<usize>| {
        glyphs[letters].iter().any(|glyph| !glyph.dots.is_empty())
    };
    if !has(0x80..0xa0) || has(0xc0..0xe0) {
        return;
    }
    let old = glyphs.to_vec();
    // The capital letters and the first half of the small ones, then the rest.
    glyphs[0xc0..0xf0].clone_from_slice(&old[0x80..0xb0]);
    glyphs[0xf0..].clone_from_slice(&old[0xe0..0xf0]);
    (glyphs[0xa8], glyphs[0xb8]) = (old[0xf0].clone(), old[0xf1].clone());
}

/// Rows start at the bottom.
fn read_dots(runs: &[u8], height: usize) -> Result<Vec<Dot>> {
    let mut dots = Vec::new();
    let (mut x, mut row) = (0, 0);
    let mut bytes = runs.iter().copied();
    let mut next = || bytes.next().context("truncated glyph");
    loop {
        let mut draw = |color| {
            // The lowest line of some letters is below the font.
            if let Some(y) = (height - 1).checked_sub(row) {
                dots.push(Dot { x, y, color });
            }
            x += 1;
        };
        match (next()?, next()?) {
            (0, 0) => (x, row) = (0, row + 1),
            (0, 1) => return Ok(dots),
            (0, 2) => {
                x += usize::from(next()?);
                row += usize::from(next()?);
            }
            (0, count) => {
                for _ in 0..count {
                    draw(next()?);
                }
                if count % 2 == 1 {
                    next()?;
                }
            }
            (count, color) => (0..count).for_each(|_| draw(color)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_fonts_have_the_same_order() {
        let letter = |i| Glyph { advance: i, dots: vec![Dot { x: 0, y: 0, color: 1 }] };
        let mut dos = vec![Glyph::default(); GLYPHS];
        for i in (0x80..0xb0).chain(0xe0..0xf2) {
            dos[i] = letter(i);
        }
        reorder(&mut dos);
        let found = |letter| dos[usize::from(encode(letter))].advance;
        assert_eq!(
            ['А', 'Я', 'а', 'п', 'р', 'я', 'Ё'].map(found),
            [0x80, 0x9f, 0xa0, 0xaf, 0xe0, 0xef, 0xf0]
        );
        let windows = dos.clone();
        reorder(&mut dos);
        assert_eq!(dos, windows);
    }

    fn font(runs: &[u8]) -> Vec<u8> {
        let mut data = vec![0; 8];
        data.extend(3_u32.to_le_bytes());
        data.extend(0_u32.to_le_bytes());
        data.extend(MAGIC);
        data.resize(HEADER, 0);
        for _ in 0..GLYPHS {
            data.extend(2080_u32.to_le_bytes());
            data.extend(5_u32.to_le_bytes());
        }
        data.extend(runs);
        data
    }

    #[test]
    fn every_glyph_has_its_letter() {
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(decode(&bytes).chars().map(encode).collect::<Vec<_>>(), bytes);
        assert_eq!(decode(&[0xcf, 0xe0, 0xf0, 0xea, 0xe0, 0xed]), "Паркан");
        assert_eq!(encode('語'), b'?');
    }

    #[test]
    fn glyphs_are_upside_down() -> Result<()> {
        // Right 1 and up 1; a run of 2; next row; three single dots; end.
        let font = Font::parse(&font(&[0, 2, 1, 1, 2, 9, 0, 0, 0, 3, 4, 5, 6, 0, 0, 1]))?;
        assert_eq!((font.height, font.glyphs.len(), font.glyphs[65].advance), (3, 256, 5));
        let dots: Vec<_> = font.glyphs[65].dots.iter().map(|d| (d.x, d.y, d.color)).collect();
        assert_eq!(dots, [(1, 1, 9), (2, 1, 9), (0, 0, 4), (1, 0, 5), (2, 0, 6)]);
        Ok(())
    }

    #[test]
    fn rejects_damaged_fonts() {
        assert!(Font::parse(&font(&[2, 9])).is_err(), "no end");
        assert!(Font::parse(&font(&[])[..2000]).is_err());
        let mut far = font(&[0, 1]);
        far[HEADER..HEADER + 4].fill(0xff);
        assert!(Font::parse(&far).is_err());
        assert!(Font::parse(&vec![0; 4000]).is_err());
    }
}
