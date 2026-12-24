//! `ROADMAP.md` M8: no family crate depends on another family crate (`docs/architecture.md`, "Crates").
//!
//! Reads the manifests under `crates/` with a line scanner, so no dependency is needed. It covers every
//! `...dependencies` table, `[dependencies.name]` tables and renames through `package = "..."`.

mod layout {
    use std::fs;
    use std::path::Path;

    /// The family crates of `docs/architecture.md`, without the `machinekit-` prefix.
    const FAMILIES: [&str; 7] = ["whp", "xen", "qemu", "kvm", "hyperv-vmrs", "mem", "chain"];

    fn family(package: &str) -> Option<&str> {
        package
            .strip_prefix("machinekit-")
            .filter(|name| FAMILIES.contains(name))
    }

    fn unquote(s: &str) -> &str {
        s.trim().trim_matches(['"', '\''])
    }

    /// Package names a manifest depends on.
    fn dependencies(manifest: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut in_list = false;
        let mut in_one = false;
        for line in manifest.lines().map(str::trim) {
            if let Some(header) = line.strip_prefix('[') {
                let header = header.split(']').next().unwrap_or_default();
                in_list = header.ends_with("dependencies");
                let one = header
                    .split_once("dependencies.")
                    .map(|(_, name)| unquote(name));
                in_one = one.is_some();
                out.extend(one.map(String::from));
                continue;
            }
            if line.starts_with('#') || !(in_list || in_one) {
                continue;
            }
            if in_list {
                if let Some((key, _)) = line.split_once('=') {
                    let key = unquote(key);
                    out.push(key.split('.').next().unwrap_or(key).into());
                }
            }
            if let Some((_, rest)) = line.split_once("package") {
                if let Some(value) = rest.trim_start().strip_prefix('=') {
                    if let Some(name) = value.split(['"', '\'']).nth(1) {
                        out.push(name.into());
                    }
                }
            }
        }
        out
    }

    fn crossings(package: &str, manifest: &str) -> Vec<String> {
        let Some(own) = family(package) else {
            return Vec::new();
        };
        dependencies(manifest)
            .into_iter()
            .filter(|d| family(d).is_some_and(|other| other != own))
            .map(|d| format!("{package} -> {d}"))
            .collect()
    }

    #[test]
    fn no_cross_family() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("crates directory");
        let mut families = 0;
        let mut found = Vec::new();
        for entry in fs::read_dir(crates).expect("read crates") {
            let dir = entry.expect("entry").path();
            let Ok(manifest) = fs::read_to_string(dir.join("Cargo.toml")) else {
                continue;
            };
            let package = dir.file_name().and_then(|n| n.to_str()).expect("name");
            assert!(
                manifest.contains(&format!("name = \"{package}\"")),
                "{package}: directory and package name differ"
            );
            families += usize::from(family(package).is_some());
            found.extend(crossings(package, &manifest));
        }
        assert!(families >= 2, "found {families} family crates");
        assert_eq!(found, Vec::<String>::new());
    }

    #[test]
    fn the_scanner_sees_every_form_of_dependency() {
        let manifest = r#"
[package]
name = "machinekit-whp"
[dependencies]
machinekit-core = { path = "../machinekit-core" }
# machinekit-kvm = "1"
machinekit-mem = { path = "../machinekit-mem" }
[dev-dependencies]
alias = { path = "../x", package = "machinekit-xen" }
[target.'cfg(windows)'.dependencies]
machinekit-qemu.workspace = true
[build-dependencies.machinekit-chain]
path = "../machinekit-chain"
"#;
        assert_eq!(
            crossings("machinekit-whp", manifest),
            [
                "machinekit-whp -> machinekit-mem",
                "machinekit-whp -> machinekit-xen",
                "machinekit-whp -> machinekit-qemu",
                "machinekit-whp -> machinekit-chain",
            ]
        );
        assert_eq!(
            crossings("machinekit-model", manifest),
            Vec::<String>::new()
        );
    }
}
