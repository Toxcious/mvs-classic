//! A guided shot detaches equipment at launch and drops a body at its
//! final position. A reflection transfers the hit, but not the equipment.
use super::{CharData, Child, Listener, Op, Rules, Target};
use crate::package::full::pilot;

pub(super) fn install(rules: &mut Rules, d: &CharData) {
    rules.pilot.insert(1, pilot::project(d));
    let role = Some(1);
    rules.events.push(Listener { role, kind: 1, choices: vec![vec![Op::SetEquipment { attached: false }]] });
    let drop = Op::Spawn { child: Child::project_drop("@body:11"), target: Target::Event };
    rules.events.push(Listener { role, kind: 9, choices: vec![vec![drop]] });
}

pub(super) const GUEST: &str = r#"
    local.get $role i32.const 1 i32.eq
    if
        i32.const 0 call $act
        return
    end
"#;
