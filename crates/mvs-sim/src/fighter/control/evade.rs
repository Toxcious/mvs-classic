//! The evade: the dodge, invulnerability, the evade meter, a dodged attack and its text.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- the call surface of evade: the dodge, invulnerability and the evade meter

/// `evadeForce`: EvadeButtonPressed(Direction): Evade passes 5 (Default), Neutral Evade 4.
/// Every evade path (EvadeFromBranch, the air and ground evades, DoPreAttackRotation, Evade Server) takes Direction ==
/// 4 ? 4 : Get8WayDirection(), so only a neutral press overrides the stick, and a buffered evade keeps it (ButtonPress
/// stores it). A pawn that overrides EvadeButtonPressed and calls the parent with another Direction
/// (`CharHooks::evade_direction`: Pawn_C015 passes 5) gives the parent that one.
pub fn evade_force(w: &mut World, f: FighterId) -> Option<ForcedPress> {
    let pressed = dir_num(if w.fighter(f).controls.inp.neutral_evade { Dir::Neutral } else { Dir::Default });
    let over = w.fighter(f).hooks.char.evade_direction;
    let d = match over {
        Some(h) => h(w, f, pressed),
        None => pressed,
    };
    (d == dir_num(Dir::Neutral)).then_some(ForcedPress { dir: dir_num(Dir::Neutral) })
}

/// A direction's EActionDirection byte.
pub fn dir_num(d: Dir) -> i32 {
    i32::from(d as u8)
}

/// The direction of an EActionDirection byte (`None`: no direction of the enum).
pub fn dir_of(n: i32) -> Option<Dir> {
    Some(match n {
        0 => Dir::Up,
        1 => Dir::Down,
        2 => Dir::Fwd,
        3 => Dir::Back,
        4 => Dir::Neutral,
        5 => Dir::Default,
        6 => Dir::FwdUp,
        7 => Dir::FwdDown,
        8 => Dir::BackUp,
        9 => Dir::BackDown,
        _ => return None,
    })
}

/// `enableInvulnerability`: EnableInvulnerability / Enable Invulnerability Local (Enable,
/// IsFlashingEvadeBlink): AddInvulnerability or RemoveInvulnerability, IsFlashingEvadeBlink, DodgedSuccessfully =
/// false, then UpdateEvadeBlinkParameter.
pub fn enable_invulnerability(w: &mut World, f: FighterId, on: bool, flashing: bool) {
    let me = w.fighter_mut(f);
    let n = me.invuln.invuln_count;
    me.invuln.invuln_count = if on { n + 1 } else { (n - 1).max(0) };
    me.evade.dodged_successfully = false;
    update_evade_blink(w, f, flashing);
}

/// `updateEvadeBlink`: UpdateEvadeBlinkParameter: EvadeBlink = IsInvulnerable or
/// IsEvadeBlinkEnabled (never written) ? 1 : 0, UseEvadeSine = IsFlashingEvadeBlink ? 1 : -1, EvadeFresnel =
/// EvadeBlinkFresnelIntensity.
pub fn update_evade_blink(w: &mut World, f: FighterId, flashing: bool) {
    let on = if w.fighter(f).invuln.invuln_count > 0 { 1.0 } else { 0.0 };
    mat_scalar(w, f, crate::name!("EvadeBlink"), on);
    mat_scalar(w, f, crate::name!("UseEvadeSine"), if flashing { 1.0 } else { -1.0 });
    mat_scalar(w, f, crate::name!("EvadeFresnel"), EVADE_BLINK_FRESNEL);
}

/// `matScalar`.
pub fn mat_scalar(w: &mut World, f: FighterId, name: Name, value: Real) {
    emit(w, f, |fighter| Event::MatScalar { fighter, name, value });
}

/// `endInvulnLocal`: CancelInvuln's end (ubergraph 138135): Enable Invulnerability Local(false,
/// true), then EvadeFresnel 0.5 and UseEvadeSine 0.
pub fn end_invuln_local(w: &mut World, f: FighterId) {
    enable_invulnerability(w, f, false, true);
    mat_scalar(w, f, crate::name!("EvadeFresnel"), 0.5);
    mat_scalar(w, f, crate::name!("UseEvadeSine"), 0.0);
}

/// `cancelInvuln`: CancelInvuln(IsJump): with HasSpawnInvulnerability, a jump keeps it and
/// anything else ends it (the pending Delay still resumes here later). Otherwise, unless DodgedSuccessfully, an
/// invulnerable fighter with the EvadeInvulnerableTimer running loses the evade window.
pub fn cancel_invuln(w: &mut World, f: FighterId, is_jump: bool) {
    let me = w.fighter_mut(f);
    if me.invuln.has_spawn_invuln {
        if is_jump {
            return;
        }
        me.invuln.has_spawn_invuln = false;
        // DestroySpawnVFX
        emit(w, f, |fighter| Event::SpawnFx { fighter, on: false });
        end_invuln_local(w, f);
        return;
    }
    if me.evade.dodged_successfully || me.invuln.invuln_count <= 0 || me.evade.evade_invuln <= 0.0 {
        return;
    }
    me.evade.evade_invuln = 0.0;
    end_invuln_local(w, f);
}

/// The navigation set the fighter plays (`f.nav`).
pub fn nav_set<'a>(data: &'a GameData, w: &World, f: FighterId) -> &'a NavSet {
    let def = &char_data_in(data, w, f).def;
    match w.fighter(f).anim.nav {
        SetRef::Base => &def.nav,
        SetRef::Named(n) => def.nav_sets.get(w.names.str(n)).unwrap_or(&def.nav),
    }
}

/// An attack table entry's conditions as `condsOk` takes them (an empty slot `None`).
pub(super) fn entry_conds(w: &World, e: &AttackEntry) -> Vec<Option<Name>> {
    e.conditions.iter().map(|c| c.as_deref().map(|c| data_name(w, c))).collect()
}

/// The first entry of `list` for direction `d` whose conditions hold (`list.find`), cloned.
pub(super) fn find_entry(w: &mut World, f: FighterId, list: &[AttackEntry], d: Dir) -> Option<AttackEntry> {
    for e in list {
        if e.required_direction_input != dir_num(d) {
            continue;
        }
        let conds = entry_conds(w, e);
        if conds_ok(w, f, Some(&conds), false) {
            return Some(e.clone());
        }
    }
    None
}

/// BFGetAttack(Evades / EvadesGroundToAir, button 3, the direction) (BaseFighter @39603, @44555, @48049):
/// BranchManagerGetAttack @126 asks Comp_AbilityOverrideManager.CheckForOverride first (@1658-1900, CanBranchToSameAtk
/// true, no excludes), as `pick_attack` does for an attack; a row a pack names and that fails the second match is no
/// entry (the table is not read). Else the table's first entry for the direction (`find_entry`).
// Unverified: no pack of the build's data has an evade (button 3) row (Arya's stolen tables answer the attack buttons,
// HeartBuff's HeartBeamOverride the special, Tom and Jerry's NoJerryTauntOverride the taunt, the hold pack the item
// and the attack), so no match runs the override side.
pub(super) fn evade_entry(w: &mut World, f: FighterId, list: &[AttackEntry], d: Dir) -> Option<AttackEntry> {
    match override_attack(w, f, Some(Btn::Dodge), d, None, true, None) {
        Override::Row(a) => Some(a),
        Override::Refused => None,
        Override::None => find_entry(w, f, list, d),
    }
}

/// The pawn's EvadeGroundToAir? (a class default only Pawn_BatmanV2 and Pawn_SuperMan set).
pub(super) fn evade_ground_to_air(w: &World, f: FighterId) -> bool {
    char_data(w, f).fighter.pawn.get("EvadeGroundToAir?").is_some_and(js_truthy)
}

/// What the evade's tutorial events name it (`evadeTutorial`'s kind).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum EvadeKind {
    Drop,
    Air,
    Gta,
    Ground,
}

/// `tryDodge`. neutral: Direction 4 (Neutral Evade), which replaces the stick's direction
/// (the turn to MoveX before the evade, SetRotation at ubergraph 116695, still happens).
/// The evade's own turn: DoPreAttackRotation(Direction == 4 ? 4 : Get8WayDirection, false, StickAttackX) after the
/// entry is looked up, on the air path (@39914), the platform drop (@44866) and the ground-to-air path (@48360); the
/// plain ground evade has none. It reads no AllowPreAttackRotation. By then MoveX has turned him already, so it turns
/// him only with MoveX 0: an Up / Down direction to the right stick past StickAttackXDeadzone (`preAttackRotation`).
pub fn try_dodge(w: &mut World, f: FighterId, neutral: bool) -> bool {
    start_dodge(w, f, neutral, false)
}

pub(super) fn start_dodge(w: &mut World, f: FighterId, neutral: bool, from_branch: bool) -> bool {
    // EvadeFromBranch @116642-116729, out of hitstun: a MoveX that is not 0 turns him to it (SetRotation, which writes
    // FacingLeft at once in a standalone game, @61066 -> @138216), ahead of the isEvading test @114740, the EndJump
    // and the ground / air split @39171, whatever the path below does next. Every Get8WayDirection below reads the
    // turned facing, so a stick to his back is Forward there: the tables' Back, BackUp and BackDown rows are never
    // picked (Pawn_SuperMan's EvadesGroundToAir BackUp row, GroundAir_U, is left for GroundAir_FU).
    // BPI_EvadeFromBranch's DoPreAttackRotation(Direction, false, 0) @89 on the branch path is the same turn
    // (`executeBranch`).
    let x = w.fighter(f).controls.inp.x;
    if x != 0.0 {
        set_facing(w, f, if x < 0.0 { -1.0 } else { 1.0 });
    }
    // Evade press / EvadeFromBranch: EndJump(0, false, false) when not already evading, before the air evade count
    // is checked. The ground / air choice (39171) is GetIsInAir after that EndJump: a ground jump still scheduled is
    // dropped and the evade is the ground one; once the jump is issued, the jump stop launch is pending and the evade
    // is the air one, started on the ground (memory captures of the build).
    if !w.fighter(f).evade.evading {
        end_jump_at_start(w, f);
    }
    let on_ground = !in_air(w, f);
    if !on_ground {
        // BaseFighter @39208-39298, before StopAnimMontage @39420. BPI_EvadeFromBranch already
        // accepted the count at @75, so a closed gate consumes the branch without stopping its montage.
        if crate::real(w.fighter(f).air.air_evades) >= air_evade_max(w, f) {
            return false;
        }
        if w.fighter(f).evade.gate.closed {
            if from_branch {
                crate::fighter::anim::clear_queued_attack(w, f);
            }
            return from_branch;
        }
        // @41372 -> @42673, including BlockEvadeMontage.
        w.fighter_mut(f).evade.gate.close(0, 0.15);
    }
    // GroundEvadeAvailable? false (`noGroundEvade`): the ground path pops at @43669, ahead of its StopAnimMontage.
    // Unverified: taken as no evade and the press's other handling as the port has it for a refused evade;
    // BPI_IsEvadeAvailable's reader (Comp_Pawn_HitstunHandler) does not read it in the port.
    if on_ground && w.fighter(f).evade.no_ground_evade {
        return false;
    }
    // StopAnimMontage(null) @39420 / @43679. A branch stops the active instance here. A free
    // evade leaves the DefaultGroup stop to the play and its proxy handling below.
    let stopped = if from_branch {
        if !stop_active_grouped(w, f) {
            stop_montage(w, f, None, None);
        }
        true
    } else {
        on_ground && stop_active_grouped(w, f)
    };
    let (ix, iy, facing) = {
        let me = w.fighter(f);
        (me.controls.inp.x, me.controls.inp.y, me.body.facing_dir)
    };
    let d = if neutral { Dir::Neutral } else { get8_way(ix, iy, facing) };
    // A platform drop closes EvadeGate without testing it (@44348). Its own Delay @46810
    // reopens the same gate as the air dodge. Both paths run even with BlockEvadeMontage.
    let through = on_ground && matches!(d, Dir::Down | Dir::FwdDown | Dir::BackDown) && drop_base(w, f);
    if through {
        w.fighter_mut(f).evade.gate.close(1, 0.15);
    }
    if w.fighter(f).evade.block_evade_montage {
        let kind = if through {
            EvadeKind::Drop
        } else if !on_ground {
            EvadeKind::Air
        } else if evade_ground_to_air(w, f) {
            EvadeKind::Gta
        } else {
            EvadeKind::Ground
        };
        return blocked_evade(w, f, kind, stopped, d, neutral);
    }
    // Evades, FWD_Evade and SpotDodgeAnim are read here, at the evade's start (NavSet).
    let data = w.data.clone();
    let nav = nav_set(&data, w, f);
    let ev: &[AttackEntry] = nav.evades.as_deref().unwrap_or(&[]);
    let mut name: Option<Name> = None;
    // The ground evade's drop (@43772-44146, then 44160): the direction (Direction == 4 ? 4 : Get8WayDirection, so
    // never for the neutral evade's Direction 4, whatever the stick says) is Down (1), ForwardDown (7) or BackDown (9)
    // and the movement base's owner is a BasePlatformBP, or a SpawnedPlatformParent whose CanPassThrough(TeamIndex) is
    // true (@47620-47873; dropBase): EvadingThroughPlatform, HandlePlatformCollision, EvadeGate off,
    // AirAttackAvailable, and the montage of the air evade set.
    // Only the air path pushes the count increment (@39309 -> @43472).
    let mut drop = false;
    if through && let Some(e) = evade_entry(w, f, ev, d) {
        let rsx = w.fighter(f).controls.inp.rsx.unwrap_or(0.0);
        // @44866
        pre_attack_rotation(w, f, None, d, ix, rsx);
        name = Some(data_name(w, &e.attack_montage));
        w.fighter_mut(f).air.air_attack_available = true;
        drop = true;
    }
    let mut to_air = false;
    if drop {
        // the montage is the air set's, chosen above
    } else if on_ground && evade_ground_to_air(w, f) {
        // BaseFighter @47878 (a pawn with EvadeGroundToAir?, a class default only Pawn_BatmanV2 and Pawn_SuperMan set;
        // the pawn data is the whole class default object, so theirs carries it and the EvadesGroundToAir table): in
        // place of the plain ground evade, the air evade's steps over that table without its count:
        // BFGetAttack(EvadesGroundToAir, no conditions array, button 3, Direction == 4 ? 4 : Get8WayDirection) @48049,
        // BFCurrentAttack and AddRecentAttackToQueue with the entry @48215-48242, DoPreAttackRotation(the direction,
        // false, StickAttackX) @48360, AirControlGate / DashFallGate / CheckLateralFriction @48437-48459, the
        // constant-false BeginAttack @48473, Evade Server(montage, direction, EvadingThroughPlatform) @49891 and the
        // play at GetEvadeAnimMontagePlayRate @50749-50772.
        // No entry for the direction (@48201 -> @51242: Evade Server without a montage, then isEvading = false) is not
        // ported and warns. BlockEvadeMontage (@47921 -> @51264) is blockedEvade.
        let table = pawn_table(&data, w, f, "EvadesGroundToAir");
        let Some(e) = evade_entry(w, f, &table, d) else {
            let ch = w.names.str(w.fighter(f).ch);
            let msg = format!(
                "EvadesGroundToAir: no entry for direction {} ({ch}): the evade without a montage is not ported",
                dir_num(d)
            );
            warn_text(w, &msg);
            return false;
        };
        let rsx = w.fighter(f).controls.inp.rsx.unwrap_or(0.0);
        // @48360
        pre_attack_rotation(w, f, None, d, ix, rsx);
        name = Some(data_name(w, &e.attack_montage));
        to_air = true;
    } else if on_ground {
        // The plain ground evade (BaseFighter @51390-53112): SpotDodgeAnim when the direction is Neutral, Up or Down and
        // not DoingEscape, FWD_Evade otherwise (the up diagonals too).
        // The direction is Get8WayDirection's sector: a stick more up or down than 67.5 degrees off the side is Up /
        // Down, the spot dodge, whatever its X. He has turned to MoveX above (@116642-116729).
        let s = if matches!(d, Dir::Neutral | Dir::Up | Dir::Down) { &nav.spot_dodge } else { &nav.fwd_evade };
        name = s.as_deref().filter(|s| !s.is_empty()).map(|s| data_name(w, s));
    } else {
        if !stopped {
            stop_active_grouped(w, f);
        }
        let Some(e) = evade_entry(w, f, ev, d) else { return false };
        let rsx = w.fighter(f).controls.inp.rsx.unwrap_or(0.0);
        // @39914
        pre_attack_rotation(w, f, None, d, ix, rsx);
        name = Some(data_name(w, &e.attack_montage));
        let air = &mut w.fighter_mut(f).air;
        air.air_evades += 1;
        air.air_attack_available = true;
    }
    let Some(name) = name.filter(|n| !n.is_none()) else { return false };
    add_recent_attack(w, f, Btn::Dodge, if on_ground && !drop && !to_air { None } else { Some(name) });
    // Evade Server runs before the local UpdateEvadeValues (the multicast skips it when locally controlled), so this
    // evade gets the window computed by the previous one. A new window replaces a running one. The bot's pawn is
    // locally controlled too (AController::IsLocalController 1429e48e0, standalone).
    // Evade Server: EnableInvulnerability(!BlockEvadeInvulnerability, never set for Shaggy); a running
    // EvadeInvulnerableTimer is cleared with EnableInvulnerability(false); then the timer, or with no time
    // EnableInvulnerability(false).
    // Set in the input event, so pending until this frame's timer tick (timerFrames): 0.225 s protects 15 frames.
    evade_server(w, f, crate::real(dir_num(d)));
    let me = w.fighter_mut(f);
    me.evade.last_evade_time = me.clock.time;
    let kind = if drop {
        EvadeKind::Drop
    } else if !on_ground {
        EvadeKind::Air
    } else if to_air {
        EvadeKind::Gta
    } else {
        EvadeKind::Ground
    };
    evade_tutorial(w, f, kind, neutral);
    update_evade_values(w, f);
    evade_sounds(w, f);
    // @42463
    tutorial_event_of(w, f, TutorialEvent::Evade);
    if !on_ground {
        // the pushed @43472: AirEvadeNumber + 1, HandleAirMoveDesaturation @43591
        handle_air_move_desaturation(w, f);
    }
    // The evade plays' proxies (BFA2269F ground-to-air, D7E07901 plain ground, 433D65E4 air, 2AA56D73 the drop) clear
    // BeginAttack and isEvading at their blend-out and interrupt (proxyClear). The ground evade
    // stops the montage (@43679) before isEvading = true (@43705), the air evade after it (@39314, @39420): the
    // replaced instance's handlers run after this evade's isEvading there.
    let mut owed: Vec<MontageProxy> = Vec::new();
    let proxy: MontageProxy = if drop { PROXY_EVADE_DROP } else { PROXY_EVADE };
    start_montage(w, f, name, &proxy, if on_ground { None } else { Some(&mut owed) });
    // PlayAnimMontage(montage, GetEvadeAnimMontagePlayRate): AnimMontagePlayRate (1) x
    // EvadeAnimMontagePlayRateModifier (the evade fold); the notifies follow the montage clock at that
    // rate.
    let rate = evade_play_rate(w, f);
    let me = w.fighter_mut(f);
    if rate != 1.0
        && let Some(m) = &mut me.montages.montage
    {
        m.play_rate = f64::from(rate);
    }
    // BaseFighter isEvading
    me.evade.evading = me.montages.montage.is_some();
    if drop && me.evade.evading {
        me.platforms.evading_through_platform = true;
        let vy = me.body.vy;
        handle_platform_collision(w, f, vy);
    }
    for o in owed {
        proxy_clear(w, f, o);
    }
    // Every evade start guards its BeginAttack = true with a constant false branch (40027, 44979, 48473, 51469), so an
    // evade counts as attacking only for its montage's isAttackingFlag (Batman_Nav_EvadeN_Montage 0-0.134 s,
    // Shaggy_Ground_Evade_N_Montage 0-0.152 s); after it the stick moves and turns the fighter (memory: air control from
    // 9 f into a down air dodge).
    w.fighter_mut(f).charge.begin_attack = false;
    lateral_friction_event(w, f, true, false);
    true
}

/// SFX_Evade: the container's SFX_Evade (class default) and, unless Comp_Actor_VO GetIsSpeaking (false for every
/// pawn offline: Ak_VO_Effort_C), VO_Evade.
pub(super) fn evade_sounds(w: &mut World, f: FighterId) {
    sfx(w, f, Some(crate::name!("sfx_shared_combat_evade")));
    let vo = char_data(w, f).def.sfx.vo_evade.as_deref().filter(|s| !s.is_empty()).map(|s| data_name(w, s));
    sfx(w, f, vo);
}

/// An attack table of the pawn's class default (`f.data.pawn[key]`), read from the data (empty, with a warning,
/// without one or when it does not read as attack rows).
pub fn pawn_table(data: &GameData, w: &World, f: FighterId, key: &str) -> Vec<AttackEntry> {
    let Some(v) = char_data_in(data, w, f).fighter.pawn.get(key) else {
        let msg = format!("pawn table {key} of {} is not in the data", w.names.str(w.fighter(f).ch));
        warn_text(w, &msg);
        return Vec::new();
    };
    match mvs_data::value::from_value::<Vec<AttackEntry>>(v.clone()) {
        Ok(t) => t,
        Err(e) => {
            let msg = format!("pawn table {key} of {} does not read as attack rows: {e}", w.names.str(w.fighter(f).ch));
            warn_text(w, &msg);
            Vec::new()
        }
    }
}

/// `evadeTutorial`: the evade's tutorial events behind Evade Server, ahead of
/// UpdateEvadeValues: the platform drop's EvadeThroughPlatform (@46596), which goes on to the air evade's; the air
/// evade's direction byte (@41988) and EvadeAir (@42300); the ground to air evade's byte (@50429); the plain ground
/// evade's (@54837). The byte's index: Get8WayDirectionNoFacing, or 4 for the neutral evade's Direction 4
/// (@41844-41894).
pub(super) fn evade_tutorial(w: &mut World, f: FighterId, kind: EvadeKind, neutral: bool) {
    if !tutorial_world(w, f) {
        return;
    }
    let inp = &w.fighter(f).controls.inp;
    let d = crate::real(dir_num(if neutral { Dir::Neutral } else { get8_way_no_facing(inp.x, inp.y) }));
    match kind {
        EvadeKind::Gta => return tutorial_event_of(w, f, evade_tutorial_byte(EvadeTutorialByteKind::Gta, d)),
        EvadeKind::Ground => return tutorial_event_of(w, f, evade_tutorial_byte(EvadeTutorialByteKind::Ground, d)),
        EvadeKind::Drop => tutorial_event_of(w, f, TutorialEvent::EvadeThroughPlatform),
        EvadeKind::Air => {}
    }
    tutorial_event_of(w, f, evade_tutorial_byte(EvadeTutorialByteKind::Air, d));
    tutorial_event_of(w, f, TutorialEvent::EvadeAir);
}

/// `evadeServer`: Evade Server's invulnerability (see tryDodge) and its Evade Multicast's
/// broadcast EvadeTriggered(Direction, SelectFloat(0, EvadeInvulnerableTime, BlockEvadeInvulnerability)) (BaseFighter
/// @149437; the duration is the invulnerable time: BlockEvadeInvulnerability has no writer the port reaches). Its one
/// listener is Buff_PolymorphParent.
/// Deviation: Evade Server's refusal (@148604: hitstun, dead, a failed branch validation) is not modelled here or in
/// tryDodge.
pub(super) fn evade_server(w: &mut World, f: FighterId, dir: Real) {
    crate::combat::parry::evade_started(w, f, dir == crate::real(dir_num(Dir::Neutral))); // the port's own Parry
    enable_invulnerability(w, f, true, false);
    if w.fighter(f).evade.evade_invuln > 0.0 {
        w.fighter_mut(f).evade.evade_invuln = 0.0;
        enable_invulnerability(w, f, false, false);
    }
    let t = w.fighter(f).evade.evade_invuln_time;
    if t > 0.0 {
        w.fighter_mut(f).evade.evade_invuln = timer_frames(Some(t));
    } else {
        enable_invulnerability(w, f, false, false);
    }
    evade_triggered(w, f, dir);
}

/// `evadeTriggered`: the multicast's broadcast EvadeTriggered(Direction, Duration) and EvadeTimeFX(Duration) (BaseFighter
/// @149437-149474; EvadeFromAttack's @170285-170315), Duration the evade's invulnerable time.
pub fn evade_triggered(w: &mut World, f: FighterId, dir: Real) {
    let me = w.fighter_mut(f);
    let (fighter, time) = (me.id, me.evade.evade_invuln_time);
    me.events.push(Event::EvadeTimeFx { fighter, time });
    let me = w.fighter(f);
    if me.buffs.buffs.is_empty() {
        return;
    }
    let duration = me.evade.evade_invuln_time;
    let arg = BuffSignalArg { dir: Some(dir), duration: Some(duration), ..BuffSignalArg::default() };
    buff_signal(w, f, BuffSignal::EvadeTriggered, arg);
}

/// `dropBase`: the ground evade's platform drop test (BaseFighter @44160-44309, else
/// @47620-47873): GetMovementBase's owner a BasePlatformBP (a stage platform), or a SpawnedPlatformParent whose
/// CanPassThrough(Comp_Actor_Destructible.TeamIndex) is true; any other base takes the plain evade (@47878). The jump
/// press's drop has the same test.
pub fn drop_base(w: &World, f: FighterId) -> bool {
    let me = w.fighter(f);
    match me.platforms.base {
        Some(PlatformRef::Stage(_)) => true,
        Some(b) => platform_can_pass_through(w, b, me.team.team),
        None => false,
    }
}

/// `blockedEvade`: BlockEvadeMontage (BaseFighter; written true by Buff_PolymorphParent @4536
/// alone, false at its EndPlay): the evade's own steps run and its montage does not play; the buff's EvadeTriggered
/// handler plays the creature's.
/// - Air (@39171-39475): AirEvadeNumber < AirEvadeMax, isEvading @39314, LastEvadeTime, AirAttackAvailable @39381,
///   StopAnimMontage(null) @39420, then the test @39475 -> @43346 BPI_IncrementPlayerAttackCount -> @41372 Evade Server,
///   and the pushed @43472 AirEvadeTime = 10, AirEvadeNumber + 1. No Evades lookup (BFGetAttack @39603 is on the
///   unblocked side): no entry needed, no pre-attack turn, nothing added to the recent attacks.
/// - Ground (@43669-43745): StopAnimMontage(null) @43679, isEvading @43705, LastEvadeTime. The platform drop
///   (@44160-44370: EvadingThroughPlatform, HandlePlatformCollision, AirAttackAvailable) and then @44427 -> @47494 ->
///   @46324 Evade Server; EvadeGroundToAir? @47921 -> @51264 -> @49818 Evade Server; the plain one @51419 -> @56481 ->
///   @53804 Evade Server (AirControlGate, DashFallGate, CheckLateralFriction @51433-51455 skipped).
///
/// Each Evade Server gets the montage of a ubergraph local the blocked path did not write (used only when the server
/// refuses the evade, which the port does not model). SFX_Evade and UpdateEvadeValues follow Evade Server as on the
/// unblocked path. The turn to MoveX (@116642-116729) is tryDodge's, ahead of this, on every path. The drop's base
/// test is the unblocked one's (dropBase: the same @44160-44309 / @47620-47873).
/// The blocked drop skips the Evades lookup (@44427 -> @47494).
fn blocked_evade(w: &mut World, f: FighterId, kind: EvadeKind, stopped: bool, d: Dir, neutral: bool) -> bool {
    let me = w.fighter_mut(f);
    me.evade.evading = true;
    me.evade.last_evade_time = me.clock.time;
    if kind == EvadeKind::Air {
        me.air.air_attack_available = true;
    }
    if !stopped {
        stop_anim_montage(w, f);
    }
    if kind == EvadeKind::Drop {
        let me = w.fighter_mut(f);
        me.platforms.evading_through_platform = true;
        let vy = me.body.vy;
        handle_platform_collision(w, f, vy);
        w.fighter_mut(f).air.air_attack_available = true;
    }
    evade_server(w, f, crate::real(dir_num(d)));
    evade_tutorial(w, f, kind, neutral);
    update_evade_values(w, f);
    evade_sounds(w, f);
    // @42463
    tutorial_event_of(w, f, TutorialEvent::Evade);
    if kind == EvadeKind::Air {
        w.fighter_mut(f).air.air_evades += 1;
        // HandleAirMoveDesaturation @43591
        handle_air_move_desaturation(w, f);
    }
    w.fighter_mut(f).charge.begin_attack = false;
    true
}

/// `enableInvulnerabilityRaw`: AddInvulnerability alone (SpawnInvulnerability).
pub fn enable_invulnerability_raw(w: &mut World, f: FighterId) {
    w.fighter_mut(f).invuln.invuln_count += 1;
}

/// `clearInvuln`: match start: no invulnerability or pending spawn Delays. TrainGameMode's
/// spawn calls EnableInvulnerability(false, false) on the new pawn (count already 0), which runs the blink update.
pub fn clear_invuln(w: &mut World, f: FighterId) {
    let pinned = w.sandbox.is_some() && crate::sandbox::settings(w, f).invulnerable;
    let me = w.fighter_mut(f);
    me.invuln.invuln = 0.0;
    me.invuln.invuln_count = i32::from(pinned);
    me.invuln.has_spawn_invuln = false;
    me.evade.evade_invuln = 0.0;
    update_evade_blink(w, f, false);
}

/// `updateEvadeValues`: UpdateEvadeValues (also IncrementEvadeCount).
pub fn update_evade_values(w: &mut World, f: FighterId) {
    // the port's own Dodge Frenzy and dodge rules: no limit spends none, another count another cost
    let spends = crate::world::own_rules::evade_spends(w, f)
        && !(w.sandbox.is_some() && crate::sandbox::settings(w, f).infinite_dodge);
    let cost = crate::world::own_rules::dodge_cost(w);
    let e = &mut w.fighter_mut(f).evade;
    let before = e.evade_count;
    if !spends {
        e.last_evade_spent_meter = true;
    } else if e.evade_count < MAX_EVADE_COUNT {
        e.last_evade_spent_meter = true;
        e.evade_count = js::min(e.evade_count + cost, MAX_EVADE_COUNT);
    } else {
        e.last_evade_spent_meter = false;
        // @612
        tutorial_event_of(w, f, TutorialEvent::DodgeMeterEmpty);
    }
    let r = w.fighter(f).evade.evade_count / MAX_EVADE_COUNT;
    let base = evade_base_invuln(w, f);
    let time = if crate::world::own_rules::dodge_steady(w) {
        // (the port's own Steady: whole while the meter had half a dodge or more left, none past it: the beta's
        // extra dodge a meter short of full by a rounding takes is not a whole one)
        let room = !spends || before + cost * 0.5 <= MAX_EVADE_COUNT;
        if w.fighter(f).evade.last_evade_spent_meter && room { base } else { 0.0 }
    } else {
        base * (1.0 - r * r)
    };
    w.fighter_mut(f).evade.evade_invuln_time = time;
}

/// `replenishEvade`: ReplenishDodgeMeter (BPI_DecrementEvadeCount, DecrementEvadeCount).
#[allow(clippy::neg_cmp_op_on_partial_ord, reason = "the negated comparison `!(count > 0)`, which a NaN count passes")]
pub fn replenish_evade(w: &mut World, f: FighterId, amount: Real) {
    if w.sandbox.is_some() && crate::sandbox::settings(w, f).empty_dodge {
        return;
    }
    let e = &mut w.fighter_mut(f).evade;
    if !(e.evade_count > 0.0) {
        return;
    }
    e.evade_count = js::max(e.evade_count - amount, 0.0);
    if e.evade_count == 0.0 {
        // @311
        tutorial_event_of(w, f, TutorialEvent::DodgeMeterFull);
    }
}

/// `tickEvadeRegen`: HandleEvadeUse runs every tick: the first time EvadeCount >= 1 a DoOnce
/// (never reset) restarts the looping timer that calls DecrementEvadeCount every EvadeInvulnerabilityRechargeTime.
/// World timers keep running through hitpause and while dead.
pub fn tick_evade_regen(w: &mut World, f: FighterId) {
    // the port's own Recharge Speed: None gives no refill over time
    let Some(scale) = crate::world::own_rules::dodge_recharge_scale(w) else { return };
    let scale = match crate::world::physics::settings(w, f).recharge_speed {
        1 => scale * 0.5,
        2 => scale * 1.5,
        _ => scale,
    };
    let me = w.fighter_mut(f);
    let tick = crate::real(me.clock.tick);
    // The DoOnce's K2_SetTimerDelegate (68693) replaces a timer ResetEvadeRegenTimer started before it.
    if !me.evade.evade_regen_once && me.evade.evade_count >= 1.0 {
        me.evade.evade_regen_once = true;
        me.evade.evade_regen_start = tick;
        return;
    }
    if me.evade.evade_regen_start < 0.0 {
        return;
    }
    let start = me.evade.evade_regen_start;
    // EvadeInvulnerabilityRechargeTime
    let t = evade_recharge(w, f) * scale;
    let period = js::round(t * 60.0);
    let n = tick - start;
    if n > 0.0 && n % period == 0.0 {
        // EVADE_RECHARGE_AMOUNT, the cost of a dodge (the port's own dodge count scales both)
        let amount = crate::world::own_rules::dodge_cost(w);
        replenish_evade(w, f, amount);
    }
}

/// `crouchEvadeRate`: Pawn_C019 K2_OnStartCrouch (1434-1457):
/// EvadeInvulnerabilityRechargeTime = 0.5, ResetEvadeRegenTimer; K2_OnEndCrouch (1476-1503): the value saved at
/// BeginPlay (1227), ResetEvadeRegenTimer. ACharacter calls them from the CMC's Crouch / UnCrouch.
/// ResetEvadeRegenTimer (159394 -> 68670) sets the looping timer again at the new rate past the DoOnce, whatever the
/// meter holds. Set in the CMC tick, it is pending for this frame, so its first period counts from the next frame
/// (tickEvadeRegen runs the timer tick at the next beginFrame).
pub fn crouch_evade_rate(w: &mut World, f: FighterId, on: bool) {
    w.fighter_mut(f).evade.evade_crouch_rate = on;
    // The write replaces what the evade fold wrote : 0.5, or the unbuffed BeginPlay value at the end.
    clear_evade_recharge_fold(w, f);
    let me = w.fighter_mut(f);
    me.evade.evade_regen_start = crate::real(me.clock.tick + 1);
}

// ---- the dodged attack (Comp_Pawn_HitBoxHandler pfgDoDamage on an invulnerable victim)
//
// pfgDoDamage @410-782, at the entry of every call for a fighter HitActor: with an entry of the handler's
// DodgingFighters map for it (HitActor -> the AttackID it dodged), a call of the same AttackID on a victim still
// invulnerable stops there @772; any other call removes the entry @782 and goes on.
// Then, behind IgnoreActor @2826, the hit record @2906 and HitOnlyOneFighter @3236 and ahead of the owner's hitstun
// test @4922, an invulnerable victim @4608-4682 -> @7381: CanBeHitBy(the owner's TeamIndex) @7452-7528 (another team,
// not DamageDisabled: the caller's test), then (the owner's BPI_CanMarkFighter, false when the owner is no BPI_Marker
// @8356, or LocalHitInformation.BaseKnockBack > 0) and the victim's TeamIndex != -23 (@7623-7858; no decoded class
// sets that team). BaseKnockBack is the hit box's own there: ahead of the dealt mods @5822 and the vacuum @13721. Then
// Map_Add(DodgingFighters, victim, AttackID) @7868 and the victim's BPI_SetDodgedSuccessfully(true, the handler's
// owner) @8035 -> BaseFighter @108271: DodgedSuccessfully = true (@176451), broadcast EvadedAttack(AttackingActor)
// @108294 (CharHooks.evadedAttack) and AfterEvadedAttack @108322.
// The handler's ReceiveTick (ubergraph @8263-8396 -> @4921-5267) removes every entry whose fighter overlaps none of
// HitBoxesToDamage (CheckDodgingFighterOverlap): dodgeTick below, once a frame per host behind the frame's overlap
// tests. The world tests an invulnerable fighter under a hit box at every overlap update of every frame (the melee,
// projectile and item tests), so an entry not confirmed in a frame (`at`) has seen a handler tick without the overlap.
// (attackDodged's own `!over` test is the same rule for a host no pass runs on.)
// Unverified: where the handler's tick falls among the frame's overlap updates is not read; an overlap that ends and
// begins again inside two frames is taken as kept. The build makes a call per begin-overlap event; the port is called
// per update while the overlap lasts and takes the first update of an AttackID as that event (`seen`).
// Then SpawnDodgeEffectRatelimited(HitActor) @8082 (spawnDodgeEffect) and BPI_ProcessTutorialEvent(DodgeSuccess)
// @8205. The handler's HitDodged broadcast @8264 is not ported: its one binder, BuffParentActor's OwnerHitDodged
// (@6033), calls BPI On Fighter Owner Hit Dodged, whose body is BuffParentActor's empty @3477 in every class (no child
// overrides it).
// The map is the handler's, so the fighter's for its own hit boxes and the spawned actor's for its own: an optional
// field of the host, made at its first dodged attack.
// Two hit boxes of one handler with different AttackIDs over one fighter: each box's begin-overlap is one call. The
// second finds the first's entry with another id, removes it @782 and adds its own @7868 (one more dodge); no call
// follows while both stay, so the map keeps the id of the box that came last. The world picks a box per update and can
// pick the other id from one update to the next: `seen` holds the frame each AttackID was last over the fighter, and
// only an id not seen in this frame or the last one is a begin-overlap (a call). Boxes that share an AttackID are one
// here: the second's call would return @410 all the same.

/// A dodge host's `dodge` field (a holder of a Comp_Pawn_HitBoxHandler); `None` for a reference to no such holder or
/// to one that is gone.
pub fn dodge_slot(w: &mut World, host: ActorRef) -> Option<&mut Option<DodgeState>> {
    match host {
        ActorRef::Fighter(f) => w.fighters.get_mut(f).map(|me| &mut me.evade.dodge),
        ActorRef::Projectile(p) => w.actors.projectiles.get_mut(p).map(|a| &mut a.dodge),
        ActorRef::Item(i) => w.actors.items.get_mut(i).map(|a| &mut a.dodge),
        ActorRef::Marker(m) => w.actors.markers.get_mut(m).map(|a| &mut a.dodge),
        ActorRef::Mortar(m) => w.actors.mortars.get_mut(m).map(|a| &mut a.dodge),
        ActorRef::Actor(a) => world_actor_dodge(w, a),
        ActorRef::Stage(s) => crate::stages::the_court::hoop::dodge_slot(w, s),
        ActorRef::Ship(_) | ActorRef::AimPunch(_) | ActorRef::Accelerator(_) => None,
        // The buff's class keeps its handler's dodge variables in its ext.
        ActorRef::Buff(b) => crate::combat::buffs::buff_mut(w, b).and_then(|e| e.ext.dodge_mut()),
    }
}

/// `dodgeOf`: the host's dodge variables, made at its first dodge or burst.
pub(super) fn dodge_of(w: &mut World, host: ActorRef) -> Option<&mut DodgeState> {
    Some(dodge_slot(w, host)?.get_or_insert_with(DodgeState::default))
}

/// `host.useDelayedDodgeText`: the handler template's UseDelayedDodgeText, false only on HarleyJackInTheBox's and
/// HarleyBomb's (world actors); the class default true elsewhere.
pub(super) fn uses_delayed_dodge_text(w: &World, host: ActorRef) -> bool {
    match host {
        ActorRef::Actor(a) => world_actor_delayed_dodge_text(w, a),
        _ => true,
    }
}

/// `attackDodged`: `host`'s hit box with `attack_id` is over the invulnerable enemy fighter
/// `vic` in this update. tick: the world's frame count. attacker: the handler's owner when it is a fighter. can_mark:
/// the owner's BPI_CanMarkFighter. True when the dodge counted; a projectile's or an item's may then be the port's
/// own parry (`combat::parry::dodged`), a fighter's melee box's only at its caller (`phases`).
#[allow(clippy::too_many_arguments, reason = "the call's parameters")]
pub fn attack_dodged(
    w: &mut World,
    host: ActorRef,
    vic: FighterId,
    attack_id: i32,
    base_knock_back: Real,
    tick: i32,
    attacker: Option<FighterId>,
    can_mark: bool,
) -> bool {
    // @7452-7528: CanBeHitBy(the owner's team) pops ahead of DodgingFighters @7868 and DodgeQuest_Update @8332 (no
    // dodge, no entry, so no DODGED text): DamageDisabled (HandleWinLoss) here, the team test at every caller.
    if w.fighter(vic).invuln.damage_disabled {
        return false;
    }
    // The port's own spare switch: an opponent spared the hit has nothing to dodge (an item the stage dropped is
    // not spared: the host's own dealing fighter, before the attacker the caller names).
    let spared = if matches!(host, ActorRef::Item(_)) {
        crate::combat::phases::spared_from(w, host, vic)
    } else {
        attacker.is_some_and(|a| crate::combat::phases::spares(w, a, vic))
            || crate::combat::phases::spared_from(w, host, vic)
    };
    if spared {
        return false;
    }
    let vid = w.fighter(vic).id;
    let Some(d) = dodge_slot(w, host) else { return false };
    if !dodge_entry(d, vid, attack_id, tick, can_mark || base_knock_back > 0.0) {
        return false;
    }
    let by = attacker.map_or(host, ActorRef::Fighter);
    crate::world::wheel_combat::dodged(w, vic, by);
    dodge_tail(w, vic, by, attacker);
    spawn_dodge_effect(w, host, vic, tick);
    // @8205
    tutorial_event_of(w, vic, TutorialEvent::DodgeSuccess);
    // pfgDoDamage @8332
    dodge_quest(w, host, vic, tick);
    // the port's own Parry
    if !matches!(host, ActorRef::Fighter(_)) {
        crate::combat::parry::dodged(w, vic, host);
    }
    true
}

/// `attackDodged` with a dealer no list holds as the host (the perks'
/// BlastBoxExitKnockbackExplosion, checkForBlastBoxBounce, and Buff_C016_DistanceShot's explosion,
/// Lebron's perks), no attacker: its dodge record is the dealer's own, made new for each explosion and shared
/// by the explosion's loop. Its handler has UseDelayedDodgeText (the class default).
/// Deviation: the build hands the dealer actor itself to EvadedAttack and AfterEvadedAttack (AttackingActor, and
/// `actorBy` of it for the buffs); the dealer is in no list here, so the port's broadcasts carry no actor
/// (`dodge_tail_of`).
pub fn dealer_dodged(
    w: &mut World,
    d: &crate::combat::perks::PerkDealer,
    vic: FighterId,
    attack_id: i32,
    base_knock_back: Real,
    tick: i32,
) {
    if w.fighter(vic).invuln.damage_disabled || crate::combat::phases::spares(w, d.owner, vic) {
        return; // (and the port's own spare switch: an opponent spared the hit has nothing to dodge)
    }
    let vid = w.fighter(vic).id;
    if !dodge_entry(&mut d.dodge.borrow_mut(), vid, attack_id, tick, base_knock_back > 0.0) {
        return;
    }
    crate::world::wheel_combat::dodged(w, vic, ActorRef::Fighter(d.owner));
    dodge_tail_of(w, vic, None, None);
    let fx = d.dodge.borrow_mut().as_mut().is_some_and(|s| fx_gate(s, tick));
    if fx {
        push_dodge_effect(w, vic, true);
    }
    // @8205
    tutorial_event_of(w, vic, TutorialEvent::DodgeSuccess);
    // pfgDoDamage @8332
    if !w.fighter(vic).life.is_minion && d.dodge.borrow_mut().as_mut().is_some_and(|s| quest_gate(s, tick)) {
        w.fighter_mut(vic).stats.attacks_dodged += 1;
    }
}

/// `dodgeOver` of a dealer no list holds (`dealer_dodged`).
pub fn dealer_dodge_over(w: &World, d: &crate::combat::perks::PerkDealer, vic: FighterId) {
    let vid = w.fighter(vic).id;
    if let Some(s) = d.dodge.borrow_mut().as_mut() {
        s.fighters.shift_remove(&vid);
    }
}

/// `attackDodged`'s record of the dodging fighter `vid` in the host's variables `d`; true: the dodge goes on to its
/// tail (`mark`: the caller's `canMark || baseKnockBack > 0`).
pub(super) fn dodge_entry(d: &mut Option<DodgeState>, vid: Fid, attack_id: i32, tick: i32, mark: bool) -> bool {
    if let Some(e) = d.as_mut().and_then(|d| d.fighters.get_mut(&vid)) {
        let (mut over, mut had) = (false, false);
        e.seen.retain(|&id, &mut t| {
            if tick - t > 1 {
                return false;
            }
            over = true;
            if id == attack_id {
                had = true;
            }
            true
        });
        if !over {
            // the handler's tick found the fighter over no hit box
            e.id = None;
        }
        e.seen.insert(attack_id, tick);
        e.at = tick;
        if had {
            // the overlap goes on: no call
            return false;
        }
        if e.id == Some(attack_id) {
            // @410: the same AttackID
            return false;
        }
        // @782
        e.id = None;
    } else {
        let mut seen = IndexMap::new();
        seen.insert(attack_id, tick);
        d.get_or_insert_with(DodgeState::default).fighters.insert(vid, DodgeEntry { id: None, seen, at: tick });
    }
    if !mark {
        return false;
    }
    if let Some(e) = d.get_or_insert_with(DodgeState::default).fighters.get_mut(&vid) {
        e.id = Some(attack_id);
    }
    true
}

/// `dodgeQuest`: Comp_Pawn_HitBoxHandler DodgeQuest_Update(HitActor) @12471, the stat
/// trackers' part (the quests are not ported): GetByFighter(HitActor) has to succeed @12611, then the handler's gate
/// (Temp_bool_IsClosed_Variable_4, a DoOnce whoever dodged) closes, the dodger's account gets TotalAttacksDodged @13687
/// (no bot test there) and a 0.8 s timer @13757 opens it again. The gate is the host's (the handler's holder: a buff
/// actor's state made per explosion has a new one each time). The build runs it on a dedicated server only (@12492);
/// the sim counts it on every page, for every fighter, and the online server adds it to the dodger's account.
/// Unverified: GetByFighter of a minion is taken to fail (a stock controller, no player data); the timer's frame
/// (K2_SetTimerDelegate 0.8, not looping) is counted as a timer tick from the dodge's tick, and where
/// the timer manager's tick falls against the overlap updates is not read.
pub(super) fn dodge_quest(w: &mut World, host: ActorRef, vic: FighterId, tick: i32) {
    if w.fighter(vic).life.is_minion {
        return;
    }
    let Some(d) = dodge_of(w, host) else { return };
    if quest_gate(d, tick) {
        w.fighter_mut(vic).stats.attacks_dodged += 1;
    }
}

/// The handler's DodgeQuest_Update gate (DODGE_QUEST_GATE): true when it was open (it closes for 0.8 s).
pub(super) fn quest_gate(d: &mut DodgeState, tick: i32) -> bool {
    let gate = timer_ticks(Some(0.8));
    let tick = crate::real(tick);
    if tick < d.quest_gate {
        return false;
    }
    d.quest_gate = tick + gate;
    true
}

/// `dodgeTail`: BaseFighter BPI_SetDodgedSuccessfully(true, AttackingActor) (pfgDoDamage
/// @8035 on an invulnerable victim, its one caller): @108271 DodgedSuccessfully = true
/// (SetDodgedSuccessfullyMulticast), then the broadcasts EvadedAttack(AttackingActor) @108294 and
/// AfterEvadedAttack(AttackingActor) @108322, ahead of the caller's dodge burst. The pawn's own handler
/// (`CharHooks::evaded_attack`, bound at its BeginPlay) comes before a buff's (bound at the buff's BeginPlay). by: the
/// handler's owner (a fighter, a spawned actor or an item); attacker: the same when it is a fighter.
pub fn dodge_tail(w: &mut World, vic: FighterId, by: ActorRef, attacker: Option<FighterId>) {
    dodge_tail_of(w, vic, Some(by), attacker);
}

/// `dodgeTail` with `by` none for a host no list holds (`dealer_dodged`): the broadcasts carry no actor.
pub(super) fn dodge_tail_of(w: &mut World, vic: FighterId, by: Option<ActorRef>, attacker: Option<FighterId>) {
    w.fighter_mut(vic).evade.dodged_successfully = true;
    let h = w.fighter(vic).hooks.char.evaded_attack;
    if let Some(h) = h {
        h(w, vic, attacker);
    }
    // a run-time binder's broadcast
    match by {
        Some(by) => {
            broadcast_bound(w, DelegateList::Pawn(vic, PawnList::EvadedAttack), &DelegateCall::EvadedAttack { by })
        }
        None if crate::world::flow::delegate_list_mut(w, DelegateList::Pawn(vic, PawnList::EvadedAttack))
            .is_some_and(|l| !l.is_empty()) =>
        {
            crate::fighter::common::warn_once(w, crate::name!("EvadedAttack of a PerkDealer to a run-time binder"));
        }
        None => {}
    }
    if w.fighter(vic).buffs.buffs.is_empty() {
        return;
    }
    let by = by.map(|a| actor_by(w, a, attacker));
    let arg = BuffSignalArg { by, ..BuffSignalArg::default() };
    buff_signal(w, vic, BuffSignal::EvadedAttack, arg.clone());
    buff_signal(w, vic, BuffSignal::AfterEvadedAttack, arg);
}

// ---- the dodge burst
//
// Comp_Pawn_HitBoxHandler SpawnDodgeEffectRatelimited(HitActor) U@16445 -> U@3891: a gate (IsClosed_2) that closes,
// calls SpawnDodgeEffectMulticast @3953 and opens behind Delay(0.2) @3976 (resumes at U@38); the Multicast U@8048 a
// second gate of the same kind (IsClosed_3) around SpawnDodgeEffect(HitActor) @8119, its Delay(0.2) @8208 (U@15). Both
// are the handler's own variables: one burst per attacking handler per 0.2 s, whoever dodged. As for the DODGED text's
// two gates (DODGE_TEXT_GATE below) they close in one call and open on one frame: one frame number.
// SpawnDodgeEffect (the client side): PS_EvadeConfirm on the dodger's Capsule and PF_Post_Event(ui_ability_evade, the
// dodger) @940, posted here as the dodger's sound.
// Unverified: the Delay is made in pfgDoDamage, inside an overlap update; it is counted from that frame as the text's
// (whether the frame it is made in counts, with the handler's tick ahead of or behind the overlap, not read).
// Its caller: attackDodged's success. Behind the Multicast's gate, a handler with UseDelayedDodgeText false raises
// SpawnDodgePopText(HitActor) at once @8142-8185, the DODGED text the others raise at the overlap's end (dodgeTick).

/// `spawnDodgeEffect`.
pub fn spawn_dodge_effect(w: &mut World, host: ActorRef, vic: FighterId, tick: i32) {
    let delayed = uses_delayed_dodge_text(w, host);
    let Some(d) = dodge_of(w, host) else { return };
    if fx_gate(d, tick) {
        push_dodge_effect(w, vic, delayed);
    }
}

/// The handler's burst gates (DODGE_FX_GATE): true when they were open (they close for 0.2 s).
pub(super) fn fx_gate(d: &mut DodgeState, tick: i32) -> bool {
    let gate = latent_frames(0.2);
    let tick = crate::real(tick);
    if tick < d.fx_gate {
        return false;
    }
    d.fx_gate = tick + gate;
    true
}

/// SpawnDodgeEffect on the dodger `vic`, and the DODGED text at once for a handler without UseDelayedDodgeText.
pub(super) fn push_dodge_effect(w: &mut World, vic: FighterId, delayed: bool) {
    let me = w.fighter_mut(vic);
    let fighter = me.id;
    me.events.push(Event::EvadeFx { fighter });
    me.events.push(Event::Sound {
        fighter,
        ev: crate::name!("ui_ability_evade"),
        x: None,
        y: None,
        hit: None,
        pooled: false,
        key: None,
    });
    if !delayed {
        // @8185
        me.events.push(dodged_text(fighter));
    }
}

/// The DODGED pop text of fighter `fighter`.
pub(super) fn dodged_text(fighter: Fid) -> Event {
    Event::PopText { fighter, kind: PopKind::Dodged, stacks: 0.0, gain: None, params: None }
}

/// `dodgeOver`: a call of `host`'s pfgDoDamage on a fighter that is not invulnerable: its
/// entry goes @782 (and the hit box's next update over it, should it be invulnerable again, is taken as a new
/// overlap).
pub fn dodge_over(w: &mut World, host: ActorRef, vic: FighterId) {
    let vid = w.fighter(vic).id;
    if let Some(Some(d)) = dodge_slot(w, host) {
        d.fighters.shift_remove(&vid);
    }
}

// ---- the DODGED text
//
// Comp_Pawn_HitBoxHandler ReceiveTick U@8263 (authority U@8325): for each key of DodgingFighters (Map_Keys U@8346)
// CheckDodgingFighterOverlap U@4985 (@0-551: GetOverlappingActors(BaseFighter_C) of every key of HitBoxesToDamage); a
// fighter over none of them: Map_Remove U@5115 and, with UseDelayedDodgeText U@5175 (class default true; false on the
// handler templates of HarleyJackInTheBox and HarleyBomb, whose text comes at the dodge itself through
// SpawnDodgeEffectRatelimited U@8093-8208: spawnDodgeEffect), SpawnDodgeTextRateLimited(fighter) U@5244. Whether he is
// still invulnerable is not asked, and the removal at pfgDoDamage @782 (dodgeOver, and attackDodged's `e.id = null`:
// the dodge ended in a hit, or a box with another AttackID came) raises nothing.
// SpawnDodgeTextRateLimited U@5681-5730: a gate (IsClosed_1) that closes, calls SpawnDodgeTextMulticast and opens
// behind Delay(0.2) (resumes at U@566). SpawnDodgeTextMulticast U@5527-5576: a second gate (IsClosed) of the same kind
// (U@543) around SpawnDodgePopText U@5553. Both are the handler's own variables, so one text per attacking handler per
// 0.2 s whoever dodged; a fighter removed while a gate is closed has lost his text (the entry is gone). Where every
// machine runs the whole sim (the port offline and online) the two close in one call and their Delays, made in one
// call, end in one latent pass: one frame number holds both.
// The Delay is latentFrames(0.2) frames from the tick that closed the gate to the first tick that finds it open: a
// component runs ReceiveTick and then its latent actions with the world delta, so the frame the Delay is made in counts
// (the component tick, then its latent actions).
// Unverified: the pass runs once at the end of the frame, behind every overlap update; where the handler's tick falls
// among them is not read (the text's frame is within one of the build's).
// Deviation: "overlaps a hit box" is what the world's tests see (the host's active hit boxes over the fighter's hurt
// shapes, behind their own gates: a fighter's HitOnlyOneFighter box that has hit somebody no longer counts); the
// build's GetOverlappingActors also sees any other component of the pawn that answers the hit box's channel, so its
// text can come later.
// A dead host gets no pass: a destroyed actor's handler never ticks again and nothing on its destroy raises the text.
// Map_Keys order is taken as this map's insertion order (it decides who gets the text when two fighters leave one
// host's boxes in the same frame).

/// `dodgeTick`: once a frame for every live host that can hold the map, behind the frame's
/// overlap tests. Nothing is made here but the event of a text, pushed to `events`.
pub fn dodge_tick(w: &mut World, host: ActorRef, tick: i32, events: &mut Vec<Event>) {
    // DODGE_TEXT_GATE
    let gate = latent_frames(0.2);
    if !matches!(dodge_slot(w, host), Some(Some(h)) if !h.fighters.is_empty()) {
        return;
    }
    let text = uses_delayed_dodge_text(w, host);
    // (the port's own Parry: a parrier's PARRIED stands in its DODGED's place)
    let parried: Vec<Fid> = if w.setup.parry { crate::combat::parry::parrying(w) } else { Vec::new() };
    let Some(Some(h)) = dodge_slot(w, host) else { return };
    let t = crate::real(tick);
    for (&vic, e) in &mut h.fighters {
        // dodgePass
        if e.id.is_none() || e.at == tick {
            continue;
        }
        // U@5115
        e.id = None;
        // U@5175, U@5681 / U@5527
        if !text || t < h.gate {
            continue;
        }
        h.gate = t + gate;
        // SpawnDodgePopText U@5553
        if !parried.contains(&vic) {
            events.push(dodged_text(vic));
        }
    }
}
