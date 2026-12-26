//! Timed public marks through the Wasm host, including a recipient without a script.
use super::{build, read, replay, spark, step_pair, words};
use mvs_sim::{
    InputState, MatchSetup, World, package,
    setup::MatchPlayer,
    world::{blast, reset},
};

fn guest(body: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
        (import "mvs_v1" "input" (func $held (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_v1" "fighter" (func $fighter (param i32 i32) (result f32)))
        (import "mvs_v1" "mark" (func $mark (param i32 i32 i32) (result i32)))
        (import "mvs_v1" "set_mark" (func $set (param i32 i32 i32 i32 i32 i32 i32 i32 i32)))
        (import "mvs_v1" "direct" (func $direct (param i32 i32 i32 f32 f32 i32)))
        (import "mvs_v1" "helper" (func $helper (param i32 i32) (result i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func $own (param i32) (result i32)
            (call $mark (i32.const -1) (i32.const 7) (local.get 0)))
        (func (export "before_control") {body}))"#
    ))
    .unwrap()
}

fn step(w: &mut World, input: InputState) {
    step_pair(w, input, InputState::default());
}

fn native_target() -> World {
    let code = guest(
        r#"
        (local $f i32)
        (loop $read
            (call $write (local.get $f) (call $own (local.get $f)))
            (local.set $f (i32.add (local.get $f) (i32.const 1)))
            (br_if $read (i32.lt_u (local.get $f) (i32.const 7))))
        (if (call $held (i32.const 2)) (then
            (call $write (i32.const 7) (i32.const 99))
            (call $set (i32.const 7) (i32.const 0) (i32.const 0) (i32.const 0)
                (i32.const 0) (i32.const 0) (i32.const 0) (i32.const -1) (i32.const 0))
            (return)))
        (if (i32.or (call $held (i32.const 0)) (call $held (i32.const 1))) (then
            (call $set (i32.const 7) (call $own (i32.const 0))
                (i32.trunc_f32_s (call $fighter (i32.const 1) (i32.const 10)))
                (i32.trunc_f32_s (call $fighter (i32.const 1) (i32.const 11)))
                (select (i32.const -17) (i32.const 19) (call $held (i32.const 0)))
                (i32.add (call $own (i32.const 4)) (i32.const 1))
                (i32.const 6) (i32.const -1) (i32.const 0))))"#,
    );
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let (id, def) = spark::package(spark::RELAY, &code);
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
    w
}

#[test]
#[ignore = "needs MVS_STORE"]
fn native_recipient_refresh_expiry_replacement_and_stale_clear() {
    let mut w = native_target();
    let victim = w.players[1];
    w.fighter_mut(victim).stats.kos = 3;
    let cast = InputState { attack: true, ..Default::default() };
    let idle = InputState::default();
    step(&mut w, cast);
    step(&mut w, idle);
    assert_eq!(words(&w, 0), &[0, -17, 1, 3, 1, 5, -1, 0]);
    step(&mut w, cast);
    step(&mut w, idle);
    assert_eq!(words(&w, 0), &[0, -17, 1, 3, 2, 5, -1, 0]);

    let mut ko = w.clone();
    replay(&mut ko, |w| {
        w.fighter_mut(victim).body.x = 100000.;
        blast::check_blast(w, victim);
        w.step(&[idle; 2]);
        w.events.clear();
    });
    assert!(ko.fighter(victim).life.dead > 0.);
    assert_eq!(words(&ko, 0), &[1, 0, 0, 0, 0, 0, 0, 0]);
    let mut cleared = w.clone();
    step(&mut cleared, InputState { jump: true, ..idle });
    step(&mut cleared, idle);
    assert_eq!(words(&cleared, 0), &[1, 0, 0, 0, 0, 0, 0, 99]);

    step(&mut w, InputState { special: true, ..idle });
    step(&mut w, idle);
    assert_eq!(words(&w, 0), &[1, 19, 1, 3, 3, 5, -1, 0]);
    step(&mut w, InputState { jump: true, ..idle });
    assert!(read(&w).notice.is_some_and(|s| s.contains("stale mark")));
    step(&mut w, idle);
    assert_eq!(words(&w, 0), &[1, 19, 1, 3, 3, 3, -1, 0]);
    for _ in 0..3 {
        step(&mut w, idle);
    }
    assert_eq!(words(&w, 0), &[2, 0, 0, 0, 0, 0, 0, 0]);
    step(&mut w, cast);
    step(&mut w, idle);
    assert_eq!(words(&w, 0), &[2, -17, 1, 3, 1, 5, -1, 0]);
    reset::reset(&mut w);
    step(&mut w, idle);
    assert_eq!(words(&w, 0), &[0; 8]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn same_key_two_sources_have_independent_lives() {
    let code = guest(
        r#"
        (call $write (i32.const 0) (call $mark (i32.const 0) (i32.const 7) (i32.const 1)))
        (call $write (i32.const 1) (call $mark (i32.const 2) (i32.const 7) (i32.const 1)))
        (call $write (i32.const 2) (call $mark (i32.const 0) (i32.const 7) (i32.const 5)))
        (call $write (i32.const 3) (call $mark (i32.const 2) (i32.const 7) (i32.const 5)))
        (call $write (i32.const 4) (call $mark (i32.const 2) (i32.const 7) (i32.const 8)))
        (if (call $held (i32.const 1)) (then unreachable))
        (if (call $held (i32.const 0)) (then
            (call $set (i32.const 7) (call $own (i32.const 0)) (i32.const 1) (i32.const 0)
                (i32.const 43) (i32.const 1) (i32.const 20) (i32.const -1) (i32.const 0))))"#,
    );
    let mut w = build(4, spark::RELAY, &code);
    let b = w.players[2];
    w.fighter_mut(b).stats.kos = 2;
    let mut input = [InputState::default(); 4];
    input[0].attack = true;
    input[2].attack = true;
    let advance = |w: &mut World, inputs: [InputState; 4]| {
        replay(w, |w| {
            w.step(&inputs);
            w.events.clear();
        })
    };
    advance(&mut w, input);
    let idle = [InputState::default(); 4];
    advance(&mut w, idle);
    for i in 0..4 {
        assert_eq!(&words(&w, i)[..5], &[43, 43, 19, 19, 2]);
    }
    let mut disabled = w.clone();
    let mut trap = idle;
    trap[2].special = true;
    advance(&mut disabled, trap);
    advance(&mut disabled, idle);
    assert!(package::script::inspect(&disabled, b).unwrap().disabled);
    assert_eq!(&words(&disabled, 1)[..4], &[43, 0, 17, 0]);
    replay(&mut w, |w| {
        w.fighter_mut(b).body.x = 100000.;
        blast::check_blast(w, b);
        w.step(&idle);
        w.events.clear();
    });
    assert!(w.fighter(b).life.dead > 0.);
    assert_eq!(&words(&w, 1)[..4], &[43, 0, 18, 0]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn helper_retirement_clears_marks_and_refuses_a_competing_write() {
    use mvs_sim::{actors::ActorRef, combat::reflect, fighter::moves::V2};
    let code = guest(
        r#"
        (call $write (i32.const 0) (call $own (i32.const 0)))
        (call $write (i32.const 1) (call $own (i32.const 1)))
        (call $write (i32.const 2) (call $own (i32.const 6)))
        (call $write (i32.const 3) (call $own (i32.const 7)))
        (if (call $held (i32.const 0)) (then
            (call $direct (i32.const 3) (call $helper (i32.const 3) (i32.const 0))
                (select (i32.const -1) (i32.const 1) (call $helper (i32.const 3) (i32.const 1)))
                (f32.const 0) (f32.const 0) (i32.const 0))))
        (if (call $held (i32.const 1)) (then
            (call $write (i32.const 4) (i32.const 1))
            (call $set (i32.const 7) (call $own (i32.const 0)) (i32.const 1) (i32.const 0)
                (i32.const 47) (i32.const 1) (i32.const 60) (i32.const 3)
                (call $helper (i32.const 3) (i32.const 0)))))"#,
    );
    let mut w = build(2, spark::ORBIT, &code);
    let idle = InputState::default();
    let summon = InputState { attack: true, ..idle };
    let bind = InputState { special: true, ..idle };
    let conflict = InputState { attack: true, special: true, ..idle };
    step(&mut w, conflict);
    assert_eq!(words(&w, 0)[4], 0);
    assert!(w.actors.projectiles.is_empty());
    step(&mut w, summon);
    step(&mut w, bind);
    step(&mut w, idle);
    assert_eq!(&words(&w, 0)[..5], &[0, 47, 3, 0, 1]);

    // A transfer severs the original source even if the projectile
    // returns before any controller has had a chance to observe it.
    let [a, b] = [w.players[0], w.players[1]];
    let id = w.actors.projectiles.iter().next().unwrap().0;
    let mut transferred = w.clone();
    replay(&mut transferred, |w| {
        for to in [b, a] {
            assert!(reflect::reflect_projectile(w, to, ActorRef::Projectile(id), V2 { x: 1., y: 0. }, None));
        }
        w.step(&[idle; 2]);
        w.events.clear();
    });
    assert_eq!(&words(&transferred, 0)[..4], &[1, 0, 0, 0]);

    // Losing only the recipient clears the effect, leaving the actor live.
    let mut ko = w.clone();
    replay(&mut ko, |w| {
        w.fighter_mut(b).body.x = 100000.;
        blast::check_blast(w, b);
        w.step(&[idle; 2]);
        w.events.clear();
    });
    assert!(ko.fighter(b).life.dead > 0.);
    assert_eq!(&words(&ko, 0)[..4], &[1, 0, 0, 0]);
    assert!(ko.actors.projectiles.get(id).is_some_and(|p| !p.dead && p.owner == Some(a)));

    step(&mut w, conflict);
    assert!(read(&w).notice.is_some_and(|s| s.contains("mark source retiring")));
    step(&mut w, idle);
    assert_eq!(&words(&w, 0)[..4], &[0, 47, 3, 0]);
    step(&mut w, summon);
    step(&mut w, idle);
    assert_eq!(&words(&w, 0)[..4], &[1, 0, 0, 0]);
    step(&mut w, summon);
    step(&mut w, bind);
    step(&mut w, idle);
    assert_eq!(&words(&w, 0)[..4], &[1, 47, 3, 1]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn partner_can_use_another_sources_mark_only_on_the_right_stock() {
    // The third player tags its nearest opponent. The first consumes that
    // information in contact, without access to the third player's words.
    let code = wat::parse_str(
        r#"(module
        (import "mvs_v1" "fighter" (func $fighter (param i32 i32) (result f32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "start_move" (func $start (param i32)))
        (import "mvs_v1" "event" (func $event (param i32) (result i32)))
        (import "mvs_v1" "set_damage" (func $damage (param f32)))
        (import "mvs_v1" "mark" (func $mark (param i32 i32 i32) (result i32)))
        (import "mvs_v1" "set_mark" (func $set (param i32 i32 i32 i32 i32 i32 i32 i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func (export "before_control")
            (if (call $pressed (i32.const 0)) (then (call $start (i32.const 0))))
            (if (call $pressed (i32.const 1)) (then
                (call $set (i32.const 0) (i32.const 0)
                    (i32.trunc_f32_s (call $fighter (i32.const 1) (i32.const 10)))
                    (i32.trunc_f32_s (call $fighter (i32.const 1) (i32.const 11)))
                    (i32.const 17) (i32.const 3) (i32.const 15) (i32.const -1) (i32.const 0)))))
        (func $partner (param i32) (result i32) (call $mark (i32.const 2) (i32.const 0) (local.get 0)))
        (func (export "contact") (param i32 i32 f32)
            (if (local.get 0) (then return))
            (if (i32.ne (call $partner (i32.const 1)) (i32.const 17)) (then return))
            (if (i32.ne (call $partner (i32.const 2)) (call $event (i32.const 1))) (then return))
            (if (i32.ne (call $partner (i32.const 3)) (call $event (i32.const 11))) (then return))
            (call $damage (f32.add (local.get 2) (f32.convert_i32_s (call $partner (i32.const 4)))))))"#,
    )
    .unwrap();
    let mut base = build(4, spark::ORBIT, &code);
    for (i, x) in [0., 94., -550., 800.].into_iter().enumerate() {
        let id = base.players[i];
        let b = &mut base.fighter_mut(id).body;
        b.x = x;
        b.prev_x = x;
        b.facing_dir = 1.;
    }
    for (tag, changed, expected) in [(false, false, 4.), (true, false, 7.), (true, true, 4.)] {
        let mut w = base.clone();
        let victim = w.players[1];
        for t in 0..10 {
            let mut input = [InputState::default(); 4];
            input[2].special = tag && t == 0;
            input[0].attack = t == 1;
            replay(&mut w, |w| {
                if changed && t == 2 {
                    w.fighter_mut(victim).stats.kos += 1;
                }
                w.step(&input);
                w.events.clear();
            });
        }
        assert_eq!(w.fighter(victim).stats.damage, expected, "tag {tag}, changed {changed}");
    }
}
