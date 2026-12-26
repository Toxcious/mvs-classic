//! Exercise the public motion history through a real controller and rollback.
use super::{build, press, replay, spark, special, step_pair, words};
use mvs_sim::{
    InputState, World, fighter,
    package::script::history,
    world::{blast, stage},
};

fn guest(age: usize, flags: i32) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
        (import "mvs_v1" "gate" (func $gate (param i32 i32 f32 f32 f32 f32 f32 i32 i32)))
        (import "mvs_v1" "history" (func $history (param i32 i32) (result f32)))
        (import "mvs_v1" "rewind" (func $rewind (param i32 i32)))
        (import "mvs_v1" "input" (func $held (param i32) (result i32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "consume" (func $consume (param i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func (export "before_control") (local $age i32)
            (local.set $age (i32.const 1))
            (if (call $pressed (i32.const 0)) (then
                (call $consume (i32.const 0))
                (call $gate (i32.const 0) (i32.const 1)
                    (f32.const 0) (f32.add (call $history (i32.const 1) (i32.const 1)) (f32.const 12))
                    (f32.const -350) (f32.add (call $history (i32.const 1) (i32.const 1)) (f32.const 12))
                    (f32.const 40) (i32.const 20) (i32.const 1))))
            (if (call $pressed (i32.const 1)) (then
                (call $consume (i32.const 1))
                (local.set $age (i32.const {age}))))
            (call $write (i32.const 0) (i32.trunc_f32_s (call $history (i32.const 0) (i32.const 0))))
            (call $write (i32.const 1) (i32.trunc_f32_s (call $history (local.get $age) (i32.const 0))))
            (call $write (i32.const 2) (call $held (i32.const 1)))
            (if (call $held (i32.const 1)) (then
                (call $rewind (local.get $age) (i32.const {flags}))))))"#
    ))
    .unwrap()
}

fn arena(age: usize, flags: i32) -> World {
    let mut w = build(2, spark::WINCH, &guest(age, flags));
    spark::in_range(&mut w);
    at(&mut w, 1, 600.);
    w
}

fn at(w: &mut World, player: usize, x: f32) {
    let f = w.players[player];
    let b = &mut w.fighter_mut(f).body;
    b.x = x;
    b.prev_x = x;
    b.vx = 0.;
}

#[test]
#[ignore = "needs MVS_STORE"]
fn wraps_then_consumes_without_restoring_damage_or_the_other_player() {
    let mut w = arena(178, 0);
    let [a, b] = [w.players[0], w.players[1]];
    for x in 0_i16..190 {
        at(&mut w, 0, f32::from(x));
        press(&mut w, InputState::default());
    }
    assert_eq!(history::len(&w, a), 180);
    assert_eq!(history::view(&w, a, 180).unwrap()[0], 10.);
    assert_eq!(history::view(&w, a, 181), None);
    assert_eq!(history::view(&w, a, 0), None);
    at(&mut w, 1, 510.);
    w.fighter_mut(a).stats.damage = 52.;
    replay(&mut w, |w| {
        let start = w.fighter(b).clock.tick;
        for (i, (x, count)) in [(13., 180), (12., 2), (11., 1)].into_iter().enumerate() {
            press(w, special());
            assert_eq!(words(w, 0), [count, 13 - i32::try_from(i).unwrap(), 1]);
            assert_eq!(w.fighter(a).body.x, x);
            assert_eq!(history::len(w, a), 2 - i);
            assert_eq!(w.fighter(a).stats.damage, 52.);
            assert_eq!(w.fighter(b).body.x, 510.);
        }
        let before = words(w, 0).to_vec();
        press(w, special());
        assert_eq!(history::len(w, a), 0);
        assert_eq!(words(w, 0), before);
        assert_eq!(w.fighter(b).clock.tick, start + 4);
        press(w, InputState::default());
        assert_eq!(history::len(w, a), 1);
    });
}

#[test]
#[ignore = "needs MVS_STORE"]
fn new_wall_refuses_the_whole_transaction_and_ko_clears_history() {
    let mut w = arena(2, 0);
    let a = w.players[0];
    at(&mut w, 0, -250.);
    press(&mut w, InputState::default());
    let saved = history::view(&w, a, 1).unwrap();
    let before = words(&w, 0).to_vec();
    at(&mut w, 0, 240.);
    let shape = stage::RuntimeSolidSpec {
        cls: "block".into(),
        floor: true,
        center: [0., -saved[0], saved[1]],
        half_extent: [60., 55., 60.],
        component: w.fighter(a).ch,
        flags: None,
        rot: None,
    };
    assert!(stage::add_runtime_solid(&mut w, 71, &shape));
    step_pair(&mut w, special(), InputState::default());
    assert_eq!(words(&w, 0), before);
    assert_eq!(history::view(&w, a, 2), Some(saved));
    assert_eq!(w.fighter(a).body.x, 240.);
    replay(&mut w, |w| {
        w.fighter_mut(a).body.x = 100000.;
        blast::check_blast(w, a);
        press(w, InputState::default());
        assert_eq!(history::len(w, a), 0);
        assert!(history::len(w, w.players[1]) > 0);
    });
}

#[test]
#[ignore = "needs MVS_STORE"]
fn velocity_and_facing_are_independently_opt_in() {
    for flags in 0..4 {
        let mut w = arena(2, flags);
        let a = w.players[0];
        fighter::set_grounded(&mut w, a, false);
        let b = &mut w.fighter_mut(a).body;
        b.y += 260.;
        b.prev_y = b.y;
        b.vx = 380.;
        b.vy = 450.;
        b.facing_dir = 1.;
        press(&mut w, InputState::default());
        let sample = history::view(&w, a, 1).unwrap();
        assert_eq!(&sample[2..], &[380., 450., 1.]);
        let b = &mut w.fighter_mut(a).body;
        b.x = 300.;
        b.prev_x = b.x;
        b.vx = -380.;
        b.vy = -450.;
        b.facing_dir = -1.;
        step_pair(&mut w, special(), InputState::default());
        assert_eq!(words(&w, 0)[2], 1);
        let b = &w.fighter(a).body;
        assert!(b.x.abs() < 10.);
        assert_eq!(b.vx > 0., flags & 1 != 0);
        assert_eq!(b.vy > 0., flags & 1 != 0);
        assert_eq!(b.facing_dir > 0., flags & 2 != 0);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn rewind_arrival_cannot_trigger_a_second_teleport_in_the_same_step() {
    let mut w = arena(3, 0);
    let a = w.players[0];
    press(&mut w, InputState::default());
    at(&mut w, 0, 220.);
    press(&mut w, InputState { attack: true, ..Default::default() });
    assert_eq!(mvs_sim::package::script::portal(&w, a)[1], 20.);
    step_pair(&mut w, special(), InputState::default());
    assert_eq!(w.fighter(a).body.x, 0.);
    step_pair(&mut w, InputState::default(), InputState::default());
    assert_eq!(w.fighter(a).body.x, -350.);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn corrected_input_restores_the_abandoned_path_and_blast_exit_wins() {
    use mvs_sim::{snapshot::SnapshotRing, state::hash_of};
    let mut w = arena(2, 0);
    let a = w.players[0];
    at(&mut w, 0, -200.);
    press(&mut w, InputState::default());
    at(&mut w, 0, 180.);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let mut expected = w.clone();
    press(&mut expected, InputState::default());
    press(&mut w, special());
    assert_eq!(w.fighter(a).body.x, -200.);
    assert!(ring.load(0, &mut w));
    press(&mut w, InputState::default());
    assert_eq!(hash_of(&w), hash_of(&expected));
    at(&mut w, 0, 100000.);
    step_pair(&mut w, special(), InputState::default());
    assert!(w.fighter(a).life.dead > 0.);
    assert_eq!(history::len(&w, a), 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn eight_full_histories_survive_multi_step_rollback() {
    use mvs_sim::{snapshot::SnapshotRing, state::hash_of};
    let mut w = build(8, spark::WINCH, &guest(61, 3));
    for _ in 0..200 {
        w.step(&[InputState::default(); 8]);
        w.events.clear();
    }
    for &f in &w.players {
        assert_eq!(history::len(&w, f), 180);
    }
    let mut snapshots = SnapshotRing::new(16, &w);
    let advance = |w: &mut World, tick: usize| {
        let mut inputs = [InputState::default(); 8];
        if tick < 8 {
            inputs[tick] = special();
        }
        w.step(&inputs);
        w.events.clear();
        hash_of(w)
    };
    let mut hashes = Vec::new();
    for tick in 0..16 {
        snapshots.save(u32::try_from(tick).unwrap(), &w);
        hashes.push(advance(&mut w, tick));
    }
    for &f in &w.players {
        assert!(history::len(&w, f) < 140);
    }
    for first in [0, 5, 12] {
        assert!(snapshots.load(u32::try_from(first).unwrap(), &mut w));
        for (tick, expected) in hashes.iter().enumerate().skip(first) {
            assert_eq!(advance(&mut w, tick), *expected);
        }
    }
}
