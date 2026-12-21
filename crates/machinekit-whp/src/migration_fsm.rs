//! The WHP partition migration group as a state machine over both partitions.
//!
//! Source `Start`, destination `Accept`, source `Complete`, destination `WHvSetupPartition`
//! (`docs/notes-whp-state.md` section 3.3, anchor tag L). An error code is returned only where
//! a page gives one; every other refused call is [`Refusal::NotStated`]. A refused call changes
//! nothing.

/// An error code a page gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// `E_INVALIDARG`.
    InvalidArg,
    /// `HRESULT_FROM_WIN32(ERROR_INVALID_DATA)`.
    InvalidData,
    /// `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)`.
    NotSupported,
    /// `HRESULT_FROM_WIN32(ERROR_INVALID_STATE)`.
    InvalidState,
}

/// Why a call is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The page gives this code.
    Documented(ErrorCode),
    /// The call is out of sequence or prohibited and no page says what it returns.
    NotStated,
}

/// The source partition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Not migrating.
    Normal,
    /// Between `Start` and `Complete`.
    Migrating,
    /// After `Complete`: only delete is permitted.
    Completed,
    /// Deleted.
    Deleted,
}

/// The destination partition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    /// Not yet created by `Accept`.
    Absent,
    /// Created by `Accept`: only setup and delete are permitted.
    Accepted,
    /// Set up; the migration is finished.
    SetUp,
    /// Deleted.
    Deleted,
}

/// What is wrong with the data and handles `Accept` receives, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Payload {
    /// Nothing.
    Good,
    /// The serialized partition cannot be parsed.
    Unparsable,
    /// Transferred handles are missing or invalid.
    BadHandles,
    /// The migration version is not supported.
    UnsupportedVersion,
}

/// Whether a partition operation outside the migration group is permitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    /// Permitted as far as migration is concerned.
    Allowed,
    /// Prohibited by the migration state.
    Blocked,
    /// Operations that would invalidate the serialized state are blocked; no page lists them.
    DependsOnOperation,
}

/// One migration between two partition objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migration {
    source: Source,
    destination: Destination,
    /// The migration handle is open and `Accept` has not consumed it.
    pending: bool,
    /// `Complete` succeeded; deleting the source afterwards does not undo it.
    completed: bool,
}

const INVALID_STATE: Refusal = Refusal::Documented(ErrorCode::InvalidState);

impl Default for Migration {
    fn default() -> Self {
        Self::new()
    }
}

impl Migration {
    /// A set-up source partition and no destination.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            source: Source::Normal,
            destination: Destination::Absent,
            pending: false,
            completed: false,
        }
    }

    /// The source partition's state.
    #[must_use]
    pub const fn source(&self) -> Source {
        self.source
    }

    /// The destination partition's state.
    #[must_use]
    pub const fn destination(&self) -> Destination {
        self.destination
    }

    /// `WHvStartPartitionMigration` on the source.
    ///
    /// # Errors
    ///
    /// `ERROR_INVALID_STATE` if the partition is already involved in a migration. After
    /// `Complete` or delete no code is stated.
    pub fn start(&mut self) -> Result<(), Refusal> {
        match self.source {
            Source::Normal if self.destination == Destination::Absent => {
                self.source = Source::Migrating;
                self.pending = true;
                Ok(())
            }
            Source::Migrating => Err(INVALID_STATE),
            _ => Err(Refusal::NotStated),
        }
    }

    /// `WHvAcceptPartitionMigration` on the destination.
    ///
    /// # Errors
    ///
    /// The documented code for a bad `payload`. With no pending migration no code is stated.
    pub fn accept(&mut self, payload: Payload) -> Result<(), Refusal> {
        if !self.pending {
            return Err(Refusal::NotStated);
        }
        let code = match payload {
            Payload::Good => {
                self.pending = false;
                self.destination = Destination::Accepted;
                return Ok(());
            }
            Payload::Unparsable => ErrorCode::InvalidArg,
            Payload::BadHandles => ErrorCode::InvalidData,
            Payload::UnsupportedVersion => ErrorCode::NotSupported,
        };
        Err(Refusal::Documented(code))
    }

    /// `WHvCompletePartitionMigration` on the source.
    ///
    /// # Errors
    ///
    /// `ERROR_INVALID_STATE` if the source is not migrating, or if a virtual PCI device still
    /// has MMIO mapped. Completing before `Accept` is out of sequence with no stated code.
    pub fn complete(&mut self, vpci_mmio_mapped: bool) -> Result<(), Refusal> {
        if self.source != Source::Migrating || vpci_mmio_mapped {
            return Err(INVALID_STATE);
        }
        if self.destination != Destination::Accepted {
            return Err(Refusal::NotStated);
        }
        self.source = Source::Completed;
        self.completed = true;
        Ok(())
    }

    /// `WHvCancelPartitionMigration` on the source. An accepted destination is left as it is.
    ///
    /// # Errors
    ///
    /// `ERROR_INVALID_STATE` if the source is not migrating.
    pub fn cancel(&mut self) -> Result<(), Refusal> {
        if self.source != Source::Migrating {
            return Err(INVALID_STATE);
        }
        self.source = Source::Normal;
        self.pending = false;
        Ok(())
    }

    /// `WHvSetupPartition` on the destination, the last step.
    ///
    /// # Errors
    ///
    /// `ERROR_INVALID_STATE` before the source completes. With no accepted partition, or after
    /// setup, no code is stated.
    pub fn setup(&mut self) -> Result<(), Refusal> {
        if self.destination != Destination::Accepted {
            return Err(Refusal::NotStated);
        }
        if !self.completed {
            return Err(INVALID_STATE);
        }
        self.destination = Destination::SetUp;
        Ok(())
    }

    /// `WHvDeletePartition` on the source. Cancels a migration in progress.
    ///
    /// # Errors
    ///
    /// No code is stated for deleting a deleted partition.
    pub fn delete_source(&mut self) -> Result<(), Refusal> {
        if self.source == Source::Deleted {
            return Err(Refusal::NotStated);
        }
        self.pending = false;
        self.source = Source::Deleted;
        Ok(())
    }

    /// `WHvDeletePartition` on the destination. No page says what this does to the source.
    ///
    /// # Errors
    ///
    /// No code is stated when there is no destination partition.
    pub fn delete_destination(&mut self) -> Result<(), Refusal> {
        match self.destination {
            Destination::Accepted | Destination::SetUp => {
                self.destination = Destination::Deleted;
                Ok(())
            }
            Destination::Absent | Destination::Deleted => Err(Refusal::NotStated),
        }
    }

    /// Whether the source permits an operation other than complete, cancel and delete.
    #[must_use]
    pub const fn source_other(&self) -> Permission {
        match self.source {
            Source::Normal => Permission::Allowed,
            Source::Migrating => Permission::DependsOnOperation,
            Source::Completed | Source::Deleted => Permission::Blocked,
        }
    }

    /// Whether the destination permits an operation other than setup and delete.
    #[must_use]
    pub const fn destination_other(&self) -> Permission {
        match self.destination {
            Destination::SetUp => Permission::Allowed,
            Destination::Absent | Destination::Accepted | Destination::Deleted => {
                Permission::Blocked
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAD_STATE: Result<(), Refusal> = Err(INVALID_STATE);
    const NOT_STATED: Result<(), Refusal> = Err(Refusal::NotStated);

    fn accepted() -> Migration {
        let mut m = Migration::new();
        m.start().unwrap();
        m.accept(Payload::Good).unwrap();
        m
    }

    /// A refused call returns `expected` and leaves the state alone.
    fn refused(
        m: &mut Migration,
        call: impl FnOnce(&mut Migration) -> Result<(), Refusal>,
        expected: Result<(), Refusal>,
    ) {
        let before = *m;
        assert_eq!(call(m), expected);
        assert_eq!(*m, before);
    }

    #[test]
    fn the_documented_sequence() {
        let mut m = Migration::new();
        assert_eq!(m.source_other(), Permission::Allowed);
        assert_eq!(m.start(), Ok(()));
        assert_eq!(m.source_other(), Permission::DependsOnOperation);
        refused(&mut m, Migration::start, BAD_STATE);
        refused(&mut m, |m| m.complete(false), NOT_STATED);
        assert_eq!(m.accept(Payload::Good), Ok(()));
        assert_eq!(m.destination_other(), Permission::Blocked);
        refused(&mut m, Migration::setup, BAD_STATE);
        refused(&mut m, |m| m.complete(true), BAD_STATE);
        assert_eq!(m.complete(false), Ok(()));
        assert_eq!(m.source_other(), Permission::Blocked);
        refused(&mut m, Migration::cancel, BAD_STATE);
        refused(&mut m, |m| m.complete(false), BAD_STATE);
        refused(&mut m, Migration::start, NOT_STATED);
        assert_eq!(m.setup(), Ok(()));
        assert_eq!(m.destination(), Destination::SetUp);
        assert_eq!(m.destination_other(), Permission::Allowed);
        refused(&mut m, Migration::setup, NOT_STATED);
    }

    #[test]
    fn accept_errors() {
        let mut m = Migration::new();
        refused(&mut m, |m| m.accept(Payload::Good), NOT_STATED);
        m.start().unwrap();
        for (payload, code) in [
            (Payload::Unparsable, ErrorCode::InvalidArg),
            (Payload::BadHandles, ErrorCode::InvalidData),
            (Payload::UnsupportedVersion, ErrorCode::NotSupported),
        ] {
            refused(
                &mut m,
                |m| m.accept(payload),
                Err(Refusal::Documented(code)),
            );
        }
        m.accept(Payload::Good).unwrap();
        refused(&mut m, |m| m.accept(Payload::Good), NOT_STATED);
    }

    #[test]
    fn nothing_to_cancel_or_complete_before_start() {
        let mut m = Migration::new();
        refused(&mut m, Migration::cancel, BAD_STATE);
        refused(&mut m, |m| m.complete(false), BAD_STATE);
        refused(&mut m, Migration::setup, NOT_STATED);
        refused(&mut m, Migration::delete_destination, NOT_STATED);
    }

    #[test]
    fn cancel_before_and_after_accept() {
        let mut m = Migration::new();
        m.start().unwrap();
        assert_eq!(m.cancel(), Ok(()));
        assert_eq!(m.source(), Source::Normal);
        refused(&mut m, |m| m.accept(Payload::Good), NOT_STATED);
        assert_eq!(m.start(), Ok(()), "a cancelled source can start again");

        let mut m = accepted();
        assert_eq!(m.cancel(), Ok(()));
        assert_eq!(m.source_other(), Permission::Allowed);
        refused(&mut m, Migration::setup, BAD_STATE);
    }

    #[test]
    fn deleting_the_source_cancels_only_before_complete() {
        let mut m = accepted();
        assert_eq!(m.delete_source(), Ok(()));
        refused(&mut m, Migration::setup, BAD_STATE);
        refused(&mut m, Migration::delete_source, NOT_STATED);

        let mut m = accepted();
        m.complete(false).unwrap();
        assert_eq!(m.delete_source(), Ok(()));
        assert_eq!(m.setup(), Ok(()));
    }

    #[test]
    fn a_deleted_destination_stays_deleted() {
        let mut m = accepted();
        assert_eq!(m.delete_destination(), Ok(()));
        assert_eq!(m.source(), Source::Migrating);
        refused(&mut m, Migration::setup, NOT_STATED);
        refused(&mut m, |m| m.complete(false), NOT_STATED);
    }
}
