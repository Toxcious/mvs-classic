//! Use the imported default fighter's ordinary ground and air dodge rules.
//! The package keeps its own body, attacks, guest indices and presentation.
use mvs_data::{
    CharData, Value,
    fighter::{AttackEntry, Branch, BranchGroup},
};

const FORWARD: &str = "@evade.ground";
const SPOT: &str = "@evade.spot";

const CANCELS: &str = "@evade.spot.cancels";

/// Copy only explicit ground entries, including their ordinary eligibility checks.
/// Borrowed moves are script-only and never enter this group.
pub(super) fn add_cancel(d: &mut CharData, entry: &AttackEntry, both_sides: bool) {
    let group = d
        .fighter
        .branch_groups
        .entry(CANCELS.into())
        .or_insert_with(|| BranchGroup { branch_groups: None, branches: Some(Vec::new()) });
    let rows = group.branches.as_mut().expect("local dodge branches");
    let button = if entry.required_button_input == 0 { "HeavyAttack" } else { "SpecialAttack" };
    let dir = super::moves::DIRECTIONS[usize::try_from(entry.required_direction_input).expect("validated direction")];
    for direction in [Some(dir), both_sides.then_some("Back")].into_iter().flatten() {
        let mut conditions = entry.conditions.clone();
        conditions.push(Some("PlayerOnGroundCondition_C".into()));
        rows.push(Branch {
            attack: entry.attack_montage.clone(),
            button: format!("EActionButton::AB_{button}"),
            direction: format!("EActionDirection::AD_{direction}"),
            conditions,
            priority: 1,
            ability_slot: entry.ability_slot,
            allow_pre_attack_rotation: entry.allow_pre_attack_rotation,
            display_name: None,
            unique_id: format!("{CANCELS}.{}", rows.len()),
        });
    }
}

/// The optional rig clip for a package dodge. Directional air evades
/// share one clip, including a downward dodge through a platform.
pub fn dodge_clip(montage: &str) -> Option<&'static str> {
    match montage {
        FORWARD => Some("dodge.ground"),
        SPOT => Some("dodge.spot"),
        name if name.starts_with("@evade.air.") => Some("dodge.air"),
        _ => None,
    }
}

pub(super) fn install(target: &mut CharData, source: &CharData, spot_frames: Option<u8>) -> Result<(), String> {
    let nav = &source.def.nav;
    let forward = nav.fwd_evade.as_deref().ok_or("missing forward dodge")?;
    let spot = nav.spot_dodge.as_deref().ok_or("missing spot dodge")?;
    let mut air = nav.evades.clone().filter(|rows| !rows.is_empty()).ok_or("missing air dodges")?;

    let mut add = |from: &str, name: &str| -> Result<(), String> {
        let mut montage = source.fighter.montages.get(from).ok_or_else(|| format!("missing dodge {from}"))?.clone();
        montage.name = name.into();
        // Keep notify times and the original blend. Only the tail before
        // blend-out changes, including when a second dodge becomes legal.
        if let Some(frames) = spot_frames.filter(|_| name == SPOT) {
            montage.length = f64::from(f32::from(frames) / 60.);
            for segment in montage.slots.iter_mut().flat_map(|slot| &mut slot.segments) {
                segment.a1 = montage.length;
            }
        }
        // PackageBody is constant across the whole clip. Keep the donor's
        // slot and blend without sampling any of its collision data.
        for slot in &mut montage.slots {
            for segment in &mut slot.segments {
                segment.anim = "PackageBody".into();
            }
        }
        montage.skin_slot_notifies.clear();
        montage.notifies.retain(|n| {
            matches!(
                n.cls.as_str(),
                "AnimNotify_AerialAttack_C"
                    | "AnimNotify_BlockFastFall_C"
                    | "AnimNotify_BranchWindow_C"
                    | "AnimNotify_CrouchStopAnim_C"
                    | "AnimNotify_EvadeMoveCommand_C"
                    | "AnimNotify_LaunchSelf_C"
                    | "AnimNotify_MovementStopAnim_C"
                    | "AnimNotify_SetGravity_C"
                    | "AnimNotify_SetRotationRightStick_C"
                    | "AnimNotify_isAttackingFlag_C"
            )
        });
        for n in &mut montage.notifies {
            if n.cls != "AnimNotify_BranchWindow_C" {
                continue;
            }
            // Retain jump and dodge cancels, never the default fighter's
            // attack list. The down-forward air dodge rolls on landing.
            n.p.shift_remove("BranchGroups");
            if name == SPOT && target.fighter.branch_groups.contains_key(CANCELS) {
                n.p.insert("BranchGroups".into(), Value::Arr(vec![Value::Str(CANCELS.into())]));
            }
            if let Some(Value::Arr(rows)) = n.p.get_mut("Branches") {
                rows.retain_mut(|row| {
                    let Value::Obj(fields) = row else { return false };
                    let Some(Value::Str(attack)) = fields.get_mut("Attack") else { return false };
                    if attack != forward {
                        return false;
                    }
                    *attack = FORWARD.into();
                    true
                });
            }
        }
        target.fighter.montages.insert(name.into(), montage);
        Ok(())
    };
    add(forward, FORWARD)?;
    add(spot, SPOT)?;
    // The native drop-through path also reads the downward air rows.
    for row in &mut air {
        let name = format!("@evade.air.{}", row.required_direction_input);
        add(&row.attack_montage, &name)?;
        row.attack_montage = name;
    }
    target.def.nav.fwd_evade = Some(FORWARD.into());
    target.def.nav.spot_dodge = Some(SPOT.into());
    target.def.nav.evades = Some(air);
    Ok(())
}
