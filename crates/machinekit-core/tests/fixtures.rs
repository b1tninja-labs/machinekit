//! No VM file, image or Microsoft binary is vendored.

use std::fs;
use std::path::Path;

const FORBIDDEN: [&str; 15] = [
    "avhdx", "bin", "dll", "exe", "img", "iso", "mkstate", "sys", "vhd", "vhdx", "vmcx", "vmgs",
    "vmrs", "vsv", "wim",
];

fn walk(dir: &Path, found: &mut Vec<String>) {
    for item in fs::read_dir(dir).unwrap() {
        let item = item.unwrap();
        let path = item.path();
        let kind = item.file_type().unwrap();
        if kind.is_dir() {
            let name = item.file_name();
            if name != "target" && name != ".git" {
                walk(&path, found);
            }
        } else if kind.is_file() {
            let extension = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase());
            if extension.is_some_and(|e| FORBIDDEN.contains(&e.as_str())) {
                found.push(path.display().to_string());
            }
        }
    }
}

#[test]
fn none_vendored() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(root.join("ROADMAP.md").is_file(), "not the workspace root");
    let mut found = Vec::new();
    walk(&root, &mut found);
    assert!(found.is_empty(), "vendored files: {found:?}");
}
