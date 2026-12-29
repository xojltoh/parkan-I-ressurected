//! `NL` archives (`*.LIB`, `*.MV`): the resource libraries of Nikita's NGI.

use crate::{lzhuf, lzss};
use anyhow::{Context, Result, bail, ensure};
use std::io::Read;

const MAGIC: &[u8] = b"NL\0\x01";
const HEADER: usize = 32;
const RECORD: usize = 32;
const NAME: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Stored,
    Lzss,
    Lzhuf,
    Deflate,
}

impl Method {
    fn from_flags(flags: u16) -> Result<Self> {
        Ok(match flags {
            0 => Self::Stored,
            0x40 => Self::Lzss,
            0x80 => Self::Lzhuf,
            0x100 => Self::Deflate,
            _ => bail!("unknown storage method {flags:#x}"),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub method: Method,
    /// Unpacked size.
    pub size: usize,
    packed: std::ops::Range<usize>,
}

pub struct Archive {
    data: Vec<u8>,
    entries: Vec<Entry>,
}

impl Archive {
    pub fn parse(data: Vec<u8>) -> Result<Self> {
        ensure!(data.len() >= HEADER && data.starts_with(MAGIC), "not an NL archive");
        let count = usize::from(u16_at(&data, 4));
        let mut directory = data
            .get(HEADER..HEADER + count * RECORD)
            .context("truncated archive directory")?
            .to_vec();
        decrypt(&mut directory, u16_at(&data, 20));
        let entries = directory
            .as_chunks::<RECORD>()
            .0
            .iter()
            .map(|record| Entry::parse(record, data.len()))
            .collect::<Result<_>>()?;
        Ok(Self { data, entries })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Finds an entry by name, ignoring case.
    pub fn find(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.name.eq_ignore_ascii_case(name))
    }

    /// Unpacks an entry of this archive.
    pub fn read(&self, entry: &Entry) -> Result<Vec<u8>> {
        let packed = &self.data[entry.packed.clone()];
        let bytes = match entry.method {
            Method::Stored => packed.to_vec(),
            Method::Lzss => lzss::decode(packed, entry.size),
            Method::Lzhuf => lzhuf::decode(packed, entry.size),
            Method::Deflate => {
                let mut bytes = Vec::with_capacity(entry.size);
                flate2::read::DeflateDecoder::new(packed)
                    .take(entry.size as u64 + 1)
                    .read_to_end(&mut bytes)
                    .with_context(|| format!("unpack {}", entry.name))?;
                bytes
            }
        };
        ensure!(
            bytes.len() == entry.size,
            "{} unpacks to {} bytes instead of {}",
            entry.name,
            bytes.len(),
            entry.size
        );
        Ok(bytes)
    }
}

impl Entry {
    fn parse(record: &[u8], file_size: usize) -> Result<Self> {
        let name = record[..NAME].split(|&b| b == 0).next().unwrap_or_default();
        ensure!(name.is_ascii() && !name.is_empty(), "invalid entry name {name:x?}");
        let name = String::from_utf8_lossy(name).into_owned();
        let method =
            Method::from_flags(u16_at(record, 16)).with_context(|| format!("entry {name}"))?;
        let [size, start, packed_size] = [20, 24, 28].map(|at| u32_at(record, at) as usize);
        let mut end = start.checked_add(packed_size).context("entry size overflows")?;
        // The packer counted one byte too many after Deflate streams.
        if method == Method::Deflate && end == file_size + 1 {
            end = file_size;
        }
        ensure!(end <= file_size, "entry {name} extends past the end of the archive");
        Ok(Self { name, method, size, packed: start..end })
    }

    pub fn packed_size(&self) -> usize {
        self.packed.len()
    }
}

/// The directory is scrambled with a XOR stream seeded from the header.
fn decrypt(bytes: &mut [u8], key: u16) {
    let [mut a, mut b] = key.to_le_bytes();
    for byte in bytes {
        a = a << 1 ^ b;
        b = b >> 1 ^ a;
        *byte ^= a;
    }
}

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from(u16_at(bytes, at)) | u32::from(u16_at(bytes, at + 2)) << 16
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An archive holding one entry; `end` overrides its packed size.
    fn sample(flags: u16, size: u32, packed: &[u8], packed_size: usize) -> Vec<u8> {
        let mut data = MAGIC.to_vec();
        data.resize(HEADER, 0);
        data[4] = 1;
        data[20..22].copy_from_slice(&0x7efb_u16.to_le_bytes());
        let mut record = b"A.TXT".to_vec();
        record.resize(16, 0);
        record.extend(flags.to_le_bytes());
        record.extend([0, 0]);
        record.extend(size.to_le_bytes());
        record.extend(64_u32.to_le_bytes());
        record.extend(u32::try_from(packed_size).unwrap().to_le_bytes());
        decrypt(&mut record, 0x7efb);
        data.extend(record);
        data.extend(packed);
        data
    }

    #[test]
    fn reads_an_entry() -> Result<()> {
        let archive = Archive::parse(sample(0, 5, b"hello", 5))?;
        let entry = archive.find("a.txt").context("entry")?;
        assert_eq!((entry.name.as_str(), entry.packed_size()), ("A.TXT", 5));
        assert_eq!(archive.read(entry)?, b"hello");
        assert!(archive.find("b.txt").is_none());
        Ok(())
    }

    #[test]
    fn deflate_may_claim_one_extra_byte() -> Result<()> {
        let packed = [1, 2, 0, 0xfd, 0xff, b'h', b'i'];
        let archive = Archive::parse(sample(0x100, 2, &packed, 8))?;
        assert_eq!(archive.read(&archive.entries()[0])?, b"hi");
        assert!(Archive::parse(sample(0x100, 2, &packed, 9)).is_err());
        Ok(())
    }

    #[test]
    fn rejects_damaged_archives() -> Result<()> {
        assert!(Archive::parse(b"NL".to_vec()).is_err());
        assert!(Archive::parse(sample(0, 5, b"hell", 5)).is_err());
        assert!(Archive::parse(sample(0x20, 5, b"hello", 5)).is_err());
        let mut cut = sample(0, 5, b"hello", 5);
        cut.truncate(40);
        assert!(Archive::parse(cut).is_err());
        let wrong_size = Archive::parse(sample(0x40, 5, b"\xffhi", 3))?;
        assert!(wrong_size.read(&wrong_size.entries()[0]).is_err());
        Ok(())
    }
}
