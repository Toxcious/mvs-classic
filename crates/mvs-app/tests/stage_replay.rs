//! A private process for a fixed stage catalog with the included map switched off.

use std::fs;

use mvs_app::replay::file::{self, Header, ReplayFile, ReplayKind};
use mvs_app::replay::stage::StageRevision;
use mvs_app::replay::{list, play};
use mvs_protocol::weather::{SkyPick, TimePick, Weather};
use mvs_stage::package;

/// Run Switchyard on its own and with a rule. The recorder chooses the format.
/// A seek must put both scripts back at the right tick.
fn scripted_round(store: &mvs_store::Store, profile: &std::path::Path, with_rule: bool) {
    use mvs_app::replay::record::{self, Begin, Recorder};
    use mvs_app::rules;
    use mvs_sim::{InputState, World};
    use std::sync::Arc;

    let stage = package::find("map_stage_other").unwrap();
    let mut setup = mvs_app::run::default_setup();
    setup.allow_hazards = true;
    let mut data = mvs_data::GameData::load(&store.base(), &["shaggy"], &stage.layout.base).unwrap();
    mvs_stage::apply(&mut data, &stage.layout, &|_| None).unwrap();
    assert!(stage.resident().is_some());
    let data = Arc::new(data);
    let seed = 12;
    let mut world = World::new(data.clone(), seed, &setup).unwrap();
    let mut refs = Vec::new();
    if with_rule {
        let mods = profile.join("mods");
        let rain = mods.join("Rain");
        fs::create_dir_all(&rain).unwrap();
        let manifest = include_str!("../../../examples/rules/MeteorShower/mutator.toml");
        let script = include_str!("../../../examples/rules/scripts/shower.wat");
        fs::write(
            rain.join("mutator.toml"),
            manifest.replace("interval = 180", "script = \"rule.wasm\"\nsettings = [180]"),
        )
        .unwrap();
        fs::write(rain.join("rule.wasm"), wat::parse_str(script).unwrap()).unwrap();
        let catalog = rules::scan_for_play(&mods, |_| true);
        refs.push(catalog.entries[0].reference());
        assert_eq!(refs[0].settings, [180]);
        rules::activate(catalog).unwrap();
        world.activate_rules(rules::active().resolve(&refs).unwrap()).unwrap();
    }
    let mut bots = mvs_app::run::match_bots(&mut world);
    let begin = Begin {
        kind: if with_rule { ReplayKind::Custom } else { ReplayKind::LocalPlay },
        setup,
        seed,
        stage: stage.layout.base.clone(),
        map: Some(stage.map.clone()),
        weather: Weather::DEFAULT,
        me: 0,
        names: Vec::new(),
        content: "test".into(),
        data: profile.to_owned(),
    };
    let mut rec = Recorder::new(begin, &world).unwrap();
    let end = play::CHECK_EVERY + 300;
    let mut warned = false;
    for tick in 0..end {
        world.events.clear();
        let mut inputs = [InputState::default(); 2];
        inputs[0].attack = tick.is_multiple_of(30);
        play::think(&mut world, &mut bots, &mut inputs, false);
        world.step(&inputs);
        warned |= world.custom_rules.markers().next().is_some();
        rec.push(&inputs, &world);
    }
    let state = world.stage_logic().unwrap();
    assert!(state.tick > 0 && state.fault.is_none());
    assert_eq!(warned, with_rule);
    let file = rec.finish(&world, None).unwrap();
    assert_eq!(file.header.format, if with_rule { file::FORMAT } else { file::STAGE_FORMAT });
    assert_eq!(file.header.dependencies.rules, refs);
    assert_eq!(file.header.stage_package.as_ref().unwrap().digest, stage.digest);
    let folder = profile.join("replays");
    let header = file.header.clone();
    // The writer must snapshot the revision used by the world even after an edit.
    let script_path = stage.folder.as_ref().unwrap().join("stage.toml");
    let original = fs::read(&script_path).unwrap();
    fs::write(&script_path, "changed").unwrap();
    record::write(file, folder.clone());
    record::settle();
    fs::write(script_path, original).unwrap();
    let path = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|path| file::read_header(path).is_ok_and(|h| h == header))
        .expect("recorded match");
    assert!(profile.join("replay-mods").is_dir());
    let start = play::start_of_in(&path, "test", profile).unwrap();
    let mut again = World::new(data, seed, &start.setup).unwrap();
    again.activate_rules(start.custom_rules).unwrap();
    let mvs_app::app::MatchKind::Playback { file: Some(replay) } = start.kind else { panic!("no playback") };
    let mut playback = play::Playback::new(*replay);
    let mut bots = mvs_app::run::match_bots(&mut again);
    for to in [end, play::CHECK_EVERY + 20, end] {
        playback.seek_to(&mut again, &mut bots, to);
        assert!(playback.seek_steps(&mut again, &mut bots, &mut Vec::new(), end).is_none());
        assert_eq!(playback.drifted, None);
        if to == end {
            assert_eq!(record::hash(&again), record::hash(&world));
        }
    }
}

/// Unlike playback, new matches must see only active packages. Use the same catalog here
/// so this also exercises two layouts on one base without changing any other test's library.
fn new_match_maps(profile: &std::path::Path) {
    use mvs_sim::setup::TeamStyle::{FreeForAll, OneVsOne, TwoVsTwo};
    let active = mvs_ui::bundle::selectable_layouts();
    assert!(!active.iter().any(|l| l.key == "moonbridge"));
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no dev store, skipping the scripted round and menu projection");
        return;
    };
    if store.version(mvs_data::KIND).is_some() {
        scripted_round(&store, profile, false);
        scripted_round(&store, profile, true);
    } else {
        eprintln!("no game data, skipping the scripted round");
    }
    if store.version("ui").is_none() {
        eprintln!("no menu data, skipping the menu projection");
        return;
    }
    let bundle = mvs_ui::Bundle::load(&store, "menu").unwrap();
    let menu = bundle.menu.as_ref().unwrap();
    assert!(!menu.maps.contains_key("map_custom_moonbridge"));
    for (map, name) in [("map_stage_landing", "Landing"), ("map_stage_other", "Other")] {
        let stage = &menu.maps[map];
        assert_eq!(stage.display_name, name);
        assert_eq!(stage.slug, map);
        assert!(menu.offline_maps_local.contains(&stage.slug));
        assert!(!menu.offline_maps.contains(&stage.slug), "{map} should not appear in solo modes");
        assert!(stage.rotations.iter().all(|r| r.starts_with("Custom")));
        assert!(bundle.match_map_fits(map, OneVsOne, false));
        for style in [TwoVsTwo, FreeForAll] {
            assert!(bundle.match_map_fits(map, style, false));
            assert!(bundle.match_map_fits(map, style, true));
        }
    }
    assert_ne!(menu.maps["map_stage_landing"].level, menu.maps["map_stage_other"].level);
    assert_ne!(menu.maps["map_stage_landing"].texture, menu.maps["map_stage_other"].texture);
}

#[test]
fn watch_checks_the_exact_stage_and_still_opens_hidden_moonbridge() {
    let dir = std::env::temp_dir().join(format!("mvs-replay-stage-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let folder = dir.join("My Landing");
    package::landing(&folder, "landing", "Landing").unwrap();
    let p = package::load(&folder).unwrap();
    let needed = StageRevision {
        id: p.id.clone(),
        gameplay: p.gameplay.clone(),
        presentation: p.presentation.clone(),
        digest: p.digest.clone(),
        script_api: mvs_script::Interface::Stage.namespace().into(),
    };
    let mut layout = p.layout.clone();
    let weather = Weather::new(TimePick::Random, SkyPick::Thunder);
    let mut replay = ReplayFile {
        header: Header {
            format: file::STAGE_FORMAT,
            protocol: mvs_protocol::version::PROTOCOL,
            version: mvs_version::VERSION.into(),
            content: "test".into(),
            setup: file::wire_of(&mvs_app::run::default_setup()).unwrap(),
            spare_opponents: false,
            seed: 1,
            stage: layout.base.clone(),
            map: Some(p.map.clone()),
            stage_package: Some(needed),
            dependencies: Default::default(),
            weather,
            kind: ReplayKind::LocalPlay,
            me: 0,
            inputs: 2,
            humans: vec![],
            names: vec![],
            date: String::new(),
            ticks: 0,
            ended: false,
            winners: vec![],
        },
        streams: vec![],
        events: vec![],
        hashes: vec![],
    };
    let other = dir.join("Same base");
    mvs_stage::logic::make_switchyard(&other, "other", "Other").unwrap();
    let mut catalog = package::scan_indexed(&dir, |_, _| true, |stage| !stage.included(), |_| None, false);
    assert!(catalog.errors.is_empty(), "{:?}", catalog.errors);
    assert_eq!(catalog.stages.len(), 2);
    assert!(catalog.stages.iter().all(|s| s.files.is_empty() && s.resident().is_none()));
    catalog.disabled.push("map_stage_off".into());
    package::activate_catalog(catalog).unwrap();
    new_match_maps(&dir);
    let path = dir.join("round.mvsreplay");
    let watch = |f: &ReplayFile| {
        fs::write(&path, f.to_bytes()).unwrap();
        play::start_of_in(&path, "test", &dir)
    };
    let start = watch(&replay).unwrap();
    assert_eq!(start.map, replay.header.map);
    assert_eq!(start.weather, weather);
    assert_eq!(ReplayFile::read(&path).unwrap(), replay);
    assert!(list::entries(&dir)[0].playable);
    for field in ["id", "gameplay", "presentation", "digest", "scriptApi"] {
        let mut bad = replay.clone();
        let mut value = serde_json::to_value(&bad.header.stage_package).unwrap();
        value[field] = "different".into();
        bad.header.stage_package = serde_json::from_value(value).unwrap();
        assert!(watch(&bad).is_err(), "{field}");
    }
    let mut bad = replay.clone();
    bad.header.map = Some("map_stage_other".into());
    assert!(watch(&bad).is_err(), "another package with the same base");
    for id in ["off", "missing"] {
        bad.header.map = Some(format!("map_stage_{id}"));
        bad.header.stage_package.as_mut().unwrap().id = id.into();
        let err = watch(&bad).unwrap_err();
        let row = &list::entries(&dir)[0];
        assert!(!row.playable && !row.map_gone);
        let problem = row.mod_problem.as_ref().unwrap().message();
        assert!(err.contains(&problem) && problem.contains(id));
        let expected = if id == "off" {
            mvs_ui::menu::custom_text::replay_stage_disabled(id)
        } else {
            mvs_ui::menu::custom_text::replay_stage_missing(id, &bad.header.stage_package.as_ref().unwrap().digest)
        };
        assert_eq!(problem, expected);
    }
    fs::write(&path, replay.to_bytes()).unwrap();
    assert!(list::entries(&dir)[0].playable);
    layout.snowy = !layout.snowy;
    fs::write(folder.join("layout.json"), serde_json::to_vec(&layout).unwrap()).unwrap();
    assert!(play::start_of_in(&path, "test", &dir).is_err(), "edited since listing");
    fs::remove_dir_all(&folder).unwrap();
    assert!(play::start_of_in(&path, "test", &dir).is_err(), "deleted since listing");
    let old = "map_custom_moonbridge";
    assert!(package::find(old).is_none());
    replay.header.format = 2;
    replay.header.stage_package = None;
    replay.header.stage.clone_from(&package::included().layout.base);
    replay.header.map = Some(old.into());
    assert_eq!(watch(&replay).unwrap().map.as_deref(), Some(old));
    assert!(list::entries(&dir)[0].playable);
    assert_eq!(mvs_stage::layout_of_map(old).unwrap().stage_name(), "Custom_moonbridge");
    fs::remove_dir_all(&dir).unwrap();
}
