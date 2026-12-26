//! Exercise real controller decisions. Every step restores the world and
//! checks the replay hash, including platform deletion and both endpoints.
use super::{build, press, replay, spark, step_pair, words};
use mvs_sim::{
    InputState, World,
    package::script,
    world::{blast, flow, stage},
};

fn winch(n: usize) -> World {
    let mut w = build(n, spark::WINCH, spark::WINCH_WASM);
    spark::in_range(&mut w);
    at(&mut w, 1, 320.);
    w
}

fn at(w: &mut World, i: usize, x: f32) {
    let f = w.players[i];
    let b = &mut w.fighter_mut(f).body;
    b.x = x;
    b.prev_x = x;
    b.vx = 0.;
    b.vy = 0.;
}

fn cast(y: f32) -> InputState {
    InputState { special: true, y, ..Default::default() }
}

fn grab(x: f32) -> InputState {
    InputState { attack: true, x, ..Default::default() }
}

fn step(w: &mut World, input: InputState) {
    step_pair(w, input, InputState::default());
}

fn platform(w: &mut World, spec: i32, x: f32, y: f32, floor: bool) {
    let shape = stage::RuntimeSolidSpec {
        cls: "test".into(),
        floor,
        center: [0., -x, y],
        half_extent: [60., 55., 14.],
        component: w.fighter(w.players[0]).ch,
        flags: None,
        rot: None,
    };
    assert!(stage::add_runtime_solid(w, spec, &shape));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn pull_then_contact_then_throw_once() {
    let mut w = winch(2);
    let b = w.players[1];
    step(&mut w, cast(0.));
    assert_eq!(words(&w, 0)[0], 1, "{:?}", script::inspect(&w, w.players[0]).unwrap().notice);
    assert!(!w.fighter(b).buffs.grappled);
    assert!(w.fighter(b).body.x < 320.);
    for _ in 0..35 {
        step(&mut w, cast(0.));
        if w.fighter(b).buffs.grappled {
            break;
        }
    }
    assert!(w.fighter(b).buffs.grappled, "{:?} {:?}", words(&w, 0), w.fighter(b).body);
    step_pair(&mut w, cast(0.), grab(-1.));
    assert_eq!(words(&w, 0)[1], 3);
    assert_eq!(words(&w, 1)[0], 0);
    step(&mut w, InputState::default());
    assert!(!w.fighter(b).buffs.grappled && !w.fighter(b).moves.move_none);
    assert!(w.fighter(b).body.vx > 500. && w.fighter(b).body.vy > 0.);
    step(&mut w, InputState::default());
    assert_eq!(words(&w, 0), [1, 0, 1]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn competing_grabs_interrupt_and_recovery() {
    let mut w = winch(3);
    at(&mut w, 1, 280.);
    at(&mut w, 2, 560.);
    let [a, b, c] = [w.players[0], w.players[1], w.players[2]];
    w.fighter_mut(c).body.facing_dir = -1.;
    replay(&mut w, |w| {
        w.step(&[grab(1.), InputState::default(), grab(-1.)]);
        w.events.clear();
    });
    assert!(w.fighter(b).buffs.grappled);
    assert_eq!((words(&w, 0)[0], words(&w, 2)[0]), (1, 0));
    assert!(script::inspect(&w, c).unwrap().notice.is_some());
    let mut ko = w.clone();
    replay(&mut ko, |w| {
        w.fighter_mut(a).body.x = 100000.;
        blast::check_blast(w, a);
        flow::respawn(w, a);
    });
    assert!(!ko.fighter(b).buffs.grappled && !ko.fighter(b).moves.move_none);
    replay(&mut w, |w| {
        w.fighter_mut(a).hit.hitstun = 10.;
        w.step(&[grab(1.), InputState::default(), InputState::default()]);
        w.events.clear();
    });
    assert!(!w.fighter(b).buffs.grappled && !w.fighter(b).moves.move_none);
    assert_eq!(words(&w, 0)[2], 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn remote_hold_expires_and_cannot_cycle() {
    let mut w = winch(2);
    let [a, b] = [w.players[0], w.players[1]];
    step_pair(&mut w, grab(1.), grab(-1.));
    assert!(w.fighter(b).buffs.grappled && !w.fighter(a).buffs.grappled);
    assert_eq!(words(&w, 1)[0], 0);
    for _ in 0..90 {
        step(&mut w, grab(1.));
    }
    assert!(!w.fighter(b).buffs.grappled && !w.fighter(b).moves.move_none);
    assert_eq!(words(&w, 0)[2], 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn moving_anchor_follows_and_detaches_before_slot_reuse() {
    let mut w = winch(2);
    let a = w.players[0];
    let y = w.fighter(a).body.y;
    platform(&mut w, 40, 250., y + 210., false);
    step(&mut w, cast(1.));
    assert_eq!(words(&w, 0)[0], 1, "{:?}", script::inspect(&w, a).unwrap().notice);
    assert!(w.fighter(a).body.vx > 0. && w.fighter(a).body.vy > 0.);
    replay(&mut w, |w| {
        stage::runtime_solid_place(w, 40, -200., y + 230.);
        press(w, cast(1.));
    });
    assert_eq!(words(&w, 0)[1], 1);
    assert!(w.fighter(a).body.vx < 0.);
    replay(&mut w, |w| {
        stage::remove_runtime_solid(w, 40);
        platform(w, 41, 300., y + 210., false);
        press(w, cast(1.));
    });
    assert_eq!(words(&w, 0)[1], 0);
    assert!(w.fighter(a).body.vx < 0.);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn swap_reserves_both_and_rejects_one_blocked_end() {
    use mvs_sim::combat::buffs;
    let mut w = winch(2);
    let [a, b] = [w.players[0], w.players[1]];
    let mut both = w.clone();
    step_pair(&mut both, cast(-1.), cast(-1.));
    assert_eq!((words(&both, 0)[0], words(&both, 1)[0]), (1, 0));
    assert!((both.fighter(a).body.x - 320.).abs() < 1. && both.fighter(b).body.x.abs() < 1.);
    // The wider second player cannot fit beside a moving wall at A.
    buffs::set_size_scale_to(&mut w, b, 2.);
    let y = w.fighter(a).body.y;
    platform(&mut w, 42, -500., y, true);
    stage::runtime_solid_place(&mut w, 42, -110., y);
    step(&mut w, cast(-1.));
    assert_eq!(words(&w, 0)[0], 0);
    assert!(script::inspect(&w, a).unwrap().notice.unwrap().contains("blocked"));
    assert!(w.fighter(a).body.x.abs() < 1. && (w.fighter(b).body.x - 320.).abs() < 1.);
    stage::runtime_solid_place(&mut w, 42, -500., y);
    step(&mut w, InputState::default());
    step(&mut w, cast(-1.));
    assert_eq!(words(&w, 0)[0], 1, "{:?}", script::inspect(&w, a).unwrap().notice);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn blocked_grip_preserves_cast_and_reset_frees_both() {
    let mut w = winch(2);
    let [a, b] = [w.players[0], w.players[1]];
    let y = w.fighter(a).body.y;
    platform(&mut w, 43, 130., y + 34., true);
    step(&mut w, grab(1.));
    assert_eq!(words(&w, 0)[0], 0);
    assert!(script::inspect(&w, a).unwrap().notice.unwrap().contains("grip blocked"));
    assert!(!w.fighter(b).buffs.grappled);
    assert!((w.fighter(b).body.x - 320.).abs() < 1.);
    stage::remove_runtime_solid(&mut w, 43);
    for _ in 0..24 {
        step(&mut w, InputState::default());
    }
    step(&mut w, grab(1.));
    assert!(w.fighter(b).buffs.grappled);
    replay(&mut w, mvs_sim::world::reset::reset);
    assert!(!w.fighter(b).buffs.grappled && !w.fighter(b).moves.move_none);
    assert_eq!(words(&w, 0), [0; 3]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn release_early_drops_pull_without_throwing() {
    let mut w = winch(2);
    let b = w.players[1];
    step(&mut w, cast(0.));
    step(&mut w, InputState::default());
    step(&mut w, InputState::default());
    assert_eq!(words(&w, 0), [1, 0, 0]);
    assert!(!w.fighter(b).buffs.grappled);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn competing_passengers_release_on_stock_loss_and_input_correction() {
    let code = wat::parse_str(
        r#"(module
        (import "mvs_v1" "fighter" (func $f (param i32 i32) (result f32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "link_to" (func $link (param i32 i32 i32 f32 f32 f32 i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func (export "before_control")
            (call $write (i32.const 1) (i32.trunc_f32_s (call $f (i32.const 3) (i32.const 10))))
            (if (call $pressed (i32.const 1)) (then
                (call $write (i32.const 0) (i32.const 1))
                (call $link
                    (i32.trunc_f32_s (call $f (i32.const 2) (i32.const 10)))
                    (i32.trunc_f32_s (call $f (i32.const 2) (i32.const 11)))
                    (i32.const 6) (f32.const 500) (f32.const 0) (f32.const 140) (i32.const 30))))))"#,
    )
    .unwrap();
    let mut w = build(3, spark::WINCH, &code);
    spark::in_range(&mut w);
    let [a, b, c] = [w.players[0], w.players[1], w.players[2]];
    let team = w.fighter(a).team.team;
    let floor = w.fighter(a).body.y;
    for (i, x) in [0., 150., 300.].into_iter().enumerate() {
        at(&mut w, i, x);
        let v = w.fighter_mut(w.players[i]);
        v.team.team = team;
        v.body.y = floor;
        v.body.prev_y = floor;
    }
    let idle = InputState::default();
    let go = cast(0.);
    let run = |w: &mut World, left| {
        w.step(&[left, idle, go]);
        w.events.clear();
        w.step(&[idle; 3]);
        w.events.clear();
    };
    let mut ring = super::SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let mut expected = w.clone();
    run(&mut expected, idle);
    replay(&mut w, |w| run(w, go));
    assert_eq!(&words(&w, 0)[..2], &[1, w.fighter(b).id]);
    assert_eq!(&words(&w, 2)[..2], &[0, -1]);
    for lost in [a, b] {
        let mut ko = w.clone();
        replay(&mut ko, |w| {
            w.fighter_mut(lost).body.x = 100000.;
            blast::check_blast(w, lost);
            flow::respawn(w, lost);
            w.step(&[idle; 3]);
            w.events.clear();
        });
        if lost == a {
            // The respawn resets the rider's words. Test the released
            // claim through the other passenger instead.
            replay(&mut ko, |w| run(w, idle));
            assert_eq!(&words(&ko, 2)[..2], &[1, ko.fighter(b).id]);
        } else {
            assert_eq!(words(&ko, 0)[1], -1);
        }
        assert!(!ko.fighter(b).buffs.grappled);
    }
    assert!(ring.load(0, &mut w));
    run(&mut w, idle);
    assert_eq!(super::hash_of(&w), super::hash_of(&expected));
    assert_eq!(&words(&w, 2)[..2], &[1, w.fighter(b).id]);
    assert!(!w.fighter(c).buffs.grappled);
}
