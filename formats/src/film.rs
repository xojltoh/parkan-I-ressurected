//! Films: `MUSIC/*.NAV`, with a table of where the pictures and their sound are.

use crate::{indeo3, indeo4, runs};
use anyhow::{Context, Result, bail, ensure};
use std::io::{Read, Seek, SeekFrom};

const MAGIC: &[u8; 4] = b"Navi";
const HEADER: usize = 100;
const ENTRY: usize = 20;
/// More than an hour.
const MAX_PICTURES: usize = 100_000;
/// Larger parts are damaged.
const MAX_PART: u32 = 4 << 20;

pub struct Film<R> {
    file: R,
    /// Of the codec, such as `iv32`.
    pub codec: [u8; 4],
    pub width: usize,
    pub height: usize,
    /// How many milliseconds each picture is seen.
    pub pause: u32,
    pub channels: u16,
    /// Samples of 16 bits in a second, for each channel.
    pub rate: u32,
    parts: Vec<Part>,
    /// Of films with few colors.
    palette: Vec<[u8; 3]>,
}

/// The picture that is seen, which the next one changes.
pub enum Decoder {
    Indeo3(indeo3::Decoder),
    Indeo4(indeo4::Decoder),
    Runs(runs::Decoder),
}

impl Decoder {
    /// Pictures have to come in their order.
    pub fn decode(&mut self, picture: &[u8]) -> Result<()> {
        match self {
            Self::Indeo3(decoder) => decoder.decode(picture),
            Self::Indeo4(decoder) => decoder.decode(picture),
            Self::Runs(decoder) => decoder.decode(picture),
        }
    }

    /// The pixels: red, green and blue.
    pub fn colors(&self) -> Vec<[u8; 3]> {
        match self {
            Self::Indeo3(decoder) => decoder.colors(),
            Self::Indeo4(decoder) => decoder.colors(),
            Self::Runs(decoder) => decoder.colors(),
        }
    }
}

/// Red, green and blue of a pixel from its brightness, blue and red. Black is
/// 16 and white 235, as on television.
pub(crate) fn color([light, blue, red]: [u8; 3]) -> [u8; 3] {
    let [blue, red] = [blue, red].map(|value| i32::from(value) - 128);
    // In 256ths.
    let light = (i32::from(light) - 16) * 298 + 128;
    let mix = [light + 409 * red, light - 100 * blue - 208 * red, light + 516 * blue];
    mix.map(|value| u8::try_from((value >> 8).max(0)).unwrap_or(u8::MAX))
}

struct Part {
    /// Where it is, and its length.
    sound: (u32, u32),
    picture: (u32, u32),
}

impl<R: Read + Seek> Film<R> {
    pub fn open(mut file: R) -> Result<Self> {
        let mut header = [0; HEADER];
        file.read_exact(&mut header).context("the header is too short")?;
        ensure!(header.starts_with(MAGIC), "not a film");
        let long = |bytes: &[u8], at: usize| {
            u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        let short = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
        let count = usize::try_from(long(&header, 72))?;
        ensure!(count <= MAX_PICTURES, "{count} pictures are too many");
        ensure!(short(80) == 1 && short(94) == 16, "the sound is of an unknown kind");
        let (channels, rate) = (short(82), long(&header, 84));
        ensure!(matches!(channels, 1 | 2) && rate > 0, "the sound is of an unknown kind");
        let pause = long(&header, 68);
        ensure!((1..=1000).contains(&pause), "a picture takes {pause} milliseconds");
        let colors = usize::try_from(long(&header, 60))?;
        ensure!(colors <= 256, "{colors} colors are too many");
        let mut palette = vec![0; colors * 4];
        file.read_exact(&mut palette).context("the palette is too short")?;
        let mut table = vec![0; count * ENTRY];
        file.read_exact(&mut table).context("the table is too short")?;
        let part = |entry: &[u8; ENTRY]| Part {
            sound: (long(entry, 0), long(entry, 16)),
            picture: (long(entry, 4), long(entry, 12)),
        };
        Ok(Self {
            file,
            codec: [header[20], header[21], header[22], header[23]],
            width: usize::try_from(long(&header, 32))?,
            height: usize::try_from(long(&header, 36))?,
            pause,
            channels,
            rate,
            palette: palette.as_chunks().0.iter().map(|&[b, g, r, _]| [r, g, b]).collect(),
            parts: table.as_chunks().0.iter().map(part).collect(),
        })
    }

    pub fn decoder(&self) -> Result<Decoder> {
        let size = (self.width, self.height);
        Ok(match &self.codec {
            b"iv32" => Decoder::Indeo3(indeo3::Decoder::new(size.0, size.1)?),
            b"iv41" => Decoder::Indeo4(indeo4::Decoder::new(size.0, size.1)?),
            b"mrle" => Decoder::Runs(runs::Decoder::new(size.0, size.1, self.palette.clone())?),
            codec => bail!("the codec {} is unknown", codec.escape_ascii()),
        })
    }

    /// How many pictures there are.
    pub fn len(&self) -> usize {
        self.parts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// Still compressed.
    pub fn picture(&mut self, number: usize) -> Result<Vec<u8>> {
        let place = self.parts.get(number).context("no such picture")?.picture;
        self.read(place).with_context(|| format!("picture {number}"))
    }

    /// The sound of all pictures; the channels take turns.
    pub fn sound(&mut self) -> Result<Vec<i16>> {
        let mut samples = Vec::new();
        for i in 0..self.parts.len() {
            let sound = self.read(self.parts[i].sound).with_context(|| format!("sound {i}"))?;
            samples.extend(sound.as_chunks().0.iter().copied().map(i16::from_le_bytes));
        }
        Ok(samples)
    }

    fn read(&mut self, (start, size): (u32, u32)) -> Result<Vec<u8>> {
        ensure!(size <= MAX_PART, "{size} bytes are too many");
        self.file.seek(SeekFrom::Start(start.into()))?;
        let mut data = vec![0; usize::try_from(size)?];
        self.file.read_exact(&mut data).context("the file is too short")?;
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn film() -> Vec<u8> {
        let mut data = vec![0; HEADER];
        data[..4].copy_from_slice(MAGIC);
        data[20..24].copy_from_slice(b"iv32");
        for (at, value) in [(32, 640), (36, 248), (68, 100), (72, 2), (84, 22050)] {
            data[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
        }
        (data[80], data[82], data[94]) = (1, 2, 16);
        for value in [140_u32, 144, 7, 3, 4, 147, 149, 3, 1, 2] {
            data.extend(value.to_le_bytes());
        }
        data.extend([1, 0, 2, 0, 7, 8, 9, 255, 255, 6]);
        data
    }

    #[test]
    fn pictures_and_sound_are_found() -> Result<()> {
        let mut film = Film::open(Cursor::new(film()))?;
        assert_eq!((&film.codec, film.width, film.height), (b"iv32", 640, 248));
        assert_eq!((film.pause, film.channels, film.rate, film.len()), (100, 2, 22050, 2));
        assert_eq!((film.picture(0)?, film.picture(1)?), (vec![7, 8, 9], vec![6]));
        assert_eq!(film.sound()?, [1, 2, -1]);
        assert!(film.picture(2).is_err());
        assert!(film.decoder().is_ok());
        film.codec = *b"iv50";
        assert!(film.decoder().is_err());
        Ok(())
    }

    #[test]
    fn damaged_films_are_errors() {
        for size in 0..140 {
            assert!(Film::open(Cursor::new(&film()[..size])).is_err());
        }
        let mut long = film();
        long[75] = 255;
        assert!(Film::open(Cursor::new(long)).is_err());
        let mut short = film();
        short.pop();
        assert!(Film::open(Cursor::new(short)).and_then(|mut film| film.picture(1)).is_err());
    }
}
