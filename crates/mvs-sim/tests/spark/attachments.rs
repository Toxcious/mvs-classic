//! Drive both kinds of attachment through the guest ABI against a native pawn.
use super::{read, spark, step_pair, words};
use mvs_sim::{InputState, MatchSetup, World, fighter, package, setup::MatchPlayer, world::stage};

fn attachment(ally: bool) -> World {
    let (side, op) = if ally { (2, 6) } else { (1, 3) };
    let code = wat::parse_str(format!(
        r#"(module
        (import "mvs_v1" "input" (func $input (param i32) (result i32)))
        (import "mvs_v1" "axis" (func $axis (param i32) (result f32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_v1" "fighter" (func $fighter (param i32 i32) (result f32)))
        (import "mvs_v1" "link_to" (func $link (param i32 i32 i32 f32 f32 f32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func $field (param i32 i32) (result i32)
            (i32.trunc_f32_s (call $fighter (local.get 0) (local.get 1))))
        (func (export "before_control")
            (call $write (i32.const 0) (call $input (i32.const 8)))
            (call $write (i32.const 1) (call $field (i32.const 3) (i32.const 10)))
            (if (f32.gt (call $axis (i32.const 1)) (f32.const 0.5)) (then
                (call $write (i32.const 2) (i32.const 1))
                (call $link (call $field (i32.const 3) (i32.const 10))
                    (i32.add (call $field (i32.const 3) (i32.const 11)) (call $input (i32.const 1)))
                    (i32.const 7) (f32.const 0) (f32.const 360) (f32.const 140) (i32.const 0))
                (return)))
            (if (call $input (i32.const 1)) (then
                (call $link (call $field (i32.const {side}) (i32.const 10))
                    (call $field (i32.const {side}) (i32.const 11))
                    (i32.const {op}) (f32.const 500) (f32.const 40) (f32.const 140) (i32.const 5))))))"#
    ))
    .unwrap();
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let (id, def) = spark::package(spark::WINCH, &code);
    let setup = MatchSetup {
        players: [id, "shaggy".to_string()]
            .into_iter()
            .map(|character| MatchPlayer { character: Some(character), ..Default::default() })
            .collect(),
        ..Default::default()
    };
    let mut w = package::lab_world(data, 7, &setup, &[def]).unwrap();
    for _ in 0..90 {
        w.step(&[InputState::default(); 2]);
        w.events.clear();
    }
    spark::in_range(&mut w);
    let [a, b] = [w.players[0], w.players[1]];
    if ally {
        w.fighter_mut(b).team.team = w.fighter(a).team.team;
    }
    w.fighter_mut(b).stats.kos = 2;
    step_pair(&mut w, InputState { special: true, ..Default::default() }, InputState::default());
    assert_eq!(read(&w).notice, None);
    w
}

#[test]
#[ignore = "needs MVS_STORE"]
fn passenger_tracks_native_carrier_then_jumps_free() {
    let mut w = attachment(true);
    let [rider, carrier] = [w.players[0], w.players[1]];
    let movement = InputState { x: 1., ..Default::default() };
    let start = w.fighter(carrier).body.x;
    step_pair(&mut w, InputState { y: 1., ..Default::default() }, movement);
    assert_eq!(words(&w, 0), &[6, w.fighter(carrier).id, 1]);
    step_pair(&mut w, InputState::default(), movement);
    let b = &w.fighter(carrier).body;
    assert!(b.x > start);
    assert_eq!(w.fighter(rider).body.x, b.x + b.facing_dir * 360.);
    assert_eq!(w.fighter(rider).body.vx, b.vx);
    assert_eq!(fighter::actor_y(&w, rider), fighter::actor_y(&w, carrier) + 140.);
    assert!(!w.fighter(rider).buffs.grappled && !w.fighter(carrier).buffs.grappled);
    step_pair(&mut w, InputState { jump: true, ..Default::default() }, movement);
    assert_eq!(&words(&w, 0)[..2], &[0, -1]);
    // Link release is immediate. The ordinary air jump's NetImpulse
    // becomes visible on the third tick of this input sequence.
    for _ in 0..2 {
        step_pair(&mut w, InputState { jump: true, ..Default::default() }, movement);
    }
    assert!(w.fighter(rider).body.vy > 0.);
    assert!(fighter::actor_y(&w, rider) > fighter::actor_y(&w, carrier) + 140.);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn grip_shift_checks_stock_path_and_original_expiry() {
    let mut w = attachment(false);
    let t = w.players[1];
    let x = w.fighter(t).body.x;
    assert!(w.fighter(t).buffs.grappled);
    let idle = InputState::default();
    let shift = InputState { y: 1., ..idle };
    step_pair(&mut w, InputState { special: true, ..shift }, idle);
    assert_eq!(words(&w, 0)[2], 0);
    assert_eq!(w.fighter(t).body.x, x);
    assert!(read(&w).notice.unwrap().contains("stale attachment"));
    let wall = stage::RuntimeSolidSpec {
        cls: "test".into(),
        floor: true,
        center: [0., -(x + 160.), fighter::actor_y(&w, t)],
        half_extent: [60., 4., 80.],
        component: w.fighter(t).ch,
        flags: None,
        rot: None,
    };
    assert!(stage::add_runtime_solid(&mut w, 51, &wall));
    step_pair(&mut w, shift, idle);
    assert_eq!(words(&w, 0)[2], 0);
    assert_eq!(w.fighter(t).body.x, x);
    assert!(read(&w).notice.unwrap().contains("cannot shift attachment"));
    stage::remove_runtime_solid(&mut w, 51);
    step_pair(&mut w, shift, idle);
    assert_eq!(words(&w, 0), &[3, w.fighter(t).id, 1]);
    assert_eq!(w.fighter(t).body.x, x + 320.);
    step_pair(&mut w, idle, idle);
    assert!(w.fighter(t).buffs.grappled);
    step_pair(&mut w, idle, idle);
    assert_eq!(&words(&w, 0)[..2], &[0, -1]);
    assert!(!w.fighter(t).buffs.grappled && !w.fighter(t).moves.move_none);
}
