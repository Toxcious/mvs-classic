//! The editable Switchyard folder through the normal package loader, match, checkpoint and rematch.

use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim::{InputState, World};
use mvs_stage::package;
use std::sync::{Arc, OnceLock};

/// Keep the test selection stable even with multiple matches running at once.
pub fn switchyard() -> Option<World> {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no dev store; nothing checked");
        return None;
    };
    static MAP: OnceLock<String> = OnceLock::new();
    let map = MAP.get_or_init(|| {
        let path = std::env::temp_dir().join(format!(
            "mvs-switchyard-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        mvs_stage::logic::make_switchyard(&path, "test_switchyard", "Switchyard").expect("write the example");
        let p = package::load(&path).expect("load the example");
        std::fs::remove_dir_all(path).unwrap();
        let key = p.map.clone();
        package::activate(vec![package::included().clone(), p], vec![]).unwrap();
        key
    });
    let package = package::find(map).expect("stage stays enabled");
    let cast = ["shaggy", "superman"];
    let mut data = mvs_data::GameData::load(&store, &cast, &package.layout.base).unwrap();
    mvs_stage::apply(&mut data, &package.layout, &|_| None).unwrap();
    let setup = MatchSetup {
        team_style: TeamStyle::OneVsOne,
        players: cast.iter().map(|&name| MatchPlayer { character: Some(name.into()), ..Default::default() }).collect(),
        allow_hazards: false,
        flow: false,
        ..Default::default()
    };
    Some(World::new(Arc::new(data), 57, &setup).unwrap())
}

fn idle(w: &mut World) {
    w.step(&[InputState::default(), InputState::default()]);
    w.events.clear();
}

#[test]
fn rejected_turn_cancels_the_whole_translation() {
    let Some(mut w) = switchyard() else { return };
    for _ in 0..30 {
        idle(&mut w);
    }
    let id = w.players[0];
    let b = &mut w.fighter_mut(id).body;
    b.x = 0.0;
    b.prev_x = 0.0;
    let mut state = w.stage_logic().unwrap().clone();
    // An extreme sweep beside a fighter exceeds the motion budget. Check both the physical
    // collider and the pose read by presentation and the next callback.
    state.objects[0].x = 5000;
    state.objects[0].centidegrees = 150;
    assert!(w.restore_stage_logic(state));
    idle(&mut w);
    let object = &w.stage_logic().unwrap().objects[0];
    assert_eq!((object.x, object.y, object.centidegrees), (0, 0, 0));
    let m = &w.stage_run.as_ref().unwrap().solids[0].m;
    assert_eq!((m.dx, m.dy, m.mx, m.my, m.vx, m.vy), (0., 0., 0., 0., 0., 0.));
    assert!(w.stage_logic().unwrap().events.iter().any(|e| e[0] == 9 && e[1] == 0));
}

pub fn hit_switch(w: &mut World) {
    let f = w.players[0];
    let b = &mut w.fighter_mut(f).body;
    b.x = -550.0;
    b.prev_x = b.x;
    b.facing_dir = 1.0;
    for _ in 0..30 {
        idle(w);
    }
    for i in 0..120 {
        let attack = InputState { attack: i % 36 == 0, ..Default::default() };
        w.step(&[attack, InputState::default()]);
        w.events.clear();
        let stage = w.stage_logic().expect("the script is bound");
        assert_eq!(stage.fault, None);
        if stage.phase == 1 {
            assert_eq!(stage.signals, [1]);
            return;
        }
    }
    panic!("a neutral attack over the switch did not start the warning");
}

#[test]
fn the_span_folds_and_rebuilds_identically_after_rollback() {
    // Step away just as the warning ends. Staying on the lift can keep the rebuild sensor occupied.
    fn after_hit(w: &mut World, age: usize) {
        let x = if (44..=61).contains(&age) { -1.0 } else { 0.0 };
        w.step(&[InputState { x, ..Default::default() }, InputState::default()]);
        w.events.clear();
    }

    let Some(mut w) = switchyard() else { return };
    let initial = hash_of(&w.stage_logic);
    hit_switch(&mut w);
    let mut saves = SnapshotRing::new(1, &w);
    saves.save(0, &w);
    let book = mvs_sim_trace::Book::new(&w.data);
    let mut expected = Vec::new();
    for age in 1..=245 {
        after_hit(&mut w, age);
        expected.push(hash_of(&w));
        let stage = w.stage_logic().unwrap();
        assert_eq!(stage.fault, None);
        assert!(!stage.objects[4].active);
        if age == 75 {
            assert_eq!(stage.objects[0].centidegrees, 4500);
            let record = mvs_sim_trace::frame_of(&w, &book, &[], &[]);
            assert!(!record.unmapped.iter().any(|k| k.contains("platform")), "{:?}", record.unmapped);
            let mut other = saves.get(0).unwrap().clone();
            let read = mvs_sim_trace::load_frame(&mut other, &book, &record.frame);
            assert!(!read.misses.iter().any(|k| k.contains("stageRun")), "{:?}", read.misses);
            assert_eq!(hash_of(&w.stage_logic), hash_of(&other.stage_logic));
            assert_eq!(hash_of(&w.stage_run), hash_of(&other.stage_run));
            mvs_sim::world::reset::reset(&mut other);
            assert_eq!(hash_of(&other.stage_logic), initial);
            let terrain = other.stage_run.as_ref().unwrap();
            assert_eq!(terrain.solids[0].rotation.angle, None);
            assert!(!terrain.boxes.iter().find(|b| b.solid == 0).unwrap().dead);
        } else if age == 106 {
            assert!(!w.stage_run.as_ref().unwrap().solids[0].enabled);
            assert_eq!(stage.signals, [2]);
        } else if age == 225 {
            assert!(w.stage_run.as_ref().unwrap().solids[0].enabled);
            assert_eq!(stage.signals, [3]);
        }
    }
    assert!(saves.load(0, &mut w));
    for (i, expect) in expected.iter().enumerate() {
        after_hit(&mut w, i + 1);
        assert_eq!(hash_of(&w), *expect, "step {i}");
    }
    let fresh = World::new(w.data.clone(), 57, &w.setup).unwrap();
    assert_eq!(hash_of(&fresh.stage_logic), initial);
}
