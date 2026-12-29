//! Bits, the lowest of each byte first, and codes made of them.

use anyhow::{Context, Result, ensure};

/// A code is as many ones as its row has a number, a zero, which the last row
/// does without, and then so many bits.
pub struct Book {
    rows: Vec<u8>,
}

impl Book {
    pub fn new(rows: &[u8]) -> Self {
        Self { rows: rows.to_vec() }
    }
}

pub struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    pub fn position(&self) -> usize {
        self.at
    }

    /// To a bit further on.
    pub fn seek(&mut self, at: usize) -> Result<()> {
        ensure!((self.at..=self.data.len() * 8).contains(&at), "a part has the wrong length");
        self.at = at;
        Ok(())
    }

    /// To the next whole byte.
    pub fn align(&mut self) {
        self.at = self.at.next_multiple_of(8);
    }

    /// The next bits without taking them, zeros after the end; 57 at least.
    fn peek(&self) -> u64 {
        let rest = self.data.get(self.at / 8..).unwrap_or(&[]);
        let bytes = rest.first_chunk().copied().unwrap_or_else(|| {
            let mut bytes = [0; 8];
            bytes[..rest.len()].copy_from_slice(rest);
            bytes
        });
        u64::from_le_bytes(bytes) >> (self.at % 8)
    }

    /// Up to 32 bits.
    pub fn take(&mut self, count: u32) -> Result<u32> {
        let bits = self.peek() & ((1 << count) - 1);
        self.at += usize::try_from(count)?;
        ensure!(self.at <= self.data.len() * 8, "the data ends too early");
        Ok(u32::try_from(bits)?)
    }

    pub fn flag(&mut self) -> Result<bool> {
        Ok(self.take(1)? != 0)
    }

    pub fn symbol(&mut self) -> Result<usize> {
        Ok(usize::try_from(self.take(8)?)?)
    }

    pub fn code(&mut self, book: &Book) -> Result<u32> {
        let last = book.rows.len() - 1;
        let row = usize::try_from(self.peek().trailing_ones())?.min(last);
        self.take(u32::try_from(if row == last { row } else { row + 1 })?)?;
        let count = u32::from(book.rows[row]);
        let before: u32 = book.rows[..row].iter().map(|&bits| 1 << bits).sum();
        // The highest bit is first.
        let bits = self.take(count)?.reverse_bits().unbounded_shr(32 - count);
        Ok(before + bits)
    }

    /// A numbered book, or one that is written here; nothing if none is named.
    pub fn book(&mut self, numbered: &[&[u8]; 7]) -> Result<Option<Book>> {
        if !self.flag()? {
            return Ok(None);
        }
        let number = usize::try_from(self.take(3)?)?;
        if let Some(rows) = numbered.get(number) {
            return Ok(Some(Book::new(rows)));
        }
        let count = self.take(4)?;
        ensure!(count > 0, "a book is empty");
        let rows = (0..count).map(|_| Ok(u8::try_from(self.take(4)?)?));
        let rows = rows.collect::<Result<_>>().context("a book has no end")?;
        Ok(Some(Book { rows }))
    }
}
