//! A text form of the [`compat`](crate::compat) profiles. It is this project's own format, not one any hypervisor
//! writes.
//!
//! UTF-8, one directive a line, words separated by ASCII white space. Blank lines and lines whose first word starts
//! with `#` are skipped. The first other line is `machinekit-profile 1 source` or `machinekit-profile 1 target`.
//! Numbers are decimal or `0x` hexadecimal. A GUID is 32 hexadecimal digits in the caller's byte order, hyphens
//! ignored.
//!
//! | Directive | Role | Meaning |
//! |---|---|---|
//! | `vendor intel\|amd\|other:<12 bytes as 24 hex digits>` | both | processor vendor |
//! | `host_signature <u32>` | both | the host's `CPUID.01H:EAX` |
//! | `generation 1\|2` | both | VM generation |
//! | `version <major>.<minor>` | source | the VM's configuration version |
//! | `supports_version <major>.<minor>` | target, repeatable | a version the target runs |
//! | `limit_processor_features true\|false` | both | |
//! | `limit_cpuid true\|false` | both | |
//! | `cpuid <leaf> <subleaf> <eax> <ebx> <ecx> <edx>` | both, repeatable | one CPUID result |
//! | `synthetic_feature <name>` | both, repeatable | |
//! | `device <kind> <id>` | both, repeatable | |
//! | `offer <relid> <interface guid> <instance guid> [<sub-channel index>]` | both, repeatable | one `VMBus` offer; the index is 0, a primary channel, when left out |
//! | `reoffered <instance guid>` | target, repeatable | |
//! | `none supports_version\|synthetic_feature\|device\|offer` | as the directive | the list is known to be empty |
//!
//! A directive that is absent leaves its value unknown, which [`compat::check`](crate::compat::check) refuses.
//! An unknown directive, extra words and a repeated value are errors, so nothing is skipped by mistake. A repeated
//! `cpuid` leaf or `offer` is kept: the comparison reports it.
//!
//! A [`Error::Invalid`] from here gives the byte offset of the line. The collections are bounded by `max_count`,
//! the input by `max_input` and `max_alloc`, and what is kept by the allocation limits.

use std::collections::BTreeSet;

use machinekit_core::{Budget, Error, Limits, Result};

use crate::compat::{
    ConfigVersion, CpuidLeaf, Device, Generation, Guid, Offer, ProcessorLimits, SourceProfile,
    TargetProfile, Vendor,
};

#[derive(Default)]
struct Raw {
    vendor: Option<Vendor>,
    host_signature: Option<u32>,
    generation: Option<Generation>,
    version: Option<ConfigVersion>,
    supports: Option<BTreeSet<ConfigVersion>>,
    limits: ProcessorLimits,
    cpuid: Option<Vec<CpuidLeaf>>,
    synthetic_features: Option<BTreeSet<String>>,
    devices: Option<BTreeSet<Device>>,
    offers: Option<Vec<Offer>>,
    reoffered: BTreeSet<Guid>,
    /// Lists declared empty with `none`.
    none: BTreeSet<&'static str>,
}

/// Where an error is.
#[derive(Clone, Copy)]
struct At(u64);

impl At {
    fn error(self, field: &'static str, reason: &'static str) -> Error {
        Error::Invalid {
            field,
            offset: self.0,
            reason,
        }
    }

    fn number<T: TryFrom<u64>>(self, field: &'static str, text: &str) -> Result<T> {
        let (digits, radix) = match text.strip_prefix("0x") {
            Some(hex) => (hex, 16),
            None => (text, 10),
        };
        (!digits.starts_with('+'))
            .then(|| u64::from_str_radix(digits, radix).ok())
            .flatten()
            .and_then(|v| T::try_from(v).ok())
            .ok_or_else(|| self.error(field, "not a number in range"))
    }

    fn hex<const N: usize>(self, field: &'static str, text: &str) -> Result<[u8; N]> {
        let bad = || {
            self.error(
                field,
                "wrong number of hexadecimal digits, or not hexadecimal",
            )
        };
        let mut out = [0; N];
        let mut digits = 0;
        for c in text.chars().filter(|&c| c != '-') {
            let value = c.to_digit(16).ok_or_else(bad)?;
            let byte = out.get_mut(digits / 2).ok_or_else(bad)?;
            // One hexadecimal digit fits a byte.
            *byte = (*byte << 4) | u8::try_from(value).unwrap_or(0);
            digits += 1;
        }
        if digits == 2 * N { Ok(out) } else { Err(bad()) }
    }

    fn once<T>(self, field: &'static str, slot: &mut Option<T>, value: T) -> Result<()> {
        match slot.replace(value) {
            None => Ok(()),
            Some(_) => Err(self.error(field, "given twice")),
        }
    }

    fn version(self, field: &'static str, text: &str) -> Result<ConfigVersion> {
        let (major, minor) = text
            .split_once('.')
            .ok_or_else(|| self.error(field, "not major.minor"))?;
        Ok(ConfigVersion {
            major: self.number(field, major)?,
            minor: self.number(field, minor)?,
        })
    }

    fn flag(self, field: &'static str, text: &str) -> Result<bool> {
        match text {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(self.error(field, "not true or false")),
        }
    }
}

struct Reader {
    limits: Limits,
    budget: Budget,
}

impl Reader {
    /// Bounds and charges one more item of a collection that holds `len`.
    fn room<T>(&mut self, len: usize, text: usize) -> Result<()> {
        let count = len as u64 + 1;
        if count > self.limits.max_count {
            return Err(Error::Limit {
                limit: "max_count",
                value: count,
                max: self.limits.max_count,
            });
        }
        // Twice the item, for the growth of the collection, and its strings.
        self.budget.charge((2 * size_of::<T>() + text) as u64)
    }

    fn push<T>(&mut self, list: &mut Option<Vec<T>>, value: T) -> Result<()> {
        let list = list.get_or_insert_default();
        self.room::<T>(list.len(), 0)?;
        list.push(value);
        Ok(())
    }

    fn insert<T: Ord>(
        &mut self,
        set: &mut BTreeSet<T>,
        text: usize,
        value: impl FnOnce() -> T,
        at: At,
        field: &'static str,
    ) -> Result<()> {
        self.room::<T>(set.len(), text)?;
        if set.insert(value()) {
            Ok(())
        } else {
            Err(at.error(field, "given twice"))
        }
    }

    fn directive(&mut self, raw: &mut Raw, words: &[&str], target: bool, at: At) -> Result<()> {
        let source_only = |field| {
            (!target)
                .then_some(())
                .ok_or_else(|| at.error(field, "not valid in a target profile"))
        };
        match *words {
            ["vendor", name] => {
                let vendor = match name {
                    "intel" => Vendor::Intel,
                    "amd" => Vendor::Amd,
                    _ => match name.strip_prefix("other:") {
                        Some(hex) => Vendor::Other(at.hex("vendor", hex)?),
                        None => return Err(at.error("vendor", "not intel, amd or other:<hex>")),
                    },
                };
                at.once("vendor", &mut raw.vendor, vendor)
            }
            ["host_signature", value] => {
                let value = at.number("host_signature", value)?;
                at.once("host_signature", &mut raw.host_signature, value)
            }
            ["generation", value] => {
                let value = match value {
                    "1" => Generation::One,
                    "2" => Generation::Two,
                    _ => return Err(at.error("generation", "not 1 or 2")),
                };
                at.once("generation", &mut raw.generation, value)
            }
            ["version", value] => {
                source_only("version")?;
                let value = at.version("version", value)?;
                at.once("version", &mut raw.version, value)
            }
            ["limit_processor_features", value] => {
                let value = at.flag("limit_processor_features", value)?;
                at.once(
                    "limit_processor_features",
                    &mut raw.limits.limit_processor_features,
                    value,
                )
            }
            ["limit_cpuid", value] => {
                let value = at.flag("limit_cpuid", value)?;
                at.once("limit_cpuid", &mut raw.limits.limit_cpuid, value)
            }
            _ => self.list(raw, words, target, at),
        }
    }

    /// The directives that add to a list.
    fn list(&mut self, raw: &mut Raw, words: &[&str], target: bool, at: At) -> Result<()> {
        let target_only = |field| {
            target
                .then_some(())
                .ok_or_else(|| at.error(field, "not valid in a source profile"))
        };
        match *words {
            ["supports_version", value] => {
                target_only("supports_version")?;
                let value = at.version("supports_version", value)?;
                self.insert(
                    raw.supports.get_or_insert_default(),
                    0,
                    || value,
                    at,
                    "supports_version",
                )
            }
            ["cpuid", leaf, subleaf, eax, ebx, ecx, edx] => {
                let n = |text| at.number::<u32>("cpuid", text);
                let value = CpuidLeaf {
                    leaf: n(leaf)?,
                    subleaf: n(subleaf)?,
                    registers: [n(eax)?, n(ebx)?, n(ecx)?, n(edx)?],
                };
                self.push(&mut raw.cpuid, value)
            }
            ["synthetic_feature", name] => self.insert(
                raw.synthetic_features.get_or_insert_default(),
                name.len(),
                || name.to_owned(),
                at,
                "synthetic_feature",
            ),
            ["device", kind, id] => self.insert(
                raw.devices.get_or_insert_default(),
                kind.len() + id.len(),
                || Device {
                    kind: kind.to_owned(),
                    id: id.to_owned(),
                },
                at,
                "device",
            ),
            ["offer", relid, interface, instance, ref index @ ..] if index.len() <= 1 => {
                let value = Offer {
                    relid: at.number("offer", relid)?,
                    interface: at.hex("offer", interface)?,
                    instance: at.hex("offer", instance)?,
                    subchannel_index: match index.first() {
                        Some(text) => at.number("offer", text)?,
                        None => 0,
                    },
                };
                self.push(&mut raw.offers, value)
            }
            ["reoffered", instance] => {
                target_only("reoffered")?;
                let value: Guid = at.hex("reoffered", instance)?;
                self.insert(&mut raw.reoffered, 0, || value, at, "reoffered")
            }
            ["none", list] => {
                let list = match list {
                    "supports_version" => {
                        target_only("none")?;
                        raw.supports.get_or_insert_default();
                        "supports_version"
                    }
                    "synthetic_feature" => {
                        raw.synthetic_features.get_or_insert_default();
                        "synthetic_feature"
                    }
                    "device" => {
                        raw.devices.get_or_insert_default();
                        "device"
                    }
                    "offer" => {
                        raw.offers.get_or_insert_default();
                        "offer"
                    }
                    _ => return Err(at.error("none", "not the name of a list")),
                };
                if raw.none.insert(list) {
                    Ok(())
                } else {
                    Err(at.error("none", "given twice"))
                }
            }
            _ => Err(at.error("directive", "unknown, or the wrong number of words")),
        }
    }
}

fn read(input: &[u8], target: bool, limits: &Limits) -> Result<Raw> {
    let len = input.len() as u64;
    for (limit, max) in [
        ("max_input", limits.max_input),
        ("max_alloc", limits.max_alloc),
    ] {
        if len > max {
            return Err(Error::Limit {
                limit,
                value: len,
                max,
            });
        }
    }
    let text = std::str::from_utf8(input)
        .map_err(|e| At(e.valid_up_to() as u64).error("profile", "not UTF-8"))?;
    let role = if target { "target" } else { "source" };
    let mut reader = Reader {
        limits: *limits,
        budget: Budget::new(limits),
    };
    let mut raw = Raw::default();
    let mut headed = false;
    let mut offset = 0_u64;
    for line in text.split_inclusive('\n') {
        let at = At(offset);
        offset += line.len() as u64;
        // One word more than the longest directive is enough to refuse a line.
        let mut words = [""; 8];
        let mut count = 0;
        for (slot, word) in words.iter_mut().zip(line.split_ascii_whitespace()) {
            *slot = word;
            count += 1;
        }
        let words = &words[..count];
        if words.first().is_none_or(|w| w.starts_with('#')) {
            continue;
        }
        if headed {
            reader.directive(&mut raw, words, target, at)?;
        } else if words == ["machinekit-profile", "1", role] {
            headed = true;
        } else {
            return Err(at.error(
                "profile header",
                "not `machinekit-profile 1` followed by the role wanted here",
            ));
        }
    }
    if !headed {
        return Err(At(offset).error("profile header", "missing"));
    }
    for (list, filled) in [
        (
            "supports_version",
            raw.supports.as_ref().is_some_and(|l| !l.is_empty()),
        ),
        (
            "synthetic_feature",
            raw.synthetic_features
                .as_ref()
                .is_some_and(|l| !l.is_empty()),
        ),
        (
            "device",
            raw.devices.as_ref().is_some_and(|l| !l.is_empty()),
        ),
        ("offer", raw.offers.as_ref().is_some_and(|l| !l.is_empty())),
    ] {
        if filled && raw.none.contains(list) {
            return Err(At(offset).error("none", "the list it declares empty has entries"));
        }
    }
    Ok(raw)
}

/// Reads a source profile.
///
/// # Errors
///
/// [`Error::Invalid`] for anything the format does not allow, or [`Error::Limit`].
pub fn source(input: &[u8], limits: &Limits) -> Result<SourceProfile> {
    let raw = read(input, false, limits)?;
    Ok(SourceProfile {
        vendor: raw.vendor,
        host_signature: raw.host_signature,
        generation: raw.generation,
        version: raw.version,
        limits: raw.limits,
        cpuid: raw.cpuid,
        synthetic_features: raw.synthetic_features,
        devices: raw.devices,
        offers: raw.offers,
    })
}

/// Reads a target profile.
///
/// # Errors
///
/// As [`source`].
pub fn target(input: &[u8], limits: &Limits) -> Result<TargetProfile> {
    let raw = read(input, true, limits)?;
    Ok(TargetProfile {
        vendor: raw.vendor,
        host_signature: raw.host_signature,
        generation: raw.generation,
        supported_versions: raw.supports,
        limits: raw.limits,
        cpuid: raw.cpuid,
        synthetic_features: raw.synthetic_features,
        devices: raw.devices,
        offers: raw.offers,
        reoffered: raw.reoffered,
    })
}
