//! x64 `WHV_VIRTUAL_PROCESSOR_STATE_TYPE` values and the size rules of get and set.
//!
//! `docs/notes-whp-state.md` section 2.2 (anchor tag L). No page states a blob's size or
//! layout: a size is learned from a get and repeated to a set. What is decoded anyway, and on what inference, is
//! in [`crate::blobs`].

use machinekit_core::{Error, Limits, Result};

/// A category of virtual processor state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StateType {
    /// `SynicMessagePage`.
    SynicMessagePage,
    /// `SynicEventFlagPage`.
    SynicEventFlagPage,
    /// `SynicTimerState`.
    SynicTimerState,
    /// `InterruptControllerState2`: local APIC state.
    InterruptControllerState2,
    /// `XsaveState`.
    XsaveState,
    /// `NestedState`.
    NestedState,
}

impl StateType {
    /// Every x64 state type, in code order.
    pub const ALL: [Self; 6] = [
        Self::SynicMessagePage,
        Self::SynicEventFlagPage,
        Self::SynicTimerState,
        Self::InterruptControllerState2,
        Self::XsaveState,
        Self::NestedState,
    ];

    /// The enumerator value.
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::SynicMessagePage => 0x0000,
            Self::SynicEventFlagPage => 0x0001,
            Self::SynicTimerState => 0x0002,
            Self::InterruptControllerState2 => 0x1000,
            Self::XsaveState => 0x1001,
            Self::NestedState => 0x1002,
        }
    }

    /// The type for a code. The pages give `E_INVALIDARG` for any other value.
    #[must_use]
    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.code() == code)
    }

    /// The enumerator name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SynicMessagePage => "WHvVirtualProcessorStateTypeSynicMessagePage",
            Self::SynicEventFlagPage => "WHvVirtualProcessorStateTypeSynicEventFlagPage",
            Self::SynicTimerState => "WHvVirtualProcessorStateTypeSynicTimerState",
            Self::InterruptControllerState2 => {
                "WHvVirtualProcessorStateTypeInterruptControllerState2"
            }
            Self::XsaveState => "WHvVirtualProcessorStateTypeXsaveState",
            Self::NestedState => "WHvVirtualProcessorStateTypeNestedState",
        }
    }

    /// A size the TLFS implies but no WHP page states. Advisory only: nothing enforces it.
    #[must_use]
    pub const fn tlfs_implied_size(self) -> Option<u32> {
        match self {
            Self::SynicMessagePage | Self::SynicEventFlagPage => Some(4096),
            _ => None,
        }
    }

    /// Whether the partition needs local APIC emulation for this state.
    #[must_use]
    pub const fn needs_local_apic_emulation(self) -> bool {
        matches!(self, Self::InterruptControllerState2)
    }
}

/// What `WHvGetVirtualProcessorState` reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GetOutcome {
    /// `S_OK` with `BytesWritten`.
    Written(u32),
    /// `WHV_E_INSUFFICIENT_BUFFER`; `BytesWritten` holds the size needed.
    InsufficientBuffer(u32),
}

/// What the caller does after a get.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GetStep {
    /// Call again with a buffer of this many bytes.
    Retry(u32),
    /// The first this many bytes of the buffer are the state.
    Done(u32),
}

/// Applies the size-discovery rule to the result of a get made with `offered` bytes.
///
/// # Errors
///
/// [`Error::Limit`] if the size needed is over `limits.max_alloc`. [`Error::Invalid`] if the
/// report contradicts the buffer offered, which would otherwise overrun or loop.
pub fn after_get(offered: u32, outcome: GetOutcome, limits: &Limits) -> Result<GetStep> {
    let invalid = |reason| {
        Err(Error::Invalid {
            field: "BytesWritten",
            offset: 0,
            reason,
        })
    };
    match outcome {
        GetOutcome::Written(n) if n > offered => invalid("more bytes written than offered"),
        GetOutcome::Written(n) => Ok(GetStep::Done(n)),
        GetOutcome::InsufficientBuffer(need) if need <= offered => {
            invalid("size needed is not larger than the buffer offered")
        }
        GetOutcome::InsufficientBuffer(need) if u64::from(need) > limits.max_alloc => {
            Err(Error::Limit {
                limit: "max_alloc",
                value: u64::from(need),
                max: limits.max_alloc,
            })
        }
        GetOutcome::InsufficientBuffer(need) => Ok(GetStep::Retry(need)),
    }
}

/// Checks the set rule: the buffer must be exactly the size of the state.
///
/// `state_size` is what the destination reported through the get protocol, since set has no
/// size query of its own.
///
/// # Errors
///
/// [`Error::Invalid`] on any difference.
pub fn check_set_size(state_size: u32, blob_len: usize) -> Result<()> {
    if u32::try_from(blob_len) == Ok(state_size) {
        Ok(())
    } else {
        Err(Error::Invalid {
            field: "BufferSizeInBytes",
            offset: 0,
            reason: "does not match the size of the state",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_the_note() {
        let codes: Vec<u32> = StateType::ALL.iter().map(|t| t.code()).collect();
        assert_eq!(codes, [0, 1, 2, 0x1000, 0x1001, 0x1002]);
        for t in StateType::ALL {
            assert_eq!(StateType::from_code(t.code()), Some(t));
            assert!(t.name().starts_with("WHvVirtualProcessorStateType"));
        }
        assert_eq!(StateType::from_code(3), None);
        assert_eq!(StateType::from_code(0x8000_0002), None);
    }

    #[test]
    fn size_is_discovered_then_used() {
        let limits = Limits::default();
        let first = after_get(0, GetOutcome::InsufficientBuffer(1024), &limits);
        assert_eq!(first, Ok(GetStep::Retry(1024)));
        let second = after_get(1024, GetOutcome::Written(1000), &limits);
        assert_eq!(second, Ok(GetStep::Done(1000)));
    }

    #[test]
    fn hostile_sizes_are_refused() {
        let limits = Limits {
            max_alloc: 100,
            ..Limits::default()
        };
        assert_eq!(
            after_get(0, GetOutcome::InsufficientBuffer(100), &limits),
            Ok(GetStep::Retry(100))
        );
        assert!(matches!(
            after_get(0, GetOutcome::InsufficientBuffer(101), &limits),
            Err(Error::Limit { .. })
        ));
        for (offered, outcome) in [
            (64, GetOutcome::InsufficientBuffer(64)),
            (0, GetOutcome::InsufficientBuffer(0)),
            (64, GetOutcome::Written(65)),
        ] {
            assert!(matches!(
                after_get(offered, outcome, &limits),
                Err(Error::Invalid { .. })
            ));
        }
    }

    #[test]
    fn set_needs_the_exact_size() {
        assert_eq!(check_set_size(8, 8), Ok(()));
        assert!(check_set_size(8, 7).is_err());
        assert!(check_set_size(8, 9).is_err());
    }

    #[test]
    fn only_the_apic_state_needs_emulation_and_only_synic_pages_have_an_implied_size() {
        for t in StateType::ALL {
            assert_eq!(
                t.needs_local_apic_emulation(),
                t == StateType::InterruptControllerState2
            );
            assert_eq!(t.tlfs_implied_size().is_some(), t.code() < 2);
        }
    }
}
