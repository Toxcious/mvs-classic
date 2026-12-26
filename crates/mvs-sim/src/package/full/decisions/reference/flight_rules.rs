//! The local parity guest selects the blast strength, bounce limit response
//! and the perk's split. These bindings are absent from ordinary packages.
use super::{CharData, Listener, Op, Rules};
use crate::{package::full::flight, registry::props::flag};

pub(super) fn install(rules: &mut Rules, d: &CharData) {
    let commands = flight::reference(d);
    let cmd = |name: &str| Op::Flight { flight: commands.iter().find(|(k, _)| *k == name).unwrap().1 };
    // Each victim's damage can synchronously broadcast HitAnything on
    // this shot. Only the outer response may destroy it after the last hit.
    let mark = || Op::Word { index: 1, value: 1 };
    let blast = |index| Op::Blast { index, ignore: true };
    let rows = d.fighter.actors.as_ref().unwrap();
    let child = &rows["CantSplitDynamite_SpawnedActor_C"].p;
    rules.fuse.insert(7, flight::Fuse::project(&rows["Dynamite_SpawnedActor_C"].p));
    rules.fuse.insert(8, flight::Fuse::project(child));
    for role in [7, 8] {
        let mut listen = |kind, choices| rules.events.push(Listener { role: Some(role), kind, choices });
        let arm = if role == 7 { "Arm" } else { "ArmChild" };
        listen(1, vec![vec![cmd(arm)], vec![cmd(arm), cmd("LockAim")]]);
        listen(2, vec![vec![cmd("TickFlight")]]);
        let reflect = if role == 7 {
            // A child can kill the parent synchronously. Suppress the
            // parent's terminal blast only after the last launch returns.
            vec![vec![cmd("Reflected")], vec![Op::Fan, Op::Word { index: 0, value: 1 }, cmd("StopAndDestroy")]]
        } else {
            let mut perk = vec![];
            if !flag(child, "AlwaysShowVisibles") {
                perk.push(cmd("MuteCollision"));
            }
            perk.extend([cmd("LifeOnce"), cmd("Reflected")]);
            vec![vec![cmd("LifeOnce"), cmd("Reflected")], perk]
        };
        listen(4, reflect);
        listen(5, vec![vec![cmd("Block")]]);
        listen(6, (0..3).map(|i| vec![mark(), blast(i), Op::Destroy]).collect());
        let mut bounce: Vec<_> = (0..3).map(|i| vec![cmd("CountBounce"), mark(), blast(i), cmd("EndBounce")]).collect();
        bounce.push(vec![cmd("CountBounce")]);
        listen(8, bounce);
        listen(9, (0..3).map(|i| vec![mark(), blast(i)]).collect());
    }
}

pub(super) const GUEST: &str = r#"
    local.get $role i32.const 7 i32.eq
    local.get $role i32.const 8 i32.eq i32.or
    if
        local.get $event i32.const 1 i32.eq
        if i32.const 7 call $field call $act return end
        local.get $event i32.const 2 i32.eq
        local.get $event i32.const 5 i32.eq i32.or
        if i32.const 0 call $act return end
        local.get $event i32.const 4 i32.eq
        if
            local.get $role i32.const 7 i32.eq
            if
                i32.const 7 call $field
                i32.const 29 call $field i32.eqz i32.and
                i32.const 30 call $field i32.eqz i32.and
                call $act
            else
                i32.const 7 call $field call $act
            end
            return
        end
        i32.const 13 call $field if return end
        local.get $event i32.const 8 i32.eq
        if
            i32.const 26 call $field i32.eqz if return end
            i32.const 27 call $field i32.const 1 i32.gt_s
            if i32.const 3 call $act return end
        end
        local.get $event i32.const 9 i32.eq
        i32.const 12 call $field i32.and if return end
        ;; Hit, last bounce and expiry all choose the same damage row.
        i32.const 28 call $field
        if
            i32.const 2
            local.get $role i32.const 8 i32.eq
            i32.const 29 call $field i32.or
            i32.const 30 call $field i32.or i32.sub call $act
        else
            i32.const 0 call $act
        end
        return
    end
"#;

#[test]
fn nested_hit_cannot_destroy_the_shot_mid_blast() {
    use mvs_script::{Budget, Phase, View};
    let vm = mvs_script::compile(&super::companion_guest()).unwrap();
    let choose = |role, kind, marked| {
        let phase = Phase::Actor { kind, role, slot: 0, generation: 1 };
        let mut fields = [0; 32];
        fields[13] = marked;
        fields[26] = 1;
        fields[27] = 1;
        fields[28] = 1;
        let view = View { actor: Some(fields), ..Default::default() };
        vm.with_view(0, phase, &mut [0; 2], &mut Budget::default(), &mut [], (None, view)).unwrap().act
    };
    for (role, row) in [(7, 2), (8, 1)] {
        for kind in [6, 8, 9] {
            assert_eq!(choose(role, kind, 0), Some(row));
            assert_eq!(choose(role, kind, 1), None);
        }
    }
}
