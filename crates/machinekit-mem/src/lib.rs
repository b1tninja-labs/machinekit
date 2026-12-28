//! Guest-physical memory and guest-virtual translation. Pure: bytes in, typed values out.

mod elf;
mod flat;
mod memory;
mod sparse;
mod translate;

pub use elf::{ElfCoreMemory, ElfCoreSource, ElfSourceError, ReadAt};
pub use flat::FlatMemory;
pub use memory::{GuestMemory, Hole};
pub use sparse::SparseMemory;
pub use translate::{
    Access, FaultReason, Level, Mapping, PageFault, Paging, PagingMode, Step, TranslateError,
    Vendor, translate, translate_traced,
};
