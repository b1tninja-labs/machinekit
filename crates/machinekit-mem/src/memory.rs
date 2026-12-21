//! The guest-physical read interface.

use machinekit_core::{Error, Result};

/// A guest-physical range that the source does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hole {
    /// First missing address.
    pub gpa: u64,
    /// Missing bytes.
    pub len: u64,
}

/// Guest-physical memory that may have holes.
pub trait GuestMemory {
    /// Fills `buf` from `gpa`. Bytes the source does not hold are zeroed and returned as holes, in
    /// ascending order. No holes means every byte of `buf` came from the source.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] if the range passes the end of the address space.
    fn read(&self, gpa: u64, buf: &mut [u8]) -> Result<Vec<Hole>>;
}

/// The exclusive end of a read.
pub(crate) fn end_of(gpa: u64, len: usize) -> Result<u64> {
    gpa.checked_add(len as u64).ok_or(Error::Invalid {
        field: "gpa range",
        offset: gpa,
        reason: "passes the end of the address space",
    })
}
