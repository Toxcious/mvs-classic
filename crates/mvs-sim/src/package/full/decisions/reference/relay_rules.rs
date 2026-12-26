//! The guest picks the carrying and homing paths. Drop the carried body
//! before running the pulse so it participates in the same overlap query.
use super::{CharData, Listener, Op, Rules, Target, steering};
use crate::package::full::{child::Child, flight::Flight, relay};

pub(super) fn install(rules: &mut Rules, d: &CharData) {
    rules.relay.extend(relay::project(d));
    let commands = steering::reference(d);
    let steer = |name: &str, target| Op::Steer {
        steering: commands.iter().find(|(k, _)| *k == name).unwrap().1.clone(),
        target,
    };
    let mut listen = |role, kind, ops| rules.events.push(Listener { role: Some(role), kind, choices: vec![ops] });
    listen(4, 1, vec![Op::SetEquipment { attached: false }, steer("ArcReset", Target::Event)]);
    listen(4, 2, vec![steer("Arc", Target::Event)]);
    listen(5, 1, vec![steer("Home", Target::Latest((1 << 10) | (1 << 11)))]);
    for role in [4, 5] {
        listen(role, 5, vec![Op::Flight { flight: Flight::Block {} }]);
    }
    let drop = Op::Spawn { child: Child::project_drop("@body:11"), target: Target::Event };
    listen(4, 9, vec![drop, Op::Pulse]);
    listen(5, 9, vec![Op::Pulse]);
}

pub(super) const GUEST: &str = r#"
    local.get $role i32.const 4 i32.eq
    local.get $role i32.const 5 i32.eq i32.or
    if i32.const 0 call $act return end
"#;
