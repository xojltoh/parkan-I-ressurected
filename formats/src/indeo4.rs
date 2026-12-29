//! Pictures of Indeo 4 (`IV41`), which the English introduction uses.
//!
//! A picture has three planes, brightness and two of color with a sixteenth
//! of its pixels. Each is a grid of macroblocks: first come the headers of
//! all of them, then the coefficients of their blocks. A block that moves
//! changes what it takes from the picture before, any other begins from the
//! average brightness of the block before it.
//!
//! What no film of the game uses is refused: tiles, more than one band,
//! transparency, other transforms.

mod bits;
mod slant;
mod tables;

use anyhow::{Context, Result, bail, ensure};
use bits::{Bits, Book};
use tables::{
    BLOCK_BOOKS, END, ESCAPE, MACROBLOCK_BOOKS, MOVED_4, MOVED_8, ORDER_4, ORDER_8, RUNS, STILL_4,
    STILL_8,
};

const SYNC: u32 = 0x3fff8;
const MAX_SIDE: usize = 1024;
/// Pixels of the brightness on a side of a macroblock.
const MACROBLOCK: usize = 16;
/// How many pixels share a color, down and across.
const COLOR: usize = 4;
/// The number of the only size that needs no words.
const USUAL_SIZE: u32 = 0;
const USUAL: [usize; 2] = [640, 480];
const OTHER_SIZE: u32 = 7;
/// Between black and white.
const GRAY: i32 = 128;
const STRONGEST: i32 = 31;

/// What the first bits of a picture say.
struct Header {
    /// Whether blocks may move.
    moves: bool,
    /// Whether later pictures are made from this one.
    is_kept: bool,
    macroblocks: Book,
    /// The table of planes that name none.
    runs: usize,
    /// Whether macroblocks without coefficients name a strength, too.
    always_strength: bool,
}

impl Header {
    fn parse(bits: &mut Bits, size: [usize; 2]) -> Result<Self> {
        ensure!(bits.take(18)? == SYNC, "not a picture of Indeo 4");
        let (moves, is_kept) = match bits.take(3)? {
            0 | 1 => (false, true),
            2 => (true, true),
            4 => (true, false),
            kind => bail!("a picture is of the unknown kind {kind}"),
        };
        ensure!(bits.take(2)? == 0, "a transparent picture");
        if bits.flag()? {
            bits.take(24)?; // Its length.
        }
        ensure!(!bits.flag()?, "a locked picture");
        let stated = match bits.take(3)? {
            USUAL_SIZE => USUAL,
            OTHER_SIZE => {
                let height = usize::try_from(bits.take(16)?)?;
                [usize::try_from(bits.take(16)?)?, height]
            }
            size => bail!("the size {size} is unknown"),
        };
        ensure!(stated == size, "the size of pictures changes");
        ensure!(!bits.flag()?, "a picture of tiles");
        ensure!(bits.take(2)? == 0, "the colors have an unknown size");
        ensure!(bits.take(4)? == 0b1111, "a plane has several bands");
        if bits.flag()? {
            bits.take(20)?; // The number of the picture.
        }
        if bits.flag()? {
            bits.take(8)?; // The time to decode it.
        }
        let macroblocks = bits.book(&MACROBLOCK_BOOKS)?.context("no book for macroblocks")?;
        bits.book(&BLOCK_BOOKS)?; // Every plane names its own.
        let runs = table(bits)?.unwrap_or(RUNS.len() - 1);
        bits.flag()?;
        let always_strength = bits.flag()?;
        bits.take(5)?; // The strength, which every plane names itself.
        if bits.flag()? {
            bits.take(3)?;
        }
        if bits.flag()? {
            bits.take(16)?; // A checksum.
        }
        while bits.flag()? {
            bits.take(8)?;
        }
        bits.flag()?;
        bits.align();
        Ok(Self { moves, is_kept, macroblocks, runs, always_strength })
    }
}

/// How the macroblocks of a plane are written.
struct Band {
    strength: i32,
    blocks: Book,
    runs: [[u8; 2]; 256],
}

impl Band {
    /// Nothing if the plane stays as it is.
    fn parse(
        bits: &mut Bits,
        number: usize,
        layout: &Layout,
        header: &Header,
    ) -> Result<Option<Self>> {
        ensure!(usize::try_from(bits.take(2)?)? == number, "plane {number} is missing");
        ensure!(bits.take(4)? == 0, "a plane has several bands");
        if bits.flag()? {
            bits.align();
            return Ok(None);
        }
        if bits.flag()? {
            bits.take(16)?; // The length of this header.
        }
        ensure!(bits.take(2)? == 1, "motion is not by half pixels");
        if bits.flag()? {
            bits.take(16)?; // A checksum.
        }
        ensure!(bits.take(2)? == layout.size_code, "blocks have an unknown size");
        // Motion and strength of the colors are those of the brightness.
        let follows = [number > 0; 2];
        ensure!([bits.flag()?, bits.flag()?] == follows, "a plane follows none or itself");
        let strength = bits.take(5)?.cast_signed();
        if !bits.flag()? {
            let transform = [bits.take(5)?, bits.take(4)?, bits.take(5)?];
            ensure!(transform == layout.transform, "the transform {transform:?} is unknown");
        }
        let blocks = bits.book(&BLOCK_BOOKS)?.context("no book for blocks")?;
        let mut runs = RUNS[table(bits)?.unwrap_or(header.runs)];
        if bits.flag()? {
            for _ in 0..bits.take(8)? {
                let [first, second] = [bits.symbol()?, bits.symbol()?];
                runs.swap(first, second);
            }
        }
        bits.align();
        Ok(Some(Self { strength, blocks, runs }))
    }
}

/// The number of a table of runs, if one is named.
fn table(bits: &mut Bits) -> Result<Option<usize>> {
    Ok(if bits.flag()? { Some(usize::try_from(bits.take(3)?)?) } else { None })
}

#[derive(Clone, Copy, Default)]
struct Macroblock {
    /// Down and to the right in half pixels, if it comes from the picture before.
    motion: Option<[i32; 2]>,
    /// A bit for each block that has coefficients.
    coded: u32,
    /// What it adds to the strength of the plane.
    stronger: i32,
}

impl Macroblock {
    /// What an empty one of a color is where the brightness has this.
    fn unchanged_color(&self) -> Self {
        let motion = self.motion.unwrap_or_default().map(shrink);
        Self { motion: Some(motion), ..Self::default() }
    }
}

/// What differs between brightness and colors.
struct Layout {
    /// Pixels on a side of a block.
    block: usize,
    /// Blocks on a side of a macroblock.
    blocks: usize,
    size_code: u32,
    transform: [u32; 3],
    order: &'static [u8],
    still: &'static [u16],
    moved: &'static [u16],
}

const BRIGHTNESS: Layout = Layout {
    block: 8,
    blocks: 2,
    size_code: 0,
    transform: [4, 0, 13],
    order: &ORDER_8,
    still: &STILL_8,
    moved: &MOVED_8,
};

const COLORS: Layout = Layout {
    block: 4,
    blocks: 1,
    size_code: 2,
    transform: [11, 5, 15],
    order: &ORDER_4,
    still: &STILL_4,
    moved: &MOVED_4,
};

struct Plane {
    layout: &'static Layout,
    /// In macroblocks.
    columns: usize,
    rows: usize,
    pixels: Vec<u8>,
    /// Of the last picture that others are made from.
    before: Vec<u8>,
}

impl Plane {
    fn new(layout: &'static Layout, columns: usize, rows: usize) -> Self {
        let pixels = vec![0; columns * rows * (layout.block * layout.blocks).pow(2)];
        Self { layout, columns, rows, before: pixels.clone(), pixels }
    }

    fn width(&self) -> usize {
        self.columns * self.layout.block * self.layout.blocks
    }

    /// The macroblocks of this plane; `bright` are those of the brightness,
    /// for colors.
    fn decode(
        &mut self,
        bits: &mut Bits,
        number: usize,
        header: &Header,
        bright: &[Macroblock],
    ) -> Result<Vec<Macroblock>> {
        let still = Macroblock { motion: Some([0; 2]), ..Macroblock::default() };
        let mut macroblocks = vec![still; self.columns * self.rows];
        let Some(band) = Band::parse(bits, number, self.layout, header)? else {
            ensure!(header.moves, "a plane is missing");
            self.pixels.copy_from_slice(&self.before);
            return Ok(macroblocks);
        };
        let start = bits.position();
        let is_empty = bits.flag()?;
        ensure!(is_empty || bits.flag()?, "the length of a plane is missing");
        let mut length = if is_empty { 0 } else { bits.take(8)? };
        if length == 255 {
            length = bits.take(24)?;
        }
        bits.align();
        if is_empty {
            ensure!(header.moves, "a plane is missing");
            for (block, bright) in macroblocks.iter_mut().zip(bright) {
                *block = bright.unchanged_color();
            }
        } else {
            let mut motion = [0; 2];
            for (i, block) in macroblocks.iter_mut().enumerate() {
                *block = match bright.get(i) {
                    Some(bright) => Self::color(bits, header, bright)?,
                    None => Self::bright(bits, header, &mut motion)?,
                };
            }
            bits.align();
        }
        self.blocks(bits, &band, &macroblocks)?;
        if !is_empty {
            bits.seek(start + usize::try_from(length)? * 8)?;
        }
        Ok(macroblocks)
    }

    /// The header of a macroblock of the brightness. Motion is relative to the
    /// last that had one.
    fn bright(bits: &mut Bits, header: &Header, motion: &mut [i32; 2]) -> Result<Macroblock> {
        let is_empty = bits.flag()?;
        ensure!(header.moves || !is_empty, "a still picture has an empty block");
        let moves = header.moves && !is_empty && bits.flag()?;
        let coded = if is_empty { 0 } else { bits.take(4)? };
        let mut number = || Ok::<_, anyhow::Error>(value(bits.code(&header.macroblocks)?));
        let stronger = if coded != 0 || header.always_strength { number()? } else { 0 };
        if moves {
            for part in &mut *motion {
                *part += number()?;
            }
        }
        let motion = if is_empty { Some([0; 2]) } else { moves.then_some(*motion) };
        Ok(Macroblock { motion, coded, stronger })
    }

    /// The header of a macroblock of a color, which follows the brightness.
    fn color(bits: &mut Bits, header: &Header, bright: &Macroblock) -> Result<Macroblock> {
        let is_empty = bits.flag()?;
        ensure!(header.moves || !is_empty, "a still picture has an empty block");
        if is_empty {
            return Ok(bright.unchanged_color());
        }
        let motion = bright.motion.map(|motion| motion.map(shrink));
        Ok(Macroblock { motion, coded: bits.take(1)?, stronger: bright.stronger })
    }

    /// The coefficients of all blocks, and what becomes of them.
    fn blocks(&mut self, bits: &mut Bits, band: &Band, macroblocks: &[Macroblock]) -> Result<()> {
        let Layout { block: size, blocks, .. } = *self.layout;
        let width = self.width();
        let mut average = 0;
        for (i, macroblock) in macroblocks.iter().enumerate() {
            let strength = (band.strength + macroblock.stronger).clamp(0, STRONGEST);
            let steps =
                if macroblock.motion.is_some() { self.layout.moved } else { self.layout.still };
            for part in 0..blocks.pow(2) {
                let x = (i % self.columns * blocks + part % blocks) * size;
                let y = (i / self.columns * blocks + part / blocks) * size;
                let mut values = [0; 64];
                let values = &mut values[..size * size];
                let is_coded = macroblock.coded >> part & 1 != 0;
                if is_coded {
                    coefficients(bits, band, self.layout.order, values)?;
                    for (value, &step) in values.iter_mut().zip(steps) {
                        *value = scale(*value, (i32::from(step) * strength) >> 9);
                    }
                }
                if let Some(motion) = macroblock.motion {
                    self.shift([x, y], motion)?;
                    if !is_coded {
                        continue;
                    }
                } else {
                    values[0] += average;
                    average = values[0];
                }
                slant::invert(values, size);
                for (line, values) in values.chunks_exact(size).enumerate() {
                    let start = (y + line) * width + x;
                    for (pixel, value) in self.pixels[start..start + size].iter_mut().zip(values) {
                        let base =
                            if macroblock.motion.is_some() { i32::from(*pixel) } else { GRAY };
                        *pixel = clamp(base + value);
                    }
                }
            }
        }
        Ok(())
    }

    /// Copies a block from the picture before; between pixels it is their mean.
    fn shift(&mut self, [x, y]: [usize; 2], [down, right]: [i32; 2]) -> Result<()> {
        let (size, width) = (self.layout.block, self.width());
        let height = self.pixels.len() / width;
        let place = |at: usize, by: i32, end: usize| {
            let from = at.checked_add_signed(isize::try_from(by >> 1).ok()?)?;
            let half = usize::from(by & 1 != 0);
            (from + size + half <= end).then_some((from, half))
        };
        let place = place(x, right, width).zip(place(y, down, height));
        let ((from_x, half_x), (from_y, half_y)) = place.context("a block comes from outside")?;
        for line in 0..size {
            let from = (from_y + line) * width + from_x;
            let to = (y + line) * width + x;
            let to = &mut self.pixels[to..to + size];
            let first = &self.before[from..from + size + half_x];
            if half_x + half_y == 0 {
                to.copy_from_slice(first);
                continue;
            }
            let second = &self.before[from + half_y * width..][..size + half_x];
            for (i, pixel) in to.iter_mut().enumerate() {
                let sum = [first[i], first[i + half_x], second[i], second[i + half_x]];
                let sum: u16 = sum.into_iter().map(u16::from).sum();
                *pixel = u8::try_from(sum / 4)?;
            }
        }
        Ok(())
    }
}

/// Motion of the brightness as colors see it, which have fewer pixels.
fn shrink(motion: i32) -> i32 {
    motion.signum() * ((motion.abs() + 2) / 4)
}

/// Numbers are written 0, 1, -1, 2, -2 and so on.
fn value(code: u32) -> i32 {
    let half = code.div_ceil(2).cast_signed();
    if code.is_multiple_of(2) { -half } else { half }
}

/// A coefficient with its step, in the middle of what is rounded to it.
fn scale(value: i32, step: i32) -> i32 {
    if step <= 1 {
        return value;
    }
    value * step + value.signum() * (((step ^ 1) - 1) >> 1)
}

fn clamp(value: i32) -> u8 {
    u8::try_from(value.max(0)).unwrap_or(u8::MAX)
}

fn coefficients(bits: &mut Bits, band: &Band, order: &[u8], values: &mut [i32]) -> Result<()> {
    let mut next = 0;
    loop {
        let symbol = usize::try_from(bits.code(&band.blocks)?)?;
        let (run, code) = match *band.runs.get(symbol).context("a symbol is unknown")? {
            END => return Ok(()),
            ESCAPE => {
                let run = bits.code(&band.blocks)?;
                let low = bits.code(&band.blocks)?;
                (usize::try_from(run)?, low | bits.code(&band.blocks)? << 6)
            }
            [run, code] => (run.into(), code.into()),
        };
        next += run;
        let &place = order.get(next).context("a block has too many coefficients")?;
        values[usize::from(place)] = value(code);
        next += 1;
    }
}

pub struct Decoder {
    /// Brightness, red and blue.
    planes: [Plane; 3],
    size: [usize; 2],
    /// Whether the next picture is made from the newest.
    is_kept: bool,
}

impl Decoder {
    pub fn new(width: usize, height: usize) -> Result<Self> {
        let good = |side: usize| (16..=MAX_SIDE).contains(&side) && side.is_multiple_of(COLOR);
        ensure!(good(width) && good(height), "pictures of {width} by {height} are unknown");
        let [columns, rows] = [width, height].map(|side| side.div_ceil(MACROBLOCK));
        let plane = |layout| Plane::new(layout, columns, rows);
        let planes = [plane(&BRIGHTNESS), plane(&COLORS), plane(&COLORS)];
        Ok(Self { planes, size: [width, height], is_kept: false })
    }

    pub fn decode(&mut self, data: &[u8]) -> Result<()> {
        let bits = &mut Bits::new(data);
        let header = Header::parse(bits, self.size)?;
        if self.is_kept {
            for plane in &mut self.planes {
                std::mem::swap(&mut plane.pixels, &mut plane.before);
            }
        }
        // Half a picture is nothing to build on.
        self.is_kept = false;
        let mut bright = Vec::new();
        for (number, plane) in self.planes.iter_mut().enumerate() {
            let macroblocks = plane
                .decode(bits, number, &header, &bright)
                .with_context(|| format!("plane {number}"))?;
            if number == 0 {
                bright = macroblocks;
            }
        }
        self.is_kept = header.is_kept;
        Ok(())
    }

    /// The pixels of the newest picture: red, green and blue.
    pub fn colors(&self) -> Vec<[u8; 3]> {
        let [bright, red, blue] = &self.planes;
        let [width, height] = self.size;
        let color = |i: usize| {
            let (x, y) = (i % width, i / width);
            let at = y / COLOR * blue.width() + x / COLOR;
            let light = bright.pixels[y * bright.width() + x];
            crate::film::color([light, blue.pixels[at], red.pixels[at]])
        };
        (0..width * height).map(color).collect()
    }

    /// Brightness, red and blue, and the width of each.
    #[cfg(test)]
    fn planes(&self) -> [(&[u8], usize); 3] {
        self.planes.each_ref().map(|plane| (&*plane.pixels, plane.width()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Writer {
        bits: Vec<bool>,
    }

    impl Writer {
        fn put(&mut self, value: u32, count: u32) -> &mut Self {
            self.bits.extend((0..count).map(|bit| value >> bit & 1 != 0));
            self
        }

        /// Codes of a book with a single row of eight bits.
        fn codes(&mut self, codes: &[u8]) -> &mut Self {
            for code in codes {
                self.put(code.reverse_bits().into(), 8);
            }
            self
        }

        fn book(&mut self) -> &mut Self {
            self.put(1, 1).put(7, 3).put(1, 4).put(8, 4)
        }

        fn bytes(&self) -> Vec<u8> {
            let byte =
                |bits: &[bool]| bits.iter().rev().fold(0, |byte, &bit| byte << 1 | u8::from(bit));
            self.bits.chunks(8).map(byte).collect()
        }
    }

    /// A plane with the only macroblock and the coefficients that are given.
    fn plane(number: u32, macroblock: &Writer, codes: &[u8]) -> Vec<u8> {
        let (layout, follows) = if number == 0 { (&BRIGHTNESS, 0) } else { (&COLORS, 0b11) };
        let [transform, order, matrix] = layout.transform;
        let mut header = Writer::default();
        header.put(number, 2).put(0, 4 + 1 + 1).put(1, 2).put(0, 1).put(layout.size_code, 2);
        header
            .put(follows, 2)
            .put(0, 5 + 1)
            .put(transform, 5)
            .put(order, 4)
            .put(matrix, 5)
            .book()
            .put(1, 1)
            .put(1, 3)
            .put(0, 1);
        let mut content = Writer::default();
        content.codes(codes);
        let content = [macroblock.bytes(), content.bytes()].concat();
        let mut length = Writer::default();
        length.put(0b10, 2).put(u32::try_from(content.len()).unwrap_or(0) + 2, 8);
        [header.bytes(), length.bytes(), content].concat()
    }

    /// A picture of 16 by 16 pixels, in which colors have no coefficients.
    fn picture(kind: u32, macroblock: &Writer, codes: &[u8]) -> Vec<u8> {
        let mut header = Writer::default();
        header.put(SYNC, 18).put(kind, 3).put(0, 4).put(OTHER_SIZE, 3).put(16, 16).put(16, 16);
        header.put(0, 3).put(15, 4).put(0, 2).book().put(0, 1);
        header.put(0, 1).put(0b11, 2).put(0, 5 + 4);
        let mut color = Writer::default();
        color.put(0, 2);
        let planes = [plane(0, macroblock, codes), plane(1, &color, &[]), plane(2, &color, &[])];
        [header.bytes(), planes.concat()].concat()
    }

    fn lines(decoder: &Decoder) -> Vec<&[u8]> {
        decoder.planes()[0].0.chunks(16).collect()
    }

    /// The first and the last block change the average brightness by 5, 40.
    fn still() -> Vec<u8> {
        let mut macroblock = Writer::default();
        macroblock.put(0, 1).put(0b1001, 4).codes(&[0]);
        // Symbol 38 of the table escapes: a run, the low bits, the high bits.
        picture(0, &macroblock, &[38, 0, 9, 0, 0, 38, 0, 15, 1, 0])
    }

    #[test]
    fn brightness_goes_on_from_block_to_block() -> Result<()> {
        let mut decoder = Decoder::new(16, 16)?;
        decoder.decode(&still())?;
        let lines = lines(&decoder);
        // Half of 5, and of 5 + 40.
        assert_eq!([lines[0][0], lines[7][7], lines[0][8], lines[8][0]], [131; 4]);
        assert_eq!([lines[8][8], lines[15][15]], [151; 2]);
        assert!(decoder.colors().iter().all(|[r, g, b]| r == g && g == b));
        Ok(())
    }

    #[test]
    fn blocks_change_the_last_picture_that_is_kept() -> Result<()> {
        let mut decoder = Decoder::new(16, 16)?;
        decoder.decode(&still())?;
        let mut macroblock = Writer::default();
        macroblock.put(0, 1).put(1, 1).put(1, 4).codes(&[0, 0, 0]);
        let next = |kind| picture(kind, &macroblock, &[38, 0, 19, 0, 0]);
        // Pictures of the kind 4 are not kept, those of the kind 2 are.
        for (kind, bright) in [(4, 136), (4, 136), (2, 136), (2, 141)] {
            decoder.decode(&next(kind))?;
            let lines = lines(&decoder);
            assert_eq!([lines[0][0], lines[0][8], lines[8][8]], [bright, 131, 151]);
        }
        let mut outside = Writer::default();
        outside.put(0, 1).put(1, 1).put(0, 4).codes(&[0, 0, 1]);
        assert!(decoder.decode(&picture(2, &outside, &[])).is_err());
        Ok(())
    }

    #[test]
    fn numbers_and_steps() {
        assert_eq!([0, 1, 2, 3, 4].map(value), [0, 1, -1, 2, -2]);
        assert_eq!([1, 2, 3, 4, 5].map(|step| scale(-5, step)), [-5, -11, -15, -22, -26]);
        assert_eq!([-6, -2, -1, 1, 2, 5, 6].map(shrink), [-2, -1, 0, 0, 1, 1, 2]);
    }

    #[test]
    fn half_pixels_are_means_rounded_down() -> Result<()> {
        let mut plane = Plane::new(&COLORS, 2, 2);
        for (i, pixel) in plane.before[..10].iter_mut().enumerate() {
            *pixel = u8::try_from(i * i)?;
        }
        plane.shift([0, 0], [1, 1])?;
        assert_eq!(plane.pixels[0], (1 + 64 + 81) / 4);
        plane.shift([0, 0], [0, 3])?;
        assert_eq!(plane.pixels[0], u8::midpoint(1, 4));
        plane.shift([4, 4], [-8, -8])?;
        assert_eq!(plane.pixels[4 * 8 + 4], 0);
        assert!(plane.shift([4, 4], [0, 1]).is_err() && plane.shift([0, 0], [-1, 0]).is_err());
        Ok(())
    }

    #[test]
    fn damaged_pictures_are_errors() -> Result<()> {
        let good = still();
        for size in 0..good.len() {
            assert!(Decoder::new(16, 16)?.decode(&good[..size]).is_err(), "{size}");
        }
        for at in 0..good.len() {
            for value in 0..=255 {
                let mut bad = good.clone();
                bad[at] = value;
                // An error or a wrong picture, but no panic.
                let _ = Decoder::new(16, 16)?.decode(&bad);
            }
        }
        assert!(Decoder::new(32, 16)?.decode(&good).is_err());
        assert!(Decoder::new(0, 16).is_err() && Decoder::new(16, 5000).is_err());
        Ok(())
    }

    #[test]
    fn tables_name_each_symbol_once() {
        for runs in RUNS {
            let symbols = std::collections::HashSet::from(runs);
            assert_eq!(symbols.len(), 256);
            assert!(symbols.contains(&END) && symbols.contains(&ESCAPE));
        }
        let mut order = ORDER_8;
        order.sort_unstable();
        assert!(order.iter().enumerate().all(|(i, &place)| i == usize::from(place)));
    }
}
