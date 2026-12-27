//! Pure model of Windows Hypervisor Platform (WHP) partition state.
//!
//! No WHP call is made and there is no `windows` dependency. Facts come from
//! `docs/notes-whp-state.md`, read from local copies of Microsoft Learn pages (anchor tag L), and, where a module
//! cites `msdocs:`, from the same pages and the TLFS as served by `primarysource`.
//! The WHP pages give no layout for any state blob; [`blobs`] applies the layouts published elsewhere to the three
//! blobs that have one, and says that the correspondence is inferred.

pub mod blobs;
pub mod migration_fsm;
pub mod plan;
pub mod props;
pub mod regmap;
pub mod regnames;
pub mod statetypes;
