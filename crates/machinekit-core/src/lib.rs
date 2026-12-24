//! Limits, errors and a bounded byte cursor shared by every machinekit crate.

mod cursor;
mod limits;

pub mod container;

pub use cursor::Cursor;
pub use limits::{Budget, Error, Limits, Result};
