//! Pictures of Indeo 3 (`IV32`), which most films of the game use.
//!
//! A picture has three planes, brightness and two of color with a sixteenth
//! of its pixels, with 7 bits for each. A tree of two-bit codes splits a plane
//! into cells. Each is predicted from the line above, or from anywhere in the
//! picture before, and then changed by pairs of a code book.

mod books;

use anyhow::{Context, Result, bail, ensure};
use books::{BOOKS, Book};

const MAX_SIDE: usize = 1024;
/// Cells and motion are in blocks of so many pixels.
const BLOCK: usize = 4;
/// Of a tree; deeper ones are damaged.
const MAX_DEPTH: u32 = 32;
/// Above the first line of a plane is this brightness.
const EDGE: u8 = 0x40;
const BRIGHTEST: u8 = 0x7f;
/// Where the header of a picture begins, and what offsets are relative to.
const HEADER: usize = 16;
const VERSION: u16 = 32;
const SECOND_BUFFER: u16 = 1 << 9;
const HALF_VECTORS: u16 = 3 << 4;

struct Plane {
    width: usize,
    height: usize,
    /// The picture and the one before, by turns. The first line is the edge.
    pixels: [Vec<u8>; 2],
}

#[derive(Clone, Copy)]
struct Cell {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    /// Whether it is known where its prediction comes from.
    has_source: bool,
    /// Down and to the right, in the picture before.
    motion: Option<[i8; 2]>,
}

/// Codes of two bits, with whole bytes in between: those that belong to a code
/// follow the byte it is in.
struct Codes<'a> {
    data: &'a [u8],
    bit: usize,
    /// The end of the bytes so far.
    bytes: Option<usize>,
}

impl<'a> Codes<'a> {
    fn next(&mut self) -> Result<u8> {
        if self.bit.is_multiple_of(8)
            && let Some(end) = self.bytes.take()
        {
            self.bit = end * 8;
        }
        let byte = self.data.get(self.bit / 8).context("a tree of cells has no end")?;
        let code = byte >> (6 - self.bit % 8) & 3;
        self.bit += 2;
        Ok(code)
    }

    fn rest(&self) -> &'a [u8] {
        let start = self.bytes.unwrap_or(self.bit.div_ceil(8));
        self.data.get(start..).unwrap_or(&[])
    }

    fn skip(&mut self, bytes: usize) {
        self.bytes = Some(self.bytes.unwrap_or(self.bit.div_ceil(8)) + bytes);
    }
}

/// The bytes of one cell.
struct Bytes<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bytes<'_> {
    fn next(&mut self) -> Result<u8> {
        let byte = *self.data.get(self.at).context("a cell has no end")?;
        self.at += 1;
        Ok(byte)
    }
}

/// How the blocks of a cell are written.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Mode {
    /// Changes the line above.
    Plain,
    /// The same with every other line left out.
    Tall,
    /// The same with every other column left out, too.
    Large,
    /// Changes what motion brought; two lines and maybe two columns at once.
    Moved { lines: usize, columns: usize },
}

impl Mode {
    fn new(number: u8, moved: bool) -> Result<Self> {
        Ok(match (number, moved) {
            (0 | 1, false) => Self::Plain,
            (0 | 1, true) => Self::Moved { lines: 1, columns: 1 },
            (3 | 4, false) => Self::Tall,
            (10, false) => Self::Large,
            (10, true) => Self::Moved { lines: 2, columns: 2 },
            (11, true) => Self::Moved { lines: 2, columns: 1 },
            _ => bail!("a cell has the unknown mode {number}"),
        })
    }

    /// How many pixels stand for one, down and across.
    fn zoom(self) -> [usize; 2] {
        match self {
            Self::Plain => [1, 1],
            Self::Tall => [2, 1],
            Self::Large => [2, 2],
            Self::Moved { lines, columns } => [lines, columns],
        }
    }
}

impl Plane {
    fn new(width: usize, height: usize) -> Self {
        let mut pixels = vec![0; width * (height + 1)];
        pixels[..width].fill(EDGE);
        Self { width, height, pixels: [pixels.clone(), pixels] }
    }

    fn decode(&mut self, data: &[u8], header: &Header, buffer: usize) -> Result<()> {
        let count = u32::from_le_bytes(*data.first_chunk().context("a plane is missing")?);
        let size = usize::try_from(count)?.checked_mul(2).context("too many motions")?;
        let motions = data[4..].get(..size).context("motions are missing")?;
        let codes = &mut Codes { data: &data[4 + size..], bit: 0, bytes: None };
        // Large planes begin with strips.
        let strip = if self.width == header.width { 40 } else { 10 };
        let whole = Cell {
            x: 0,
            y: 0,
            width: self.width / BLOCK,
            height: self.height / BLOCK,
            has_source: false,
            motion: None,
        };
        self.cells(whole, codes, &Tree { header, motions, buffer, strip }, MAX_DEPTH)
    }

    /// Goes through the parts of a cell until all of it is done.
    fn cells(&mut self, mut cell: Cell, codes: &mut Codes, tree: &Tree, depth: u32) -> Result<()> {
        ensure!(depth > 0, "a tree of cells is too deep");
        loop {
            ensure!(cell.width > 0 && cell.height > 0, "a cell is empty");
            match (codes.next()?, cell.has_source) {
                (0, _) => {
                    let part = Cell { height: half(cell.height), ..cell };
                    self.cells(part, codes, tree, depth - 1)?;
                    (cell.y, cell.height) = (cell.y + part.height, cell.height - part.height);
                }
                (1, _) => {
                    let width = match cell.width {
                        width if width > tree.strip * 2 => tree.strip * 2,
                        width if width > tree.strip => tree.strip,
                        width => half(width),
                    };
                    self.cells(Cell { width, ..cell }, codes, tree, depth - 1)?;
                    (cell.x, cell.width) = (cell.x + width, cell.width - width);
                }
                (2, false) => cell.has_source = true,
                (_, false) => {
                    let index = usize::from(*codes.rest().first().context("a motion is missing")?);
                    codes.skip(1);
                    let motion = tree.motions.get(index * 2..index * 2 + 2);
                    let motion = motion.with_context(|| format!("no motion {index}"))?;
                    cell.motion = Some([motion[0].cast_signed(), motion[1].cast_signed()]);
                    cell.has_source = true;
                }
                (2, true) => {
                    ensure!(codes.next()? == 0, "a cell is of an unknown kind");
                    let motion = cell.motion.context("a cell comes from nowhere")?;
                    return self.shift(&cell, motion, tree.buffer);
                }
                (_, true) => {
                    let mut bytes = Bytes { data: codes.rest(), at: 0 };
                    self.change(&cell, &mut bytes, tree)?;
                    codes.skip(bytes.at);
                    return Ok(());
                }
            }
        }
    }

    /// Copies a cell from the picture before.
    fn shift(&mut self, cell: &Cell, [down, right]: [i8; 2], buffer: usize) -> Result<()> {
        let [width, height] = [cell.width * BLOCK, cell.height * BLOCK];
        let to = [cell.x * BLOCK, cell.y * BLOCK + 1];
        let from = to[0]
            .checked_add_signed(right.into())
            .zip(to[1].checked_add_signed(down.into()))
            .filter(|&(x, y)| x + width <= self.width && y + height <= self.height + 1);
        let (x, y) = from.context("a cell comes from outside")?;
        let [first, second] = &mut self.pixels;
        let (new, old) = if buffer == 0 { (first, second) } else { (second, first) };
        for line in 0..height {
            let from = (y + line) * self.width + x;
            let to = (to[1] + line) * self.width + to[0];
            new[to..to + width].copy_from_slice(&old[from..from + width]);
        }
        Ok(())
    }

    fn change(&mut self, cell: &Cell, bytes: &mut Bytes, tree: &Tree) -> Result<()> {
        let code = bytes.next()?;
        let (number, index) = (code >> 4, code & 15);
        let mode = Mode::new(number, cell.motion.is_some())?;
        // Every other line may have a second book.
        let books = if matches!(number, 1 | 4) {
            let pair = tree.header.pairs[usize::from(index)];
            [pair & 15, pair >> 4]
        } else {
            [index; 2]
        };
        let book = |index: u8| {
            let index = usize::from(index) + usize::from(tree.header.first_book);
            let &book = BOOKS.get(index).with_context(|| format!("no code book {index}"))?;
            Ok::<_, anyhow::Error>((book, index >= 16))
        };
        let books = [book(books[0])?, book(books[1])?];
        if let Some(motion) = cell.motion {
            self.shift(cell, motion, tree.buffer)?;
        }
        let width = self.width;
        let pixels = &mut self.pixels[tree.buffer];
        let start = (cell.y * BLOCK + 1) * width + cell.x * BLOCK;
        if cell.motion.is_none()
            && let Some(step) = index.checked_sub(8)
        {
            // The line above may have finer steps than this book.
            let above = start - width;
            for pixel in &mut pixels[above..above + cell.width * BLOCK] {
                *pixel = coarse(step, *pixel);
            }
        }

        let [down, across] = mode.zoom();
        let mut run = Run { blocks: 0, skips: false };
        for y in (0..cell.height).step_by(down) {
            for x in (0..cell.width).step_by(across) {
                ensure!(x + across <= cell.width && y + down <= cell.height, "a block sticks out");
                let mut block = Block {
                    at: start + y * BLOCK * width + x * BLOCK,
                    pixels,
                    width,
                    mode,
                    first: y == 0,
                    top: y == 0 && cell.y == 0,
                };
                if run.blocks > 0 {
                    run.blocks -= 1;
                    block.repeat(run.skips);
                } else {
                    block.decode(bytes, &books, &mut run)?;
                }
            }
        }
        Ok(())
    }
}

struct Tree<'a> {
    header: &'a Header,
    motions: &'a [u8],
    buffer: usize,
    strip: usize,
}

fn half(size: usize) -> usize {
    if size > 2 { (size + 2) / 4 * 2 } else { 1 }
}

/// The nearest brightness that a book with larger steps can work with.
fn coarse(step: u8, pixel: u8) -> u8 {
    const BEFORE: [i16; 8] = [1, 1, 2, -3, -3, 3, 4, 4];
    const AFTER: [i16; 8] = [0, 1, 0, 4, 4, 1, 0, 1];
    let (kind, pixel) = (usize::from(step), pixel & BRIGHTEST);
    match (step, pixel) {
        // Exceptions in the original decoder.
        (0, 127) => 126,
        (1, 119 | 120) => 118,
        (2, 126 | 127) => 124,
        (6, 124..) => 120,
        (1, 7) | (4, 8) => 10,
        _ => {
            let size = i16::from(step) + 2;
            let value = (i16::from(pixel) + BEFORE[kind]) / size * size + AFTER[kind];
            u8::try_from(value.max(0)).map_or(BRIGHTEST, |value| value.min(BRIGHTEST))
        }
    }
}

/// Blocks that follow without bytes of their own.
struct Run {
    blocks: u8,
    /// They stay as they are.
    skips: bool,
}

struct Block<'a> {
    pixels: &'a mut [u8],
    at: usize,
    width: usize,
    mode: Mode,
    /// Whether it is in the first row of its cell.
    first: bool,
    /// Whether it is in the first row of the plane.
    top: bool,
}

impl Block<'_> {
    fn decode(
        &mut self,
        bytes: &mut Bytes,
        books: &[(Book, bool); 2],
        run: &mut Run,
    ) -> Result<()> {
        let mut line = 0;
        while line < BLOCK {
            let code = bytes.next()?;
            let left = BLOCK - line;
            // `Large` and wide blocks have one book only, which both are.
            let ((pairs, square), swap) = books[line % 2];
            let count = u8::try_from(pairs.len() / 2)?;
            match code {
                ..=247 => {
                    let [first, second] = if code < count {
                        [bytes.next()?, code]
                    } else {
                        let code = code - count;
                        let pair = [code / square, code % square];
                        if swap { [pair[1], pair[0]] } else { pair }
                    };
                    let pair = |index: u8| {
                        let at = usize::from(index) * 2;
                        pairs.get(at..at + 2).context("a pair is not in its book")
                    };
                    let (first, second) = (pair(first)?, pair(second)?);
                    self.add(line, [first[0], first[1], second[0], second[1]]);
                    line += 1;
                }
                249 | 250 => {
                    ensure!(line == 0, "a block is skipped too late");
                    if code == 249 {
                        *run = Run { blocks: 1, skips: true };
                    }
                    break;
                }
                251 => {
                    let count = bytes.next()?;
                    ensure!(count < 64 && count & 31 > 0, "a run of blocks has the length {count}");
                    *run = Run { blocks: (count & 31) - 1, skips: count & 32 != 0 };
                    if !run.skips || self.mode == Mode::Large {
                        self.keep(line, left);
                    }
                    break;
                }
                252 | 253 => {
                    if code == 252 {
                        *run = Run { blocks: 1, skips: false };
                    }
                    self.keep(line, left);
                    break;
                }
                254 | 255 => {
                    // Up to the second line, or the third.
                    let end = 257 - usize::from(code);
                    ensure!(line < end, "lines end before they begin");
                    self.keep(line, end - line);
                    line = end;
                }
                248 => bail!("a block has the unknown code {code}"),
            }
        }
        Ok(())
    }

    fn row(&self, line: usize) -> usize {
        self.at + line * self.width
    }

    /// The line above a row, with every other pixel only where a cell begins.
    fn above<const N: usize>(&self, row: usize, coarse: bool) -> [u8; N] {
        let above = row - self.width;
        std::array::from_fn(|i| self.pixels[above + if coarse { i & !1 } else { i }])
    }

    fn put(&mut self, row: usize, pixels: &[u8]) {
        self.pixels[row..row + pixels.len()].copy_from_slice(pixels);
    }

    /// Fills in a row between that above and that below.
    fn blend<const N: usize>(&mut self, row: usize) {
        let below: [u8; N] = std::array::from_fn(|i| self.pixels[row + self.width + i]);
        let above: [u8; N] = self.above(row, false);
        let middle: [u8; N] = std::array::from_fn(|i| u8::midpoint(above[i], below[i]));
        let is_edge = self.top && row == self.at;
        self.put(row, if is_edge { &below } else { &middle });
    }

    /// Predicts a line and changes it.
    fn add(&mut self, line: usize, changes: [i8; BLOCK]) {
        let change = |pixel: u8, change: i8| pixel.wrapping_add_signed(change) & BRIGHTEST;
        match self.mode {
            Mode::Plain => {
                let row = self.row(line);
                let above: [u8; BLOCK] = self.above(row, false);
                self.put(
                    row,
                    &std::array::from_fn::<_, BLOCK, _>(|i| change(above[i], changes[i])),
                );
            }
            Mode::Tall => {
                let row = self.row(line * 2);
                let above: [u8; BLOCK] = self.above(row, false);
                let new: [u8; BLOCK] = std::array::from_fn(|i| change(above[i], changes[i]));
                self.put(row + self.width, &new);
                self.blend::<BLOCK>(row);
            }
            Mode::Large => {
                let row = self.row(line * 2);
                let above: [u8; BLOCK * 2] = self.above(row, self.first && line == 0);
                let new: [u8; BLOCK * 2] =
                    std::array::from_fn(|i| change(above[i], changes[i / 2]));
                self.put(row + self.width, &new);
                self.blend::<{ BLOCK * 2 }>(row);
            }
            Mode::Moved { lines, columns } => {
                for row in line * lines..(line + 1) * lines {
                    let row = self.row(row);
                    let pixels = &mut self.pixels[row..row + BLOCK * columns];
                    for (i, pixel) in pixels.iter_mut().enumerate() {
                        *pixel = change(*pixel, changes[i / columns]);
                    }
                }
            }
        }
    }

    /// Lines that are as predicted.
    fn keep(&mut self, line: usize, count: usize) {
        match self.mode {
            Mode::Plain | Mode::Tall => {
                let [down, _] = self.mode.zoom();
                let above: [u8; BLOCK] = self.above(self.row(line * down), false);
                for line in line * down..(line + count) * down {
                    self.put(self.row(line), &above);
                }
            }
            Mode::Large => {
                let coarse = self.first && line == 0;
                let above: [u8; BLOCK * 2] = self.above(self.row(line * 2), coarse);
                for line in line * 2..(line + count) * 2 {
                    self.put(self.row(line), &above);
                }
                if coarse {
                    self.blend::<{ BLOCK * 2 }>(self.at);
                }
            }
            Mode::Moved { .. } => {}
        }
    }

    /// A whole block without bytes.
    fn repeat(&mut self, skips: bool) {
        if !skips || self.mode == Mode::Large {
            self.keep(0, BLOCK);
        }
    }
}

struct Header {
    width: usize,
    height: usize,
    flags: u16,
    first_book: u8,
    /// Which two books cells with two of them use.
    pairs: [u8; 16],
    /// Where the planes are: brightness, blue, red.
    planes: [usize; 3],
}

impl Header {
    fn parse(data: &[u8]) -> Result<Self> {
        let data: &[u8; 48] = data.first_chunk().context("the header is too short")?;
        let short = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
        let long =
            |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        ensure!(short(0) == VERSION, "version {} is unknown", short(0));
        let flags = short(2);
        ensure!(flags & HALF_VECTORS == 0, "motion by half pixels is unknown");
        let mut planes = [0; 3];
        for (plane, at) in planes.iter_mut().zip([16, 24, 20]) {
            *plane = usize::try_from(long(at))?;
        }
        Ok(Self {
            width: short(14).into(),
            height: short(12).into(),
            flags,
            first_book: data[8],
            pairs: std::array::from_fn(|i| data[32 + i]),
            planes,
        })
    }
}

pub struct Decoder {
    planes: [Plane; 3],
    /// Which buffer has the newest picture.
    buffer: usize,
}

impl Decoder {
    pub fn new(width: usize, height: usize) -> Result<Self> {
        let good = |side: usize| (16..=MAX_SIDE).contains(&side) && side.is_multiple_of(BLOCK);
        ensure!(good(width) && good(height), "pictures of {width} by {height} are unknown");
        let color = [width, height].map(|side| (side / 4).next_multiple_of(BLOCK));
        let plane = |[width, height]: [usize; 2]| Plane::new(width, height);
        Ok(Self { planes: [plane([width, height]), plane(color), plane(color)], buffer: 0 })
    }

    pub fn decode(&mut self, data: &[u8]) -> Result<()> {
        let data = data.get(HEADER..).context("a picture is too short")?;
        // One without content repeats the last.
        if data.get(4..8) == Some(&128_u32.to_le_bytes()) {
            return Ok(());
        }
        let header = Header::parse(data)?;
        let size = [self.planes[0].width, self.planes[0].height];
        ensure!([header.width, header.height] == size, "the size of pictures changes");
        self.buffer = usize::from(header.flags & SECOND_BUFFER != 0);
        for (plane, &start) in self.planes.iter_mut().zip(&header.planes) {
            let data = data.get(start..).context("a plane is outside")?;
            plane.decode(data, &header, self.buffer)?;
        }
        Ok(())
    }

    /// The pixels of the newest picture: red, green and blue.
    pub fn colors(&self) -> Vec<[u8; 3]> {
        let [bright, blue, red] = self.planes();
        let value = |pixel: u8| i32::from(pixel) * 2;
        let color = |(i, &pixel): (usize, &u8)| {
            let [x, y] = [i % bright.1 / 4, i / bright.1 / 4];
            let [blue, red] = [blue, red].map(|(plane, width)| value(plane[y * width + x]) - 128);
            // Black is 16 and white 235, as on television; in 256ths.
            let light = (value(pixel) - 16) * 298 + 128;
            let mix = [light + 409 * red, light - 100 * blue - 208 * red, light + 516 * blue];
            mix.map(|value| u8::try_from((value >> 8).max(0)).unwrap_or(u8::MAX))
        };
        bright.0.iter().enumerate().map(color).collect()
    }

    /// Brightness, blue and red, from 0 to 127, and the width of each.
    fn planes(&self) -> [(&[u8], usize); 3] {
        self.planes.each_ref().map(|plane| (&plane.pixels[self.buffer][plane.width..], plane.width))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of 16 by 16 pixels with these bytes for the only cell of the
    /// brightness, and nothing in the colors.
    fn picture(flags: u16, cell: &[u8]) -> Vec<u8> {
        let plane = |cell: &[u8]| [&[0, 0, 0, 0, 0b1011_0000], cell].concat();
        let (bright, color) = (plane(cell), plane(&[0, 253]));
        let starts = [48, 48 + bright.len(), 48 + bright.len() + color.len()];
        let mut data = vec![0; HEADER];
        data.extend(VERSION.to_le_bytes());
        data.extend(flags.to_le_bytes());
        data.extend([0; 8]);
        data.extend([16, 0, 16, 0]);
        data.extend(
            starts.iter().flat_map(|&start| u32::try_from(start).unwrap_or(0).to_le_bytes()),
        );
        data.resize(HEADER + 48, 0);
        data.extend([bright, color.clone(), color].concat());
        data
    }

    fn lines(decoder: &Decoder) -> Vec<&[u8]> {
        decoder.planes()[0].0.chunks(16).collect()
    }

    #[test]
    fn blocks_change_the_line_above() -> Result<()> {
        let mut decoder = Decoder::new(16, 16)?;
        // The first pair is (0, 0), the second (2, 2); then the rest of the
        // block, and 15 blocks, stay as predicted.
        decoder.decode(&picture(0, &[0, 1, 0, 253, 251, 15]))?;
        let lines = lines(&decoder);
        assert_eq!(lines[0][..6], [64, 64, 66, 66, 64, 64]);
        assert_eq!(lines[15], lines[0]);
        assert!(decoder.colors().iter().all(|[r, g, b]| r == g && g == b));
        Ok(())
    }

    #[test]
    fn large_blocks_are_blended_at_their_top() -> Result<()> {
        let mut decoder = Decoder::new(16, 16)?;
        // Two pairs (2, 2), for eight pixels.
        decoder.decode(&picture(0, &[0xa0, 1, 1, 253, 251, 3]))?;
        let lines = lines(&decoder);
        assert_eq!(lines[0][..9], [66, 66, 66, 66, 66, 66, 66, 66, 64]);
        assert_eq!(lines[8][..9], lines[7][..9]);
        Ok(())
    }

    #[test]
    fn damaged_pictures_are_errors() -> Result<()> {
        let good = picture(0, &[0, 1, 0, 253, 251, 15]);
        for size in 0..good.len() - 2 {
            // The end of the last plane is all that may be missing.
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
        assert!(Decoder::new(0, 16).is_err() && Decoder::new(16, 5000).is_err());
        Ok(())
    }
}
