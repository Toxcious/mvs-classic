//! An empty selection adds no bytes. The sample mutator may never act during the countdown.
use super::*;
use crate::state::{StateHasher, hash_of};

#[test]
fn empty_rules_keep_the_existing_hash() {
    assert_eq!(hash_of(&ActiveRules::default()), StateHasher::default().finish());
}

use crate::setup::{MatchPlayer, MatchSetup, Rules};
use crate::snapshot::SnapshotRing;

const HOLD: &str = include_str!("../../../../../examples/rules/scripts/hold.wat");
const SHOWER: &str = include_str!("../../../../../examples/rules/scripts/shower.wat");

fn effect() -> Effect {
    Effect { warning: 30, fall: 12, radius: 90, damage: 8, knockback: 1600 }
}

fn mode(id: &str, script: Option<&str>) -> Arc<Definition> {
    let kind = Kind::Mode { zone: Some("switch".into()), hold: script.is_none().then_some(2), target: 2 };
    let bytes = script.map(|s| wat::parse_str(s).unwrap());
    let settings = if script.is_some() { vec![2] } else { Vec::new() };
    Definition::compile(id, id, id, &settings, kind, bytes.as_deref()).unwrap()
}

fn shower(script: bool) -> Arc<Definition> {
    let kind = Kind::Mutator { interval: (!script).then_some(60), effects: vec![effect()] };
    let bytes = script.then(|| wat::parse_str(SHOWER).unwrap());
    let settings = if script { vec![60] } else { Vec::new() };
    Definition::compile("shower", "shower", "v1", &settings, kind, bytes.as_deref()).unwrap()
}

#[test]
fn one_scorer_and_unique_ordered_ids() {
    assert!(ActiveRules::new(vec![mode("a", None), mode("b", None)]).is_err());
    assert!(ActiveRules::new(vec![shower(false), shower(false)]).is_err());
    assert!(ActiveRules::new(vec![shower(false), mode("a", None)]).is_err());
    assert!(ActiveRules::new(vec![mode("a", None), shower(false)]).is_ok());
}

#[test]
fn example_scripts_and_invalid_batch_are_checked_without_a_store() {
    let mut guest = WorldView { tick: 60, settings: [60; 8], ..Default::default() };
    let rain = shower(true);
    let mut state = Progress::default();
    let mut scores = [0; 2];
    let mut finish = None;
    let mut words = [0; 1024];
    let call = |d: &Definition, view: &WorldView, words: &mut [i32]| {
        d.program.as_ref().unwrap().tick(view, words, &mut Budget::default()).unwrap()
    };
    let mut commands = call(&rain, &guest, &mut words);
    assert_eq!(commands.len(), 2);
    commands.push(WorldCommand::Effect { index: 1, x: 0, y: 0 });
    assert!(!apply(&rain.kind, &mut state, commands, &[0; 8], &mut scores, &mut finish));
    assert!(state.falls.is_empty());
    let hold = mode("hold", Some(HOLD));
    let tie = vec![WorldCommand::Score { team: 0, points: 2 }, WorldCommand::Finish { team: 1 }];
    assert!(!apply(&hold.kind, &mut state, tie, &[0; 8], &mut scores, &mut finish));
    assert_eq!(scores, [0; 2]);
    assert_eq!(finish, None);
    guest.objects.push([0, 0, 10, 10, 1, 1, 0, 0]);
    guest.settings = hold.settings;
    assert!(call(&hold, &guest, &mut words).is_empty());
    assert_eq!(call(&hold, &guest, &mut words), vec![WorldCommand::Score { team: 1, points: 1 }]);
}

fn world(stage: &str) -> Option<World> {
    let dir = mvs_store::dev_store_dir();
    let Ok(store) = mvs_store::Store::open(&dir) else {
        eprintln!("no store at {}: skipped", dir.display());
        return None;
    };
    let data = Arc::new(mvs_data::GameData::load(&store, &["shaggy"], stage).expect("data"));
    let player = MatchPlayer { character: Some("shaggy".into()), ..MatchPlayer::default() };
    let setup = MatchSetup {
        players: vec![player.clone(), player],
        rules: Some(Rules { knockouts_to_win: 1.0, duration: 420.0, stocks: false }),
        flow: true,
        ..MatchSetup::default()
    };
    Some(World::new(data, 7, &setup).expect("bind"))
}

fn step(w: &mut World) {
    w.flow.tick += 1;
    tick(w, w.events.len());
}

#[test]
fn uncontested_time_survives_rewind_and_ring_outs_never_win_a_mode() {
    let Some(base) = world("trainingroomsmall") else { return };
    for script in [None, Some(HOLD)] {
        let mut w = base.clone();
        let selection = ActiveRules::new(vec![mode("hold", script)]).unwrap();
        assert!(w.activate_rules(selection.clone()).is_err());
        crate::world::stage_logic::with_sensor(&mut w, "switch", [-100, 0, 100, 150]);
        let mut bad = w.clone();
        Arc::make_mut(&mut bad.setup).players[0].team = Some(2);
        assert!(bad.activate_rules(selection.clone()).is_err());
        w.activate_rules(selection).unwrap();
        for id in w.players.clone() {
            let f = w.fighter_mut(id);
            f.body.x = 0.0;
            f.body.y = 75.0;
        }
        let other = w.players[1];
        flow::start_match(&mut w);
        step(&mut w);
        step(&mut w);
        assert_eq!(w.objective_control(), None);
        assert_eq!(w.flow.team_knockouts, [0.0, 0.0]);
        w.fighter_mut(other).body.x = 200.0;
        step(&mut w);
        assert_eq!(w.objective_control(), Some((0, script.is_none().then_some(0.5))));
        let mut ring = SnapshotRing::new(2, &w);
        ring.save(0, &w);
        step(&mut w);
        assert_eq!(w.flow.team_knockouts, [1.0, 0.0]);
        let hash = hash_of(&w);
        assert!(ring.load(0, &mut w));
        step(&mut w);
        assert_eq!(hash_of(&w), hash);
        flow::score_ring_out(&mut w, other);
        assert!(flow::kill_player_fighter(&mut w, other));
        assert_eq!(w.flow.team_knockouts, [1.0, 0.0]);
        assert!(!w.flow.match_over);
        step(&mut w);
        step(&mut w);
        assert!(w.flow.match_over);
        assert_eq!(w.flow.winning_team, 0);
        assert_eq!(w.flow.team_knockouts, [2.0, 0.0]);
        crate::world::reset::reset(&mut w);
        assert!(!w.flow.match_over);
        assert_eq!(w.flow.team_knockouts, [0.0, 0.0]);
        assert!(w.custom_rules.rounds[0].state.words.iter().all(|&x| x == 0));
    }
}

#[test]
fn hazards_use_playable_landings_on_a_stage_without_a_main_floor() {
    let Some(mut w) = world("trainingroomsmall") else { return };
    Arc::make_mut(&mut w.data).stage.name = "Custom_stage_islands".into();
    w.stage.blast = crate::world::BlastBounds { left: -1500.0, right: 1500.0, bottom: -1000.0, top: 1500.0 };
    w.stage.ko_box0.z = [w.stage.blast.bottom, w.stage.blast.top];
    w.stage.ground.top = f64::from(w.stage.blast.bottom) - mvs_stage::PARK_DEPTH + mvs_stage::PARK_HALF;
    let platform = |left, right, top| crate::fighter::StagePlatform { left, right, top, ..Default::default() };
    w.stage.stage_platforms =
        vec![platform(-700.0, -300.0, 100.0), platform(100.0, 300.0, 100.0), platform(400.0, 600.0, 350.0)];
    w.activate_rules(ActiveRules::new(vec![shower(false)]).unwrap()).unwrap();
    flow::start_match(&mut w);
    for id in w.players.clone() {
        let body = &mut w.fighter_mut(id).body;
        body.x = 500.0;
        body.y = 450.0;
    }
    for _ in 0..60 {
        step(&mut w);
    }
    let marker = w.custom_rules.markers().next().unwrap();
    assert_eq!((marker.x, marker.floor), (500.0, 350.0));

    Arc::make_mut(&mut w.setup).mutators = vec!["Chaos_Magnet".into(), "Chaos_Flood".into(), "Chaos_LavaFloor".into()];
    w.flow.tick = w.flow.match_start_tick + own_rules::LAVA_RISE_TICKS;
    let hole = own_rules::hole_at(&w, 0.0).unwrap();
    assert_eq!((hole.x, hole.y), (-200.0, 100.0 + own_rules::HOLE_HEIGHT));
    assert_eq!(own_rules::lava_level(&w), Some(100.0 + own_rules::LAVA_OVER));
    assert_eq!(own_rules::water_at(&w, 0.0).unwrap().level, 100.0 + own_rules::WATER_OVER);
}

#[test]
fn warning_and_fall_restore_on_two_stages() {
    for stage in ["trainingroomsmall", "m011"] {
        let Some(mut w) = world(stage) else { return };
        w.activate_rules(ActiveRules::new(vec![shower(false)]).unwrap()).unwrap();
        for _ in 0..60 {
            step(&mut w);
        }
        assert_eq!(w.custom_rules.markers().count(), 0);
        flow::start_match(&mut w);
        for _ in 0..60 {
            step(&mut w);
        }
        let marker = w.custom_rules.markers().next().unwrap();
        assert!(marker.height.is_none());
        let target = w.players[0];
        let f = w.fighter_mut(target);
        f.body.x = marker.x;
        f.body.y = marker.floor + 60.0;
        f.moves.move_none = false;
        f.capsule.capsule_off = false;
        assert!(own_rules::can_apply_effect(&w, target));
        let mut hidden = w.clone();
        hidden.fighter_mut(target).capsule.capsule_off = true;
        for _ in 0..42 {
            step(&mut hidden);
        }
        assert_eq!(hidden.custom_rules.rounds[0].state.falls[0].struck & 1, 0);
        let mut ring = SnapshotRing::new(2, &w);
        ring.save(0, &w);
        for _ in 0..42 {
            step(&mut w);
        }
        let hash = hash_of(&w);
        assert_ne!(w.custom_rules.rounds[0].state.falls[0].struck & 1, 0);
        assert!(ring.load(0, &mut w));
        for _ in 0..42 {
            step(&mut w);
        }
        assert_eq!(hash_of(&w), hash);
        step(&mut w);
        assert_eq!(w.custom_rules.markers().count(), 0);
    }
}

#[test]
fn invalid_guest_batch_discards_words_and_scores_and_resets_the_fault() {
    let Some(mut w) = world("trainingroomsmall") else { return };
    let bad = r#"(module
        (import "mvs_mode_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_mode_v1" "score" (func $score (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "tick")
          (call $write (i32.const 0) (i32.const 99))
          (call $score (i32.const 0) (i32.const 1))
          (call $score (i32.const 2) (i32.const 1))))"#;
    crate::world::stage_logic::with_sensor(&mut w, "switch", [-100, 0, 100, 150]);
    w.activate_rules(ActiveRules::new(vec![mode("broken", Some(bad))]).unwrap()).unwrap();
    flow::start_match(&mut w);
    step(&mut w);
    assert_eq!(w.custom_rules.faults().next(), Some("broken"));
    assert_eq!(w.custom_rules.diagnostics().next(), Some(("broken", "invalid rule commands")));
    assert!(!w.script_failed());
    assert_eq!(w.custom_rules.rounds[0].state.words[0], 0);
    assert_eq!(w.flow.team_knockouts, [0.0, 0.0]);
    crate::world::reset::reset(&mut w);
    assert_eq!(w.custom_rules.faults().count(), 0);
}
