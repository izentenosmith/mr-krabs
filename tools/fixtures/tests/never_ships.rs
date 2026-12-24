//! The generator is for tests: no crate may depend on it outside `[dev-dependencies]`.

use std::path::Path;

/// The sections of a `Cargo.toml` that name `mrk-fixtures` and end up in a build.
fn shipping_sections(manifest: &str) -> Vec<String> {
    let mut section = String::new();
    let mut found = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            section = header.trim_end_matches(']').to_owned();
        }
        let is_named = line.contains("mrk-fixtures") && !line.starts_with('#');
        let is_shipped = section.contains("dependencies") && !section.contains("dev-dependencies");
        if is_named && is_shipped {
            found.push(section.clone());
        }
    }
    found
}

#[test]
fn no_member_depends_on_it_outside_dev_dependencies() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let workspace = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let members = workspace.split_once("members = [").unwrap().1;
    let members: Vec<&str> = members
        .split_once(']')
        .unwrap()
        .0
        .split('"')
        .skip(1)
        .step_by(2)
        .collect();
    assert!(members.contains(&"tools/fixtures") && members.contains(&"apps/desktop/src-tauri"));
    for member in members {
        let manifest = std::fs::read_to_string(root.join(member).join("Cargo.toml")).unwrap();
        assert_eq!(shipping_sections(&manifest), [""; 0], "{member}");
    }
}

#[test]
fn the_check_sees_every_way_to_depend_on_it() {
    let shipped = [
        "[dependencies]\nmrk-fixtures.workspace = true",
        "[dependencies.mrk-fixtures]\npath = \"x\"",
        "[build-dependencies]\nmrk-fixtures = { path = \"x\" }",
        "[target.'cfg(unix)'.dependencies]\nfiles = { package = \"mrk-fixtures\" }",
    ];
    for manifest in shipped {
        assert_eq!(shipping_sections(manifest).len(), 1, "{manifest}");
    }
    let dev = "[dependencies]\nserde = \"1\"\n[dev-dependencies]\nmrk-fixtures.workspace = true";
    assert!(shipping_sections(dev).is_empty());
}
