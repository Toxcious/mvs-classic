//! Exercise the public reader on real folders, including a mapped entry point.
use crate::author::presentation;
use std::{fs, path::PathBuf};

struct Package(PathBuf);

impl Package {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mvs-doc-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn put(&self, name: &str, data: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    fn read(&self, json: &str) -> Result<Vec<u8>, String> {
        self.put("presentation.json", json);
        presentation(&self.0.join("fighter.toml"))
    }
}

impl Drop for Package {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn include(name: &str) -> String {
    serde_json::json!({"$include":name}).to_string()
}

#[test]
fn semantic_errors_follow_the_field_path_instead_of_incidental_names() {
    let dir = Package::new("source");
    dir.put("presentation.json", &include("body.json"));
    dir.put("body.json", r#"{"hud":{"$include":"hud.json"}}"#);
    dir.put("hud.json", "{}");
    let doc = crate::author::presentation_source(&dir.0.join("fighter.toml")).unwrap();
    assert!(doc.explain("hud.icons: missing").starts_with("hud.json"));
    assert!(doc.explain("costume_audio: unknown costume hud").starts_with("body.json"));
    assert!(doc.explain("hudson: missing").starts_with("body.json"));
}

#[test]
fn nested_fragments_use_root_paths_and_keep_token_spelling_and_order() {
    let dir = Package::new("order");
    dir.put("files.toml", "'presentation.json'='art/index.json'");
    dir.put("art/index.json", r#"{ "z": { "$include": "styles/shared.json" }, "a": {"$include":"values/main.json"} }"#);
    dir.put("styles/shared.json", r#"[ false, {"$include":"values/main.json"}, null ]"#);
    dir.put("values/main.json", r#" { "b" : -0.020E+03, "a": "x  \" \\ \u0041 $include" } "#);
    let load = || presentation(&dir.0.join("fighter.toml")).unwrap();
    let value = r#"{"b":-0.020E+03,"a":"x  \" \\ \u0041 $include"}"#;
    assert_eq!(load(), format!(r#"{{"z":[false,{value},null],"a":{value}}}"#).as_bytes());
    dir.put("values/main.json", "true");
    assert_eq!(load(), br#"{"z":[false,true,null],"a":true}"#);
}

#[test]
fn reject_malformed_values_in_place_and_name_the_fragment() {
    let dir = Package::new("syntax");
    let start = include("art/index.json");
    dir.put("art/index.json", &include("effects/step.json"));
    dir.put("ok.json", "0");
    for input in [
        "",
        "1 2",
        "true false",
        "[0,]",
        "[1 2]",
        "1 .5",
        "t rue",
        "01",
        r#""\q""#,
        r#"{"a":1,"\u0061":2}"#,
        r#"{"$include":1}"#,
        r#"{"$include":"ok.json","more":false}"#,
        r#"{"more":false,"$include":"ok.json"}"#,
        r#"{"$include":"ok.json","$include":"ok.json"}"#,
    ] {
        dir.put("effects/step.json", input);
        let why = dir.read(&start).unwrap_err();
        assert!(why.contains("step.json"), "{input}: {why}");
    }
    dir.put("effects/step.json", &start);
    assert!(dir.read(&start).is_err());
    dir.put("effects/step.json", "[]");
    assert_eq!(dir.read(&start).unwrap(), b"[]");
}

#[test]
fn only_regular_json_files_in_the_package_can_be_included() {
    let dir = Package::new("paths");
    dir.put("a/b/c/leaf.json", "true");
    dir.put("a/b/c/d/leaf.json", "false");
    dir.put("moves/bad.json", "1");
    dir.put("wrong.toml", "2");
    dir.put("leaf.json", "3");
    assert_eq!(dir.read(&include("a/b/c/leaf.json")).unwrap(), b"true");
    for path in [
        "a/b/c/d/leaf.json",
        "moves/bad.json",
        "wrong.toml",
        "a/../leaf.json",
        "/leaf.json",
        "a//b/c/leaf.json",
        "a/./b/c/leaf.json",
        r"a\b\c\leaf.json",
        "C:/leaf.json",
    ] {
        assert!(dir.read(&include(path)).is_err(), "{path}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.0.join("a"), dir.0.join("alias")).unwrap();
        assert!(dir.read(&include("alias/b/c/leaf.json")).is_err());
        std::os::unix::fs::symlink(dir.0.join("a/b/c/leaf.json"), dir.0.join("alias.json")).unwrap();
        assert!(dir.read(&include("alias.json")).is_err());
    }
}

#[test]
fn include_hops_and_combined_json_depth_are_bounded_independently() {
    let dir = Package::new("depth");
    for i in 1..=12 {
        dir.put(&format!("{i}.json"), &include(&format!("{}.json", i + 1)));
    }
    dir.put("13.json", "0");
    assert_eq!(dir.read(&include("2.json")).unwrap(), b"0");
    assert!(dir.read(&include("1.json")).is_err());
    let nested = |n, value: &str| format!("{}{value}{}", "[".repeat(n), "]".repeat(n));
    dir.put("leaf.json", &nested(24, "0"));
    assert!(dir.read(&nested(23, &include("leaf.json"))).is_ok());
    assert!(dir.read(&nested(24, &include("leaf.json"))).is_err());
}

#[test]
fn repeated_uses_count_toward_each_budget() {
    let dir = Package::new("budget");
    let copies = |n| format!("[{}]", vec![include("one.json"); n].join(","));
    dir.put("one.json", "0");
    assert!(dir.read(&copies(1024)).is_ok());
    assert!(dir.read(&copies(1025)).is_err());
    dir.put("one.json", &format!("{}0", " ".repeat(1 << 20)));
    assert!(dir.read(&copies(7)).is_ok());
    assert!(dir.read(&copies(8)).is_err());
    dir.put("one.json", &format!("\"{}\"", "x".repeat(1 << 20)));
    assert!(dir.read(&copies(1)).is_ok());
    assert!(dir.read(&copies(2)).is_err());
}
