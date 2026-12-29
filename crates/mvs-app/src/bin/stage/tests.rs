//! A creator can keep notes in a working folder without shipping them to players.

use super::*;

#[test]
fn starts_need_support_inside_the_blast_box_even_with_hazards_off() {
    let Ok(store) = Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("skip: no dev store");
        return;
    };
    let store = store.base();
    let temp = Scratch::new().unwrap();
    let folder = temp.0.join("landing");
    package::landing(&folder, "trial_floor", "Landing").unwrap();
    let mut p = read(&folder).unwrap();
    let mut stage = validate(&store, &p, &[]).unwrap().stage;
    let fits = |st: &mvs_data::StageData| {
        mvs_sim::world::starts::big_match_starts_ok(st, mvs_sim::setup::TeamStyle::FreeForAll)
    };
    assert!(fits(&stage));
    for markers in [&mut stage.spawns, &mut stage.respawns] {
        markers.truncate(4);
        for (marker, y) in markers.iter_mut().zip([75., -75., 225., -225.]) {
            marker.loc[1] = y;
        }
    }
    assert!(fits(&stage), "room to place the extra starts on the deck");
    stage.blast_boxes[mvs_stage::BLAST_BOX].y = vec![-290., 290.];
    assert!(mvs_ui::bundle::small_starts(&stage));
    assert!(!fits(&stage), "extra starts would be outside the blast box");

    let check = |p: &Package| validate(&store, p, &[]).map(|_| ());
    p.layout.floor.center.as_mut().unwrap()[2] -= 10_000.;
    assert!(check(&p).is_err());
    p.layout.solids.push(
        serde_json::from_value(json!({
            "id":0,"kind":"box","name":"deck","center":[0,0,-20],"halfExtent":[160,2528,20],
            "flags":2043,"profile":"Floor"
        }))
        .unwrap(),
    );
    check(&p).unwrap();
    p.layout.solids[0].center[0] = 300.;
    assert!(check(&p).is_err(), "deck misses the fight plane");
    p.layout.solids[0].center[0] = 0.;
    p.layout.solids[0].flags |= mvs_sim::consts::SOLID_ONE_WAY;
    assert!(check(&p).is_err(), "one-way solids do not block fighters");
    p.layout.solids[0].flags &= !mvs_sim::consts::SOLID_ONE_WAY;
    for (disabled, hazard) in [(true, false), (false, true), (false, false)] {
        let deck =
            mvs_stage::logic::Object { name: "deck".into(), solid: Some(0), disabled, hazard, ..Default::default() };
        p.logic = Some(mvs_stage::logic::Logic { objects: vec![deck], ..Default::default() });
        assert_eq!(check(&p).is_ok(), !disabled && !hazard);
    }
}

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
        assert_eq!(case["replayed_steps"], mvs_sim::setup::MATCH_START_TICKS - 1 + 600);
        assert_eq!(case["checks"], 5);
    }
}
