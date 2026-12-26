//! Exercise the guest boundary with the real compiler, pooled instances and per-tick budgets.
use super::{Budget, CONTROL, Commands, Fault, HIT, Phase, View, compile, guest};

const ACTOR: Phase = Phase::Actor { kind: 2, role: 11, slot: 7, generation: 19 };
const TEAM: Phase = Phase::TeamOutcome { defending: true, result: 1, tick: 23 };
const IMPORTS: &str = r#"
    (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
    (import "mvs_v1" "actor" (func $field (param i32) (result i32)))
    (import "mvs_v1" "act" (func $act (param i32)))"#;

fn view() -> View {
    let mut fields = [0; 32];
    fields[0] = -21;
    fields[31] = 45;
    View { actor: Some(fields), ..Default::default() }
}

fn actor(extra: &str, body: &str) -> Vec<u8> {
    let exports = format!(r#"{IMPORTS} {extra} (func (export "on_actor") (param i32 i32 i32 i32) {body})"#);
    guest(&exports, "", "")
}

#[test]
fn callback_is_optional_and_has_its_own_signature() {
    let team = compile(&guest(r#"(func (export "team_outcome") (param i32 i32 i32))"#, "", "")).unwrap();
    assert!(team.listens(TEAM));
    assert!(!team.listens(ACTOR));
    let vm = compile(&actor("", "")).unwrap();
    assert!(vm.listens(ACTOR));
    assert!(!vm.listens(TEAM));
    assert!(!vm.listens(Phase::Signal { kind: 2, id: 11 }));
    assert_eq!(vm.call(0, ACTOR, &mut [], &mut Budget::default()).unwrap().act, None);
    for bad in [
        r#"(func (export "on_actor") (param i32 i32 i32))"#,
        r#"(func (export "on_actor") (param i32 i32 i32 f32))"#,
        r#"(func (export "on_actor") (param i32 i32 i32 i32) (result i32) i32.const 0)"#,
        r#"(global (export "on_actor") i32 (i32.const 0))"#,
        r#"(import "mvs_v1" "actor" (func (param i32)))"#,
        r#"(import "mvs_v1" "act" (func (param i32) (result i32)))"#,
    ] {
        assert!(compile(&guest(bad, "", "")).is_err(), "{bad}");
    }
}

#[test]
fn actor_arguments_and_snapshot_are_metered_and_local_to_the_call() {
    let vm = compile(&actor(
        "",
        r#"
        i32.const 0 local.get 0 call $write
        i32.const 1 local.get 1 call $write
        i32.const 2 local.get 2 call $write
        i32.const 3 local.get 3 call $write
        i32.const 4 i32.const 0 call $field call $write
        i32.const 5 i32.const 31 call $field call $write
        local.get 0 call $act"#,
    ))
    .unwrap();
    let mut words = [0; 6];
    let mut budget = Budget::default();
    let cmd = vm.with_view(1, ACTOR, &mut words, &mut budget, &mut [], (None, view())).unwrap();
    assert_eq!(words, [2, 11, 7, 19, -21, 45]);
    assert_eq!(cmd, Commands { act: Some(2), ..Default::default() });
    assert_eq!(budget.queries, Budget::default().queries - 8);
    assert_eq!(budget.commands, Budget::default().commands - 1);
    assert!(budget.fuel < Budget::default().fuel);
    words.fill(13);
    assert_eq!(vm.call(1, ACTOR, &mut words, &mut budget), Err(Fault::Invalid("actor field")));
    assert_eq!(words, [13; 6]);
    for index in [0, 255] {
        let phase = Phase::Actor { kind: index, role: 0, slot: 0, generation: 0 };
        let cmd = vm.with_view(1, phase, &mut words, &mut budget, &mut [], (None, view())).unwrap();
        assert_eq!(cmd.act, Some(index as u32));
    }
}

#[test]
fn actor_imports_are_exclusive_to_the_actor_phase() {
    for body in ["i32.const 0 call $act", "i32.const 0 call $field drop"] {
        let extra = format!(
            r#"{IMPORTS}
            (func (export "team_outcome") (param i32 i32 i32) {body})
            (func (export "on_signal") (param i32 i32) {body})"#
        );
        let vm = compile(&guest(&extra, body, body)).unwrap();
        for phase in [CONTROL, HIT, TEAM, Phase::Signal { kind: 1, id: 2 }] {
            let result = vm.with_view(0, phase, &mut [], &mut Budget::default(), &mut [], (None, view()));
            assert!(matches!(result, Err(Fault::Invalid(_))), "{phase:?} {body}");
        }
    }
}

#[test]
fn faults_and_forbidden_commands_discard_the_entire_batch() {
    let more = r#"
        (import "mvs_v1" "impulse" (func $push (param f32 f32)))
        (import "mvs_v1" "armor" (func $armor (param f32 i32)))
        (import "mvs_v1" "direct" (func $direct (param i32 i32 i32 f32 f32 i32)))
        (import "mvs_v1" "event" (func $event (param i32) (result i32)))"#;
    for bad in [
        "i32.const -1 call $field drop",
        "i32.const 32 call $field drop",
        "i32.const -1 call $act",
        "i32.const 256 call $act",
        "i32.const 0 call $act i32.const 0 call $act",
        "i32.const 3 call $act f32.const 1 f32.const 2 call $push",
        "f32.const 3 i32.const 2 call $armor",
        "i32.const 0 i32.const 0 i32.const 1 f32.const 0 f32.const 0 i32.const 1 call $direct",
        "i32.const 0 call $event drop",
    ] {
        let vm = compile(&actor(more, &format!("i32.const 0 i32.const 42 call $write {bad}"))).unwrap();
        let mut words = [7];
        let mut helpers = [crate::Helper::default()];
        let result = vm.with_view(
            0,
            ACTOR,
            &mut words,
            &mut Budget::default(),
            &mut helpers,
            (Some(crate::Event::default()), view()),
        );
        assert!(matches!(result, Err(Fault::Invalid(_))), "{bad}");
        assert_eq!(words, [7]);
        assert!(helpers[0].order.is_none());
    }
}

#[test]
fn actor_overruns_and_traps_do_not_publish_words() {
    let vm = compile(&actor(
        "",
        r#"
        i32.const 0 i32.const 42 call $write
        i32.const 1 call $field call $act
        unreachable"#,
    ))
    .unwrap();
    for (mut budget, expected) in [
        (Budget { queries: 1, ..Default::default() }, Fault::Overrun),
        (Budget { commands: 0, ..Default::default() }, Fault::Overrun),
        (Budget::default(), Fault::Trap),
    ] {
        let mut words = [7];
        assert_eq!(vm.with_view(0, ACTOR, &mut words, &mut budget, &mut [], (None, view())), Err(expected));
        assert_eq!(words, [7]);
    }
    assert_eq!(vm.call(0, CONTROL, &mut [], &mut Budget::default()), Ok(Commands::default()));
}
