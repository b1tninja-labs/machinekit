//! Resource limits and the error type.

use std::fmt;

/// Upper bounds a reader applies before it allocates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Largest input, in bytes.
    pub max_input: u64,
    /// Largest element count in one collection.
    pub max_count: u64,
    /// Largest single allocation, in bytes.
    pub max_alloc: u64,
    /// Largest sum of the allocations one read makes, in bytes. [`Budget`] keeps the sum.
    pub max_total_alloc: u64,
    /// Deepest nesting.
    pub max_depth: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input: 1 << 36,
            max_count: 1 << 20,
            max_alloc: 1 << 28,
            max_total_alloc: 1 << 30,
            max_depth: 32,
        }
    }
}

/// Why a read failed. `field` names what was being read and `offset` is absolute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The input ended early.
    Truncated {
        /// What was being read.
        field: &'static str,
        /// Where the read started.
        offset: u64,
        /// Bytes wanted.
        need: u64,
        /// Bytes left.
        have: u64,
    },
    /// A value exceeded a limit.
    Limit {
        /// Which limit.
        limit: &'static str,
        /// The value seen.
        value: u64,
        /// The bound.
        max: u64,
    },
    /// A value is not allowed.
    Invalid {
        /// What was being read.
        field: &'static str,
        /// Where it was read.
        offset: u64,
        /// Why it is refused.
        reason: &'static str,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated {
                field,
                offset,
                need,
                have,
            } => write!(f, "truncated {field} at {offset}: need {need}, have {have}"),
            Self::Limit { limit, value, max } => {
                write!(f, "limit {limit} exceeded: {value} > {max}")
            }
            Self::Invalid {
                field,
                offset,
                reason,
            } => write!(f, "invalid {field} at {offset}: {reason}"),
        }
    }
}

impl std::error::Error for Error {}

/// The result of a bounded read.
pub type Result<T> = std::result::Result<T, Error>;

/// What one read has used of its [`Limits`]: bytes allocated so far and the current nesting depth.
///
/// A reader makes one budget for the whole read, passes it down, and asks it before each allocation and each
/// level of nesting. Bytes are never given back, so the sum also bounds buffers that were dropped on the way.
#[derive(Debug, Clone)]
pub struct Budget {
    limits: Limits,
    allocated: u64,
    depth: u32,
}

impl Budget {
    /// An unused budget.
    #[must_use]
    pub const fn new(limits: &Limits) -> Self {
        Self {
            limits: *limits,
            allocated: 0,
            depth: 0,
        }
    }

    /// The bounds this budget enforces.
    #[must_use]
    pub const fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Bytes charged so far.
    #[must_use]
    pub const fn allocated(&self) -> u64 {
        self.allocated
    }

    /// Records one allocation of `bytes`, to be called before making it. A refused charge is not recorded.
    ///
    /// # Errors
    ///
    /// [`Error::Limit`] naming `max_alloc` if `bytes` is too large by itself, or `max_total_alloc` if the sum
    /// would be.
    pub fn charge(&mut self, bytes: u64) -> Result<()> {
        within("max_alloc", bytes, self.limits.max_alloc)?;
        let sum = self.allocated.saturating_add(bytes);
        within("max_total_alloc", sum, self.limits.max_total_alloc)?;
        self.allocated = sum;
        Ok(())
    }

    /// Records one allocation of `count` values of `T`, without making it.
    ///
    /// # Errors
    ///
    /// As [`Budget::charge`].
    pub fn charge_items<T>(&mut self, count: u64) -> Result<()> {
        self.charge(count.saturating_mul(size_of::<T>() as u64))
    }

    /// An empty vector with room for `count` values, charged before it is allocated. `max_count` is not
    /// applied here, because a byte buffer is not a collection of elements.
    ///
    /// # Errors
    ///
    /// As [`Budget::charge`], or [`Error::Invalid`] if the allocator cannot provide the room.
    pub fn vec<T>(&mut self, count: u64) -> Result<Vec<T>> {
        self.charge_items::<T>(count)?;
        let mut out = Vec::new();
        usize::try_from(count)
            .ok()
            .and_then(|count| out.try_reserve_exact(count).ok())
            .ok_or(Error::Invalid {
                field: "allocation",
                offset: 0,
                reason: "not enough memory",
            })?;
        Ok(out)
    }

    /// Runs `read` one level of nesting deeper. The level is left when `read` returns, with or without an error.
    ///
    /// # Errors
    ///
    /// [`Error::Limit`] naming `max_depth`, without calling `read`, or whatever `read` returns.
    pub fn nested<T, E: From<Error>>(
        &mut self,
        read: impl FnOnce(&mut Self) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        within(
            "max_depth",
            u64::from(self.depth) + 1,
            u64::from(self.limits.max_depth),
        )?;
        self.depth += 1;
        let out = read(self);
        self.depth -= 1;
        out
    }
}

pub(crate) fn within(limit: &'static str, value: u64, max: u64) -> Result<()> {
    if value > max {
        return Err(Error::Limit { limit, value, max });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::{Container, Section};

    fn over(limit: &'static str, value: u64, max: u64) -> Error {
        Error::Limit { limit, value, max }
    }

    #[test]
    fn single_and_total_allocation() {
        let limits = Limits {
            max_alloc: 10,
            max_total_alloc: 25,
            ..Limits::default()
        };
        let mut budget = Budget::new(&limits);
        assert_eq!(budget.charge(11), Err(over("max_alloc", 11, 10)));
        assert_eq!(budget.charge(10), Ok(()));
        assert_eq!(budget.charge(10), Ok(()));
        assert_eq!(budget.charge(6), Err(over("max_total_alloc", 26, 25)));
        // The refusals were not recorded.
        assert_eq!(budget.allocated(), 20);
        assert_eq!(budget.charge(5), Ok(()));
        assert_eq!(budget.allocated(), 25);
    }

    #[test]
    fn vec_is_charged_and_a_huge_count_is_refused() {
        let mut budget = Budget::new(&Limits::default());
        assert!(budget.vec::<u64>(4).unwrap().capacity() >= 4);
        assert_eq!(budget.allocated(), 32);
        assert!(matches!(
            budget.vec::<u64>(u64::MAX),
            Err(Error::Limit {
                limit: "max_alloc",
                ..
            })
        ));

        let unlimited = Limits {
            max_alloc: u64::MAX,
            max_total_alloc: u64::MAX,
            ..Limits::default()
        };
        assert!(matches!(
            Budget::new(&unlimited).vec::<u64>(u64::MAX),
            Err(Error::Invalid {
                field: "allocation",
                ..
            })
        ));
    }

    #[test]
    fn depth_is_bounded_and_given_back() {
        fn descend(budget: &mut Budget, levels: u32) -> Result<()> {
            if levels == 0 {
                return Ok(());
            }
            budget.nested(|budget| descend(budget, levels - 1))
        }
        let limits = Limits {
            max_depth: 3,
            ..Limits::default()
        };
        let mut budget = Budget::new(&limits);
        assert_eq!(descend(&mut budget, 3), Ok(()));
        assert_eq!(descend(&mut budget, 4), Err(over("max_depth", 4, 3)));
        // Every level was left, on the error path too.
        assert_eq!(descend(&mut budget, 3), Ok(()));
    }

    #[test]
    fn container_refuses_over_total_allocation_and_depth() {
        let container = Container {
            minor: 0,
            sections: vec![Section::new(1, true, b"a"), Section::new(3, true, b"b")],
        };
        let base = Limits::default();
        let bytes = container.to_bytes(&base).unwrap();
        // Each of the directory's vectors fits alone; their sum does not.
        let largest = 2 * size_of::<Section<'_>>() as u64;
        for (name, limits) in [
            (
                "max_total_alloc",
                Limits {
                    max_alloc: largest,
                    max_total_alloc: largest,
                    ..base
                },
            ),
            (
                "max_depth",
                Limits {
                    max_depth: 0,
                    ..base
                },
            ),
        ] {
            for error in [
                Container::parse(&bytes, &limits).unwrap_err(),
                container.to_bytes(&limits).unwrap_err(),
            ] {
                assert!(
                    matches!(error, Error::Limit { limit, .. } if limit == name),
                    "{name}: {error}"
                );
            }
        }
    }
}
