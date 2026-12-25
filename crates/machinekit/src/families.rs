//! The state families, and what the CLI says about one it cannot serve.
//!
//! A family with a crate is a Cargo feature of the same name. A family without one has no feature yet. No command
//! reads a family's own files, so a request for a family other than `mem` is always refused, by name, with exit 2.

use std::ffi::OsStr;
use std::path::Path;

/// Whether a family is part of this binary.
#[derive(Clone, Copy)]
enum Build {
    Included,
    LeftOut,
    NoCrate,
}

const fn feature(enabled: bool) -> Build {
    if enabled {
        Build::Included
    } else {
        Build::LeftOut
    }
}

const FAMILIES: [(&str, Build); 7] = [
    ("whp", feature(cfg!(feature = "whp"))),
    ("hyperv-vmrs", Build::NoCrate),
    ("xen", Build::NoCrate),
    ("qemu", Build::NoCrate),
    ("kvm", feature(cfg!(feature = "kvm"))),
    ("mem", feature(cfg!(feature = "mem"))),
    ("chain", feature(cfg!(feature = "chain"))),
];

/// Why a command starting with the family name `word` cannot run, or `None` if `word` names no family.
pub(crate) fn refusal(word: &OsStr) -> Option<String> {
    let &(name, build) = FAMILIES.iter().find(|(name, _)| word == *name)?;
    Some(match build {
        Build::NoCrate => {
            format!("the `{name}` family is not available in this build: there is no reader for it")
        }
        Build::LeftOut => {
            format!("the `{name}` family is not available in this build (Cargo feature `{name}`)")
        }
        Build::Included if name == "chain" => {
            "the `chain` family is built in, but there is no `chain` command: it reads a JSON checkpoint export, \
             not AVHDX files"
                .into()
        }
        Build::Included => {
            format!("the `{name}` family is built in, but there is no `{name}` command")
        }
    })
}

/// Why `file` cannot be an input, if its extension says it belongs to a family with no reader. Only `.vmrs` is
/// recognised: no file is identified by its content.
pub(crate) fn input_refusal(file: &OsStr) -> Option<String> {
    let extension = Path::new(file).extension()?;
    if !extension.eq_ignore_ascii_case("vmrs") {
        return None;
    }
    let reason = refusal(OsStr::new("hyperv-vmrs"))?;
    Some(format!("{}: {reason}", Path::new(file).display()))
}
