//! Partition properties: captured from their buffers, and checked against a target host.
//!
//! Sources: property codes, `WHV_PARTITION_PROPERTY` and `WHV_X64_CPUID_RESULT`:
//! `msdocs:whp-whvpartitionpropertydatatypes`; what may change after setup: `msdocs:whp-whvsetpartitionproperty`
//! and `msdocs:whp-whvsetuppartition`; capabilities: `msdocs:whp-whvgetcapability`. The layouts of the two
//! feature-bank structures are from `WinHvPlatformDefs.h` (SDK 10.0.26100.0). No `WHv` call is made: the caller
//! supplies each buffer as `WHvGetPartitionProperty` wrote it.
//!
//! Processor count: no page read states a minimum, a maximum or that it is required, so refusing zero or an
//! absent count, and the caller's maximum, are this project's choices.

use machinekit_core::{Budget, Error, Limits, Result};
use std::collections::BTreeSet;

/// Property codes this module decodes, and the ones settable after setup.
pub mod code {
    /// `ExtendedVmExits`.
    pub const EXTENDED_VM_EXITS: u32 = 0x0000_0001;
    /// `ExceptionExitBitmap`.
    pub const EXCEPTION_EXIT_BITMAP: u32 = 0x0000_0002;
    /// `X64MsrExitBitmap`.
    pub const X64_MSR_EXIT_BITMAP: u32 = 0x0000_0005;
    /// `CpuidExitList`.
    pub const CPUID_EXIT_LIST: u32 = 0x0000_1003;
    /// `CpuidResultList`.
    pub const CPUID_RESULT_LIST: u32 = 0x0000_1004;
    /// `LocalApicEmulationMode`.
    pub const LOCAL_APIC_EMULATION_MODE: u32 = 0x0000_1005;
    /// `ProcessorXsaveFeatures`.
    pub const PROCESSOR_XSAVE_FEATURES: u32 = 0x0000_1006;
    /// `ProcessorFeaturesBanks`.
    pub const PROCESSOR_FEATURES_BANKS: u32 = 0x0000_100A;
    /// `ReferenceTime`. The pages give it no semantics.
    pub const REFERENCE_TIME: u32 = 0x0000_100B;
    /// `SyntheticProcessorFeaturesBanks`.
    pub const SYNTHETIC_FEATURES_BANKS: u32 = 0x0000_100C;
    /// `ProcessorCount`.
    pub const PROCESSOR_COUNT: u32 = 0x0000_1FFF;
}

/// Whether the pages list a property as modifiable after `WHvSetupPartition` (from build 19H2).
#[must_use]
pub const fn settable_after_setup(property: u32) -> bool {
    matches!(
        property,
        code::EXTENDED_VM_EXITS
            | code::EXCEPTION_EXIT_BITMAP
            | code::X64_MSR_EXIT_BITMAP
            | code::CPUID_EXIT_LIST
    )
}

/// `WHV_X64_LOCAL_APIC_EMULATION_MODE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApicMode {
    /// No local APIC emulation.
    None,
    /// xAPIC.
    XApic,
    /// x2APIC.
    X2Apic,
}

/// One `WHV_X64_CPUID_RESULT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub struct CpuidResult {
    pub function: u32,
    pub reserved: [u32; 3],
    pub eax: u32,
    pub ebx: u32,
    pub ecx: u32,
    pub edx: u32,
}

const CPUID_RESULT_LEN: usize = 32;

/// The captured properties of a partition.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartitionProperties {
    /// `ProcessorCount`.
    pub processor_count: Option<u32>,
    /// `ProcessorFeaturesBanks`, one word per bank.
    pub processor_features: Option<Vec<u64>>,
    /// `ProcessorXsaveFeatures`.
    pub xsave_features: Option<u64>,
    /// `SyntheticProcessorFeaturesBanks`, one word per bank.
    pub synthetic_features: Option<Vec<u64>>,
    /// `LocalApicEmulationMode`.
    pub apic_mode: Option<ApicMode>,
    /// `CpuidResultList`.
    pub cpuid_results: Vec<CpuidResult>,
    /// Every other property, code and buffer as captured.
    pub other: Vec<(u32, Vec<u8>)>,
}

fn invalid<T>(field: &'static str, reason: &'static str) -> Result<T> {
    Err(Error::Invalid {
        field,
        offset: 0,
        reason,
    })
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn exact<const N: usize>(field: &'static str, b: &[u8]) -> Result<[u8; N]> {
    b.try_into()
        .or_else(|_| invalid(field, "buffer has the wrong size"))
}

/// `BanksCount u32`, `Reserved0 u32`, then the banks. The C structure may be longer than the count needs.
fn banks(field: &'static str, b: &[u8]) -> Result<Vec<u64>> {
    if b.len() < 8 || (b.len() - 8) % 8 != 0 {
        return invalid(field, "buffer has the wrong size");
    }
    let count = u32_at(b, 0) as usize;
    let words = (b.len() - 8) / 8;
    if count > words {
        return invalid(field, "bank count is larger than the buffer");
    }
    Ok(b[8..]
        .chunks_exact(8)
        .take(count)
        .map(|w| u64::from_le_bytes([w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7]]))
        .collect())
}

#[allow(clippy::cast_possible_truncation)] // a count decoded from a u32
fn bank_buffer(words: &[u64]) -> Vec<u8> {
    let mut out = (words.len() as u32).to_le_bytes().to_vec();
    out.extend([0; 4]);
    out.extend(words.iter().flat_map(|w| w.to_le_bytes()));
    out
}

fn cpuid_list(b: &[u8]) -> Result<Vec<CpuidResult>> {
    if b.len() % CPUID_RESULT_LEN != 0 {
        return invalid("CpuidResultList", "buffer has the wrong size");
    }
    Ok(b.chunks_exact(CPUID_RESULT_LEN)
        .map(|c| CpuidResult {
            function: u32_at(c, 0),
            reserved: [u32_at(c, 4), u32_at(c, 8), u32_at(c, 12)],
            eax: u32_at(c, 16),
            ebx: u32_at(c, 20),
            ecx: u32_at(c, 24),
            edx: u32_at(c, 28),
        })
        .collect())
}

impl PartitionProperties {
    /// Decode captured `(code, buffer)` pairs.
    ///
    /// # Errors
    ///
    /// [`Error::Limit`] if there are more properties, a longer buffer or a larger total than `limits` allows;
    /// [`Error::Invalid`] for a repeated code, a wrong size or an unknown APIC mode.
    pub fn capture(entries: &[(u32, &[u8])], limits: &Limits) -> Result<Self> {
        let over = |limit, value: usize, max: u64| {
            if value as u64 > max {
                Err(Error::Limit {
                    limit,
                    value: value as u64,
                    max,
                })
            } else {
                Ok(())
            }
        };
        over("max_count", entries.len(), limits.max_count)?;
        let mut budget = Budget::new(limits);
        let mut out = Self::default();
        let mut seen = BTreeSet::new();
        for &(property, b) in entries {
            // What is kept is no longer than the buffer, plus its place in a list and in the set of codes.
            budget.charge(b.len() as u64)?;
            budget.charge_items::<(u32, Vec<u8>)>(2)?;
            if !seen.insert(property) {
                return invalid("property code", "appears twice");
            }
            match property {
                code::PROCESSOR_COUNT => {
                    out.processor_count = Some(u32::from_le_bytes(exact("ProcessorCount", b)?));
                }
                code::PROCESSOR_FEATURES_BANKS => {
                    out.processor_features = Some(banks("ProcessorFeaturesBanks", b)?);
                }
                code::PROCESSOR_XSAVE_FEATURES => {
                    out.xsave_features =
                        Some(u64::from_le_bytes(exact("ProcessorXsaveFeatures", b)?));
                }
                code::SYNTHETIC_FEATURES_BANKS => {
                    out.synthetic_features = Some(banks("SyntheticProcessorFeaturesBanks", b)?);
                }
                code::LOCAL_APIC_EMULATION_MODE => {
                    out.apic_mode = Some(
                        match u32::from_le_bytes(exact("LocalApicEmulationMode", b)?) {
                            0 => ApicMode::None,
                            1 => ApicMode::XApic,
                            2 => ApicMode::X2Apic,
                            _ => return invalid("LocalApicEmulationMode", "unknown mode"),
                        },
                    );
                }
                code::CPUID_RESULT_LIST => out.cpuid_results = cpuid_list(b)?,
                _ => out.other.push((property, b.to_vec())),
            }
        }
        Ok(out)
    }

    /// The buffers to set, processor count first. The pages state no order among properties.
    #[must_use]
    pub fn buffers(&self) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        if let Some(n) = self.processor_count {
            out.push((code::PROCESSOR_COUNT, n.to_le_bytes().to_vec()));
        }
        if let Some(words) = &self.processor_features {
            out.push((code::PROCESSOR_FEATURES_BANKS, bank_buffer(words)));
        }
        if let Some(x) = self.xsave_features {
            out.push((code::PROCESSOR_XSAVE_FEATURES, x.to_le_bytes().to_vec()));
        }
        if let Some(words) = &self.synthetic_features {
            out.push((code::SYNTHETIC_FEATURES_BANKS, bank_buffer(words)));
        }
        if let Some(mode) = self.apic_mode {
            out.push((
                code::LOCAL_APIC_EMULATION_MODE,
                (mode as u32).to_le_bytes().to_vec(),
            ));
        }
        if !self.cpuid_results.is_empty() {
            let bytes = self
                .cpuid_results
                .iter()
                .flat_map(|r| {
                    let [a, b, c] = r.reserved;
                    [r.function, a, b, c, r.eax, r.ebx, r.ecx, r.edx]
                })
                .flat_map(u32::to_le_bytes)
                .collect();
            out.push((code::CPUID_RESULT_LIST, bytes));
        }
        out.extend(self.other.iter().cloned());
        out
    }
}

/// What the target host reported through `WHvGetCapability`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TargetProfile {
    /// `WHvCapabilityCodeFeatures`, bit 1 is `LocalApicEmulation`.
    pub features: u64,
    /// `WHvCapabilityCodeProcessorFeaturesBanks`.
    pub processor_features: Vec<u64>,
    /// `WHvCapabilityCodeProcessorXsaveFeatures`.
    pub xsave_features: u64,
    /// `WHvCapabilityCodeSyntheticProcessorFeaturesBanks`.
    pub synthetic_features: Vec<u64>,
    /// The most processors the caller will give a partition. Not a `WHv` capability.
    pub max_processors: Option<u32>,
}

const LOCAL_APIC_EMULATION: u64 = 1 << 1;

/// One reason a target cannot take the properties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocker {
    /// No processor count, or zero.
    NoProcessors,
    /// More processors than the caller allows.
    TooManyProcessors {
        /// Captured.
        wanted: u32,
        /// Allowed.
        max: u32,
    },
    /// Processor feature bits the target lacks.
    ProcessorFeatures {
        /// Which bank.
        bank: usize,
        /// The bits.
        missing: u64,
    },
    /// XSAVE feature bits the target lacks.
    XsaveFeatures {
        /// The bits.
        missing: u64,
    },
    /// Synthetic feature bits the target lacks.
    SyntheticFeatures {
        /// Which bank.
        bank: usize,
        /// The bits.
        missing: u64,
    },
    /// The target does not emulate the local APIC.
    LocalApicEmulation,
    /// Two CPUID results for one function.
    DuplicateCpuid {
        /// The leaf.
        function: u32,
    },
}

fn missing_bits<'a>(
    wanted: &'a [u64],
    offered: &'a [u64],
) -> impl Iterator<Item = (usize, u64)> + 'a {
    wanted
        .iter()
        .enumerate()
        .map(|(i, &w)| (i, w & !offered.get(i).copied().unwrap_or(0)))
        .filter(|&(_, m)| m != 0)
}

/// Every blocker, in a fixed order: the first is the one to name. Empty means none of the checked
/// properties prevents the import; [`PartitionProperties::other`] is not checked.
#[must_use]
pub fn check(properties: &PartitionProperties, target: &TargetProfile) -> Vec<Blocker> {
    let mut out = Vec::new();
    match properties.processor_count {
        None | Some(0) => out.push(Blocker::NoProcessors),
        Some(wanted) => {
            if let Some(max) = target.max_processors.filter(|&max| wanted > max) {
                out.push(Blocker::TooManyProcessors { wanted, max });
            }
        }
    }
    if let Some(wanted) = &properties.processor_features {
        out.extend(
            missing_bits(wanted, &target.processor_features)
                .map(|(bank, missing)| Blocker::ProcessorFeatures { bank, missing }),
        );
    }
    let missing = properties.xsave_features.unwrap_or(0) & !target.xsave_features;
    if missing != 0 {
        out.push(Blocker::XsaveFeatures { missing });
    }
    if let Some(wanted) = &properties.synthetic_features {
        out.extend(
            missing_bits(wanted, &target.synthetic_features)
                .map(|(bank, missing)| Blocker::SyntheticFeatures { bank, missing }),
        );
    }
    if matches!(
        properties.apic_mode,
        Some(ApicMode::XApic | ApicMode::X2Apic)
    ) && target.features & LOCAL_APIC_EMULATION == 0
    {
        out.push(Blocker::LocalApicEmulation);
    }
    let mut leaves = BTreeSet::new();
    out.extend(
        properties
            .cpuid_results
            .iter()
            .filter(|r| !leaves.insert(r.function))
            .map(|r| Blocker::DuplicateCpuid {
                function: r.function,
            }),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(function: u32) -> CpuidResult {
        CpuidResult {
            function,
            reserved: [0; 3],
            eax: 1,
            ebx: 2,
            ecx: 3,
            edx: 4,
        }
    }

    fn sample() -> PartitionProperties {
        PartitionProperties {
            processor_count: Some(2),
            processor_features: Some(vec![0b11, 0b100]),
            xsave_features: Some(0b101),
            synthetic_features: Some(vec![0b10]),
            apic_mode: Some(ApicMode::X2Apic),
            cpuid_results: vec![result(1), result(0x4000_0000)],
            other: vec![(code::REFERENCE_TIME, vec![9; 8])],
        }
    }

    fn capture(buffers: &[(u32, Vec<u8>)]) -> Result<PartitionProperties> {
        let entries: Vec<(u32, &[u8])> = buffers.iter().map(|(c, b)| (*c, &b[..])).collect();
        PartitionProperties::capture(&entries, &Limits::default())
    }

    fn target() -> TargetProfile {
        TargetProfile {
            features: LOCAL_APIC_EMULATION,
            processor_features: vec![0b11, 0b100],
            xsave_features: 0b101,
            synthetic_features: vec![0b10],
            max_processors: Some(2),
        }
    }

    #[test]
    fn captured_buffers_are_charged_to_the_total() {
        let limits = Limits {
            max_total_alloc: 1000,
            ..Limits::default()
        };
        let buffer = [0_u8; 400];
        let entries: Vec<(u32, &[u8])> = (0x9000..0x9003).map(|c| (c, &buffer[..])).collect();
        assert!(PartitionProperties::capture(&entries[..1], &limits).is_ok());
        assert!(matches!(
            PartitionProperties::capture(&entries, &limits),
            Err(Error::Limit {
                limit: "max_total_alloc",
                ..
            })
        ));
    }

    #[test]
    fn buffers_round_trip_with_the_documented_sizes() {
        let buffers = sample().buffers();
        assert_eq!(capture(&buffers).unwrap(), sample());
        let len = |c| buffers.iter().find(|b| b.0 == c).unwrap().1.len();
        assert_eq!(len(code::PROCESSOR_FEATURES_BANKS), 24);
        assert_eq!(len(code::SYNTHETIC_FEATURES_BANKS), 16);
        assert_eq!(len(code::CPUID_RESULT_LIST), 64);
        assert_eq!(buffers[0].0, code::PROCESSOR_COUNT);
    }

    #[test]
    fn bad_buffers_are_refused_at_every_prefix() {
        for (property, buffer) in sample().buffers() {
            if property == code::REFERENCE_TIME {
                continue;
            }
            for len in 0..buffer.len() {
                // A whole number of CPUID results is a shorter list, not a broken one.
                if property == code::CPUID_RESULT_LIST && len % CPUID_RESULT_LEN == 0 {
                    continue;
                }
                assert!(
                    capture(&[(property, buffer[..len].to_vec())]).is_err(),
                    "{property:#x} {len}"
                );
            }
        }
        let twice = (code::PROCESSOR_COUNT, 1u32.to_le_bytes().to_vec());
        assert!(capture(&[twice.clone(), twice]).is_err());
        assert!(capture(&[(code::LOCAL_APIC_EMULATION_MODE, vec![3, 0, 0, 0])]).is_err());
        let limits = Limits {
            max_alloc: 4,
            ..Limits::default()
        };
        assert!(PartitionProperties::capture(&[(0x2, &[0; 8])], &limits).is_err());
    }

    #[test]
    fn a_matching_target_has_no_blockers() {
        assert_eq!(check(&sample(), &target()), []);
    }

    #[test]
    fn every_blocker_is_listed() {
        let mut properties = sample();
        properties.processor_count = Some(3);
        properties.cpuid_results.push(result(1));
        let weak = TargetProfile {
            processor_features: vec![0b01],
            max_processors: Some(2),
            ..TargetProfile::default()
        };
        assert_eq!(
            check(&properties, &weak),
            [
                Blocker::TooManyProcessors { wanted: 3, max: 2 },
                Blocker::ProcessorFeatures {
                    bank: 0,
                    missing: 0b10
                },
                Blocker::ProcessorFeatures {
                    bank: 1,
                    missing: 0b100
                },
                Blocker::XsaveFeatures { missing: 0b101 },
                Blocker::SyntheticFeatures {
                    bank: 0,
                    missing: 0b10
                },
                Blocker::LocalApicEmulation,
                Blocker::DuplicateCpuid { function: 1 },
            ]
        );
        assert_eq!(
            check(&PartitionProperties::default(), &target()),
            [Blocker::NoProcessors]
        );
    }

    #[test]
    fn only_the_four_listed_properties_change_after_setup() {
        let after: Vec<u32> = (0..0x3000).filter(|&c| settable_after_setup(c)).collect();
        assert_eq!(after, [1, 2, 5, 0x1003]);
    }
}
