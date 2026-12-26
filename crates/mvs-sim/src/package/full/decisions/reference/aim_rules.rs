//! Developer-only directional and target aimer bindings. The authored montage
//! notify still selects the activation frame. A hitstun check suppresses both
//! the release and the destroy response, as in the two activation graphs.

use super::{CharData, Child, Listener, Op, Rules, Target, steering};
use crate::{fighter::common::latent_frames, math::to_int32, registry::props::num_in};
use steering::Steering;

pub(super) fn install(rules: &mut Rules, d: &CharData) {
    let mut listen = |role, kind, ops| rules.events.push(Listener { role: Some(role), kind, choices: vec![ops] });
    let commands = steering::reference(d);
    let command = |name: &str, target| Op::Steer {
        steering: commands.iter().find(|(k, _)| *k == name).unwrap().1.clone(),
        target,
    };
    let retire = |montages: [&str; 2], include_blend_out| Op::Steer {
        steering: Steering::Retire {
            at_age: u16::try_from(to_int32(latent_frames(0.1))).unwrap(),
            unless: montages.into_iter().map(str::to_owned).collect(),
            include_blend_out,
        },
        target: Target::Event,
    };
    let release = |child| vec![Op::Spawn { child, target: Target::Event }, Op::Destroy];

    listen(12, 1, vec![command("AimReset", Target::Event)]);
    listen(
        12,
        2,
        vec![
            command("Aim", Target::Event),
            retire(["Tom_and_Jerry_SlingShot_Montage", "Tom_and_Jerry_SlingShot_Air_Montage"], false),
        ],
    );
    listen(12, 3, release(Child::project("@body:10", 3500.)));

    // Capture once, including absence. Losing this actor falls back to the
    // forward point, even when a new one appears before the release.
    let p = &d.fighter.actors.as_ref().unwrap()["TomAndJerry_NoJerry_SlingShot_Aim_C"].p;
    let point = [-num_in(p, "ServerLocation", "Y").unwrap_or(0.), num_in(p, "ServerLocation", "Z").unwrap_or(0.)];
    listen(
        9,
        1,
        vec![Op::Steer {
            steering: Steering::Capture { slot: 0, point: Some(point) },
            target: Target::Latest((1 << 10) | (1 << 11)),
        }],
    );
    listen(
        9,
        2,
        vec![
            command("Target", Target::Saved(0)),
            retire(["Tom_and_Jerry_NoJerry_SlingShot_Montage", "Tom_and_Jerry_NoJerry_SlingShot_Air_Montage"], true),
        ],
    );
    listen(9, 3, release(Child::project_ball(d, "@shot:2")));
}

pub(super) const GUEST: &str = r#"
    local.get $role i32.const 12 i32.eq
    local.get $role i32.const 9 i32.eq i32.or
    if
        local.get $event i32.const 3 i32.eq
        if
            i32.const 11 call $field i32.const 256 i32.and
            if return end
        end
        i32.const 0 call $act
        return
    end
"#;
