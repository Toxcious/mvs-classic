//! Carry a Lab Tools setup across a change of the regular Lab players.
use crate::lab_setup::lab_slots;
use mvs_sim::sandbox::{Command, MAX_TARGETS, Setting, Target};
use mvs_ui::menu::training_config::LabConfig;

/// Individual targets count occupied Lab slots first, then extra bots in spawn order.
/// A vacant slot has no successor even if another player took its old index.
pub(super) fn target(t: Target, old: &[usize], new: &[usize]) -> Option<Target> {
    let Target::One(i) = t else { return Some(t) };
    let next = if let Some(slot) = old.get(i) {
        new.iter().position(|s| s == slot)?
    } else {
        new.len().checked_add(i - old.len())?
    };
    (next < MAX_TARGETS).then_some(Target::One(next))
}

fn base_slot(t: Target, slots: &[usize]) -> Option<usize> {
    match t {
        Target::One(i) => slots.get(i).copied(),
        Target::Me => slots.first().copied(),
        _ => None,
    }
}

/// A portable setup creates every extra bot before the first edit aimed at one.
/// Ability and power numbers only mean something on the fighter that saved them.
/// A named perk may be a signature. "All compatible" resolves on the new fighter.
pub(super) fn commands(cmds: &mut Vec<Command>, old: &[usize], new: &[usize], changed: &[usize]) -> bool {
    use Command::*;
    let replaced = |t| base_slot(t, old).is_some_and(|s| changed.contains(&s));
    let remap = |t: &mut Target| {
        let Some(next) = target(*t, old, new) else { return false };
        *t = next;
        true
    };
    // Portable setups emit one Spawn per extra bot, in target order. Regular
    // seats take priority when a join would push the tail past capacity.
    let mut occupied = new.len();
    cmds.retain_mut(|cmd| match cmd {
        Spawn(s) if matches!(s.kind, mvs_sim::sandbox::SpawnKind::Bot(_)) => {
            occupied += 1;
            occupied <= MAX_TARGETS && remap(&mut s.owner)
        }
        Power(t, ..) | Ability { target: t, .. } | Refill { target: t, slot: Some(_), .. } => !replaced(*t) && remap(t),
        Perk(t, perk) => (perk.key == "all" || !replaced(*t)) && remap(t),
        Set(t, _)
        | Restore(t)
        | Remove(t)
        | Launch { target: t, .. }
        | Refill { target: t, slot: None, .. }
        | Effect(t, _)
        | Behavior(t, _)
        | WheelDamage { target: t, .. }
        | Damage(t, _)
        | Turn(t)
        | ToSpawn(t) => remap(t),
        // If the original Underdog left, use the normal choice among the remaining players.
        UnderdogDraw(t, key) => {
            if !remap(t) {
                *cmd = Spin(std::mem::take(key));
            }
            true
        }
        Spawn(s) | Stream(s, ..) => remap(&mut s.owner),
        World(_) | Defense(_) | Wheel(_) | Build(_) | Clear { .. } | Mutator(..) | Spin(_) | Reset => true,
    });
    occupied > MAX_TARGETS
}

/// Run after remapping. The new Lab choices win over values saved by Lab Tools.
/// A group damage lock can stay because it captures each new fighter's own value.
pub(super) fn overrides(cmds: &mut Vec<Command>, old: &LabConfig, new: &LabConfig) {
    let slots = lab_slots(new);
    cmds.retain(|cmd| {
        let (t, behavior) = match cmd {
            Command::Behavior(t, _) => (*t, true),
            Command::Damage(t, _)
            | Command::WheelDamage { target: t, .. }
            | Command::Set(t, Setting::LockDamage(true)) => (*t, false),
            _ => return true,
        };
        let Some(slot) = base_slot(t, &slots) else { return true };
        let (Some(a), Some(b)) = (old.players.get(slot), new.players.get(slot)) else { return false };
        if behavior { a.bot_difficulty == b.bot_difficulty } else { a.starting_damage == b.starting_damage }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use Target::{All, Me, One};
    use mvs_sim::sandbox::{Behavior, Perk, Spawn, SpawnKind};
    use mvs_ui::menu::training_config::LabPlayerConfig;

    #[test]
    fn a_vacant_slot_does_not_redirect_a_projectile_to_the_new_occupant() {
        let old = [0, 1, 3];
        let new = [0, 2, 3];
        let shot = Spawn { kind: SpawnKind::Projectile("Arrow".into()), owner: One(1), ..Spawn::default() };
        let extra = Command::Spawn(Spawn::default());
        let mut cmds = vec![
            extra.clone(),
            Command::Damage(One(1), 50.),
            Command::Spawn(shot.clone()),
            Command::Stream(shot, 30, 2),
            Command::Turn(One(2)),
        ];
        commands(&mut cmds, &old, &new, &[]);
        assert_eq!(cmds, [extra, Command::Turn(One(2))]);
        assert_eq!(target(One(1), &old, &new), None);
    }

    #[test]
    fn joining_a_full_lab_keeps_the_room_and_all_bots_that_still_fit() {
        let bot = Command::Spawn(Spawn { kind: SpawnKind::Bot("shaggy".into()), ..Spawn::default() });
        let mut cmds = vec![bot; MAX_TARGETS - 2];
        let last = One(MAX_TARGETS - 1);
        let room = Command::Build(Vec::new());
        cmds.extend([
            Command::Turn(One(MAX_TARGETS - 2)),
            Command::Turn(last),
            Command::Stream(Spawn { owner: last, ..Spawn::default() }, 60, 0),
            room.clone(),
        ]);
        assert!(commands(&mut cmds, &[0, 1], &[0, 1, 2], &[]));
        assert_eq!(cmds.len(), MAX_TARGETS - 3 + 2);
        assert_eq!(&cmds[MAX_TARGETS - 3..], &[Command::Turn(last), room]);
        assert_eq!(target(last, &[0, 1], &[0, 1, 2]), None);
    }

    #[test]
    fn a_join_moves_the_stream_owner_and_fighter_edits() {
        let old = [0, 3];
        let new = [0, 1, 3];
        let stream = |owner| Command::Stream(Spawn { owner, ..Spawn::default() }, 60, 0);
        let mut cmds = vec![stream(One(3)), Command::Turn(One(1)), Command::ToSpawn(One(2))];
        let original = cmds.clone();
        commands(&mut cmds, &old, &new, &[]);
        assert_eq!(cmds, [stream(One(4)), Command::Turn(One(2)), Command::ToSpawn(One(3))]);
        commands(&mut cmds, &new, &old, &[]);
        assert_eq!(cmds, original);
        assert_eq!(target(One(usize::MAX), &old, &new), None);

        let key = "Chaos_FreshStart#Chaos_Underdog";
        let draw = |i| Command::UnderdogDraw(One(i), key.into());
        let mut draws = vec![draw(1)];
        commands(&mut draws, &old, &new, &[]);
        assert_eq!(draws, [draw(2)]);
        // Remove the new player. A draw they held must choose again while
        // the fighter in slot 3 returns to their earlier index.
        draws.push(draw(1));
        commands(&mut draws, &new, &old, &[]);
        assert_eq!(draws, [draw(1), Command::Spin(key.into())]);
    }

    #[test]
    fn a_replacement_keeps_generic_settings_and_leaves_the_extra_bots_kit_alone() {
        let perk = |key: &str| Perk { key: key.into(), copies: 1, remove: false };
        let mut cmds = vec![
            Command::Set(All, Setting::Size(2.)),
            Command::Set(One(1), Setting::Cooldown(0.)),
            Command::Power(One(1), 0, true),
            Command::Ability { target: One(1), slot: 1, scale: 0., seconds: None, lock: true },
            Command::Refill { target: One(1), slot: Some(0), empty: false },
            Command::Perk(One(1), perk("signature")),
            Command::Perk(One(1), perk("all")),
            Command::Power(One(2), 0, true),
        ];
        commands(&mut cmds, &[0, 2], &[0, 1, 2], &[2]);
        assert_eq!(
            cmds,
            [
                Command::Set(All, Setting::Size(2.)),
                Command::Set(One(2), Setting::Cooldown(0.)),
                Command::Perk(One(2), perk("all")),
                Command::Power(One(3), 0, true),
            ]
        );
    }

    #[test]
    fn only_edited_lab_fields_win_over_remapped_overrides() {
        let player = |id: &str| LabPlayerConfig { account_id: id.into(), ..Default::default() };
        let old = LabConfig { players: vec![player("local"), player(""), player("bot")], ..Default::default() };
        let mut new = old.clone();
        new.players[0].starting_damage = 45.;
        new.players[1] = player("joined");
        new.players[2].bot_difficulty = 3;
        let mut cmds = vec![
            Command::Set(All, Setting::LockDamage(true)),
            Command::Set(One(0), Setting::LockDamage(true)),
            Command::Damage(Me, 20.),
            Command::Behavior(One(1), Behavior::Idle),
            Command::Damage(One(1), 70.),
            Command::Behavior(One(2), Behavior::Idle),
        ];
        commands(&mut cmds, &lab_slots(&old), &lab_slots(&new), &[]);
        overrides(&mut cmds, &old, &new);
        assert_eq!(
            cmds,
            [
                Command::Set(All, Setting::LockDamage(true)),
                Command::Damage(One(2), 70.),
                Command::Behavior(One(3), Behavior::Idle),
            ]
        );
    }
}
