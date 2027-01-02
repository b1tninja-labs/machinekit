//! The checkpoint tree of a virtual machine, built from an export the caller supplies.
//!
//! Nothing here queries a host, opens a file or follows a path. See [`tree`] for the accepted JSON shape.
//!
//! With the `vhdx` feature, `vhdx` checks a differencing-disk chain over files the caller supplies.

mod json;
pub mod tree;
#[cfg(feature = "vhdx")]
pub mod vhdx;
