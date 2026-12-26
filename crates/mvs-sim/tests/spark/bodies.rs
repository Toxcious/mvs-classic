//! Control two extra fighters through the guest ABI. Only the players
//! supply match inputs, including after a rollback changes the command.
use super::{build, replay, spark, step_pair, words};
use mvs_sim::{
    InputState, World,
    fighter::FighterId,
    package::script,
    snapshot::SnapshotRing,
    state::hash_of,
    world::{blast, flow},
};

fn arena() -> World {
    let code = wat::parse_str(
        r#"(module
        (import "mvs_v1" "event" (func $event (param i32) (result i32)))
        (import "mvs_v1" "body" (func $body (param i32 i32) (result f32)))
        (import "mvs_v1" "puppet" (func $order (param i32 i32 i32 f32 f32 i32 f32 f32 i32)))
        (import "mvs_v1" "axis" (func $axis (param i32) (result f32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func (export "team_outcome") (param $side i32) (param $result i32) (param $tick i32)
            (if (i32.ne (local.get $result) (i32.const 1)) (then (return)))
            (call $write (i32.const 3) (call $event (i32.const 0)))
            (call $write (i32.const 4) (call $event (i32.const 1)))
            (call $write (i32.const 5) (local.get $side)))
        (func $get (param i32 i32) (result i32)
            (i32.trunc_f32_s (call $body (local.get 0) (local.get 1))))
        (func $spawn (param $i i32) (param $x f32)
            (if (i32.lt_s (call $get (local.get $i) (i32.const 10)) (i32.const 0)) (then
                (call $order (local.get $i) (call $get (local.get $i) (i32.const 12)) (i32.const 1)
                    (local.get $x) (f32.const 20) (i32.const 90)
                    (f32.const 0) (f32.const 0) (i32.const 0)))))
        (func $drive (param $i i32) (param $x f32) (param $buttons i32)
            (call $order (local.get $i) (call $get (local.get $i) (i32.const 12)) (i32.const 0)
                (f32.const 0) (f32.const 0) (i32.const 0)
                (local.get $x) (f32.const 0) (local.get $buttons)))
        (func (export "before_control")
            (call $write (i32.const 0) (call $get (i32.const 0) (i32.const 10)))
            (call $write (i32.const 1) (call $get (i32.const 1) (i32.const 10)))
            (call $write (i32.const 2) (call $get (i32.const 0) (i32.const 12)))
            (call $write (i32.const 6) (call $get (i32.const 1) (i32.const 5)))
            (call $write (i32.const 7) (call $get (i32.const 1) (i32.const 6)))
            (call $write (i32.const 8) (call $get (i32.const 1) (i32.const 13)))
            (if (call $pressed (i32.const 1)) (then
                (call $spawn (i32.const 0) (f32.const -220))
                (call $spawn (i32.const 1) (f32.const 220))
                (return)))
            (if (f32.gt (call $axis (i32.const 1)) (f32.const 0.5)) (then
                (call $drive (i32.const 0) (f32.const -1) (i32.const 0))
                (call $drive (i32.const 1) (f32.const 1) (i32.const 0))
                (return)))
            (if (f32.lt (call $axis (i32.const 1)) (f32.const -0.5)) (then
                (call $drive (i32.const 1) (f32.const 0) (i32.const 1))
                (return)))
            (if (f32.lt (call $axis (i32.const 0)) (f32.const -0.5)) (then
                (call $write (i32.const 2) (i32.const 77))
                (call $drive (i32.const 1) (f32.const 1) (i32.const 0))
                (call $order (i32.const 0) (i32.const 0) (i32.const -1)
                    (f32.const 0) (f32.const 0) (i32.const 0)
                    (f32.const 0) (f32.const 0) (i32.const 0))))))"#,
    )
    .unwrap();
    let manifest =
        spark::WINCH.0.replace(r#""reels"]"#, r#""reels", "owner", "victim", "side", "action", "damage", "left"]"#);
    let mut w = build(2, (&manifest, spark::WINCH.1), &code);
    spark::in_range(&mut w);
    w
}

fn pair() -> World {
    let mut w = arena();
    let enemy = w.players[1];
    let b = &mut w.fighter_mut(enemy).body;
    b.x = 700.;
    b.prev_x = b.x;
    step_pair(&mut w, spark::special(), InputState::default());
    assert_eq!(&words(&w, 0)[..2], &[-1, -1]);
    idle(&mut w, 12);
    let ids = words(&w, 0);
    assert!(ids[0] >= 0 && ids[1] >= 0 && ids[0] != ids[1], "{ids:?}");
    assert_eq!(ids[2], 0);
    assert_eq!(ids[6], -1);
    assert!((1..90).contains(&ids[8]));
    assert_eq!(w.players.len(), 2);
    assert_eq!(w.pawns.as_ref().unwrap().len(), 4);
    for f in [child(&w, 0), child(&w, 1)] {
        assert_eq!(w.fighter(f).life.minion_creator, Some(w.players[0]));
        assert_eq!(w.fighter(f).ch, w.fighter(w.players[0]).ch);
        assert!(script::inspect(&w, f).is_none());
    }
    w
}

fn child(w: &World, slot: usize) -> FighterId {
    let id = words(w, 0)[slot];
    w.pawns.as_ref().unwrap().iter().copied().find(|&f| w.fighter(f).id == id).unwrap()
}

fn idle(w: &mut World, ticks: usize) {
    for _ in 0..ticks {
        w.step(&[InputState::default(); 2]);
        w.events.clear();
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn independent_axes_and_corrected_input() {
    let mut w = pair();
    let [a, b] = [child(&w, 0), child(&w, 1)];
    let start = [w.fighter(a).body.x, w.fighter(b).body.x];
    let mut expected = w.clone();
    idle(&mut expected, 8);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    replay(&mut w, |w| {
        for _ in 0..8 {
            w.step(&[InputState { y: 1., ..Default::default() }, InputState::default()]);
            w.events.clear();
        }
    });
    assert!(w.fighter(a).body.x < start[0] && w.fighter(b).body.x > start[1]);
    assert!(ring.load(0, &mut w));
    idle(&mut w, 8);
    assert_eq!(hash_of(&w), hash_of(&expected));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn summoned_fighter_deals_and_receives_its_own_damage() {
    let mut w = pair();
    let [owner, enemy] = [w.players[0], w.players[1]];
    let [a, b] = [child(&w, 0), child(&w, 1)];
    let x = w.fighter(b).body.x;
    let target = &mut w.fighter_mut(enemy).body;
    target.x = x + 94.;
    target.prev_x = target.x;
    target.facing_dir = -1.;
    let mut counter = w.clone();
    let idle_input = InputState::default();
    step_pair(&mut w, InputState { y: -1., ..idle_input }, idle_input);
    replay(&mut w, |w| idle(w, 3));
    assert_eq!(words(&w, 0)[6], 0, "guest did not see Tap on the acting body");
    replay(&mut w, |w| idle(w, 9));
    assert!(w.fighter(enemy).stats.damage > 0.);
    step_pair(&mut counter, idle_input, InputState { attack: true, ..idle_input });
    replay(&mut counter, |w| idle(w, 12));
    assert!(counter.fighter(b).stats.damage > 0.);
    assert!(words(&counter, 0)[7] > 0, "guest did not see child damage");
    let (summon, foe) = (w.fighter(b).id, w.fighter(enemy).id);
    assert_eq!(&words(&w, 0)[3..6], &[summon, foe, 0]);
    assert_eq!(&words(&counter, 0)[3..6], &[foe, summon, 1]);
    for id in [owner, a] {
        assert_eq!(counter.fighter(id).stats.damage, 0.);
        assert_eq!(w.fighter(id).stats.damage, 0.);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn replacement_rejects_stale_dismissal_and_cleans_up() {
    let mut w = pair();
    let idle_input = InputState::default();
    let dismiss = InputState { x: -1., ..idle_input };
    let other = words(&w, 0)[1];
    step_pair(&mut w, dismiss, idle_input);
    assert_eq!(words(&w, 0)[2], 77);
    idle(&mut w, 2);
    assert_eq!(&words(&w, 0)[..3], &[-1, other, 1]);
    step_pair(&mut w, spark::special(), idle_input);
    idle(&mut w, 3);
    let replacement = child(&w, 0);
    assert_eq!(words(&w, 0)[1], other);
    let mut neutral = w.clone();
    idle(&mut neutral, 3);
    step_pair(&mut w, dismiss, idle_input);
    assert_eq!(words(&w, 0)[2], 1);
    assert!(super::read(&w).notice.is_some());
    let other_body = child(&w, 1);
    let unchanged = neutral.fighter(other_body).body.x;
    idle(&mut w, 2);
    assert_eq!(child(&w, 0), replacement);
    assert_eq!(w.fighter(other_body).body.x, unchanged);
    let mut ko = w.clone();
    replay(&mut ko, |w| {
        let f = w.players[0];
        w.fighter_mut(f).body.x = 100000.;
        blast::check_blast(w, f);
        flow::respawn(w, f);
        idle(w, 2);
    });
    assert_eq!(ko.pawns.as_ref().unwrap_or(&ko.players), &ko.players);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    replay(&mut w, |w| idle(w, 95));
    assert_eq!(w.pawns.as_ref().unwrap_or(&w.players), &w.players);
    assert_eq!(&words(&w, 0)[..3], &[-1, -1, 2]);
    // A correction before both retirements restores the controllers too.
    assert!(ring.load(0, &mut w));
    let x = w.fighter(replacement).body.x;
    replay(&mut w, |w| {
        for _ in 0..6 {
            w.step(&[InputState { y: 1., ..Default::default() }, idle_input]);
            w.events.clear();
        }
    });
    assert_eq!(child(&w, 0), replacement);
    assert!(w.fighter(replacement).body.x < x);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn mirror_controllers_keep_their_own_slots_after_a_child_ringout() {
    let mut w = arena();
    let [a, b] = [w.players[0], w.players[1]];
    for (f, x) in [(a, -300.), (b, 300.)] {
        let v = &mut w.fighter_mut(f).body;
        v.x = x;
        v.prev_x = x;
    }
    step_pair(&mut w, spark::special(), spark::special());
    idle(&mut w, 12);
    let left = words(&w, 0)[..3].to_vec();
    let right = words(&w, 1)[..3].to_vec();
    assert_eq!(w.pawns.as_ref().unwrap().len(), 6);
    for (owner, slots) in [(a, &left), (b, &right)] {
        for &id in &slots[..2] {
            let f = w.pawns.as_ref().unwrap().iter().copied().find(|&p| w.fighter(p).id == id).unwrap();
            assert_eq!(w.fighter(f).life.minion_creator, Some(owner));
        }
    }
    let stock = w.fighter(a).stats.kos;
    let child = child(&w, 0);
    replay(&mut w, |w| {
        w.fighter_mut(child).body.x = 100000.;
        blast::check_blast(w, child);
        idle(w, 2);
    });
    assert_eq!(w.fighter(a).stats.kos, stock);
    assert_eq!(&words(&w, 0)[..3], &[-1, left[1], 1]);
    assert_eq!(&words(&w, 1)[..3], right);
    assert_eq!(w.pawns.as_ref().unwrap().len(), 5);
    // Same slot number and old generation are still valid for the other controller.
    step_pair(&mut w, InputState::default(), InputState { x: -1., ..Default::default() });
    idle(&mut w, 2);
    assert_eq!(&words(&w, 0)[..3], &[-1, left[1], 1]);
    assert_eq!(&words(&w, 1)[..3], &[-1, right[1], 1]);
    assert_eq!(w.pawns.as_ref().unwrap().len(), 4);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn script_only_attack_uses_the_childs_pose_and_lock() {
    let code = wat::parse_str(
        r#"(module
        (import "mvs_v1" "body" (func $body (param i32 i32) (result f32)))
        (import "mvs_v1" "puppet" (func $order (param i32 i32 i32 f32 f32 i32 f32 f32 i32)))
        (import "mvs_v1" "body_move" (func $start (param i32 i32 i32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func (export "before_control") (local $generation i32)
            (local.set $generation (i32.trunc_f32_s (call $body (i32.const 0) (i32.const 12))))
            (call $write (i32.const 0) (i32.trunc_f32_s (call $body (i32.const 0) (i32.const 10))))
            (call $write (i32.const 1) (i32.trunc_f32_s (call $body (i32.const 0) (i32.const 5))))
            (if (call $pressed (i32.const 1)) (then
                (if (f32.lt (call $body (i32.const 0) (i32.const 10)) (f32.const 0))
                    (then (call $order (i32.const 0) (local.get $generation) (i32.const 1)
                        (f32.const 220) (f32.const 20) (i32.const 90)
                        (f32.const 0) (f32.const 0) (i32.const 0)))
                    (else (call $start (i32.const 0) (local.get $generation) (i32.const 1))))))
            (if (call $pressed (i32.const 0)) (then
                (call $start (i32.const 0) (local.get $generation) (i32.const 0))))))"#,
    )
    .unwrap();
    let manifest = spark::SQUALL.0.replace(r#""charge"]"#, r#""charge", "action"]"#);
    let mut w = build(2, (&manifest, spark::SQUALL.1), &code);
    spark::in_range(&mut w);
    let [owner, enemy] = [w.players[0], w.players[1]];
    let target = &mut w.fighter_mut(enemy).body;
    target.x = 314.;
    target.prev_x = target.x;
    let neutral = InputState::default();
    step_pair(&mut w, spark::special(), neutral);
    idle(&mut w, 12);
    let actor = child(&w, 0);
    step_pair(&mut w, InputState { attack: true, ..neutral }, neutral);
    assert!(!mvs_sim::fighter::has_attack_inst(&w, actor));
    step_pair(&mut w, neutral, neutral);
    assert!(mvs_sim::fighter::has_attack_inst(&w, actor));
    assert!(!mvs_sim::fighter::has_attack_inst(&w, owner));
    // Request Gust while Sweep is active. The original melee must finish.
    step_pair(&mut w, spark::special(), neutral);
    replay(&mut w, |w| idle(w, 3));
    assert_eq!(words(&w, 0)[1], 0);
    replay(&mut w, |w| idle(w, 6));
    assert_eq!(w.fighter(enemy).stats.damage, 5.);
    assert!(w.actors.projectiles.iter().next().is_none());
}
