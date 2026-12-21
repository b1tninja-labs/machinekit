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
    /// Deepest nesting.
    pub max_depth: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input: 1 << 36,
            max_count: 1 << 20,
            max_alloc: 1 << 28,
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
