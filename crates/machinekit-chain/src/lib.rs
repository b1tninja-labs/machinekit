//! The checkpoint tree of a virtual machine, built from an export the caller supplies.
//!
//! Nothing here queries a host, opens a file or follows a path. See [`tree`] for the accepted JSON shape.

mod json;
pub mod tree;
