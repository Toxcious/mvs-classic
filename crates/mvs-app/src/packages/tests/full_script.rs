//! Round-trip a presented simulation with a guest through discovery, preflight and Lab restart.
use super::{A, discover, fixture, key, preflight};
use crate::prepare::{PrepKey, PrepareJob};
use mvs_sim::{input::NO_INPUT, package::script::inspect, state::hash_of};
use mvs_store::Store;
use std::fs;

const SCRIPT: &str = "\n[script]\nabi=1\nwords=['stamp','spare']\nreset='stock'\n";
const ATTACK: &str = "Shaggy_Heavy_D_Montage";

fn guest(moves: &[&str], stamp: i32) -> Vec<u8> {
    let names = if moves.is_empty() { String::new() } else { format!("moves={},", moves.join(",")) };
    wat::parse_str(format!(
        r#"(module
            (@custom "mvs.names" "words=stamp,spare,\0a{names}")
            (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
            (memory (export "memory") 1 1)
            (func (export "before_control") i32.const 0 i32.const {stamp} call $write)
            (func (export "hit_given") (param f32)))"#
    ))
    .unwrap()
}

#[test]
#[ignore = "needs MVS_STORE"]
fn full_script_checks_names_and_local_attack_rows() {
    let store = Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = fixture::presented("full-script-names", &store);
    let header = dir.0.join("a/fighter.toml");
    let module = header.with_extension("wasm");
    let base = fs::read_to_string(&header).unwrap() + SCRIPT;
    let reject = |text: &str, field: &str| {
        fs::write(&header, text).unwrap();
        let error = dir.read().unwrap_err();
        assert!(error.contains(field), "expected {field}, got {error}");
        assert_eq!(preflight::report(&dir.0)["error"], error);
    };
    reject(&base, "fighter.wasm");
    fs::write(&module, guest(&[], 7)).unwrap();
    reject(&base.replace("abi=1", "abi=2"), "script.abi");
    reject(&base.replace("stock", "never"), "script.reset");
    reject(&format!("{base}typo=true"), "typo");
    reject(&base.replace("'stamp','spare'", "'spare','stamp'"), "script.words differs");
    fs::write(&header, &base).unwrap();
    let stock = dir.read().unwrap();
    fs::write(&header, base.replace("stock", "match")).unwrap();
    let whole_match = dir.read().unwrap();
    assert_ne!(stock.0[0].play, whole_match.0[0].play);
    assert_eq!(stock.0[0].visual, whole_match.0[0].visual);

    fs::write(&module, guest(&[ATTACK, "Missing"], 7)).unwrap();
    reject(&format!("{base}moves=['{ATTACK}','{ATTACK}']"), "repeated script.moves");
    reject(&format!("{base}moves=['Missing','{ATTACK}']"), "script.moves differs");
    // Both names match the guest. The missing attack must still fail at simulation binding.
    reject(&format!("{base}moves=['{ATTACK}','Missing']"), "script.moves[1]");
}

#[test]
#[ignore = "needs MVS_STORE"]
fn full_script_pins_gameplay_and_recovers_after_a_failed_reload() {
    let store = Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = fixture::presented("full-script-reload", &store);
    let header = dir.0.join("a/fighter.toml");
    let module = header.with_extension("wasm");
    let text = fs::read_to_string(&header).unwrap();
    fs::write(&header, format!("{text}{SCRIPT}moves=['{ATTACK}']")).unwrap();
    fs::write(&module, guest(&[ATTACK], 7)).unwrap();
    let mut active = key(discover(&dir), A, "shaggy");
    active.packages = active.packages.select(&active.setup).unwrap();
    let run = |k: &PrepKey| PrepareJob::headless(k.clone(), store.clone()).run().unwrap().world;
    let mut live = run(&active);
    let old = &active.packages.0[0];
    let report = preflight::report(&dir.0);
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["packages"][0]["revision"], old.revision());
    assert_eq!(report["packages"][0]["moves"], 27);
    assert!(inspect(&live, live.players[1]).is_none());

    fs::write(&module, b"broken").unwrap();
    let error = discover(&dir).select(&active.setup).unwrap_err();
    assert!(error.contains("fighter.wasm") && error.contains("Wasm"), "{error}");
    let mut restart = run(&active);
    for tick in 0..120 {
        live.step(&[NO_INPUT; 2]);
        restart.step(&[NO_INPUT; 2]);
        assert_eq!(hash_of(&live), hash_of(&restart), "tick {tick}");
    }
    assert_eq!(inspect(&live, live.players[0]).unwrap().words, &[7, 0]);

    fs::write(&module, guest(&[ATTACK], 9)).unwrap();
    let repaired = key(dir.read().unwrap(), A, "shaggy");
    let new = &repaired.packages.0[0];
    assert_ne!(old.play, new.play);
    assert_ne!(old.digest, new.digest);
    assert_eq!(old.visual, new.visual);
    let mut fresh = run(&repaired);
    for _ in 0..120 {
        fresh.step(&[NO_INPUT; 2]);
    }
    assert_eq!(inspect(&fresh, fresh.players[0]).unwrap().words, &[9, 0]);
    assert_eq!(inspect(&live, live.players[0]).unwrap().words, &[7, 0]);

    let view = dir.0.join("a/presentation.json");
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&view).unwrap()).unwrap();
    doc["hud"]["enraged"] = serde_json::Value::Bool(false);
    fs::write(view, serde_json::to_vec(&doc).unwrap()).unwrap();
    let edited = dir.read().unwrap();
    assert_eq!(edited.0[0].play, new.play);
    assert_ne!(edited.0[0].visual, new.visual);
    assert_ne!(edited.0[0].digest, new.digest);
}
