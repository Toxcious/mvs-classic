//! Verify local slots, compatibility and both ways to replay saved settings.
use super::file::{MAX_BYTES, decode};
use super::*;
use mvs_sim::sandbox::{
    Boundary, Environment, Formation, Setting, SpawnKind,
    build::{self, Block, UNIT},
};

fn example() -> Scenario {
    Scenario {
        name: "Drill".into(),
        icon: 4,
        format: FORMAT,
        game: mvs_version::VERSION.into(),
        needs: Requirements {
            stage: "test".into(),
            stage_revision: None,
            fighters: vec!["a".into(), "b".into()],
            packages: vec![],
        },
        seed: 1,
        setup: vec![Command::Set(Target::All, Setting::Shots(20))],
        checkpoint: Some(Checkpoint {
            root: 34,
            end: 42,
            steps: vec![[0; 22]; 2],
            edits: vec![Edit { tick: 1, command: Command::World(Default::default()) }],
        }),
        tracks: vec![vec![[0; 22]]],
    }
}

#[test]
fn legacy_slots_keep_settings_and_tracks_but_never_replay_obsolete_commands() {
    let mut old = serde_json::to_value(example()).unwrap();
    old.as_object_mut().unwrap().remove("icon");
    old["setup"].as_array_mut().unwrap().push(serde_json::json!({"PauseRules":false}));
    let load = |value: &serde_json::Value| decode(&serde_json::to_vec(value).unwrap());
    let saved = load(&old).unwrap();
    assert_eq!(saved.icon, 0);
    assert_eq!(saved.setup, example().setup);
    assert!(saved.checkpoint.is_some());
    let mut edited = old.clone();
    edited["checkpoint"]["edits"][0]["command"] = serde_json::json!({"UpdateRule":[0, {}]});
    assert!(load(&edited).unwrap().checkpoint.is_none());
    old["setup"].as_array_mut().unwrap().push(serde_json::json!({"AddRule":{}}));
    let saved = load(&old).unwrap();
    assert_eq!(saved.setup, example().setup);
    assert_eq!(saved.tracks, example().tracks);
    assert!(saved.checkpoint.is_none());
    old["setup"].as_array_mut().unwrap().push(serde_json::json!({"Unknown":{}}));
    assert!(load(&old).is_err());
}

#[test]
fn build_presets_allow_one_final_room_and_keep_the_exact_edit_order() {
    let square = Block { turns: 0, kind: Default::default(), x: 0., y: UNIT, w: UNIT, h: UNIT };
    let room = Command::Build(vec![square, Block { x: 2. * UNIT, ..square }]);
    let clear = Command::Build(Vec::new());
    let mut presets = Presets { players: 2, ..Presets::default() };
    presets.reset();
    let changes = [room.clone(), clear.clone(), room.clone()];
    for cmd in &changes {
        presets.command(cmd);
    }
    let mut file = Scenario { checkpoint: presets.checkpoint, ..example() };
    file.setup.push(room.clone());
    let load = |file: &Scenario| decode(&serde_json::to_vec(file).unwrap());
    let saved = load(&file).unwrap();
    let edits = saved.checkpoint.unwrap().edits;
    assert!(edits.iter().map(|edit| &edit.command).eq(&changes));

    file.setup.push(room);
    assert!(load(&file).is_err());
    file.setup.pop();
    file.setup.push(Command::Set(Target::Me, Setting::Size(2.)));
    assert!(load(&file).is_err());
    file.setup = vec![clear];
    assert!(load(&file).is_err());
    file.setup = vec![Command::Build(vec![Block { h: 0., ..square }])];
    assert!(load(&file).is_err());
}

#[test]
fn large_layout_edits_stop_recording_before_they_exhaust_the_file_budget() {
    let mut presets = Presets { players: 2, ..Presets::default() };
    presets.reset();
    let room: Vec<_> = (0_u16..512)
        .map(|i| Block { turns: 0, kind: Default::default(), x: f32::from(i) * UNIT, y: UNIT, w: UNIT, h: UNIT })
        .collect();
    let count = file::BLOCK_BUDGET / room.len();
    let command = Command::Build(room);
    for _ in 0..count {
        presets.command(&command);
    }
    assert!(presets.checkpoint.is_some());
    presets.command(&command);
    assert!(presets.checkpoint.is_none());
    presets.reset();
    presets.command(&command);
    assert_eq!(presets.checkpoint.as_ref().unwrap().edits.len(), 1);
}

#[test]
fn reject_invalid_scenarios_before_applying_a_single_command() {
    let encoded = serde_json::to_string(&example()).unwrap();
    assert!(decode(encoded.as_bytes()).is_ok());
    let extra = encoded.replacen('{', r#"{"script":"run","#, 1);
    assert!(decode(extra.as_bytes()).is_err());
    let mut scenario = example();
    scenario.icon = words::ICONS.len();
    assert!(decode(&serde_json::to_vec(&scenario).unwrap()).is_err());
    scenario = example();
    scenario.checkpoint.as_mut().unwrap().edits[0].tick = 2;
    assert!(scenario.validate().is_err());
    scenario = example();
    scenario.tracks[0][0][6..10].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(scenario.validate().is_err());
    scenario = example();
    scenario.setup.push(Command::Spawn(Spawn { kind: SpawnKind::Bot("../file".into()), ..Default::default() }));
    assert!(scenario.validate().is_err());
    scenario = example();
    scenario.setup.push(Command::WheelDamage { target: Target::One(0), sudden_death: false, loan: Some([10., 20.]) });
    assert!(scenario.validate().is_err());
    scenario = example();
    scenario.tracks[0].resize(3601, [0; 22]);
    assert!(decode(&serde_json::to_vec(&scenario).unwrap()).is_err());
    assert!(decode(&vec![0; MAX_BYTES + 1]).is_err());
}

#[test]
fn package_display_names_are_never_used_as_paths() {
    let mut scenario = example();
    let id = "mod.local.example".to_owned();
    scenario.needs.fighters[0] = id.clone();
    scenario.needs.packages.push(crate::replay::deps::FighterRef {
        id,
        name: "Example: A/B".into(),
        version: 1,
        play: "a".repeat(64),
        visual: "b".repeat(64),
        revision: "c".repeat(64),
    });
    let bytes = serde_json::to_vec(&scenario).unwrap();
    assert_eq!(decode(&bytes).unwrap().needs, scenario.needs);
    scenario.needs.packages[0].name.push('\n');
    assert!(scenario.validate().is_err());
}

#[test]
fn rejected_overwrite_keeps_the_last_readable_slot() {
    let folder = std::env::temp_dir().join(format!("mvs-sandbox-save-{}", std::process::id()));
    let file = folder.join("slot-01.json");
    let mut scenario = example();
    save(&file, &scenario).unwrap();
    assert_eq!(title(&file), Some(("Drill".into(), 4)));
    assert_eq!(read(&file).unwrap().icon, 4);
    let pending = file.with_extension(format!("{}.part", std::process::id()));
    std::fs::write(&pending, b"busy").unwrap();
    scenario.name = "Replacement".into();
    assert!(save(&file, &scenario).is_err());
    assert_eq!(read(&file).unwrap().name, "Drill");
    std::fs::remove_file(pending).unwrap();
    scenario.name = "Broken".into();
    scenario.setup.push(Command::Set(Target::Me, Setting::Gravity(f32::NAN)));
    assert!(save(&file, &scenario).is_err());
    assert_eq!(read(&file).unwrap().name, "Drill");
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(folder).unwrap();
}

// A command list can pass format validation but still use an unavailable target, an unspawnable
// bot, or a stale binding. Exercise both ways a player can move the same drill to another Lab.
#[test]
fn play_exact_and_settings_only_presets() {
    use crate::highlight::keep::Kept;
    use mvs_sim::{MatchSetup, input::NO_INPUT, setup::MatchPlayer};
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("skip: no store for Lab Tools example playback");
        return;
    };
    let keys = ["shaggy", "batman"];
    let data = mvs_data::GameData::load(&store, &keys, "trainingroomsmall").unwrap();
    let config = MatchSetup {
        players: keys.into_iter().map(|k| MatchPlayer { character: Some(k.into()), ..Default::default() }).collect(),
        ..Default::default()
    };
    let mut root = World::new(std::sync::Arc::new(data), 5, &config).unwrap();
    for _ in 0..90 {
        root.events.clear();
        root.step(&[NO_INPUT; 2]);
    }
    sandbox::enable(&mut root);
    let initial = hash_of(&root);
    let start = || Kept { tick: 0, world: sandbox::fork(&root), bots: vec![None; 2] };
    let options = |w: &World| sandbox::fighters(w).into_iter().map(|f| sandbox::settings(w, f)).collect::<Vec<_>>();
    // Paused edits cannot wait for the next sim tick to drain the fighter's event queue.
    let mut frozen = start();
    for i in 0..100 {
        let cmd = Command::Refill { target: Target::One(1), slot: Some(0), empty: i % 2 == 0 };
        checkpoint::apply_setup(&mut frozen, &[cmd]).unwrap();
        for &id in &frozen.world.players {
            let f = frozen.world.fighter(id);
            assert!(f.events.is_empty() && f.controls.ui_state_ops.is_empty());
        }
    }
    let env = root.sandbox.as_ref().unwrap().environment;
    let bot = || SpawnKind::Bot("random".into());
    use Command::Set;
    use Setting::*;
    use Target::{All, Me};
    let bounds = root.stage.blast;
    let left =
        Block { turns: 0, kind: Default::default(), x: bounds.left + 150., y: bounds.top - 150., w: UNIT, h: UNIT };
    let right = Block { x: bounds.right - 150., ..left };
    let samples = [
        vec![Command::Build(vec![left]), Command::Build(vec![]), Command::Build(vec![left, right])],
        vec![Command::Build(vec![left, right]), Command::Build(vec![])],
        vec![Set(All, Knockback(100.0))],
        vec![
            Set(All, Shots(20)),
            Set(All, Spread(90.0)),
            Set(All, InfiniteAmmo(true)),
            Set(All, UnlimitedObjects(true)),
            Set(All, Cooldown(0.0)),
        ],
        vec![Command::Spawn(Spawn {
            kind: bot(),
            count: 8,
            size: 0.25,
            spacing: 70.0,
            endless: true,
            ..Default::default()
        })],
        vec![
            Set(Me, Size(3.0)),
            Set(Me, Armor(true)),
            Command::Spawn(Spawn { kind: bot(), count: 4, formation: Formation::Arc, ..Default::default() }),
        ],
        vec![Command::World(Environment { gravity: 0.0, ..env }), Set(All, InfiniteAir(true))],
        vec![Command::World(Environment { freeze_shots: true, ..env }), Set(All, Frozen(true)), Set(Me, Frozen(false))],
        vec![
            Command::World(Environment { boundary: Boundary::Bounce, bounce_shots: true, ..env }),
            Set(All, Knockback(5.0)),
        ],
        vec![Command::Spawn(Spawn { count: 6, formation: Formation::Scatter, ..Default::default() })],
        vec![Set(All, Damage(5.0)), Set(All, DamageTaken(5.0))],
    ];
    for (index, commands) in samples.into_iter().enumerate() {
        let mut current = start();
        checkpoint::apply_setup(&mut current, &commands).unwrap();
        let mut checkpoint = Checkpoint::from_setup(initial, commands).unwrap();
        let inputs = [InputState { jump: true, ..NO_INPUT }, NO_INPUT];
        current.world.events.clear();
        current.world.step(&inputs);
        checkpoint.steps.extend(inputs.iter().map(mvs_net::codec::encode));
        let edit = Command::Set(Target::Me, Setting::Speed(1.5));
        sandbox::apply(&mut current.world, &edit).unwrap();
        checkpoint.edits.push(Edit { tick: 1, command: edit });
        checkpoint.end = hash_of(&current.world);
        let scenario = Scenario { setup: setup(&current.world).unwrap(), checkpoint: Some(checkpoint), ..example() };
        let saved = decode(&serde_json::to_vec(&scenario).unwrap()).unwrap();
        let restored = saved.checkpoint.unwrap().play(start(), 2).unwrap();
        assert_eq!(hash_of(&restored.world), hash_of(&current.world), "example {index}");
        assert_eq!(setup(&restored.world).unwrap(), saved.setup, "example {index}");
        assert_eq!(options(&restored.world), options(&current.world), "example {index}");
        let mut portable = start();
        checkpoint::apply_setup(&mut portable, &saved.setup).unwrap();
        assert_eq!(options(&portable.world), options(&current.world), "example {index}");
        let room = build::blocks(&current.world);
        assert_eq!(build::blocks(&restored.world), room);
        assert_eq!(build::blocks(&portable.world), room);
        assert_eq!(
            saved.setup.iter().filter(|cmd| matches!(cmd, Command::Build(_))).count(),
            usize::from(!room.is_empty())
        );
        assert!(build::blocks(&root).is_empty());
        let loaded = portable.world.sandbox.as_ref().unwrap();
        let expected = current.world.sandbox.as_ref().unwrap();
        assert_eq!(loaded.environment, expected.environment);
        assert_eq!(hash_of(&root), initial);
    }

    // Each portable setup already includes the results of the draw. Rebuilding the
    // wheel must not halve, swap, or add damage to those numbers a second time.
    let damage = |w: &World| w.players.iter().map(|&id| w.fighter(id).stats.damage).collect::<Vec<_>>();
    for (key, expected) in [
        ("Chaos_FreshStart", [50., 5.]),
        ("Chaos_Shuffle", [100., 10.]),
        ("Chaos_DamageSwap", [10., 100.]),
        ("Chaos_BuyNowPayLater", [40., 0.]),
        ("Mutator_InstantKill", [300., 210.]),
    ] {
        let mut current = start();
        let edits =
            [Command::Damage(Target::One(0), 100.), Command::Damage(Target::One(1), 10.), Command::Spin(key.into())];
        checkpoint::apply_setup(&mut current, &edits).unwrap();
        for _ in 0..15 {
            current.world.step(&[NO_INPUT; 2]);
        }
        assert_eq!(damage(&current.world), expected, "{key}");
        let mut scenario = Scenario { setup: setup(&current.world).unwrap(), checkpoint: None, ..example() };
        if key == "Chaos_FreshStart" {
            // Older slots placed damage before the effect.
            scenario.setup.sort_by_key(|cmd| matches!(cmd, Command::Spin(_)));
        }
        let saved = decode(&serde_json::to_vec(&scenario).unwrap()).unwrap();
        let mut portable = start();
        checkpoint::apply_setup(&mut portable, &saved.setup).unwrap();
        let mut roster = start();
        apply_roster(&mut roster, &roster_setup(&current.world).unwrap()).unwrap();
        for restored in [&mut portable, &mut roster] {
            if key == "Chaos_Shuffle" {
                let xs = |w: &World| w.players.iter().map(|&f| w.fighter(f).body.x).collect::<Vec<_>>();
                assert_ne!(xs(&current.world), xs(&root));
                assert_eq!(xs(&restored.world), xs(&current.world));
            }
            assert_eq!(damage(&restored.world), expected, "{key}");
            for _ in 0..15 {
                restored.world.step(&[NO_INPUT; 2]);
            }
            assert_eq!(damage(&restored.world), expected, "{key}");
            if key == "Chaos_BuyNowPayLater" {
                assert_eq!(restored.world.wheel.as_ref().unwrap().risk.players[0].timed.debt, 60.);
            }
        }
    }

    // Damage can change during the draw or while it's active. Keep the fighter
    // who received Underdog even if a different player would get it now.
    for (draw, pin) in [
        ("Chaos_Underdog", None),
        ("Chaos_Underdog", Some("Chaos_Underdog")),
        ("Chaos_Underdog#Chaos_HotPotato", Some("Chaos_HotPotato")),
        ("Chaos_FreshStart#Chaos_Underdog", None),
        ("Chaos_Underdog#Chaos_DamageSwap", None),
    ] {
        let mut current = start();
        let mut edits = vec![Command::Damage(Target::One(1), 100.), Command::Spin(draw.into())];
        if let Some(key) = pin {
            edits.push(Command::Mutator(key.into(), true));
        }
        checkpoint::apply_setup(&mut current, &edits).unwrap();
        let scenario = Scenario { setup: setup(&current.world).unwrap(), checkpoint: None, ..example() };
        let saved = decode(&serde_json::to_vec(&scenario).unwrap()).unwrap();
        let mut portable = start();
        checkpoint::apply_setup(&mut portable, &saved.setup).unwrap();
        let mut roster = start();
        apply_roster(&mut roster, &roster_setup(&current.world).unwrap()).unwrap();
        for state in [&current, &portable, &roster] {
            assert_eq!(state.world.wheel.as_ref().unwrap().underdog, 1);
            assert_eq!(damage(&state.world), damage(&current.world));
            for key in draw.split('#') {
                assert_eq!(sandbox::mutators::pinned(&state.world, key), pin.is_some());
            }
        }
    }

    // An inherited wheel keeps drawing after entering the editor. Its current
    // bill cannot follow an unrelated pin back to a root with no loan.
    let loan = "Chaos_BuyNowPayLater";
    let inherited = MatchSetup { wheel: Some(mvs_sim::setup::Wheel::of(vec![loan.into()])), ..config.clone() };
    let mut origin = World::new(root.data.clone(), 5, &inherited).unwrap();
    for _ in 0..90 {
        origin.events.clear();
        origin.step(&[NO_INPUT; 2]);
    }
    sandbox::enable(&mut origin);
    let mut current = sandbox::fork(&origin);
    sandbox::apply(&mut current, &Command::Mutator("Mutator_Giant".into(), true)).unwrap();
    sandbox::apply(&mut current, &Command::Damage(Target::One(0), 75.)).unwrap();
    mvs_sim::world::wheel::change_to(&mut current, Some(0));
    assert_eq!(current.wheel.as_ref().unwrap().risk.players[0].timed.debt, 60.);
    let mut portable = Kept { tick: 0, world: origin, bots: vec![None; 2] };
    checkpoint::apply_setup(&mut portable, &setup(&current).unwrap()).unwrap();
    assert!(sandbox::mutators::pinned(&portable.world, "Mutator_Giant"));
    assert!(!sandbox::mutators::active(&portable.world, loan));
    assert_eq!(damage(&portable.world), damage(&current));

    // A regular Lab slot can join ahead of two extra bots. A target chosen before
    // the join must still point at that same bot, never at the new Lab player.
    let mut before = start();
    let spawn = Spawn { kind: SpawnKind::Bot("shaggy".into()), count: 2, ..Spawn::default() };
    let controls = [
        Command::Spawn(spawn),
        Command::Set(Target::One(2), Setting::LockDamage(true)),
        Command::Damage(Target::One(2), 87.),
        Command::Build(vec![right]),
    ];
    apply_roster(&mut before, &controls).unwrap();
    let second = sandbox::crowd::extras(&before.world)[1];
    before.world.fighter_mut(second).stats.damage = 10_020.;
    let mut edits = roster_setup(&before.world).unwrap();
    super::super::remap::commands(&mut edits, &[0, 1], &[0, 1, 3], &[0]);
    let mut replacement = config.clone();
    replacement.players[0].character = Some("batman".into());
    replacement.players.push(MatchPlayer { character: Some("shaggy".into()), bot: true, ..Default::default() });
    let mut next = World::new(root.data.clone(), 5, &replacement).unwrap();
    sandbox::enable(&mut next);
    let mut after = Kept { tick: 0, world: next, bots: vec![None; 3] };
    apply_roster(&mut after, &edits).unwrap();
    let w = &mut after.world;
    assert_eq!(build::blocks(w), &[right]);
    let extras = sandbox::crowd::extras(w);
    assert_eq!(extras.len(), 2);
    assert!(sandbox::settings(w, extras[0]).lock_damage);
    assert_eq!(w.fighter(extras[0]).stats.damage, 87.);
    assert_eq!(w.fighter(extras[1]).stats.damage, 9999.);
    assert!(!sandbox::settings(w, w.players[2]).lock_damage);
    sandbox::apply(w, &Command::Remove(Target::All)).unwrap();
    assert_eq!(sandbox::fighters(w), w.players);

    // A settings file must preserve the locked damage independently of the checkpoint.
    // The checkpoint also replays relative actions such as turning to face the other way.
    let target = Target::One(0);
    let commands = vec![
        Command::ToSpawn(target),
        Command::Turn(target),
        Command::Damage(target, 75.0),
        Command::Set(target, Setting::LockDamage(true)),
    ];
    let mut current = start();
    checkpoint::apply_setup(&mut current, &commands).unwrap();
    let mut checkpoint = Checkpoint::from_setup(initial, commands).unwrap();
    checkpoint.end = hash_of(&current.world);
    let scenario = Scenario { setup: setup(&current.world).unwrap(), checkpoint: Some(checkpoint), ..example() };
    let saved = decode(&serde_json::to_vec(&scenario).unwrap()).unwrap();
    assert_eq!(saved.setup.iter().filter(|cmd| matches!(cmd, Command::Damage(Target::One(0), _))).count(), 1);
    let mut exact = saved.checkpoint.unwrap().play(start(), 2).unwrap();
    let mut portable = start();
    checkpoint::apply_setup(&mut portable, &saved.setup).unwrap();
    for state in [&mut exact, &mut portable] {
        let w = &mut state.world;
        let f = w.players[0];
        assert!(sandbox::settings(w, f).lock_damage);
        assert_eq!(w.fighter(f).stats.damage, 75.0);
        w.fighter_mut(f).stats.damage = 10.0;
        w.step(&[NO_INPUT; 2]);
        assert_eq!(w.fighter(f).stats.damage, 75.0);
    }
    assert_eq!(hash_of(&root), initial);
}
