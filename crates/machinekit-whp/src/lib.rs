//! Pure model of Windows Hypervisor Platform (WHP) partition state.
//!
//! No WHP call is made and there is no `windows` dependency. Facts come from
//! `docs/notes-whp-state.md`, read from local copies of Microsoft Learn pages (anchor tag L).
//! No state blob layout is defined here, because the pages give none.

pub mod migration_fsm;
pub mod regnames;
pub mod statetypes;
