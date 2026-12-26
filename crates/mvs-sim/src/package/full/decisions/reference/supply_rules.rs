//! The fixture chooses attacks from ordered activation flags. A launch is
//! a separate marker decision and consumes one round at the instant of fire.
use super::{CharData, Listener, Op, Rules};
use crate::package::full::supply::{Action, Spent, Supply};

pub(super) fn install(rules: &mut Rules, d: &CharData) {
    rules.cues.extend(["Champagne", "LaunchCork_F", "LaunchCork_B"].map(String::from));
    let choice = |action| vec![Op::Supply { action }];
    for role in [10, 11] {
        rules.supply.insert(role, Supply::project(d));
        let mut listen = |kind, choices| rules.events.push(Listener { role: Some(role), kind, choices });
        listen(
            3,
            vec![
                choice(Action::Forward),
                choice(Action::Release),
                choice(Action::Toward),
                vec![Op::Play { montage: "Tom_and_Jerry_Jerry_Rocket_Montage".into() }],
            ],
        );
        listen(10, vec![choice(Action::Charge), choice(Action::Fire)]);
    }
    let mut listen =
        |kind, shot| rules.events.push(Listener { role: Some(0), kind, choices: vec![vec![Op::Spent { shot }]] });
    listen(1, Spent::Arm { slope: 0.5 });
    for kind in [6, 8] {
        listen(kind, Spent::Pop { gravity: 8., velocity: [400., 1500.], seconds: 0.35 });
    }
    listen(4, Spent::Return { scale: 1.25, seconds: 5., damage: 7., base: 1250., scaling: 10., slope: 0.5 });
}

pub(super) const GUEST: &str = r#"
    local.get $role i32.eqz
    if i32.const 0 call $act return end
    local.get $role i32.const 10 i32.eq
    local.get $role i32.const 11 i32.eq i32.or
    if
        local.get $event i32.const 3 i32.eq
        if
            i32.const 11 call $field i32.const 1 i32.and if return end
            ;; Condition 1 has priority even when there are no rounds.
            i32.const 11 call $field i32.const 2 i32.and
            if
                i32.const 18 call $field i32.const 0 i32.gt_s
                i32.const 19 call $field i32.eqz i32.and
                if i32.const 0 call $act end
                return
            end
            i32.const 11 call $field i32.const 4 i32.and
            if i32.const 3 call $act return end
            i32.const 18 call $field i32.const 0 i32.le_s if return end
            i32.const 19 call $field if return end
            i32.const 11 call $field i32.const 8 i32.and
            if i32.const 1 call $act return end
            i32.const 11 call $field i32.const 16 i32.and
            if i32.const 2 call $act end
            return
        end
        local.get $event i32.const 10 i32.eq
        if
            i32.const 3 call $field i32.eqz
            if i32.const 0 call $act return end
            i32.const 3 call $field i32.const 1 i32.eq
            i32.const 3 call $field i32.const 2 i32.eq i32.or
            if i32.const 1 call $act end
            return
        end
    end
"#;

#[test]
fn guest_obeys_activation_priority_ammo_and_launch_cues() {
    use mvs_script::{Budget, Phase, View};
    let vm = mvs_script::compile(&super::companion_guest()).unwrap();
    let choose = |kind, flags, ammo, left, cue| {
        let phase = Phase::Actor { kind, role: 10, slot: 0, generation: 1 };
        let mut fields = [0; 32];
        fields[3] = cue;
        fields[11] = flags;
        fields[18] = ammo;
        fields[19] = left;
        let view = View { actor: Some(fields), ..Default::default() };
        vm.with_view(0, phase, &mut [0; 2], &mut Budget::default(), &mut [], (None, view)).unwrap().act
    };
    assert_eq!(choose(3, 3, 1, 0, -1), None);
    assert_eq!(choose(3, 6, 0, 0, -1), None);
    assert_eq!(choose(3, 2, 1, 1, -1), None);
    assert_eq!(choose(3, 2, 1, 0, -1), Some(0));
    assert_eq!(choose(3, 4, 0, 1, -1), Some(3));
    assert_eq!(choose(3, 24, 1, 0, -1), Some(1));
    assert_eq!(choose(3, 16, 1, 0, -1), Some(2));
    assert_eq!(choose(10, 0, 1, 0, 0), Some(0));
    assert_eq!(choose(10, 0, 1, 0, 1), Some(1));
    assert_eq!(choose(10, 0, 1, 0, 2), Some(1));
    assert_eq!(choose(10, 0, 1, 0, -1), None);
}
