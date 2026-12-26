//! Test-only guest. Indices below address this local fixture's checked responses.
//! The guest has exactly the same host interface as any authored package.
mod aim_rules;
mod flight_rules;
mod pilot_rules;
mod relay_rules;
mod supply_rules;
mod volley_rules;
use super::{Listener, Op, Rules, Target, child::Child, steering};
use mvs_data::CharData;

pub(in crate::package::full) fn reference(d: &CharData) -> Rules {
    let mut rules = Rules::default();
    for role in [6, 10, 11, 13] {
        rules.events.push(Listener { role: Some(role), kind: 1, choices: Vec::new() });
    }
    supply_rules::install(&mut rules, d);
    aim_rules::install(&mut rules, d);
    relay_rules::install(&mut rules, d);
    pilot_rules::install(&mut rules, d);
    volley_rules::install(&mut rules, d);
    flight_rules::install(&mut rules, d);
    rules
}

pub fn companion_header() -> String {
    r#"format=2
id="mod.test.companion"
name="Companion"
version=1
simulation=1
[script]
abi=1
reset="stock"
words=["ticks","callbacks"]
"#
    .into()
}

pub fn companion_guest() -> Vec<u8> {
    wat::parse_str(
        r#"(module
        (@custom "mvs.names" "words=ticks,callbacks,\0a")
        (import "mvs_v1" "read_i32" (func $read (param i32)(result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_v1" "actor" (func $field (param i32)(result i32)))
        (import "mvs_v1" "act" (func $act (param i32)))
        (memory (export "memory") 1 1)
        (func $bump (param $i i32)
           local.get $i local.get $i call $read i32.const 1 i32.add call $write)
        (func (export "before_control") i32.const 0 call $bump)
        (func (export "hit_given") (param f32))
        (func (export "on_actor") (param $event i32) (param $role i32) (param i32 i32)
           i32.const 1 call $bump
           _SUPPLY_
           _AIM_
           _RELAY_
           _PILOT_
           _VOLLEY_
           _FLIGHT_
           ))"#
        .replace("_SUPPLY_", supply_rules::GUEST)
        .replace("_AIM_", aim_rules::GUEST)
        .replace("_RELAY_", relay_rules::GUEST)
        .replace("_PILOT_", pilot_rules::GUEST)
        .replace("_VOLLEY_", volley_rules::GUEST)
        .replace("_FLIGHT_", flight_rules::GUEST),
    )
    .expect("companion test module")
}
