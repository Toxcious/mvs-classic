//! World callbacks use the fighter sandbox, with separate capabilities and atomic batches.
use crate::{
    Budget, Fault,
    Interface::{self, Mode, Mutator, Stage},
    WorldCommand::*,
    WorldView, compile, compile_world,
};

fn guest(extra: &str, body: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {extra}
        (memory (export "memory") 1 1)
        (func (export "tick") {body}))"#
    ))
    .unwrap()
}

#[test]
fn rejects_cross_interface_imports_and_exports_before_play() {
    for (role, namespace, name) in [
        (Stage, "mvs_stage_v1", "finish"),
        (Mutator, "mvs_mode_v1", "finish"),
        (Mode, "mvs_mode_v1", "phase"),
        (Stage, "mvs_v1", "read_i32"),
    ] {
        let import = format!(r#"(import "{namespace}" "{name}" (func (param i32)))"#);
        assert!(compile_world(&guest(&import, ""), role).is_err());
    }
    assert!(compile_world(&guest(r#"(func (export "before_control"))"#, ""), Stage).is_err());
    assert!(compile_world(&guest(r#"(import "mvs_stage_v1" "phase" (func))"#, ""), Stage).is_err());
    assert!(compile_world(&guest("(func $init) (start $init)", ""), Mode).is_err());
    assert!(compile_world(&guest("", "i32.const 1 memory.grow drop"), Mutator).is_err());
    assert!(compile(&guest("", "")).is_err());
}

#[test]
fn a_stage_restores_its_words_and_vm_after_rollback_or_a_trap() {
    let bytes = guest(
        r#"
        (import "mvs_stage_v1" "input" (func $input (param i32) (result i32)))
        (import "mvs_stage_v1" "player" (func $player (param i32 i32) (result i32)))
        (import "mvs_stage_v1" "object" (func $object (param i32 i32) (result i32)))
        (import "mvs_stage_v1" "event" (func $event (param i32 i32) (result i32)))
        (import "mvs_stage_v1" "read_i32" (func $read (param i32) (result i32)))
        (import "mvs_stage_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_stage_v1" "move" (func $move (param i32 i32 i32)))
        (import "mvs_stage_v1" "enable" (func $enable (param i32 i32)))
        (import "mvs_stage_v1" "rotate" (func $rotate (param i32 i32)))
        (import "mvs_stage_v1" "timer" (func $timer (param i32 i32)))
        (import "mvs_stage_v1" "phase" (func $phase (param i32)))
        (import "mvs_stage_v1" "signal" (func $signal (param i32)))
        (global $n (export "n") (mut i32) (i32.const 42))"#,
        r#"
        (call $write (i32.const 0) (i32.add (call $read (i32.const 0)) (global.get $n)))
        (global.set $n (i32.const 13))
        (call $signal (i32.load (i32.const 0)))
        (i32.store (i32.const 0) (i32.const 7))
        (call $move (i32.const 0) (call $object (i32.const 0) (i32.const 0))
            (call $player (i32.const 0) (i32.const 7)))
        (call $rotate (i32.const 0) (call $event (i32.const 0) (i32.const 2)))
        (call $timer (i32.const 0) (call $input (i32.const 0)))
        (call $phase (call $input (i32.const 3)))
        (call $enable (i32.const 0) (call $input (i32.const 2)))
        (if (call $input (i32.const 1)) (then unreachable))"#,
    );
    let program = compile_world(&bytes, Stage).unwrap();
    let mut view = WorldView {
        tick: 15,
        hazards: true,
        phase: 3,
        players: vec![[77; 8]],
        objects: vec![[-12; 8]],
        events: vec![[1200; 8]],
        ..Default::default()
    };
    let mut words = [1];
    let mut budget = Budget::default();
    let first = program.tick(&view, &mut words, &mut budget).unwrap();
    assert_eq!(
        first,
        [
            Signal(0),
            Move { object: 0, x: -12, y: 77 },
            Rotate { object: 0, centidegrees: 1200 },
            Timer { object: 0, ticks: 15 },
            Phase(3),
            Enable { object: 0, active: true },
        ]
    );
    assert_eq!(words, [43]);
    assert_eq!(budget.commands, Budget::default().commands - 6);
    assert_eq!(budget.queries, Budget::default().queries - 9);
    view.seed = 1;
    let mut failed = Budget::default();
    assert_eq!(program.tick(&view, &mut words, &mut failed), Err(Fault::Trap));
    assert_eq!(words, [43]);
    assert!(failed.fuel < Budget::default().fuel);
    view.seed = 0;
    words = [1];
    let mut replayed = Budget::default();
    assert_eq!(program.tick(&view, &mut words, &mut replayed).unwrap(), first);
    assert_eq!(words, [43]);
    assert_eq!(replayed, budget);
}

#[test]
fn mutators_read_settings_and_only_modes_can_score_and_finish() {
    let mut view = WorldView::default();
    view.settings[2] = 4;
    for (interface, imports, body, expected) in [
        (
            Mutator,
            r#"(import "mvs_mutator_v1" "setting" (func $s (param i32) (result i32)))
            (import "mvs_mutator_v1" "effect" (func $effect (param i32 i32 i32)))"#,
            "(call $effect (call $s (i32.const 2)) (i32.const -6) (i32.const 50))",
            vec![Effect { index: 4, x: -6, y: 50 }],
        ),
        (
            Mode,
            r#"(import "mvs_mode_v1" "score" (func $score (param i32 i32)))
            (import "mvs_mode_v1" "finish" (func $finish (param i32)))"#,
            "i32.const 1 i32.const 8 call $score i32.const 1 call $finish",
            vec![Score { team: 1, points: 8 }, Finish { team: 1 }],
        ),
    ] {
        let program = compile_world(&guest(imports, body), interface).unwrap();
        assert_eq!(program.tick(&view, &mut [], &mut Budget::default()).unwrap(), expected);
    }
}

#[test]
fn bad_commands_and_exhausted_budgets_discard_the_batch() {
    let imports = r#"
        (import "mvs_stage_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_stage_v1" "signal" (func $signal (param i32)))
        (import "mvs_stage_v1" "timer" (func $timer (param i32 i32)))
        (import "mvs_stage_v1" "object" (func $object (param i32 i32) (result i32)))"#;
    let view = WorldView { objects: vec![[0; 8]], ..Default::default() };
    let signal = "i32.const 0 call $signal ";
    let timer = "i32.const 0 i32.const 7 call $timer ";
    for (body, overrun) in [
        (timer.repeat(2), false),
        (String::from("i32.const 1 i32.const 4 call $timer"), false),
        (String::from("i32.const 0 i32.const -1 call $timer"), false),
        (String::from("i32.const 0 i32.const 8 call $object drop"), false),
        (signal.repeat(33), true),
        (String::from("(loop $forever (br $forever))"), true),
    ] {
        let bytes = guest(imports, &format!("i32.const 0 i32.const 1 call $write {body}"));
        let program = compile_world(&bytes, Interface::Stage).unwrap();
        let mut budget = Budget::default();
        let mut words = [0];
        let fault = program.tick(&view, &mut words, &mut budget).unwrap_err();
        assert!(if overrun { fault == Fault::Overrun } else { matches!(fault, Fault::Invalid(_)) });
        assert_eq!(words, [0]);
        assert!(budget.fuel < Budget::default().fuel);
    }
}
