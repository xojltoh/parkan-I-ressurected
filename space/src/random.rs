//! Chance.

use serde::{Deserialize, Serialize};

/// Marsaglia's xorshift; nothing here needs better chance. Never 0.
#[derive(Clone, Deserialize, Serialize)]
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    /// Whether it still works, as one from a damaged file may not.
    pub fn is_valid(&self) -> bool {
        self.0 != 0
    }

    pub fn number(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    #[allow(clippy::cast_possible_truncation, reason = "less than the limit")]
    pub fn below(&mut self, limit: usize) -> usize {
        (self.number() % limit as u64) as usize
    }

    pub fn below_i32(&mut self, limit: u16) -> i32 {
        i32::from(self.below_u16(limit))
    }

    pub fn below_u8(&mut self, limit: u8) -> u8 {
        self.below_u16(limit.into()).to_le_bytes()[0]
    }

    /// A whole number.
    pub fn below_f32(&mut self, limit: u16) -> f32 {
        f32::from(self.below_u16(limit))
    }

    fn below_u16(&mut self, limit: u16) -> u16 {
        u16::try_from(self.number() % u64::from(limit)).unwrap_or_default()
    }

    /// Whether something happens that does so once in `times`.
    pub fn once_in(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }
}
