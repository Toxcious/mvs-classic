//! The picker, online checks and preflight must agree on split fighter packages.
use super::{Catalog, Directory, preflight};
use std::fs;

#[test]
fn nested_fragments_report_the_broken_file_and_can_be_reused() {
    let dir = Directory::new("modular-broken");
    let folder = dir.0.join("a");
    let manifest = folder.join("fighter.toml");
    fs::write(&manifest, "format=2\nid='mod.test.full'\nversion=1\nname='Test'\nsimulation=1").unwrap();
    fs::write(folder.join("samples.bin"), [0; 4]).unwrap();
    fs::create_dir_all(folder.join("gameplay/attacks")).unwrap();
    fs::write(folder.join("simulation.json"), r#"{"timeline":{"$include":"gameplay/timeline.json"}}"#).unwrap();
    let attack = r#"{"$include":"gameplay/attacks/neutral.json"}"#;
    fs::write(folder.join("gameplay/timeline.json"), format!("[{attack}, {attack}]")).unwrap();

    let catalog = Catalog::strict(&dir.0).unwrap();
    let file = folder.join("gameplay/attacks/neutral.json");
    let reject = || {
        let error = catalog.rows[0].play().unwrap_err();
        assert!(error.contains("neutral.json"), "{error}");
        assert_eq!(catalog.rows[0].load(false).unwrap_err(), error);
        assert_eq!(preflight::report(&dir.0)["error"], error);
    };
    reject();
    fs::write(&file, "{").unwrap();
    reject();

    // Check assembly alone. This small document is not a playable simulation.
    fs::write(file, r#"{ "name": "Two words", "length": 1.20 }"#).unwrap();
    let (source, _) = mvs_fighter_format::author::simulation(&manifest).unwrap();
    assert_eq!(source, br#"{"timeline":[{"name":"Two words","length":1.20},{"name":"Two words","length":1.20}]}"#);
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn splitting_a_playable_fighter_preserves_each_digest_until_content_changes() {
    use serde_json::{Value, json};

    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = super::fixture::presented("modular-full", &store);
    let folder = dir.0.join("a");
    let read = |file: &str| serde_json::from_slice::<Value>(&fs::read(folder.join(file)).unwrap()).unwrap();
    let write = |file: &str, doc: &Value| fs::write(folder.join(file), serde_json::to_vec(doc).unwrap()).unwrap();
    let split = |file: &str, value: &mut Value| {
        assert!(value.is_object(), "{file}");
        let path = folder.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
        *value = json!({"$include":file});
    };
    let check = || {
        let report = preflight::report(&dir.0);
        assert_eq!(report["ok"], true, "{report}");
        let play = Catalog::strict(&dir.0).unwrap().rows[0].play().unwrap();
        assert_eq!(report["packages"][0]["play_digest"], play.iter().map(|x| format!("{x:02x}")).collect::<String>());
        report["packages"][0].clone()
    };

    // Serialize both forms from the same values to keep key order and number spelling.
    let mut sim = read("simulation.json");
    let mut view = read("presentation.json");
    write("simulation.json", &sim);
    write("presentation.json", &view);
    let original = check();
    split("gameplay/attacks/down.json", &mut sim["timeline"]["montages"]["Shaggy_Heavy_D_Montage"]);
    split("gameplay/timeline.json", &mut sim["timeline"]);
    split("gameplay/movement.json", &mut sim["motion"]);
    split("presentation/hud.json", &mut view["hud"]);
    write("simulation.json", &sim);
    write("presentation.json", &view);
    assert_eq!(check(), original);

    let mut motion = read("gameplay/movement.json");
    motion["walk"] = json!(motion["walk"].as_f64().unwrap() + 1.);
    write("gameplay/movement.json", &motion);
    let faster = check();
    assert_ne!(original["play_digest"], faster["play_digest"]);
    assert_eq!(original["visual_digest"], faster["visual_digest"]);
    assert_ne!(original["revision"], faster["revision"]);

    let mut hud = read("presentation/hud.json");
    hud["enraged"] = json!(false);
    write("presentation/hud.json", &hud);
    let edited = check();
    assert_eq!(faster["play_digest"], edited["play_digest"]);
    assert_ne!(faster["visual_digest"], edited["visual_digest"]);
    assert_ne!(faster["revision"], edited["revision"]);

    // These are valid JSON. The typed loaders must still point to the source file.
    hud["enraged"] = json!("invalid");
    write("presentation/hud.json", &hud);
    let error = dir.read().unwrap_err();
    assert!(error.contains("hud.json"), "{error}");
    let catalog = Catalog::strict(&dir.0).unwrap();
    catalog.rows[0].play().unwrap();

    motion["walk"] = json!("invalid");
    write("gameplay/movement.json", &motion);
    let error = catalog.rows[0].play().unwrap_err();
    assert!(error.contains("movement.json"), "{error}");
}
