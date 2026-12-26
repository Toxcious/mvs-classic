//! A module of every crate's `tests/all.rs`: with `autotests` off, a test file nobody lists would never run.

/// Every file of `tests/` is a module of `all.rs` or a `[[test]]` of `Cargo.toml`.
#[test]
fn every_test_file_is_listed() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let all = std::fs::read_to_string(root.join("tests/all.rs")).expect("tests/all.rs");
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("Cargo.toml");
    for entry in std::fs::read_dir(root.join("tests")).expect("tests/") {
        let file = entry.expect("an entry of tests/").file_name().into_string().expect("a UTF-8 name");
        let Some(name) = file.strip_suffix(".rs") else { continue };
        let listed = all.lines().any(|l| l.trim() == format!("mod {name};"))
            || manifest.lines().any(|l| l.trim() == format!("name = \"{name}\""));
        assert!(listed, "tests/{file} never runs: list it in tests/all.rs");
    }
}
