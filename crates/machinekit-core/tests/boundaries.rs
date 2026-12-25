//! `ROADMAP.md` M8: what `machinekit-core` and the family crates may hold and depend on.
//!
//! Text scans of the manifests and sources, so no dependency is needed. The word list for family code and the module
//! list for purity are heuristics: they catch a named format or an I/O import, not every way of adding one.

use std::fs;
use std::path::{Path, PathBuf};

/// Words that would mean a family's format had moved into core.
const FAMILY_WORDS: [&str; 10] = [
    "whp", "whv", "kvm", "qemu", "xen", "hyper-v", "hyperv", "vmrs", "vhd", "vmcx",
];
/// Parts of `std` a pure crate has no use for.
const IMPURE: [&str; 7] = ["fs", "io", "net", "process", "env", "time", "thread"];

fn crate_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name)
}

fn manifest(name: &str) -> String {
    fs::read_to_string(crate_dir(name).join("Cargo.toml")).expect("read manifest")
}

/// The keys of every dependency table, with `[dependencies.name]` tables counted by their name.
fn dependencies(manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut listing = false;
    for line in manifest.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            let header = header.split(']').next().unwrap_or_default();
            listing = header.ends_with("dependencies");
            if let Some((_, name)) = header.split_once("dependencies.") {
                out.push(name.to_owned());
            }
        } else if listing && !line.starts_with('#') {
            if let Some((key, _)) = line.split_once('=') {
                out.push(key.trim().split('.').next().unwrap_or_default().to_owned());
            }
        }
    }
    out
}

fn sources(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
    for entry in fs::read_dir(dir).expect("read source directory") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = fs::read_to_string(&path).expect("read source");
            out.push((path, text));
        }
    }
}

fn sources_of(name: &str) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    sources(&crate_dir(name).join("src"), &mut out);
    assert!(!out.is_empty(), "{name}: no sources found");
    out
}

fn family_word(text: &str) -> Option<&'static str> {
    let text = text.to_ascii_lowercase();
    FAMILY_WORDS.into_iter().find(|w| text.contains(w))
}

/// A `std` module from [`IMPURE`] named by a path or a grouped import.
fn impure_import(text: &str) -> Option<&'static str> {
    IMPURE.into_iter().find(|module| {
        text.split("std::").skip(1).any(|rest| {
            let named = if rest.starts_with('{') {
                rest.split(';').next().unwrap_or_default()
            } else {
                rest.split(|c: char| !c.is_ascii_alphanumeric())
                    .next()
                    .unwrap_or_default()
            };
            named
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|word| word == *module)
        })
    })
}

#[test]
fn core_has_no_dependency() {
    assert_eq!(dependencies(&manifest("machinekit-core")), [""; 0]);
    assert!(!crate_dir("machinekit-core").join("build.rs").exists());
}

#[test]
fn core_has_no_family_code() {
    for (path, text) in sources_of("machinekit-core") {
        assert_eq!(family_word(&text), None, "{}", path.display());
    }
}

#[test]
fn whp_is_pure() {
    // With `unsafe` forbidden by the workspace lints and no other dependency, there is no way to call WHP.
    assert_eq!(
        dependencies(&manifest("machinekit-whp")),
        ["machinekit-core", "machinekit-model"]
    );
    assert!(
        manifest("machinekit-whp")
            .lines()
            .collect::<Vec<_>>()
            .windows(2)
            .any(|pair| pair == ["[lints]", "workspace = true"])
    );
    assert!(!crate_dir("machinekit-whp").join("build.rs").exists());
    for (path, text) in sources_of("machinekit-whp") {
        assert_eq!(impure_import(&text), None, "{}", path.display());
    }
}

#[test]
fn memory_and_chain_depend_on_core_only() {
    assert_eq!(
        dependencies(&manifest("machinekit-mem")),
        ["machinekit-core"]
    );
    // `docs/architecture.md` also allows `vhdkit` for the chain, which is not used yet.
    let chain = dependencies(&manifest("machinekit-chain"));
    assert!(
        chain
            .iter()
            .all(|d| d == "machinekit-core" || d == "vhdkit")
    );
}

#[test]
fn the_scans_can_fail() {
    let manifest =
        "[dependencies]\na = \"1\"\nb.workspace = true\n[build-dependencies.c]\npath = \"c\"\n";
    assert_eq!(dependencies(manifest), ["a", "b", "c"]);
    assert_eq!(family_word("fn read_Vmrs() {}"), Some("vmrs"));
    assert_eq!(impure_import("use std::fs::File;"), Some("fs"));
    assert_eq!(
        impure_import("use std::{\n    fmt,\n    net::TcpStream,\n};"),
        Some("net")
    );
    assert_eq!(
        impure_import("use std::{fmt, collections::BTreeSet};"),
        None
    );
}
