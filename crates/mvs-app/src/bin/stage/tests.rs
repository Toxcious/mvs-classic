//! A creator can keep notes in a working folder without shipping them to players.

use super::*;

#[test]
fn creator_archives_round_trip_without_private_work_files() {
    let temp = Scratch::new().unwrap();
    for example in ["landing", "blank", "switchyard", "moonbridge"] {
        let folder = temp.0.join(example);
        let id = format!("trial_{example}");
        create(&folder, &id, "Practice", example).unwrap();
        std::fs::write(folder.join("private.txt"), "working notes").unwrap();
        let stage = package::load(&folder).unwrap();
        let output = folder.with_extension("zip");
        let args =
            |cmd: &str, path: &Path| vec![cmd.to_owned(), folder.display().to_string(), path.display().to_string()];
        let report = run(&args("check", Path::new("--source-only"))).unwrap();
        assert_eq!(report["revision"], stage.revision);
        if example == "blank" {
            assert_eq!(report["blank"], true);
            assert!(report["base"].is_null());
            assert_eq!(report["resources"]["pbr_draws"], 4);
            assert_eq!(report["resources"]["scene_draws"], 4);
            assert_eq!(report["resources"]["particle_emitters"], 0);
            assert_eq!(report["resources"]["animated_draws"], 0);
            assert!(stage.layout.blank && stage.layout.base == mvs_stage::BLANK_BASE);
            let layout: serde_json::Value = serde_json::from_slice(&stage.files["layout.json"]).unwrap();
            assert!(layout.get("base").is_none());
            let scene = stage.scene.as_ref().unwrap();
            let deck = scene.nodes.iter().find(|node| node.id == "deck").unwrap();
            let floor = &stage.layout.floor;
            let half = deck.half.unwrap();
            assert_eq!(f64::from(half[1]), floor.half_extent.unwrap()[1]);
            assert_eq!(f64::from(deck.at[2] + half[2]), floor.center.unwrap()[2] + floor.half_extent.unwrap()[2]);
        }
        pack(&stage, &output).unwrap();
        assert!(pack(&stage, &output).is_err(), "never overwrite an existing archive");
        let entries = zip::read(&std::fs::read(&output).unwrap()).unwrap();
        assert!(entries.iter().all(|e| !e.name.ends_with("private.txt") && !e.name.ends_with("trial.json")));
        assert!(entries.iter().any(|e| e.name == format!("{id}/stage.toml")));
        // A bad save after a good check cannot fall back to the last good revision for sharing.
        fs::write(folder.join("layout.json"), "{").unwrap();
        let broken = folder.with_extension("broken.zip");
        assert!(run(&args("pack", &broken)).is_err());
        assert!(!broken.exists());
    }
}

/// Rewind from a new match, including its initial queued events, through the example's
/// transitions. The collision tests restore an already running match.
#[test]
fn switchyard_trial_replays_from_the_countdown() {
    let Ok(store) = Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no dev store; nothing checked");
        return;
    };
    let temp = Scratch::new().unwrap();
    let folder = temp.0.join("switchyard");
    create(&folder, "trial_yard", "Switchyard", "switchyard").unwrap();
    let args = ["trial".to_owned(), "--script".to_owned(), folder.join("trial.json").display().to_string()];
    let report = trial::run(&store.base(), read(&folder).unwrap(), &Options::parse(&args).unwrap()).unwrap();
    let cases = report["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2);
    for (n, case) in cases.iter().enumerate() {
        assert_eq!(case["hazards"], n == 1);
        assert_eq!(case["ticks"], 600);
        assert!(case["replayed_steps"].as_u64().unwrap() > 600);
        assert_eq!(case["checks"], 5);
    }
}
