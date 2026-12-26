//! The guest selects the same contact response for both local shot roles.
use super::{CharData, Listener, Op, Rules, Target, steering};
use crate::package::full::volley::Volley;

pub(super) fn install(rules: &mut Rules, d: &CharData) {
    let commands = steering::reference(d);
    let command = |name: &str| commands.iter().find(|(k, _)| *k == name).unwrap().1.clone();
    for role in [2, 3] {
        rules.volley.insert(role, Volley::project(d, role, command("Return"), command("Bounce")));
        let mut listen = |kind, ops| rules.events.push(Listener { role: Some(role), kind, choices: vec![ops] });
        let home = Op::Steer { steering: command("BallHome"), target: Target::Latest((1 << 10) | (1 << 11)) };
        listen(1, vec![home, Op::Volley]);
        for kind in [6, 8, 9] {
            listen(kind, vec![Op::Volley]);
        }
    }
}

pub(super) const GUEST: &str = r#"
    local.get $role i32.const 2 i32.eq
    local.get $role i32.const 3 i32.eq i32.or
    if i32.const 0 call $act return end
"#;
