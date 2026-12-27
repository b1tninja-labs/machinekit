//! Codecs for the x64 state blobs whose content has a published layout. The others stay bytes.
//!
//! | State type | Decoded as | Layout | That the WHP blob has that layout |
//! |---|---|---|---|
//! | `SynicMessagePage` | [`MessagePage`], 4096 bytes | `msdocs:tlfs-inter-partition-communication` §sim-page, `msdocs:tlfs-datatypes-hv_message` | **inferred** |
//! | `SynicEventFlagPage` | [`EventFlagPage`], 4096 bytes | the same page §sief-page, `msdocs:tlfs-datatypes-hv_synic_event_flags` | **inferred** |
//! | `XsaveState` | [`XsaveState`], header checked; components need CPUID | `sdm` §vol1.13.4 to §vol1.13.4.3 | **inferred**, and which of the two formats is not stated |
//! | `SynicTimerState` | bytes | none published for the WHP blob | |
//! | `InterruptControllerState2` | bytes | none published for the WHP blob | |
//! | `NestedState` | bytes | none published for the WHP blob | |
//!
//! `msdocs:whp-whvgetvirtualprocessorstate` names what each blob holds and gives no layout for any of them. A blob
//! that does not have the inferred layout is refused, never adjusted; the caller still holds its bytes.
//!
//! [`StateBlob::encode`] of a decoded blob returns the bytes that were given, unmodelled ones included.

use machinekit_core::{Error, Limits, Result};
use machinekit_model::synic::{EventFlagPage, MessagePage, PAGE_LEN};
use machinekit_model::xsave::{EXTENDED_OFFSET, XsaveArea, XsaveCpuid, XsaveHeader};

use crate::statetypes::StateType;

/// The `XsaveState` blob read as an XSAVE area. That it is one is inferred.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XsaveState {
    header: XsaveHeader,
    bytes: Vec<u8>,
}

impl XsaveState {
    /// The XSAVE header; [`XsaveHeader::format`] says whether the area is standard or compacted.
    #[must_use]
    pub fn header(&self) -> XsaveHeader {
        self.header
    }

    /// The whole blob, unchanged.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Checks the extended region against the CPUID data of the processor that wrote it.
    ///
    /// # Errors
    ///
    /// As [`XsaveArea::parse`].
    pub fn area(&self, cpuid: &XsaveCpuid, limits: &Limits) -> Result<XsaveArea> {
        XsaveArea::parse(&self.bytes, cpuid, limits)
    }
}

/// One state blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateBlob {
    /// `SynicMessagePage`.
    MessagePage(MessagePage),
    /// `SynicEventFlagPage`.
    EventFlagPage(EventFlagPage),
    /// `XsaveState`.
    Xsave(XsaveState),
    /// A state type with no published layout.
    Opaque {
        /// The state type.
        kind: StateType,
        /// Its bytes, of any length.
        bytes: Vec<u8>,
    },
}

/// Refuses a size by the state type's name.
fn check_size(kind: StateType, bytes: &[u8], min: usize, exact: bool) -> Result<()> {
    if bytes.len() < min {
        return Err(Error::Truncated {
            field: kind.name(),
            offset: 0,
            need: min as u64,
            have: bytes.len() as u64,
        });
    }
    if exact && bytes.len() > min {
        return Err(Error::Invalid {
            field: kind.name(),
            offset: min as u64,
            reason: "longer than the state",
        });
    }
    Ok(())
}

fn copy(bytes: &[u8], limits: &Limits) -> Result<Vec<u8>> {
    machinekit_core::Budget::new(limits)
        .vec::<u8>(bytes.len() as u64)
        .map(|mut out| {
            out.extend_from_slice(bytes);
            out
        })
}

impl StateBlob {
    /// Decodes the blob that `WHvGetVirtualProcessorState` returned for `kind`.
    ///
    /// # Errors
    ///
    /// [`Error::Truncated`] or [`Error::Invalid`] naming the state type for a wrong size: a page is exactly 4096
    /// bytes and an XSAVE area at least 576. [`Error::Invalid`] also for a message slot or an XSAVE header that the
    /// layout does not allow. [`Error::Limit`] for `max_input` or an allocation.
    pub fn decode(kind: StateType, bytes: &[u8], limits: &Limits) -> Result<Self> {
        let len = bytes.len() as u64;
        if len > limits.max_input {
            return Err(Error::Limit {
                limit: "max_input",
                value: len,
                max: limits.max_input,
            });
        }
        match kind {
            StateType::SynicMessagePage => {
                check_size(kind, bytes, PAGE_LEN, true)?;
                MessagePage::from_bytes(bytes, limits).map(Self::MessagePage)
            }
            StateType::SynicEventFlagPage => {
                check_size(kind, bytes, PAGE_LEN, true)?;
                EventFlagPage::from_bytes(bytes, limits).map(Self::EventFlagPage)
            }
            StateType::XsaveState => {
                check_size(kind, bytes, EXTENDED_OFFSET, false)?;
                Ok(Self::Xsave(XsaveState {
                    header: XsaveHeader::parse(bytes)?,
                    bytes: copy(bytes, limits)?,
                }))
            }
            StateType::SynicTimerState
            | StateType::InterruptControllerState2
            | StateType::NestedState => Ok(Self::Opaque {
                kind,
                bytes: copy(bytes, limits)?,
            }),
        }
    }

    /// The state type to set.
    #[must_use]
    pub fn kind(&self) -> StateType {
        match self {
            Self::MessagePage(_) => StateType::SynicMessagePage,
            Self::EventFlagPage(_) => StateType::SynicEventFlagPage,
            Self::Xsave(_) => StateType::XsaveState,
            Self::Opaque { kind, .. } => *kind,
        }
    }

    /// The buffer to give `WHvSetVirtualProcessorState`.
    #[must_use]
    pub fn encode(&self) -> &[u8] {
        match self {
            Self::MessagePage(page) => page.as_bytes(),
            Self::EventFlagPage(page) => page.as_bytes(),
            Self::Xsave(state) => state.as_bytes(),
            Self::Opaque { bytes, .. } => bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes that are different everywhere, unmodelled ones included.
    fn pattern(len: usize) -> Vec<u8> {
        (0..=250u8).cycle().take(len).collect()
    }

    fn valid(kind: StateType) -> Vec<u8> {
        let mut bytes = pattern(PAGE_LEN);
        match kind {
            StateType::SynicMessagePage => {
                for slot in 0..16 {
                    bytes[slot * 256 + 4] = 240;
                }
            }
            StateType::XsaveState => {
                bytes[512..576].fill(0);
                bytes[512] = 7;
            }
            _ => {}
        }
        bytes
    }

    #[test]
    fn every_state_type_encodes_back_byte_for_byte() {
        let limits = Limits::default();
        for kind in StateType::ALL {
            let bytes = valid(kind);
            let blob = StateBlob::decode(kind, &bytes, &limits).unwrap();
            assert_eq!(blob.kind(), kind);
            assert_eq!(blob.encode(), bytes, "{kind:?}");
            let opaque = matches!(blob, StateBlob::Opaque { .. });
            assert_eq!(
                opaque,
                matches!(
                    kind,
                    StateType::SynicTimerState
                        | StateType::InterruptControllerState2
                        | StateType::NestedState
                )
            );
        }
    }

    #[test]
    fn a_wrong_size_is_refused_by_name() {
        let limits = Limits::default();
        let pages = [StateType::SynicMessagePage, StateType::SynicEventFlagPage];
        for kind in pages {
            for len in [0, PAGE_LEN - 1, PAGE_LEN + 1] {
                let got = StateBlob::decode(kind, &vec![0; len], &limits);
                assert!(
                    matches!(got, Err(Error::Truncated { field, .. } | Error::Invalid { field, .. })
                        if field == kind.name()),
                    "{kind:?} {len}: {got:?}"
                );
            }
        }
        let got = StateBlob::decode(StateType::XsaveState, &[0; 575], &limits);
        assert!(
            matches!(got, Err(Error::Truncated { field, need: 576, have: 575, .. })
                if field == StateType::XsaveState.name()),
            "{got:?}"
        );
        assert!(StateBlob::decode(StateType::XsaveState, &[0; 576], &limits).is_ok());
    }

    #[test]
    fn the_xsave_format_is_read_and_a_bad_header_refused() {
        let limits = Limits::default();
        let mut bytes = vec![0; 576];
        bytes[512] = 3;
        bytes[520] = 3;
        bytes[527] = 0x80;
        let Ok(StateBlob::Xsave(state)) = StateBlob::decode(StateType::XsaveState, &bytes, &limits)
        else {
            panic!("compacted area refused");
        };
        assert_eq!(
            state.header().format(),
            machinekit_model::xsave::Format::Compacted
        );
        let none = XsaveCpuid::from_subleaves([]).unwrap();
        assert!(state.area(&none, &limits).is_ok());
        bytes[527] = 0;
        assert!(StateBlob::decode(StateType::XsaveState, &bytes, &limits).is_err());
    }
}
