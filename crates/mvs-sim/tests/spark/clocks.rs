//! Selective time through real control edges, contacts and rollback.
use super::{build, press, replay, spark, special, step_pair, words};
use mvs_sim::{InputState, World, package::script, snapshot::SnapshotRing, state::hash_of, world::blast};

const IDLE: [i32; 4] = [-1, 0, 0, 0];

// Special targets the opponent, jump targets oneself and dodge cancels.
// Down-special pauses the whole world. Up-special submits a stale stock.
fn guest(rate: i32, ticks: i32) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
        (import "mvs_v1" "clock" (func $clock (param i32 i32 i32 i32)))
        (import "mvs_v1" "clock_info" (func $info (param i32) (result i32)))
        (import "mvs_v1" "fighter" (func $fighter (param i32 i32) (result f32)))
        (import "mvs_v1" "axis" (func $axis (param i32) (result f32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "consume" (func $consume (param i32)))
        (import "mvs_v1" "timeline" (func $timeline (param i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func $id (param i32) (result i32)
            (i32.trunc_f32_s (call $fighter (local.get 0) (i32.const 10))))
        (func $stock (param i32) (result i32)
            (i32.trunc_f32_s (call $fighter (local.get 0) (i32.const 11))))
        (func (export "before_control")
            (call $write (i32.const 0) (call $info (i32.const 0)))
            (call $write (i32.const 1) (call $info (i32.const 3)))
            (if (call $pressed (i32.const 1)) (then
                (call $consume (i32.const 1))
                (if (f32.lt (call $axis (i32.const 1)) (f32.const -0.5)) (then
                    (call $timeline (i32.const 0))
                    (return)))
                (call $write (i32.const 2) (i32.const 77))
                (call $clock (call $id (i32.const 1))
                    (i32.add (call $stock (i32.const 1)) (f32.gt (call $axis (i32.const 1)) (f32.const 0.5)))
                    (i32.const {rate}) (i32.const {ticks}))))
            (if (call $pressed (i32.const 2)) (then
                (call $consume (i32.const 2))
                (call $clock (call $id (i32.const 0)) (call $stock (i32.const 0)) (i32.const 0) (i32.const 4))))
            (if (call $pressed (i32.const 3)) (then
                (call $consume (i32.const 3))
                (call $clock (call $info (i32.const 0)) (call $info (i32.const 1)) (i32.const 0) (i32.const 0))))))"#
    ))
    .unwrap()
}

fn arena(rate: i32, ticks: i32) -> World {
    let moves = format!("[[timelines]]\nticks = 3\nrate_q16 = 0\n\n{}", spark::WINCH.1);
    let mut w = build(2, (spark::WINCH.0, &moves), &guest(rate, ticks));
    spark::in_range(&mut w);
    w
}

fn elapsed(w: &World, start: [i32; 2]) -> [i32; 2] {
    [0, 1].map(|i| w.fighter(w.players[i]).clock.tick - start[i])
}

#[test]
#[ignore = "needs MVS_STORE"]
fn only_the_target_stops_and_held_edges_do_not_escape() {
    let mut w = arena(0, 6);
    let [a, b] = [w.players[0], w.players[1]];
    let id = w.fighter(b).id;
    let stock = w.fighter(b).stats.kos;
    step_pair(&mut w, special(), InputState::default());
    assert_eq!(script::clock(&w, a), [id, stock, 0, 6]);
    assert_eq!(words(&w, 0)[2], 77);
    let start = elapsed(&w, [0; 2]);
    let x = w.fighter(b).body.x;
    for n in 1..=7 {
        step_pair(&mut w, InputState::default(), InputState { x: 1., ..special() });
        assert_eq!(elapsed(&w, start), [n, i32::from(n == 7)]);
        if n <= 6 {
            assert_eq!(w.fighter(b).body.x, x);
        }
        if n < 6 {
            assert_eq!(script::clock(&w, a), [id, stock, 0, 6 - n]);
            assert_eq!(&words(&w, 0)[..2], &[id, 6 - n]);
        } else {
            assert_eq!(script::clock(&w, a), IDLE);
        }
    }
    assert_eq!(words(&w, 1)[2], 0);
    assert_eq!(script::clock(&w, b), IDLE);
    step_pair(&mut w, InputState::default(), InputState::default());
    step_pair(&mut w, InputState::default(), special());
    assert_eq!(words(&w, 1)[2], 77);
    assert_eq!(script::clock(&w, b)[0], w.fighter(a).id);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn slow_survives_a_second_writer_and_restores_mid_fraction() {
    let mut w = arena(32768, 10);
    let [a, b] = [w.players[0], w.players[1]];
    step_pair(&mut w, special(), InputState { jump: true, ..Default::default() });
    let start = elapsed(&w, [0; 2]);
    for n in 1..=11 {
        step_pair(&mut w, InputState::default(), InputState::default());
        let target = if n <= 4 {
            0
        } else if n <= 10 {
            (n - 4) / 2
        } else {
            4
        };
        assert_eq!(elapsed(&w, start), [n, target], "step {n}");
        assert_eq!(script::clock(&w, a)[3], (10 - n).max(0));
        assert_eq!(script::clock(&w, b)[3], (4 - n).max(0));
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn world_stop_spends_deadline_without_earning_local_time() {
    let mut w = arena(32768, 6);
    let a = w.players[0];
    step_pair(&mut w, special(), InputState { y: -1., ..special() });
    let start = elapsed(&w, [0; 2]);
    for (n, expected) in [[0, 0], [0, 0], [0, 0], [1, 0], [2, 1], [3, 1], [4, 2]].into_iter().enumerate() {
        step_pair(&mut w, InputState::default(), InputState::default());
        assert_eq!(elapsed(&w, start), expected);
        if n >= 5 {
            assert_eq!(script::clock(&w, a), IDLE);
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn rejected_stock_is_atomic_and_corrected_input_removes_the_stop() {
    let mut w = arena(0, 12);
    let a = w.players[0];
    let before = words(&w, 0).to_vec();
    step_pair(&mut w, InputState { y: 1., ..special() }, InputState::default());
    assert_eq!(words(&w, 0), before);
    assert_eq!(script::clock(&w, a), IDLE);
    press(&mut w, InputState::default());
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let mut direct = w.clone();
    let start = elapsed(&w, [0; 2]);
    press(&mut w, special());
    press(&mut w, InputState::default());
    press(&mut w, InputState { dodge: true, ..Default::default() });
    assert_eq!(script::clock(&w, a), IDLE);
    press(&mut w, InputState::default());
    assert_eq!(elapsed(&w, start), [4, 2]);
    assert!(ring.load(0, &mut w));
    for _ in 0..4 {
        press(&mut w, InputState::default());
        press(&mut direct, InputState::default());
    }
    assert_eq!(hash_of(&w), hash_of(&direct));
    assert_eq!(elapsed(&w, start), [4, 4]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn either_stock_loss_retires_the_clock() {
    let mut w = arena(0, 20);
    let a = w.players[0];
    press(&mut w, special());
    press(&mut w, InputState::default());
    assert_eq!(script::clock(&w, a)[3], 19);
    for f in [a, w.players[1]] {
        replay(&mut w.clone(), |w| {
            w.fighter_mut(f).body.x = 100000.;
            blast::check_blast(w, f);
            press(w, InputState::default());
            assert!(w.fighter(f).life.dead > 0.);
            assert_eq!(script::clock(w, a), IDLE);
        });
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn a_frozen_target_still_takes_a_real_hit() {
    let mut w = arena(0, 16);
    let b = w.players[1];
    press(&mut w, special());
    let start = w.fighter(b).clock.tick;
    replay(&mut w, |w| {
        let mut damage = 0.;
        for n in 0..16 {
            press(w, InputState { attack: n == 0, ..Default::default() });
            assert_eq!(w.fighter(b).clock.tick, start);
            if damage > 0. {
                assert_eq!(w.fighter(b).stats.damage, damage);
            }
            damage = w.fighter(b).stats.damage;
        }
        assert!(damage > 0.);
        assert!(w.fighter(b).hit.hitpause > 0.);
        let pause = w.fighter(b).hit.hitpause;
        press(w, InputState::default());
        assert!(w.fighter(b).hit.hitpause < pause);
    });
}

#[test]
#[ignore = "needs MVS_STORE"]
fn a_recipient_without_a_script_keeps_the_fraction_on_refresh() {
    use mvs_sim::{MatchSetup, package, setup::MatchPlayer};
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let (id, def) = spark::package(spark::WINCH, &guest(16384, 6));
    let setup = MatchSetup {
        players: [id, "shaggy".to_string()]
            .into_iter()
            .map(|character| MatchPlayer { character: Some(character), ..Default::default() })
            .collect(),
        ..Default::default()
    };
    let mut w = package::lab_world(data, 7, &setup, &[def]).unwrap();
    for _ in 0..90 {
        press(&mut w, InputState::default());
    }
    spark::in_range(&mut w);
    press(&mut w, special());
    let start = elapsed(&w, [0; 2]);
    for n in 1..=8 {
        let input = if n == 2 { special() } else { InputState::default() };
        step_pair(&mut w, input, InputState::default());
        assert_eq!(elapsed(&w, start), [n, n / 4]);
    }
    assert_eq!(script::clock(&w, w.players[0]), IDLE);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn frozen_strike_waits_until_its_next_local_tick() {
    let mut w = arena(0, 6);
    let [a, b] = [w.players[0], w.players[1]];
    let body = &mut w.fighter_mut(b).body;
    body.x = 300.;
    body.prev_x = body.x;
    step_pair(&mut w, InputState::default(), InputState { attack: true, ..Default::default() });
    for _ in 0..8 {
        if !w.fighter(b).montages.active_hits.is_empty() {
            break;
        }
        press(&mut w, InputState::default());
    }
    press(&mut w, special());
    assert!(!w.fighter(b).montages.active_hits.is_empty());
    assert_eq!(script::clock(&w, a)[3], 6);
    // Move the running player into a real active window. A stationary
    // strike may hurt them only after the attacker's next local tick.
    spark::in_range(&mut w);
    replay(&mut w, |w| {
        for _ in 0..6 {
            press(w, InputState::default());
            assert_eq!(w.fighter(a).stats.damage, 0.);
            assert!(!w.fighter(b).montages.active_hits.is_empty());
        }
        for _ in 0..3 {
            press(w, InputState::default());
        }
        assert!(w.fighter(a).stats.damage > 0.);
    });
}
