//! The launcher and the game pin the same bytes across a folder rename. A second owner
//! of an ID must fail closed even if its manifest or script is broken.
use super::*;

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/rules")
}

#[test]
fn shipped_examples_are_disabled_until_selected_and_require_exact_agreement() {
    let mut catalog = scan(&examples());
    assert_eq!(catalog.entries.len(), 2);
    for e in &mut catalog.entries {
        assert!(e.error.is_none(), "{e:?}");
        assert!(!e.enabled);
        e.enabled = true;
    }
    let mut refs: Vec<_> = catalog.entries.iter().map(Entry::reference).collect();
    refs.sort_by(|a, b| a.id.cmp(&b.id));
    assert!(!catalog.resolve(&[]).unwrap().is_active());
    assert!(catalog.resolve(&refs).unwrap().is_active());
    assert!(catalog.supports(&refs[1..], "map_m010"));
    assert!(!catalog.supports(&refs, "map_m010"));
    refs[0].settings.push(5);
    assert_eq!(catalog.check(&refs[0]), Check::Unsupported);
    assert!(catalog.resolve(&refs).is_err());
    refs[0].settings.clear();
    refs[0].revision = "a".repeat(64);
    assert!(matches!(catalog.check(&refs[0]), Check::Different(_)));
    assert!(catalog.resolve(&refs).is_err());
    catalog.entries[0].enabled = false;
    assert_eq!(catalog.check(&catalog.entries[0].reference()), Check::Disabled);
    assert_eq!(catalog.check(&RuleRef::default()), Check::Missing);
}

#[test]
fn broken_claimant_blocks_the_other_copy_and_bad_manifests_stay_local() {
    use std::fs;
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("mvs-test-rules-{}-{unique}", std::process::id()));
    let a = root.join("renamed");
    let b = root.join("Edited");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    let original = examples().join("MeteorShower");
    let source = fs::read_to_string(original.join("mutator.toml")).unwrap();
    fs::write(a.join("mutator.toml"), &source).unwrap();
    let first = load(&a).unwrap();
    assert_eq!(first.revision, load(&original).unwrap().revision);
    let approved = |entry: &Entry| entry.revision == first.revision;
    let catalog = scan_for_play(&root, approved);
    assert_eq!(catalog.check(&first.reference()), Check::Available);
    // A changed module is hashed before approval but cannot reach the compiler at game startup.
    fs::write(a.join("mutator.toml"), source.replace("interval = 180", "script = \"rule.wasm\"")).unwrap();
    fs::write(a.join("rule.wasm"), b"broken guest").unwrap();
    let catalog = scan_for_play(&root, approved);
    assert_eq!(catalog.check(&first.reference()), Check::Disabled);
    assert!(catalog.entries[0].scripted);
    assert!(catalog.entries[0].definition.is_none());
    assert!(catalog.entries[0].error.is_none());
    assert_eq!(scan_for_play(&root, |_| true).check(&first.reference()), Check::Invalid);
    let changed = catalog.entries[0].revision.clone();
    fs::write(a.join("rule.wasm"), b"another revision").unwrap();
    assert_ne!(scan_for_play(&root, approved).entries[0].revision, changed);
    fs::write(a.join("mutator.toml"), &source).unwrap();
    assert!(!load(&a).unwrap().scripted);
    for bad in [
        source.replace("warning = 60", "warning = 2"),
        source.replace("interval = 180", "target = 2"),
        source.replace("interval = 180", "script = \"../rule.wasm\""),
        source.replace("interval = 180", "unsupported = true"),
    ] {
        fs::write(b.join("mutator.toml"), bad).unwrap();
        assert_eq!(id(&b).unwrap(), first.id);
        assert!(load(&b).is_err());
        let catalog = scan(&root);
        assert_eq!(catalog.entries.len(), 2);
        assert!(catalog.entries.iter().all(|e| e.error.is_some()));
        assert_eq!(catalog.check(&first.reference()), Check::Invalid);
        let startup = scan_for_play(&root, |_| panic!("duplicate IDs must never reach approval"));
        assert_eq!(startup.check(&first.reference()), Check::Invalid);
    }
    fs::write(b.join("mode.toml"), "").unwrap();
    assert!(load(&b).is_err());
    fs::remove_dir_all(&root).unwrap();
}

/// Keep each active choice and its original files even when the owner edits a rule mid-match.
/// The custom mode scores every 60 game ticks. The mutator makes a legal request,
/// then an invalid one, to cover both a pending warning and a deterministic script fault.
fn replay_sample() -> (PathBuf, Catalog, Vec<RuleRef>) {
    use std::fs;
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let data = std::env::temp_dir().join(format!("mvs-test-rule-replay-{}-{unique}", std::process::id()));
    let mods = data.join("mods");
    let a = mods.join("score");
    let b = mods.join("fall");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir(&b).unwrap();
    fs::write(
        a.join("mode.toml"),
        r#"format=1
id="score"
name="Score"
version="1"
script="rule.wasm"
settings=[60,0]
target=3
"#,
    )
    .unwrap();
    fs::write(
        a.join("rule.wasm"),
        wat::parse_str(
            r#"(module
        (import "mvs_mode_v1" "input" (func $input (param i32) (result i32)))
        (import "mvs_mode_v1" "setting" (func $setting (param i32) (result i32)))
        (import "mvs_mode_v1" "score" (func $score (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "tick")
          (if (i32.eqz (i32.rem_u (call $input (i32.const 0)) (call $setting (i32.const 0))))
            (then (call $score (call $setting (i32.const 1)) (i32.const 1))))))"#,
        )
        .unwrap(),
    )
    .unwrap();
    let rain = fs::read_to_string(examples().join("MeteorShower/mutator.toml")).unwrap();
    fs::write(b.join("mutator.toml"), rain.replace("interval = 180", "script = \"rule.wasm\"")).unwrap();
    fs::write(
        b.join("rule.wasm"),
        wat::parse_str(
            r#"(module
        (import "mvs_mutator_v1" "input" (func $input (param i32) (result i32)))
        (import "mvs_mutator_v1" "effect" (func $effect (param i32 i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "tick")
          (if (i32.eq (call $input (i32.const 0)) (i32.const 60))
            (then (call $effect (i32.const 0) (i32.const 0) (i32.const 0))))
          (if (i32.eq (call $input (i32.const 0)) (i32.const 70))
            (then (call $effect (i32.const 7) (i32.const 0) (i32.const 0))))))"#,
        )
        .unwrap(),
    )
    .unwrap();
    let catalog = scan_for_play(&mods, |_| true);
    assert_eq!(catalog.entries.len(), 2);
    let refs = catalog.entries.iter().map(Entry::reference).collect();
    (data, catalog, refs)
}

#[test]
fn replay_requires_exact_approved_bytes_and_settings() {
    use std::fs;
    let (data, catalog, refs) = replay_sample();
    let rules = catalog.resolve(&refs).unwrap();
    assert!(replay::capture_into(&data, &rules, &Catalog::default()).is_err());
    let unwritable = data.join("mods/score/mode.toml");
    assert_eq!(replay::capture_into(&unwritable, &rules, &catalog).unwrap(), refs);
    assert!(replay::available(&data, &refs).is_err());
    // An attacker cannot swap in a new guest between approving the game and starting a recording.
    fs::write(data.join("mods/score/rule.wasm"), b"new contents").unwrap();
    assert_eq!(replay::capture_into(&data, &rules, &catalog).unwrap(), refs);
    assert!(replay::available(&data, &refs).is_ok());
    let restored = replay::resolve(&data, &refs).unwrap();
    assert_eq!(restored.mode(), Some(("Score", 3)));
    assert_eq!(mvs_sim::state::hash_of(&rules), mvs_sim::state::hash_of(&restored));
    let mut altered = refs.clone();
    altered[1].settings.pop();
    assert!(replay::available(&data, &altered).is_err());
    assert!(replay::resolve(&data, &altered).is_err());
    altered = refs.clone();
    altered.reverse();
    assert!(replay::resolve(&data, &altered).is_err());
    altered = refs.clone();
    altered[0].revision = "../".repeat(12);
    assert!(replay::resolve(&data, &altered).is_err());
    let cached = crate::mod_cache::lookup(&data, "rule", &refs[0].id, &refs[0].revision).unwrap();
    fs::write(cached.join("rule.wasm"), b"tampered").unwrap();
    assert!(replay::available(&data, &refs).is_err());
    assert!(replay::resolve(&data, &refs).is_err());
    fs::remove_dir_all(&data).unwrap();
}

#[test]
fn replay_recreates_the_score_warning_and_fault_from_tick_zero() {
    use crate::app::{MatchKind, MatchStart};
    use mvs_sim::{
        InputState, MatchSetup, World,
        setup::{MatchPlayer, Rules},
        state::hash_of,
    };
    use mvs_ui::menu::lobby::LocalLobby;
    let dir = mvs_store::dev_store_dir();
    let Ok(store) = mvs_store::Store::open(&dir) else {
        eprintln!("no store at {}: skipped", dir.display());
        return;
    };
    let (data, catalog, refs) = replay_sample();
    let rules = catalog.resolve(&refs).unwrap();
    let game = Arc::new(mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap());
    let player = MatchPlayer { character: Some("shaggy".into()), ..Default::default() };
    let setup = MatchSetup {
        players: vec![player.clone(), player],
        rules: Some(Rules { knockouts_to_win: 1.0, duration: 420.0, stocks: false }),
        flow: true,
        ..Default::default()
    };
    let lobby = Box::new(LocalLobby::new("One"));
    let mut start = MatchStart::new(setup, MatchKind::Custom { lobby }, 42);
    start.custom_rules = rules;
    let next = start.offline_rematch().unwrap();
    let mut live = World::new(game.clone(), start.seed, &start.setup).unwrap();
    let mut play = World::new(game.clone(), start.seed, &start.setup).unwrap();
    live.activate_rules(start.custom_rules).unwrap();
    let captured = replay::capture_into(&data, &live.custom_rules, &catalog).unwrap();
    play.activate_rules(replay::resolve(&data, &captured).unwrap()).unwrap();
    let mut rewind = None;
    for _ in 0..(mvs_sim::setup::MATCH_START_TICKS + 180) {
        for w in [&mut live, &mut play] {
            w.events.clear();
            w.step(&[InputState::default(); 2]);
        }
        assert_eq!(hash_of(&live), hash_of(&play));
        if live.flow.match_started && live.flow.tick - live.flow.match_start_tick == 60 {
            assert_eq!(live.flow.team_knockouts, [1.0, 0.0]);
            assert_eq!(play.custom_rules.markers().count(), 1);
            rewind = Some(play.clone());
        }
    }
    assert!(play.flow.match_over && !play.script_failed());
    assert_eq!(play.flow.winning_team, 0);
    assert_eq!(play.flow.team_knockouts, [3.0, 0.0]);
    assert_eq!(play.custom_rules.faults().count(), 1);
    let mut again = rewind.unwrap();
    while again.flow.tick < play.flow.tick {
        again.events.clear();
        again.step(&[InputState::default(); 2]);
    }
    assert_eq!(hash_of(&again), hash_of(&play));
    let mut rematch = World::new(game, 43, &next.setup).unwrap();
    rematch.activate_rules(next.custom_rules).unwrap();
    assert_eq!(replay::capture_into(&data, &rematch.custom_rules, &catalog).unwrap(), refs);
    assert_eq!(rematch.flow.team_knockouts, [0.0, 0.0]);
    assert_eq!(rematch.custom_rules.faults().count(), 0);
    assert_eq!(rematch.custom_rules.markers().count(), 0);
    std::fs::remove_dir_all(&data).unwrap();
}
