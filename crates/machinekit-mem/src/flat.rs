//! A flat dump: one contiguous run of guest-physical memory.

use machinekit_core::{Limits, Result};

use crate::{GuestMemory, Hole, SparseMemory};

/// Bytes starting at a guest-physical base address. Everything outside them is a hole.
#[derive(Debug, Clone)]
pub struct FlatMemory<'a>(SparseMemory<'a>);

impl<'a> FlatMemory<'a> {
    /// A dump whose first byte is at `base`.
    ///
    /// # Errors
    ///
    /// As [`SparseMemory::new`].
    pub fn new(base: u64, bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        SparseMemory::new([(base, bytes)], limits).map(Self)
    }
}

impl GuestMemory for FlatMemory<'_> {
    fn read(&self, gpa: u64, buf: &mut [u8]) -> Result<Vec<Hole>> {
        self.0.read(gpa, buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use machinekit_core::Error;

    #[test]
    fn reads_and_reports_holes_on_both_sides() {
        let m = FlatMemory::new(0x10, &[1, 2, 3, 4], &Limits::default()).unwrap();
        let mut buf = [0xAA; 8];
        let holes = m.read(0xE, &mut buf).unwrap();
        assert_eq!(buf, [0, 0, 1, 2, 3, 4, 0, 0]);
        assert_eq!(
            holes,
            [Hole { gpa: 0xE, len: 2 }, Hole { gpa: 0x14, len: 2 }]
        );
        assert_eq!(m.read(0x11, &mut buf[..3]).unwrap(), []);
        assert_eq!(buf[..3], [2, 3, 4]);
    }

    #[test]
    fn every_truncation_reports_the_missing_tail() {
        let image = [7_u8; 16];
        for n in 0..=image.len() {
            let m = FlatMemory::new(0, &image[..n], &Limits::default()).unwrap();
            let mut buf = [0; 16];
            let holes = m.read(0, &mut buf).unwrap();
            let missing: u64 = holes.iter().map(|h| h.len).sum();
            assert_eq!(missing, (16 - n) as u64);
            assert_eq!(buf[..n], image[..n]);
            assert_eq!(buf[n..], [0; 16][n..]);
        }
    }

    #[test]
    fn refuses_overflow_and_oversize() {
        let limits = Limits {
            max_input: 3,
            ..Limits::default()
        };
        assert!(matches!(
            FlatMemory::new(0, &[0; 4], &limits),
            Err(Error::Limit {
                limit: "max_input",
                ..
            })
        ));
        assert!(FlatMemory::new(u64::MAX, &[0; 1], &Limits::default()).is_err());
        let m = FlatMemory::new(0, &[], &Limits::default()).unwrap();
        assert!(m.read(u64::MAX, &mut [0; 1]).is_err());
    }
}
