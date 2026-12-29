//! Exercise the real Wasmtime path, including the built Spark guest.
use crate::{Budget, Commands, Fault, Phase, View, compile};

mod actor;
mod world;

const fn input(pressed: u32) -> Phase {
    Phase::BeforeControl {
        pressed,
        held: pressed,
        axes: [0.; 2],
        air: false,
        active: -1,
        form: 0,
        seed: 1,
        link: 0,
        touching: false,
        frame: -1.,
        section: -1,
        cast: -1,
    }
}
const CONTROL: Phase = input(2);
const HIT: Phase = Phase::HitGiven { damage: 100.0 };

fn guest(extra: &str, control: &str, hit: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {extra}
        (memory (export "memory") 1 1)
        (func (export "before_control") {control})
        (func (export "hit_given") (param f32) {hit}))"#
    ))
    .unwrap()
}

#[test]
fn accepts_the_full_api_and_bounds_duplicate_imports() {
    let imports = r#"
        (import "mvs_v1" "read_i32" (func (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func (param i32 i32)))
        (import "mvs_v1" "pressed" (func (param i32) (result i32)))
        (import "mvs_v1" "donor" (func (param i32 i32) (result i32)))
        (import "mvs_v1" "borrow_move" (func (param i32 i32 i32 i32)))
        (import "mvs_v1" "start_move" (func (param i32)))
        (import "mvs_v1" "consume" (func (param i32)))
        (import "mvs_v1" "input" (func (param i32) (result i32)))
        (import "mvs_v1" "event" (func (param i32) (result i32)))
        (import "mvs_v1" "actor" (func (param i32) (result i32)))
        (import "mvs_v1" "act" (func (param i32)))
        (import "mvs_v1" "move_frame" (func (result f32)))
        (import "mvs_v1" "axis" (func (param i32) (result f32)))
        (import "mvs_v1" "branch_move" (func (param i32)))
        (import "mvs_v1" "fighter" (func (param i32 i32) (result f32)))
        (import "mvs_v1" "impulse" (func (param f32 f32)))
        (import "mvs_v1" "read_state" (func (param i32) (result i32)))
        (import "mvs_v1" "has_perk" (func (param i32) (result i32)))
        (import "mvs_v1" "armor" (func (param f32 i32)))
        (import "mvs_v1" "transform" (func (param i32 i32)))
        (import "mvs_v1" "link" (func (param i32 f32 f32 f32 i32)))
        (import "mvs_v1" "link_to" (func (param i32 i32 i32 f32 f32 f32 i32)))
        (import "mvs_v1" "timeline" (func (param i32)))
        (import "mvs_v1" "helper" (func (param i32 i32) (result i32)))
        (import "mvs_v1" "mark" (func (param i32 i32 i32) (result i32)))
        (import "mvs_v1" "set_mark" (func (param i32 i32 i32 i32 i32 i32 i32 i32 i32)))
        (import "mvs_v1" "clock" (func (param i32 i32 i32 i32)))
        (import "mvs_v1" "clock_info" (func (param i32) (result i32)))
        (import "mvs_v1" "history" (func (param i32 i32) (result f32)))
        (import "mvs_v1" "rewind" (func (param i32 i32)))
        (import "mvs_v1" "portal" (func (param i32) (result f32)))
        (import "mvs_v1" "gate" (func (param i32 i32 f32 f32 f32 f32 f32 i32 i32)))
        (import "mvs_v1" "body_move" (func (param i32 i32 i32)))
        (import "mvs_v1" "body" (func (param i32 i32) (result f32)))
        (import "mvs_v1" "puppet" (func (param i32 i32 i32 f32 f32 i32 f32 f32 i32)))
        (import "mvs_v1" "direct_from" (func (param i32 i32 i32 f32 f32 i32 i32 i32)))
        (import "mvs_v1" "direct_cast" (func (param i32 i32 i32 f32 f32 i32)))
        (import "mvs_v1" "direct" (func (param i32 i32 i32 f32 f32 i32)))
        (import "mvs_v1" "set_damage" (func (param f32)))
        (import "mvs_v1" "set_pierce" (func (param i32)))
        (import "mvs_v1" "counter" (func (param i32)))
        (import "mvs_v1" "reflect" (func))"#;
    compile(&guest(imports, "", "")).unwrap();
    let extra = format!(r#"{imports} (import "mvs_v1" "reflect" (func))"#);
    let error = compile(&guest(&extra, "", "")).err().unwrap();
    assert!(error.contains("too many imports"), "{error}");
    let wide = "(func (param i32 i32 i32 i32 i32 i32 i32 i32 i32 i32))";
    let error = compile(&guest(wide, "", "")).unwrap_err();
    assert!(error.contains("up to 9 arguments"), "{error}");
}

#[test]
fn explicit_link_is_one_control_command_and_requires_a_targeted_action() {
    let imports = r#"(import "mvs_v1" "link_to" (func $t (param i32 i32 i32 f32 f32 f32 i32)))"#;
    let swap = "i32.const 7 i32.const 3 i32.const 5 f32.const 500 f32.const 0 f32.const 0 i32.const 0 call $t";
    let script = compile(&guest(imports, swap, swap)).unwrap();
    let mut budget = Budget::default();
    let action = script.call(0, CONTROL, &mut [], &mut budget).unwrap();
    assert_eq!(action.link_target, Some([7, 3]));
    assert_eq!(action.link, Some(crate::Link::Swap { reach: 500. }));
    assert_eq!(budget.commands, Budget::default().commands - 1);
    assert!(matches!(script.call(0, HIT, &mut [], &mut budget), Err(Fault::Invalid(_))));
    for code in [swap.replace("i32.const 5", "i32.const 4"), format!("{swap} {swap}")] {
        let bad = compile(&guest(imports, &code, "")).unwrap();
        assert!(matches!(bad.call(0, CONTROL, &mut [], &mut Budget::default()), Err(Fault::Invalid(_))));
    }
}

#[test]
fn rejects_bad_modules_before_play() {
    assert!(compile(b"garbage").is_err());
    assert!(compile(&vec![0; 1024 * 1024 + 1]).is_err());
    for bytes in [
        wat::parse_str(r#"(module (memory (export "memory") 1 1) (func (export "before_control")))"#).unwrap(),
        wat::parse_str(r#"(module (memory (export "memory") 1 2))"#).unwrap(),
        guest(r#"(import "mvs_v1" "read_i32" (func))"#, "", ""),
        guest(r#"(import "wasi" "read_i32" (func))"#, "", ""),
        guest("(func $init) (start $init)", "", ""),
        guest("(func $f call $f)", "", ""),
        guest("(global (mut i32) (i32.const 0))", "i32.const 1 global.set 0", ""),
        guest("", "i32.const 0 memory.grow drop", ""),
        guest("", "f64.const 1 drop", ""),
        guest("", "v128.const i32x4 0 0 0 0 drop", ""),
        guest("", "(param i32)", ""),
        guest("(data $d \"hidden\")", "", ""),
    ] {
        assert!(compile(&bytes).is_err());
    }
}

#[test]
fn resets_memory_and_globals_after_trap_and_fuel_exhaustion() {
    let script = compile(&guest(
        r#"
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (global $sp (export "sp") (mut i32) (i32.const 17))
        (data (i32.const 20) "\07")
        (func $dirty
            i32.const 0 i32.const 20 i32.load global.get $sp i32.add call $write
            i32.const 20 i32.const 1234 i32.store
            i32.const 0 global.set $sp)"#,
        "call $dirty",
        "call $dirty local.get 0 f32.const 1 f32.eq if unreachable end (loop $x br $x)",
    ))
    .unwrap();
    let mut words = [12];
    for (phase, fault) in [(Phase::HitGiven { damage: 1.0 }, Fault::Trap), (HIT, Fault::Overrun)] {
        let before = words;
        let mut b = Budget::default();
        assert_eq!(script.call(0, phase, &mut words, &mut b), Err(fault));
        assert_eq!(words, before);
        assert_eq!(b.queries, 255);
        if fault == Fault::Overrun {
            assert_eq!(b.fuel, 0);
        }
        for _ in 0..2 {
            script.call(0, CONTROL, &mut words, &mut Budget::default()).unwrap();
            assert_eq!(words, [24]);
        }
    }
}

#[test]
fn bad_import_use_and_caps_never_publish_staged_writes() {
    let imports = r#"(import "mvs_v1" "write_i32" (func $w (param i32 i32)))
        (import "mvs_v1" "consume" (func $c (param i32)))"#;
    let script = compile(&guest(
        imports,
        "i32.const 0 i32.const 10 call $w i32.const 1 call $c i32.const -1 i32.const 5 call $w",
        "i32.const 1 call $c",
    ))
    .unwrap();
    for (phase, fuel, queries, commands, fault) in [
        (CONTROL, 32768, 256, 256, Fault::Invalid("word index")),
        (HIT, 32768, 256, 256, Fault::Invalid("control phase")),
        (CONTROL, 32768, 1, 256, Fault::Overrun),
        (CONTROL, 32768, 256, 0, Fault::Overrun),
        (CONTROL, 1537, 256, 256, Fault::Overrun),
        (CONTROL, 1535, 256, 256, Fault::Overrun),
    ] {
        let mut words = [42];
        let mut b = Budget { fuel, queries, commands };
        assert_eq!(script.call(1, phase, &mut words, &mut b), Err(fault));
        assert_eq!(words, [42]);
        assert!(b.fuel < fuel);
    }
}

#[test]
fn spark_meter_and_cost() {
    let spark = compile(include_bytes!("../../../examples/lab-fighters/spark/fighter.wasm")).unwrap();
    let mut words = [0; 18];
    let mut b = Budget::default();
    spark.call(0, HIT, &mut words, &mut b).unwrap();
    assert_eq!(words[17], 10000);
    assert_eq!(b.queries, 249);
    let gain = 32768 - b.fuel;
    let commands = spark.call(0, CONTROL, &mut words, &mut b).unwrap();
    assert_eq!(commands, Commands { start: Some(1), consume: 2, ..Default::default() });
    assert_eq!(words, [0; 18]);
    assert_eq!((b.queries, b.commands), (229, 254));
    let burst = 32768 - b.fuel - gain;
    let before = b.fuel;
    spark.call(0, input(0), &mut words, &mut b).unwrap();
    println!("Spark gain {gain}, Burst {burst}, idle {}", before - b.fuel);
}

#[test]
fn logical_depth_is_checked_before_compilation() {
    let path = (1..8).map(|i| format!("(func $f{i} call $f{})", i - 1)).collect::<String>();
    let chain = format!("(func $f0) {path}");
    assert!(compile(&guest(&chain, "call $f6", "")).is_ok());
    let error = compile(&guest(&chain, "call $f7", "")).unwrap_err();
    assert!(error.contains("depth"));
}

#[test]
fn imports_cannot_exceed_or_refill_guest_fuel() {
    let script = compile(&guest(
        r#"(import "mvs_v1" "write_i32" (func $w (param i32 i32)))"#,
        "i32.const 0 i32.const 42 call $w",
        "",
    ))
    .unwrap();
    let mut budget = Budget::default();
    let mut words = [0];
    script.call(0, CONTROL, &mut words, &mut budget).unwrap();
    let cost = 32768 - budget.fuel;
    assert!(cost > 1536 + 8);
    for fuel in 1536..cost {
        words = [0];
        let mut b = Budget { fuel, ..Budget::default() };
        assert_eq!(script.call(0, CONTROL, &mut words, &mut b), Err(Fault::Overrun), "fuel {fuel}");
        assert_eq!(words, [0]);
    }
}

#[test]
fn response_phase_cannot_start_a_chain() {
    let bad = guest(r#"(func (export "contact") (param i32))"#, "", "");
    assert!(compile(&bad).unwrap_err().contains("contact"));
    let bad = guest(
        r#"(import "mvs_v1" "counter" (func $counter (param i32)))
        (func (export "outcome") (param i32 i32) i32.const 0 call $counter)
        (func (export "contact") (param i32 i32 f32) i32.const 0 call $counter i32.const 0 call $counter)"#,
        "",
        "",
    );
    let vm = compile(&bad).unwrap();
    for phase in [
        Phase::Outcome { defending: true, result: 2 },
        Phase::Contact { defending: false, projectile: false, damage: 1. },
        Phase::Contact { defending: true, projectile: false, damage: 1. },
    ] {
        assert!(matches!(vm.call(0, phase, &mut [], &mut Budget::default()), Err(Fault::Invalid(_))));
    }
    let spark = compile(include_bytes!("../../../examples/lab-fighters/spark/fighter.wasm")).unwrap();
    assert!(!spark.listens(Phase::HitTaken { damage: 2. }));
}

#[test]
fn team_observations_are_optional_typed_and_cannot_issue_commands() {
    let phase = Phase::TeamOutcome { defending: false, result: 1, tick: 20 };
    assert!(!compile(&guest("", "", "")).unwrap().listens(phase));
    let wrong = guest(r#"(func (export "team_outcome") (param i32))"#, "", "");
    assert!(compile(&wrong).unwrap_err().contains("team_outcome"));
    let bad = guest(
        r#"(import "mvs_v1" "impulse" (func $push (param f32 f32)))
        (func (export "team_outcome") (param i32 i32 i32) f32.const 1 f32.const 0 call $push)"#,
        "",
        "",
    );
    let vm = compile(&bad).unwrap();
    assert!(vm.listens(phase));
    assert!(matches!(vm.call(0, phase, &mut [], &mut Budget::default()), Err(Fault::Invalid(_))));
}

#[test]
fn contact_rejects_nonfinite_or_duplicate_damage() {
    for values in ["f32.const nan call $set", "f32.const 2 call $set f32.const 1 call $set"] {
        let wasm = guest(
            &format!(
                r#"(import "mvs_v1" "set_damage" (func $set (param f32)))
        (func (export "contact") (param i32 i32 f32) {values})"#
            ),
            "",
            "",
        );
        let vm = compile(&wasm).unwrap();
        let phase = Phase::Contact { defending: true, projectile: false, damage: 3. };
        assert!(matches!(vm.call(0, phase, &mut [], &mut Budget::default()), Err(Fault::Invalid(_))));
    }
}

#[test]
fn transform_is_one_control_decision() {
    let imports = r#"(import "mvs_v1" "transform" (func $form (param i32 i32)))
        (import "mvs_v1" "start_move" (func $start (param i32)))"#;
    let change = "i32.const 1 i32.const 60 call $form";
    for (control, hit, phase) in [
        ("", change, HIT),
        ("i32.const 1 i32.const 0 call $form", "", CONTROL),
        ("i32.const 0 i32.const 4 call $form", "", CONTROL),
        ("i32.const 1 i32.const -1 call $form", "", CONTROL),
        ("i32.const 1 i32.const 4 call $form i32.const 0 call $start", "", CONTROL),
        ("i32.const 0 call $start i32.const 1 i32.const 4 call $form", "", CONTROL),
        ("i32.const 0 i32.const 0 call $form i32.const 1 i32.const 4 call $form", "", CONTROL),
    ] {
        let vm = compile(&guest(imports, control, hit)).unwrap();
        assert!(matches!(vm.call(0, phase, &mut [], &mut Budget::default()), Err(Fault::Invalid(_))));
    }
    let vm = compile(&guest(imports, change, "")).unwrap();
    assert_eq!(vm.call(0, CONTROL, &mut [], &mut Budget::default()).unwrap().transform, Some((1, 60)));
}

#[test]
fn link_is_exclusive_bounded_and_control_only() {
    let imports = r#"(import "mvs_v1" "link" (func $link (param i32 f32 f32 f32 i32)))
        (import "mvs_v1" "start_move" (func $start (param i32)))"#;
    let pull = "i32.const 2 f32.const 700 f32.const 1050 f32.const 0 i32.const 90 call $link";
    for bad in [
        pull.replace("700", "nan"),
        pull.replace("1050", "-1"),
        pull.replace("90", "65536"),
        pull.replace("90", "0"),
        pull.replace("const 2 ", "const 6 "),
        format!("{pull} {pull}"),
        format!("{pull} i32.const 0 call $start"),
        format!("i32.const 0 call $start {pull}"),
    ] {
        let vm = compile(&guest(imports, &bad, "")).unwrap();
        assert!(matches!(vm.call(0, CONTROL, &mut [], &mut Budget::default()), Err(Fault::Invalid(_))));
    }
    let vm = compile(&guest(imports, pull, pull)).unwrap();
    assert!(matches!(vm.call(0, HIT, &mut [], &mut Budget::default()), Err(Fault::Invalid(_))));
    assert_eq!(
        vm.call(0, CONTROL, &mut [], &mut Budget::default()).unwrap().link,
        Some(crate::Link::Pull { reach: 700., speed: 1050., ticks: 90 })
    );
}

#[test]
fn helper_orders_are_metered_and_transactional() {
    let imports = r#"(import "mvs_v1" "helper" (func $view (param i32 i32) (result i32)))
        (import "mvs_v1" "direct" (func $order (param i32 i32 i32 f32 f32 i32)))"#;
    let order =
        "i32.const 0 i32.const 0 i32.const 0 call $view i32.const 1 f32.const 2 f32.const 3 i32.const 1 call $order";
    let mut slots = [crate::Helper { generation: 7, ..Default::default() }];
    for tail in
        ["unreachable", order, "i32.const 32 i32.const 0 call $view drop", "i32.const 0 i32.const 11 call $view drop"]
    {
        let guest = compile(&guest(imports, &format!("{order} {tail}"), "")).unwrap();
        assert!(guest.with_helpers(0, CONTROL, &mut [], &mut Budget::default(), &mut slots).is_err());
        assert!(slots[0].order.is_none());
    }
    let script = compile(&guest(imports, order, order)).unwrap();
    let mut budget = Budget::default();
    assert!(matches!(script.call(0, HIT, &mut [], &mut budget), Err(Fault::Invalid(_))));
    budget = Budget { queries: 1, commands: 1, ..Default::default() };
    script.with_helpers(0, CONTROL, &mut [], &mut budget, &mut slots).unwrap();
    assert_eq!((budget.queries, budget.commands), (0, 0));
    assert_eq!(slots[0].order.unwrap().generation, 7);
}

#[test]
fn timeline_is_a_single_metered_control_request() {
    let import = r#"(import "mvs_v1" "timeline" (func $t (param i32)))"#;
    let call = "i32.const 3 call $t";
    let vm = compile(&guest(import, call, call)).unwrap();
    let mut budget = Budget { commands: 1, ..Default::default() };
    assert_eq!(vm.call(0, CONTROL, &mut [], &mut budget).unwrap().timeline, Some(3));
    assert_eq!(budget.commands, 0);
    assert!(matches!(vm.call(0, CONTROL, &mut [], &mut budget), Err(Fault::Overrun)));
    assert!(matches!(vm.call(0, HIT, &mut [], &mut Budget::default()), Err(Fault::Invalid(_))));
    let twice = compile(&guest(import, &format!("{call} {call}"), "")).unwrap();
    assert!(matches!(twice.call(0, CONTROL, &mut [], &mut Budget::default()), Err(Fault::Invalid(_))));
}

#[test]
fn event_is_metered_and_does_not_leak_between_calls() {
    let imports = r#"(import "mvs_v1" "event" (func $e (param i32) (result i32)))
        (import "mvs_v1" "move_frame" (func $f (result f32)))
        (import "mvs_v1" "write_i32" (func $w (param i32 i32)))"#;
    let read = "i32.const 0 i32.const 1 call $e call $w";
    let script = compile(&guest(imports, read, read)).unwrap();
    let mut words = [0];
    let event = Some(crate::Event { victim: 7, ..Default::default() });
    let mut budget = Budget::default();
    let queries = budget.queries;
    script.with_context(0, HIT, &mut words, &mut budget, &mut [], event).unwrap();
    assert_eq!(words, [7]);
    assert_eq!(budget.queries, queries - 2);
    for phase in [HIT, CONTROL] {
        assert_eq!(script.call(0, phase, &mut words, &mut budget).unwrap_err(), Fault::Invalid("combat phase"));
    }
    for (code, why) in [("call $f drop", "control phase"), ("i32.const 12 call $e drop", "event field")] {
        let script = compile(&guest(imports, "", code)).unwrap();
        assert_eq!(
            script.with_context(0, HIT, &mut words, &mut Budget::default(), &mut [], event).unwrap_err(),
            Fault::Invalid(why)
        );
    }
    budget.queries = 0;
    assert_eq!(script.with_context(0, HIT, &mut words, &mut budget, &mut [], event).unwrap_err(), Fault::Overrun);
}

#[test]
fn signals_read_only_the_supplied_view_and_publish_a_bounded_action() {
    let extra = r#"
        (import "mvs_v1" "fighter" (func $fighter (param i32 i32) (result f32)))
        (import "mvs_v1" "impulse" (func $impulse (param f32 f32)))
        (import "mvs_v1" "read_state" (func $read (param i32) (result i32)))
        (import "mvs_v1" "has_perk" (func $perk (param i32) (result i32)))
        (func (export "on_signal") (param i32 i32)
            local.get 0 i32.const 5 call $fighter
            local.get 1 call $read local.get 1 call $perk i32.add f32.convert_i32_s
            call $impulse)"#;
    let host = compile(&guest(extra, "", "")).unwrap();
    let mut view = View::default();
    view.state[0] = (11, 7);
    view.perks[1] = 11;
    view.fighters[1][5] = 23.;
    let phase = Phase::Signal { kind: 1, id: 11 };
    assert!(host.listens(phase));
    let mut budget = Budget::default();
    let action = host.with_view(0, phase, &mut [], &mut budget, &mut [], (None, view)).unwrap();
    assert_eq!(action.impulse, Some([23., 8.]));
    assert_eq!(budget.queries, Budget::default().queries - 3);
    assert_eq!(budget.commands, Budget::default().commands - 1);
    assert!(matches!(host.call(0, phase, &mut [], &mut budget), Err(Fault::Invalid("state key"))));
}

#[test]
fn marks_are_bounded_and_transactional() {
    let imports = r#"
        (import "mvs_v1" "set_mark" (func $set (param i32 i32 i32 i32 i32 i32 i32 i32 i32)))
        (import "mvs_v1" "mark" (func $get (param i32 i32 i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))"#;
    let order = "(call $set (i32.const 7) (i32.const 5) (i32.const 2) (i32.const 1) (i32.const -6)
        (i32.const 13) (i32.const 60) (i32.const -1) (i32.const 0))";
    let get = "(call $write (i32.const 0) (call $get (i32.const -1) (i32.const 7) (i32.const 4)))";
    let vm = compile(&guest(imports, &format!("{order} {get}"), order)).unwrap();
    assert!(vm.reads_marks());
    let mut snapshot = [[0; 9]; 8];
    snapshot[7][4] = 12;
    let view = View { owner_id: 5, marks: vec![(5, snapshot)], ..Default::default() };
    let mut bank = [0];
    let mut budget = Budget::default();
    let result = vm.with_view(0, CONTROL, &mut bank, &mut budget, &mut [], (None, view)).unwrap();
    assert_eq!(bank, [12]);
    assert_eq!(result.mark.unwrap().stacks, 13);
    // Both mark and write_i32 consume a scalar access.
    assert_eq!(budget.queries, Budget::default().queries - 2);
    assert_eq!(budget.commands, Budget::default().commands - 1);
    // Reusing the same VM must not leak the previous world's marks.
    vm.call(0, CONTROL, &mut bank, &mut Budget::default()).unwrap();
    assert_eq!(bank, [0]);
    assert!(matches!(vm.call(0, HIT, &mut bank, &mut Budget::default()), Err(Fault::Invalid(_))));
    for bad in [
        format!("{order} {order}"),
        order.replace("const 13", "const 0"),
        order.replace("const 60", "const 65536"),
        order.replace("const -1", "const 32"),
        get.replace("const 7", "const 8"),
        get.replace("const 4", "const 9"),
    ] {
        let vm = compile(&guest(imports, &format!("{get} {bad}"), "")).unwrap();
        bank[0] = 42;
        assert!(matches!(vm.call(0, CONTROL, &mut bank, &mut Budget::default()), Err(Fault::Invalid(_))));
        assert_eq!(bank, [42]);
    }
}

#[test]
fn bound_reservation_requires_an_active_cast() {
    let imports = r#"(import "mvs_v1" "direct_cast" (func $reserve (param i32 i32 i32 f32 f32 i32)))"#;
    let order = "(call $reserve (i32.const 0) (i32.const 0) (i32.const 1) (f32.const 0) (f32.const 0) (i32.const 1))";
    let vm = compile(&guest(imports, order, "")).unwrap();
    let mut slots = [crate::Helper::default()];
    assert!(matches!(vm.with_helpers(0, CONTROL, &mut [], &mut Budget::default(), &mut slots), Err(Fault::Invalid(_))));
    assert!(slots[0].order.is_none());
    assert!(!vm.reads_marks());
}

#[test]
fn remote_orders_are_bounded_and_control_only() {
    let imports = r#"(import "mvs_v1" "direct_from" (func $cast (param i32 i32 i32 f32 f32 i32 i32 i32)))"#;
    let order =
        "i32.const 0 i32.const 4 i32.const 2 f32.const 0 f32.const 0 i32.const 1 i32.const 1 i32.const 7 call $cast";
    let vm = compile(&guest(imports, order, order)).unwrap();
    let mut slots = [crate::Helper::default(); 2];
    let mut budget = Budget::default();
    vm.with_helpers(0, CONTROL, &mut [], &mut budget, &mut slots).unwrap();
    assert_eq!(slots[0].proxy, Some((1, 7)));
    assert_eq!(slots[0].origin, None);
    assert_eq!(budget.commands, Budget::default().commands - 1);
    assert!(matches!(vm.call(0, HIT, &mut [], &mut budget), Err(Fault::Invalid(_))));
    for bad in [
        order.replace("1 i32.const 7", "0 i32.const 7"),
        order.replace("const 2", "const 0"),
        format!("{order} {order}"),
    ] {
        let vm = compile(&guest(imports, &bad, "")).unwrap();
        let mut slots = [crate::Helper::default(); 2];
        assert!(matches!(vm.with_helpers(0, CONTROL, &mut [], &mut budget, &mut slots), Err(Fault::Invalid(_))));
        assert!(slots[0].proxy.is_none() && slots[0].order.is_none());
    }
}

#[test]
fn puppet_orders_are_bounded_and_transactional() {
    let imports = r#"
        (import "mvs_v1" "body" (func $get (param i32 i32) (result f32)))
        (import "mvs_v1" "puppet" (func $send (param i32 i32 i32 f32 f32 i32 f32 f32 i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))"#;
    let write = "(call $write (i32.const 0) (i32.trunc_f32_s (call $get (i32.const 1) (i32.const 12))))";
    let spawn = "(call $send (i32.const 1) (i32.const 5) (i32.const 1) (f32.const 40) (f32.const 0) (i32.const 90) (f32.const -1) (f32.const 0) (i32.const 3))";
    let code = compile(&guest(imports, &format!("{write} {spawn}"), spawn)).unwrap();
    assert!(code.reads_bodies());
    let mut view = View::default();
    view.bodies[1][12] = 5.;
    let mut words = [0];
    let mut budget = Budget::default();
    let commands = code.with_view(0, CONTROL, &mut words, &mut budget, &mut [], (None, view)).unwrap();
    assert_eq!(words, [5]);
    assert_eq!(commands.bodies[1].unwrap().buttons, 3);
    assert_eq!(budget.commands, Budget::default().commands - 1);
    assert_eq!(budget.queries, Budget::default().queries - 2);
    assert!(matches!(code.call(0, HIT, &mut words, &mut budget), Err(Fault::Invalid(_))));
    for bad in [
        format!("{spawn} {spawn}"),
        spawn.replace("const 90", "const 0"),
        spawn.replace("const 40", "const nan"),
        spawn.replace("const -1", "const 1.01"),
        spawn.replace("const 3", "const 16"),
        spawn.replace("const 1) (i32.const 5", "const 2) (i32.const 5"),
        write.replace("const 12", "const 14"),
    ] {
        let vm = compile(&guest(imports, &format!("{write} {bad}"), "")).unwrap();
        assert!(matches!(vm.call(0, CONTROL, &mut words, &mut Budget::default()), Err(Fault::Invalid(_))));
        assert_eq!(words, [5]);
    }
}

#[test]
fn portal_orders_are_bounded_and_transactional() {
    let imports = r#"
        (import "mvs_v1" "portal" (func $get (param i32) (result f32)))
        (import "mvs_v1" "gate" (func $send (param i32 i32 f32 f32 f32 f32 f32 i32 i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))"#;
    let write = "(call $write (i32.const 0) (i32.trunc_f32_s (call $get (i32.const 7))))";
    let spawn = "(call $send (i32.const 0) (i32.const 1) (f32.const 40) (f32.const 0) (f32.const 150) (f32.const 0) (f32.const 12) (i32.const 90) (i32.const 3))";
    let code = compile(&guest(imports, &format!("{write} {spawn}"), spawn)).unwrap();
    let mut view = View::default();
    view.portal[7] = 5.;
    let mut words = [0];
    let mut budget = Budget::default();
    let commands = code.with_view(0, CONTROL, &mut words, &mut budget, &mut [], (None, view)).unwrap();
    assert_eq!(words, [5]);
    assert_eq!(commands.portal.unwrap().b, [150., 0.]);
    assert_eq!(budget.commands, Budget::default().commands - 1);
    assert_eq!(budget.queries, Budget::default().queries - 2);
    assert!(matches!(code.call(0, HIT, &mut words, &mut budget), Err(Fault::Invalid(_))));
    for bad in [
        format!("{spawn} {spawn}"),
        spawn.replace("const 90", "const 65536"),
        spawn.replace("const 40", "const nan"),
        spawn.replace("const 12", "const 0"),
        spawn.replace("const 3", "const 8"),
        spawn.replace("const 3", "const 16"),
        write.replace("const 7", "const 8"),
    ] {
        let vm = compile(&guest(imports, &format!("{write} {bad}"), "")).unwrap();
        assert!(matches!(vm.call(0, CONTROL, &mut words, &mut Budget::default()), Err(Fault::Invalid(_))));
        assert_eq!(words, [5]);
    }
}

#[test]
fn selective_time_calls_are_checked_and_atomic() {
    let imports = r#"
        (import "mvs_v1" "clock" (func $clock (param i32 i32 i32 i32)))
        (import "mvs_v1" "clock_info" (func $info (param i32) (result i32)))
        (import "mvs_v1" "history" (func $get (param i32 i32) (result f32)))
        (import "mvs_v1" "rewind" (func $back (param i32 i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))"#;
    let clock = "(call $clock (i32.const 5) (i32.const 2) (i32.const 32768) (i32.const 600))";
    let back = "(call $back (i32.const 180) (i32.const 3))";
    let read = "(call $write (i32.const 0) (i32.add (call $info (i32.const 3)) (i32.trunc_f32_s (call $get (i32.const 1) (i32.const 4)))))";
    let view = View { clock: [5, 2, 0, 38], history: vec![[1.; 5]], ..Default::default() };
    let vm = compile(&guest(imports, &format!("{read} {clock} {back}"), clock)).unwrap();
    assert!(vm.needs_history() && vm.reads_history());
    let mut words = [0];
    let mut budget = Budget::default();
    let cmd = vm.with_view(0, CONTROL, &mut words, &mut budget, &mut [], (None, view)).unwrap();
    assert_eq!(words, [39]);
    assert_eq!(cmd.clock.unwrap().rate, 32768);
    assert_eq!(cmd.rewind.unwrap().flags, 3);
    assert_eq!(budget.commands, Budget::default().commands - 2);
    for bad in [
        format!("{clock} {clock}"),
        format!("{back} {back}"),
        clock.replace("32768", "65537"),
        clock.replace("600", "601"),
        clock.replace("const 5", "const -1"),
        back.replace("180", "0"),
        back.replace("180", "181"),
        back.replace("const 3", "const 4"),
        read.replace("const 4", "const 5"),
        read.replace("const 3", "const 4"),
    ] {
        let vm = compile(&guest(imports, &format!("{read} {bad}"), back)).unwrap();
        for phase in [CONTROL, HIT] {
            assert!(matches!(vm.call(0, phase, &mut words, &mut Budget::default()), Err(Fault::Invalid(_))));
            assert_eq!(words, [39]);
        }
    }
}

#[test]
fn borrow_is_a_bounded_control_start_and_faults_discard_writes() {
    let query = r#"(import "mvs_v1" "donor" (func $get (param i32 i32) (result i32)))"#;
    let order = r#"(import "mvs_v1" "borrow_move" (func $take (param i32 i32 i32 i32)))"#;
    for import in [query, order] {
        assert!(compile(&guest(import, "", "")).unwrap().reads_borrow());
    }
    assert!(!compile(&guest("", "", "")).unwrap().reads_borrow());
    let imports = format!(
        r#"{query} {order}
        (import "mvs_v1" "start_move" (func $start (param i32)))
        (import "mvs_v1" "branch_move" (func $branch (param i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))"#
    );
    let read = "(call $write (i32.const 0) (call $get (i32.const 3) (i32.const 4)))";
    let take = "(call $take (i32.const 7) (i32.const 5) (i32.const 4) (i32.const 511))";
    let vm = compile(&guest(&imports, &format!("{read} {take}"), take)).unwrap();
    let mut view = View::default();
    view.donors[3][3] = 2;
    let mut words = [0];
    let mut budget = Budget::default();
    let cmd = vm.with_view(0, CONTROL, &mut words, &mut budget, &mut [], (None, view)).unwrap();
    assert_eq!(words, [2]);
    assert_eq!(cmd.borrow, Some(crate::BorrowOrder { id: 7, stock: 5, slot: 4, fallback: 511 }));
    assert!(cmd.start.is_none());
    assert_eq!(budget.commands, Budget::default().commands - 1);
    assert_eq!(budget.queries, Budget::default().queries - 2);
    assert!(matches!(vm.call(0, HIT, &mut words, &mut budget), Err(Fault::Invalid(_))));
    let absent = "(call $take (i32.const -1) (i32.const -1) (i32.const 1) (i32.const 0))";
    let vm = compile(&guest(order, absent, "")).unwrap();
    assert_eq!(vm.call(0, CONTROL, &mut words, &mut budget).unwrap().borrow.unwrap().id, -1);
    for bad in [
        format!("{take} {take}"),
        format!("{take} (call $start (i32.const 0))"),
        format!("(call $start (i32.const 0)) {take}"),
        format!("{take} (call $branch (i32.const 0))"),
        format!("(call $branch (i32.const 0)) {take}"),
        take.replace("const 7", "const -2"),
        take.replace("const 5)", "const -2)"),
        take.replace("const 4", "const 5"),
        take.replace("const 4", "const 0"),
        take.replace("511", "512"),
        take.replace("511", "-1"),
        read.replace("const 3", "const 4"),
        read.replace("const 4", "const 0"),
        read.replace("const 4", "const 5"),
    ] {
        let vm = compile(&guest(&imports, &format!("{read} {bad}"), "")).unwrap();
        assert!(matches!(vm.call(0, CONTROL, &mut words, &mut Budget::default()), Err(Fault::Invalid(_))), "{bad}");
        assert_eq!(words, [2]);
    }
}

/// The shared code calls out where this CPU's own has an instruction. Both must give the same words and use the same
/// fuel.
#[test]
fn shared_code_gives_the_words_of_this_cpus_own() {
    let a = "(f32.reinterpret_i32 (call $read (i32.const 0)))";
    let b = "(f32.reinterpret_i32 (call $read (i32.const 1)))";
    let mut code = String::new();
    let mut put = |value: String| {
        code += &format!("(call $write (i32.const {}) {value})", 2 + code.matches("$write").count());
    };
    for op in ["floor", "ceil", "trunc", "nearest", "sqrt", "abs", "neg"] {
        put(format!("(i32.reinterpret_f32 (f32.{op} {a}))"));
    }
    for op in ["add", "sub", "mul", "div", "min", "max", "copysign"] {
        put(format!("(i32.reinterpret_f32 (f32.{op} {a} {b}))"));
    }
    put(format!("(i32.reinterpret_f32 (f32.add (f32.mul {a} {b}) {a}))"));
    for op in ["i32.trunc_sat_f32_s", "i32.trunc_sat_f32_u"] {
        put(format!("({op} {a})"));
    }
    for op in ["clz", "ctz", "popcnt"] {
        put(format!("(i32.{op} (call $read (i32.const 0)))"));
    }
    for op in ["shl", "shr_s", "shr_u", "rotl"] {
        put(format!("(i32.{op} (call $read (i32.const 0)) (call $read (i32.const 1)))"));
    }
    let imports = r#"(import "mvs_v1" "read_i32" (func $read (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))"#;
    let bytes = guest(imports, &code, "");
    let (shared, own) =
        (compile(&bytes).unwrap(), crate::runtime::compile_with(&bytes, wasmtime::Config::new()).unwrap());
    let values = [
        0,
        0x8000_0000u32,
        1,
        0x007f_ffff,
        0x3f00_0000,
        0x3fc0_0000,
        0xc020_0000,
        0x3eaa_aaab,
        0x4b7f_ffff,
        0x4f00_0000,
        0xcf00_0001,
        0x7f7f_ffff,
        0x7f80_0000,
        0xff80_0000,
        0x7fc0_0000,
        0xffc0_1234,
        0x7f80_0001,
    ];
    for (a, b) in values.iter().flat_map(|a| values.map(|b| (*a, b))) {
        let run = |vm: &dyn crate::Program| {
            let (mut words, mut budget) = ([0; 32], Budget::default());
            (words[0], words[1]) = (a.cast_signed(), b.cast_signed());
            vm.call(0, CONTROL, &mut words, &mut budget).unwrap();
            (words, budget.fuel)
        };
        assert_eq!(run(&*shared), run(&*own), "{a:#x} {b:#x}");
    }
}

/// Eight nested frames as large as the profile lets them be. The limit counts from the call, so every thread ends it on
/// the same frame with the same fuel left, and the next call runs.
#[test]
fn stack_exhaustion_is_a_local_failure_on_every_thread() {
    // Keep every return value live until the last call. Dropping the reduction lets the
    // optimizer discard the operands and the large spill area along with them. The guarded
    // branch stays dormant at runtime, so the stack limit is reached before the query limit.
    let body = format!(
        "i32.const 0 {}{}i32.reinterpret_f32 call $write",
        "call $frame ".repeat(4000),
        "f32.max ".repeat(3999)
    );
    let chain: String = (0..7)
        .map(|i| {
            let next = if i == 0 { String::new() } else { format!("call $f{}", i - 1) };
            format!(
                "(func $f{i} (call $write (i32.const 0) (i32.add (call $read (i32.const 0)) (i32.const 1)))
                {next} (if (call $read (i32.const 1)) (then {body})))"
            )
        })
        .collect();
    let imports = format!(
        r#"(import "mvs_v1" "read_i32" (func $read (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_v1" "move_frame" (func $frame (result f32))) {chain}"#
    );
    let vm = compile(&guest(&imports, &format!("call $f6 (if (call $read (i32.const 1)) (then {body}))"), "call $f0"))
        .unwrap();
    let run = || {
        let (mut words, mut budget) = ([0; 2], Budget::default());
        let fault = vm.call(0, CONTROL, &mut words, &mut budget).unwrap_err();
        vm.call(0, HIT, &mut words, &mut Budget::default()).unwrap();
        assert_eq!(words, [1, 0]);
        (fault, budget)
    };
    let here = run();
    assert_eq!(here.0, Fault::Unavailable);
    std::thread::scope(|s| {
        for size in [512 * 1024, 1024 * 1024, 8 * 1024 * 1024] {
            let there = std::thread::Builder::new().stack_size(size).spawn_scoped(s, run).unwrap();
            assert_eq!(there.join().unwrap(), here, "{size}");
        }
    });
}
