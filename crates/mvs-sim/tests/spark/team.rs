//! A remote partner must distinguish three hits on one foe from alternating victims.
use super::{build, replay, spark, words};
use mvs_sim::{InputState, World, snapshot::SnapshotRing, state::hash_of};

fn observers(reflect: bool) -> World {
    let code = wat::parse_str(format!(
        r#"(module
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "start_move" (func $move (param i32)))
        (import "mvs_v1" "event" (func $event (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_v1" "read_i32" (func $read (param i32) (result i32)))
        (import "mvs_v1" "fighter" (func $fighter (param i32 i32) (result f32)))
        (import "mvs_v1" "link_to" (func $target (param i32 i32 i32 f32 f32 f32 i32)))
        (import "mvs_v1" "reflect" (func $reflect))
        (memory (export "memory") 1 1)
        (func (export "contact") (param i32 i32 f32)
            (if (i32.and (i32.const {}) (i32.and (local.get 0) (local.get 1)))
                (then (if (f32.gt (call $fighter (i32.const 0) (i32.const 0)) (f32.const 120))
                    (then (call $reflect))))))
        (func (export "before_control")
            (if (call $pressed (i32.const 0)) (then (call $move (i32.const 4))))
            (if (call $pressed (i32.const 1)) (then
                (if (call $read (i32.const 4))
                    (then
                        (call $write (i32.const 0) (i32.const 99))
                        (call $target (call $read (i32.const 1)) (call $read (i32.const 8))
                            (i32.const 3) (f32.const 1200) (f32.const 45) (f32.const 12) (i32.const 15)))
                    (else (call $move (i32.const 3)))))))
        (func (export "hit_given") (param f32))
        (func (export "team_outcome") (param $side i32) (param $result i32) (param $tick i32)
            (if (i32.ne (local.get $result) (i32.const 1)) (then (return)))
            (call $write (i32.const 0) (i32.add (i32.const 1)
                (select (call $read (i32.const 0)) (i32.const 0)
                    (i32.eq (call $read (i32.const 1)) (call $event (i32.const 1))))))
            (call $write (i32.const 1) (call $event (i32.const 1)))
            (call $write (i32.const 2) (call $event (i32.const 0)))
            (call $write (i32.const 3) (local.get $side))
            (call $write (i32.const 4) (local.get $tick))
            (call $write (i32.const 5) (i32.trunc_f32_s (call $fighter (i32.const 1) (i32.const 0))))
            (call $write (i32.const 6) (call $event (i32.const 3)))
            (call $write (i32.const 8) (call $event (i32.const 11)))
            (call $write (i32.const 7) (call $event (i32.const 2)))))"#,
        i32::from(reflect)
    ))
    .unwrap();
    let manifest = spark::RELAY.0.replace(r#""contacts"]"#, r#""contacts", "stock"]"#);
    build(4, (&manifest, spark::RELAY.1), &code)
}

fn strike(w: &mut World, victim: usize, shot: bool) {
    // At -800 the observing partner sees a decoy at -500 before the actual target.
    let decoy = 4 - victim;
    let floor = w.fighter(w.players[0]).body.y;
    for (i, x) in [(0, 0.), (victim, if shot { 260. } else { 94. }), (2, -800.), (decoy, -500.)] {
        let f = w.players[i];
        let body = &mut w.fighter_mut(f).body;
        body.x = x;
        body.y = floor;
        body.prev_x = x;
        body.prev_y = floor;
        body.vx = 0.;
        body.vy = 0.;
        body.facing_dir = 1.;
    }
    let old = words(w, 2)[4];
    for t in 0..55 {
        let mut inputs = [InputState::default(); 4];
        inputs[0].attack = t == 0 && !shot;
        inputs[0].special = t == 0 && shot;
        replay(w, |w| {
            w.step(&inputs);
            w.events.clear();
        });
    }
    let a = words(w, 2);
    let b = words(w, decoy);
    assert_ne!(old, a[4]);
    assert_eq!(&a[1..4], &[w.fighter(w.players[victim]).id, w.fighter(w.players[0]).id, 0]);
    assert_eq!(&b[1..3], &a[1..3]);
    assert_eq!(b[3], 1);
    assert_eq!(a[4], b[4]);
    assert!(a[5] > 0 && b[5].abs() < 60, "{a:?} {b:?}");
    assert_eq!(a[6], if shot { 2 } else { 1 });
    assert_eq!(a[7], a[2]);
    assert_eq!(words(w, 0), &[0; 9]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn distant_team_hits_keep_actual_participants_through_rollback() {
    let mut same = observers(false);
    let mut alternating = same.clone();
    for i in 0..3 {
        strike(&mut same, 1, i == 1);
        strike(&mut alternating, if i == 1 { 3 } else { 1 }, i == 1);
    }
    assert_eq!(words(&same, 2)[0], 3);
    assert_eq!(words(&alternating, 2)[0], 1);
    assert_eq!(words(&same, 1), &[0; 9]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn corrected_reflection_changes_team_credit_without_duplicating_events() {
    let mut start = observers(true);
    spark::in_range(&mut start);
    for (i, x) in [(1, 260.), (2, -800.), (3, -500.)] {
        let f = start.players[i];
        let body = &mut start.fighter_mut(f).body;
        body.x = x;
        body.prev_x = x;
    }
    let mut direct = start.clone();
    let mut frames = Vec::new();
    for t in 0..55 {
        let mut inputs = [InputState::default(); 4];
        inputs[0].special = t == 0;
        direct.step(&inputs);
        frames.push((inputs, hash_of(&direct), std::mem::take(&mut direct.events)));
    }
    let creator = start.fighter(start.players[0]).id;
    let reflector = start.fighter(start.players[1]).id;
    assert_eq!(&words(&direct, 3)[..4], &[1, creator, reflector, 0]);
    assert_eq!(words(&direct, 3)[7], creator);
    assert_eq!(words(&direct, 2)[3], 1);
    for delay in [1, 3, 6] {
        let mut w = start.clone();
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(0, &w);
        for _ in 0..delay {
            w.step(&[InputState::default(); 4]);
            w.events.clear();
        }
        assert!(ring.load(0, &mut w));
        for (inputs, hash, events) in &frames {
            w.step(inputs);
            assert_eq!(hash_of(&w), *hash);
            assert_eq!(&w.events, events);
            w.events.clear();
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn team_mark_grabs_the_hit_opponent_or_refuses_without_fallback() {
    let mut w = observers(false);
    let victim = w.players[1];
    let decoy = w.players[3];
    w.fighter_mut(victim).stats.kos = 2;
    strike(&mut w, 1, false);
    assert_eq!(words(&w, 2)[8], 2);

    // Remove launch distance from the targeting check. Keep a nearer
    // opponent between the observer and the marked player.
    let floor = w.fighter(w.players[0]).body.y;
    for (i, x) in [(2, -500.), (3, -300.), (1, 200.)] {
        let f = w.players[i];
        let body = &mut w.fighter_mut(f).body;
        body.x = x;
        body.prev_x = x;
        body.y = floor;
        body.prev_y = floor;
        body.vx = 0.;
        body.vy = 0.;
        body.facing_dir = 1.;
    }

    let cast = |w: &mut World| {
        let mut inputs = [InputState::default(); 4];
        inputs[2].special = true;
        replay(w, |w| {
            w.step(&inputs);
            w.events.clear();
        });
        assert!(!w.fighter(decoy).buffs.grappled);
    };
    let mut stale = w.clone();
    stale.fighter_mut(victim).stats.kos += 1;
    let mut far = w.clone();
    far.fighter_mut(victim).body.x = 900.;
    far.fighter_mut(victim).body.prev_x = 900.;
    let mut friendly = w.clone();
    friendly.fighter_mut(victim).team.team = w.fighter(w.players[2]).team.team;
    for mut rejected in [stale, far, friendly] {
        cast(&mut rejected);
        assert!(!rejected.fighter(victim).buffs.grappled);
        assert_eq!(words(&rejected, 2)[0], 1);
    }
    cast(&mut w);
    assert!(
        w.fighter(victim).buffs.grappled,
        "{:?} {:?}",
        mvs_sim::package::script::inspect(&w, w.players[2]).unwrap().notice,
        words(&w, 2)
    );
    assert_eq!(words(&w, 2)[0], 99);
}
