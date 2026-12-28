//! Memory as a set of separate ranges.

use machinekit_core::{Budget, Error, Limits, Result};

use crate::memory::end_of;
use crate::{GuestMemory, Hole};

/// Non-overlapping ranges of guest-physical memory, borrowed from the caller.
#[derive(Debug, Clone)]
pub struct SparseMemory<'a> {
    /// Sorted by start, none empty, none overlapping, no end past `u64::MAX`.
    ranges: Vec<(u64, &'a [u8])>,
}

impl<'a> SparseMemory<'a> {
    /// Takes `(gpa, bytes)` ranges in any order. Empty ranges are ignored.
    ///
    /// # Errors
    ///
    /// [`Error::Limit`] past `max_count` ranges, `max_input` total bytes, or the allocation limits for the
    /// list of ranges; [`Error::Invalid`] for ranges that overlap or pass the end of the address space.
    pub fn new(input: impl IntoIterator<Item = (u64, &'a [u8])>, limits: &Limits) -> Result<Self> {
        let mut budget = Budget::new(limits);
        let mut ranges = Vec::new();
        let (mut count, mut total) = (0_u64, 0_u64);
        for (gpa, bytes) in input {
            count += 1;
            check("max_count", count, limits.max_count)?;
            total = total.saturating_add(bytes.len() as u64);
            check("max_input", total, limits.max_input)?;
            end_of(gpa, bytes.len())?;
            if !bytes.is_empty() {
                // Twice, for the growth of the vector.
                budget.charge_items::<(u64, &[u8])>(2)?;
                ranges.push((gpa, bytes));
            }
        }
        ranges.sort_unstable_by_key(|r| r.0);
        for pair in ranges.windows(2) {
            if pair[0].0 + pair[0].1.len() as u64 > pair[1].0 {
                return Err(Error::Invalid {
                    field: "memory range",
                    offset: pair[1].0,
                    reason: "overlaps another range",
                });
            }
        }
        Ok(Self { ranges })
    }

    /// Ranges the caller has already bounded and checked: sorted by start, none empty, none overlapping, no end
    /// past `u64::MAX`.
    pub(crate) fn from_checked(ranges: Vec<(u64, &'a [u8])>) -> Self {
        Self { ranges }
    }
}

fn check(limit: &'static str, value: u64, max: u64) -> Result<()> {
    if value > max {
        return Err(Error::Limit { limit, value, max });
    }
    Ok(())
}

impl GuestMemory for SparseMemory<'_> {
    fn read(&self, gpa: u64, buf: &mut [u8]) -> Result<Vec<Hole>> {
        read_ranges(
            &self.ranges,
            gpa,
            buf,
            |bytes| bytes.len() as u64,
            |bytes, from, out| {
                // Within `bytes`, so it fits `usize`.
                let from = usize::try_from(from).unwrap_or(0);
                out.copy_from_slice(&bytes[from..from + out.len()]);
                Ok(())
            },
        )
    }
}

/// [`GuestMemory::read`] over ranges that are sorted by start, none empty, none overlapping, no end past
/// `u64::MAX`. `length` gives the size of a range and `copy` fills `out` from an offset within it.
pub(crate) fn read_ranges<T>(
    ranges: &[(u64, T)],
    gpa: u64,
    buf: &mut [u8],
    length: impl Fn(&T) -> u64,
    mut copy: impl FnMut(&T, u64, &mut [u8]) -> Result<()>,
) -> Result<Vec<Hole>> {
    let end = end_of(gpa, buf.len())?;
    buf.fill(0);
    let mut holes = Vec::new();
    let mut at = gpa;
    let first = ranges.partition_point(|(start, range)| start + length(range) <= gpa);
    for (start, range) in &ranges[first..] {
        let start = *start;
        if start >= end {
            break;
        }
        if start > at {
            holes.push(Hole {
                gpa: at,
                len: start - at,
            });
            at = start;
        }
        let stop = end.min(start + length(range));
        // Each difference is bounded by `buf.len()`, so it fits `usize`.
        let len = usize::try_from(stop - at).unwrap_or(0);
        let to = usize::try_from(at - gpa).unwrap_or(0);
        copy(range, at - start, &mut buf[to..to + len])?;
        at = stop;
    }
    if at < end {
        holes.push(Hole {
            gpa: at,
            len: end - at,
        });
    }
    Ok(holes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_across_ranges_and_gaps() {
        let m = SparseMemory::new(
            [(8, &[3, 4][..]), (0, &[1, 2][..]), (10, &[5][..])],
            &Limits::default(),
        )
        .unwrap();
        let mut buf = [0xAA; 12];
        let holes = m.read(1, &mut buf).unwrap();
        assert_eq!(buf, [2, 0, 0, 0, 0, 0, 0, 3, 4, 5, 0, 0]);
        assert_eq!(holes, [Hole { gpa: 2, len: 6 }, Hole { gpa: 11, len: 2 }]);
    }

    #[test]
    fn range_list_is_charged_to_the_total() {
        let limits = Limits {
            max_total_alloc: 100,
            ..Limits::default()
        };
        // Endless: only a limit ends it.
        let ranges = (0_u64..).map(|i| (i * 2, &[1_u8][..]));
        assert!(matches!(
            SparseMemory::new(ranges, &limits),
            Err(Error::Limit {
                limit: "max_total_alloc",
                ..
            })
        ));
    }

    #[test]
    fn refuses_overlap_and_too_many_ranges() {
        let overlap = [(0, &[1, 2][..]), (1, &[3][..])];
        assert!(matches!(
            SparseMemory::new(overlap, &Limits::default()),
            Err(Error::Invalid { offset: 1, .. })
        ));
        let limits = Limits {
            max_count: 1,
            ..Limits::default()
        };
        assert!(matches!(
            SparseMemory::new([(0, &[1][..]), (4, &[2][..])], &limits),
            Err(Error::Limit {
                limit: "max_count",
                ..
            })
        ));
    }
}
