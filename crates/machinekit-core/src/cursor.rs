//! A little-endian cursor that never panics.

use crate::{Error, Result};

/// A read position over a byte slice.
#[derive(Debug, Clone)]
pub struct Cursor<'a> {
    bytes: &'a [u8],
    base: u64,
    pos: usize,
}

impl<'a> Cursor<'a> {
    /// A cursor whose errors report offsets starting at `base`.
    #[must_use]
    pub const fn new(bytes: &'a [u8], base: u64) -> Self {
        Self {
            bytes,
            base,
            pos: 0,
        }
    }

    /// Absolute offset of the next byte.
    #[must_use]
    pub fn offset(&self) -> u64 {
        self.base.saturating_add(self.pos as u64)
    }

    /// Bytes not yet read.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    /// The next `n` bytes.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`] if fewer than `n` bytes are left.
    pub fn take(&mut self, field: &'static str, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n);
        let Some(out) = end.and_then(|end| self.bytes.get(self.pos..end)) else {
            return Err(Error::Truncated {
                field,
                offset: self.offset(),
                need: n as u64,
                have: self.remaining() as u64,
            });
        };
        self.pos += n;
        Ok(out)
    }

    /// The next `N` bytes as an array.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`].
    pub fn array<const N: usize>(&mut self, field: &'static str) -> Result<[u8; N]> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(field, N)?);
        Ok(out)
    }

    /// A `u8`.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`].
    pub fn u8(&mut self, field: &'static str) -> Result<u8> {
        Ok(self.array::<1>(field)?[0])
    }

    /// A little-endian `u16`.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`].
    pub fn u16(&mut self, field: &'static str) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array(field)?))
    }

    /// A little-endian `u32`.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`].
    pub fn u32(&mut self, field: &'static str) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array(field)?))
    }

    /// A little-endian `u64`.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`].
    pub fn u64(&mut self, field: &'static str) -> Result<u64> {
        Ok(u64::from_le_bytes(self.array(field)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_reports_offsets() {
        let mut c = Cursor::new(&[1, 2, 3], 100);
        assert_eq!(c.u16("a"), Ok(0x0201));
        assert_eq!(
            c.u32("b"),
            Err(Error::Truncated {
                field: "b",
                offset: 102,
                need: 4,
                have: 1
            })
        );
        assert_eq!(c.u8("c"), Ok(3));
    }

    #[test]
    fn huge_take_does_not_overflow() {
        let mut c = Cursor::new(&[0; 4], u64::MAX);
        assert!(c.take("x", 1).is_ok());
        assert!(c.take("x", usize::MAX).is_err());
    }
}
