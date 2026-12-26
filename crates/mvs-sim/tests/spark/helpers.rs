//! Orbit through the actual host, rollback ring and projectile pass.
use super::{
    build, matchup, opponents, press, read, replay,
    spark::{self, ORBIT, ORBIT_WASM},
    special, step_pair, words,
};
use mvs_sim::{
    InputState, World,
    fighter::PlatformRef,
    package::script,
    snapshot::SnapshotRing,
    world::{blast, reset, stage},
};

fn orbit() -> World {
    let mut w = build(2, ORBIT, ORBIT_WASM);
    spark::in_range(&mut w);
    w
}

fn drones(w: &World) -> usize {
    w.actors.projectiles.iter().filter(|(_, p)| !p.dead).count()
}

fn cast(y: f32) -> InputState {
    InputState { y, ..special() }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn pair_and_swarm() {
    for (y, n) in [(0., 2), (1., 32)] {
        let mut w = orbit();
        step_pair(&mut w, cast(y), InputState::default());
        assert_eq!(drones(&w), 0);
        step_pair(&mut w, InputState { x: 1., ..Default::default() }, InputState::default());
        assert_eq!(drones(&w), n, "{:?}", read(&w).notice);
        assert!(w.actors.projectiles.iter().all(|(_, p)| p.vx > 0. && !p.hit_on));
        let mut it = w.actors.projectiles.iter();
        assert!(it.next().unwrap().1.vy * it.next().unwrap().1.vy < 0.);
        drop(it);
        step_pair(&mut w, InputState { attack: true, ..Default::default() }, InputState::default());
        assert_eq!(words(&w, 0)[2], 1);
        assert!(words(&w, 0)[4] > 0, "{:?}", words(&w, 0));
    }
}

fn mirror() -> World {
    let mut w = orbit();
    step_pair(&mut w, cast(1.), cast(1.));
    step_pair(&mut w, InputState::default(), InputState::default());
    assert_eq!(drones(&w), 64);
    for i in 0..2 {
        assert_eq!(&words(&w, i)[4..], &[0; 4]);
    }
    w
}

#[test]
#[ignore = "needs MVS_STORE"]
fn saturated_contacts() {
    let mut w = mirror();
    for tick in 0..6 {
        let input = InputState { attack: tick % 2 == 0, ..Default::default() };
        step_pair(&mut w, input, input);
        for i in 0..2 {
            let r = script::inspect(&w, w.players[i]).unwrap();
            eprintln!("mirror tick {tick} side {i} fuel {} words {:?}", r.fuel, r.words);
            assert!(!r.disabled && r.strikes == 0, "{:?}", r.notice);
            let hits = 32 * (1 + tick / 2);
            assert_eq!(&r.words[4..], &[hits, hits, hits * 2, hits]);
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn zone_travels_and_pulses() {
    let mut w = orbit();
    press(&mut w, InputState { x: 1., ..special() });
    replay(&mut w, |w| {
        for tick in 0..37 {
            press(w, InputState::default());
            let p = w.actors.projectiles.iter().next().unwrap().1;
            assert_eq!(p.hit_on, tick % 18 < 5);
            if tick == 36 {
                assert!(p.x > 300.);
            }
        }
    });
    assert!(words(&w, 0)[7] > 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn reflected_survives_pending_replacement_and_ko() {
    let mut w = matchup(2, ORBIT, ORBIT_WASM, true);
    spark::in_range(&mut w);
    let [a, b] = [w.players[0], w.players[1]];
    let guard = InputState { y: -1., ..Default::default() };
    for input in [special(), InputState::default(), InputState { attack: true, ..Default::default() }] {
        step_pair(&mut w, input, guard);
    }
    let id = w.actors.projectiles.iter().find(|(_, p)| p.owner == Some(b)).expect("reflected").0;
    step_pair(&mut w, special(), guard);
    assert!(words(&w, 0)[0] < 2);
    let mut serviced = w.clone();
    press(&mut serviced, InputState::default());
    assert_eq!(words(&serviced, 0)[0], 2);
    replay(&mut w, |w| {
        w.fighter_mut(a).body.x = 100000.;
        blast::check_blast(w, a);
        press(w, InputState::default());
    });
    assert_eq!(drones(&w), 1);
    let shot = w.actors.projectiles.get(id).unwrap();
    assert_eq!(shot.owner, Some(b));
    assert!(!shot.dead);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn platform_carries_then_drops_rider() {
    let mut w = orbit();
    let a = w.players[0];
    press(&mut w, cast(-1.));
    press(&mut w, InputState::default());
    let spec = w.runtime_solids.as_ref().unwrap()[0].spec;
    let (x, y) = stage::runtime_solid_at(&w, spec).unwrap();
    let body = &mut w.fighter_mut(a).body;
    body.y = y + 160.;
    body.prev_y = body.y;
    body.vy = -500.;
    mvs_sim::fighter::set_grounded(&mut w, a, false);
    replay(&mut w, |w| {
        for _ in 0..30 {
            press(w, InputState::default());
        }
    });
    assert!(matches!(w.fighter(a).platforms.base, Some(PlatformRef::Stage(_))));
    assert!(w.fighter(a).body.x > x + 10., "rider {} at {:?}", w.fighter(a).body.x, stage::runtime_solid_at(&w, spec));
    let mut copy = w.clone();
    reset::reset(&mut copy);
    assert!(stage::runtime_solid_at(&copy, spec).is_none());
    step_pair(&mut w, InputState { dodge: true, ..special() }, InputState::default());
    assert!(stage::runtime_solid_at(&w, spec).is_none());
    assert!(!w.fighter(a).body.on_floor);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn platform_retirement_breaks_tether() {
    let mut w = opponents(2, spark::WINCH, spark::WINCH_WASM, Some((ORBIT, ORBIT_WASM)));
    spark::in_range(&mut w);
    step_pair(&mut w, InputState::default(), cast(-1.));
    step_pair(&mut w, cast(1.), InputState::default());
    assert_eq!(words(&w, 0)[0], 1);
    step_pair(&mut w, cast(1.), InputState { dodge: true, ..special() });
    assert_eq!(words(&w, 0)[1], 1);
    step_pair(&mut w, cast(1.), InputState::default());
    assert_eq!(words(&w, 0)[1], 0);
}

#[test]
#[ignore = "isolated timing, needs MVS_STORE"]
fn helper_rollback_cost() {
    use std::time::Instant;
    let mut w = mirror();
    let mut ring = SnapshotRing::new(2, &w);
    ring.save(0, &w);
    let mut samples = [Vec::new(), Vec::new(), Vec::new()];
    for _ in 0..301 {
        for (i, attack) in [false, true].into_iter().enumerate() {
            assert!(ring.load(0, &mut w));
            let start = Instant::now();
            w.step(&[InputState { attack, ..Default::default() }; 2]);
            samples[i].push(start.elapsed().as_nanos());
            if attack {
                let start = Instant::now();
                ring.save(1, &w);
                samples[2].push(start.elapsed().as_nanos());
            }
        }
    }
    for (name, mut group) in ["control", "collision", "save"].into_iter().zip(samples) {
        group.sort_unstable();
        eprintln!("{name} median {} ns p95 {} ns", group[150], group[285]);
    }
    eprintln!("mirror fuel {} words {:?}", read(&w).fuel, read(&w).words);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn four_swarms_reserve_a_bounded_match_budget() {
    let mut w = build(4, ORBIT, ORBIT_WASM);
    w.step(&[cast(1.); 4]);
    w.step(&[InputState::default(); 4]);
    assert_eq!(drones(&w), 64);
    for &f in &w.players[2..] {
        let s = script::inspect(&w, f).unwrap();
        assert!(!s.disabled);
        assert!(s.notice.is_some_and(|message| message.contains("64 attacking helpers")));
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn helper_release_snapshot_survives_reuse_and_rollback() {
    let code = wat::parse_str(r#"(module
        (import "mvs_v1" "helper" (func $helper (param i32 i32) (result i32)))
        (import "mvs_v1" "direct" (func $direct (param i32 i32 i32 f32 f32 i32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func (export "before_control") (local $gen i32)
            (local.set $gen (call $helper (i32.const 0) (i32.const 0)))
            (call $write (i32.const 0) (local.get $gen))
            (call $write (i32.const 1) (call $helper (i32.const 0) (i32.const 5)))
            (call $write (i32.const 2) (call $helper (i32.const 0) (i32.const 6)))
            (call $write (i32.const 3) (call $helper (i32.const 0) (i32.const 7)))
            (call $write (i32.const 4) (call $helper (i32.const 0) (i32.const 8)))
            (call $write (i32.const 5) (call $helper (i32.const 0) (i32.const 9)))
            (call $write (i32.const 6) (call $helper (i32.const 0) (i32.const 10)))
            (if (call $pressed (i32.const 1)) (then
                (call $direct (i32.const 0) (local.get $gen) (i32.const 1) (f32.const 0) (f32.const 0) (i32.const 0))))
            (if (call $pressed (i32.const 0)) (then
                (call $direct (i32.const 0) (local.get $gen) (i32.const -1) (f32.const 0) (f32.const 0) (i32.const 0))))))"#).unwrap();
    let mut w = build(2, ORBIT, &code);
    press(&mut w, special());
    assert_eq!(&words(&w, 0)[..7], &[0, 0, 0, -1, -1, -1, -1]);
    replay(&mut w, |w| {
        press(w, InputState::default());
        let seq = w.actors.projectiles.iter().next().unwrap().1.seq;
        assert_eq!(&words(w, 0)[..7], &[0, 2, 0, -1, seq, -1, -1]);
        press(w, InputState { attack: true, ..Default::default() });
        assert_eq!(drones(w), 0);
        // The snapshot during the new request still describes the last release.
        press(w, special());
        assert_eq!(&words(w, 0)[..7], &[1, 0, 1, -1, -1, -1, -1]);
        press(w, InputState::default());
        assert_eq!(&words(w, 0)[..4], &[1, 2, 1, -1]);
        assert_ne!(words(w, 0)[4], seq);
        let id = w.actors.projectiles.iter().next().unwrap().0;
        w.actors.projectiles.get_mut(id).unwrap().age = 360;
        press(w, InputState::default());
        press(w, InputState::default());
        assert_eq!(&words(w, 0)[..4], &[2, 0, 2, -1]);
        assert!(!read(w).disabled);
    });
}
