//! A fighter's life in the match: ring-outs, respawns and their states.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- life

/// `pawnGone`: true inside `spawn`'s buff ends, the ends of a pawn that is gone.
pub fn pawn_gone(w: &World) -> bool {
    w.scratch.pawn_gone
}

/// `pawnDeath`: the pawn's own part of a death (`World.koFighter`), after BaseFighter's.
pub fn pawn_death(w: &mut World, f: FighterId) {
    if let Some(h) = w.fighter(f).hooks.char.death {
        h(w, f);
    }
}

/// The base definition's HoldingItemOverride pack (`f.nav.hold` of the class defaults' navigation set).
pub(super) fn base_hold_pack(w: &World, f: FighterId) -> Vec<anim::HoldOverride> {
    let def = &common::char_data(w, w.fighter(f).base_ch).def;
    def.nav
        .hold
        .iter()
        .map(|h| anim::HoldOverride {
            air: h.air,
            dir: h.dir,
            montage: h.montage.as_deref().map_or(Name::NONE, |m| common::lit(w, m)),
        })
        .collect()
}

/// `spawn`.
pub fn spawn(w: &mut World, f: FighterId, x: Real, y: Real, facing: Real) {
    anim::stop_montage(w, f, None, None);
    // The deferred ends of the stopped montage are not dropped: a sound or VFX would be left on, a move command would
    // run on (its NotifyEnd's CompleteMoveCommand, ahead of the others as the dispatch has it: terminateFading).
    let move_ends = std::mem::take(&mut w.fighter_mut(f).branching.pending_move_ends);
    for idx in move_ends {
        moves::complete_remove_move(w, f, idx);
    }
    let late = std::mem::take(&mut w.fighter_mut(f).branching.pending_ends);
    for (n, idx) in late {
        anim::end(w, f, n, idx);
    }
    // The despawns those ends asked for are served here, before the requests are emptied below.
    // The build's AnimNotify_Spawner end destroys its actors in the call; the port queues them for the
    // World's request pass, which this fighter's requests would no longer reach. A request queued earlier in the frame
    // goes with them.
    crate::world::spawning::serve_despawns(w, f);
    {
        let fm = w.fighter_mut(f);
        fm.controls.recent_attacks.clear();
        fm.controls.attack_spam_times.clear();
        fm.controls.spam_delayed = None;
        fm.controls.rot_lock_until = -1.0;
        fm.montages.dash_montage = None;
    }
    anim::clear_fading(w, f);
    anim::clear_grouped(w, f);
    {
        let fm = w.fighter_mut(f);
        fm.body.x = x;
        fm.body.prev_x = x;
        fm.body.ak_x = x;
        fm.body.y = y;
        fm.body.prev_y = y;
        fm.body.ak_y = y;
        fm.body.vx = 0.0;
        fm.body.vy = 0.0;
    }
    fighter::set_facing(w, f, facing);
    let has_aimer = {
        let fm = w.fighter_mut(f);
        fm.requests = Requests::default();
        fm.moves.pull = None;
        fm.moves.force_move = None;
        fm.moves.force_finish = None;
        let a = &mut fm.team.ally;
        a.reached = false;
        a.shield = 0.0;
        a.launch = 0.0;
        a.reach = 0.0;
        a.vfx = 0.0;
        a.buff = 0.0;
        a.move_id = 0;
        a.vfx_born = -1.0;
        fm.items.aimer.is_some() || fm.items.aimer_under.is_some()
    };
    // The aimers go with the spawned actors (Comp_Spawner OnBaseFighterReset -> DestroyActorsOnEndPlay @9135); each
    // one's EndPlay calls ResetAim. ProjectileAimVector itself is left to the decay.
    if has_aimer {
        reset_aim(w, f);
    }
    {
        let fm = w.fighter_mut(f);
        fm.items.aimer = None;
        fm.items.aimer_under = None;
        fm.items.held_item = None;
        fm.items.item_holstered = false;
    }
    defense::reset_rage(w, f);
    // No stun pick at a respawn: ResetFighterLogic (BaseFighter @773 RemoveHitstunFromKnockBack, @809
    // RemoveHitStunFromBuff) ends the stun and reads no buff.
    // Deviation: the buffs still there (DestroyBuffWhenOwnerDefeated false, or put on after the defeat) end
    // here together without the pick an EndPlay makes among the others; the build's graph ends none at a respawn.
    w.scratch.pawn_gone = true;
    let mut i = 0;
    while let Some(b) = w.fighter(f).buffs.buffs.get(i) {
        i += 1;
        let (cls, serial) = (b.cls, b.serial);
        let r = BuffRef { fighter: f, serial };
        buffs::rescue_end(w, f, cls);
        buffs::fire_end(w, f, r);
        let live = w.fighter(f).buffs.buffs.iter().find(|b| b.serial == serial).is_some_and(|b| b.frames > 0.0);
        if live && let Some(end) = w.registry.buffs.get(w.names.str(cls)).and_then(|e| e.hooks.end) {
            end(w, f, r);
        }
    }
    // OnExitedArena already ended attached holds. Also clean up a reset without a ring-out.
    // Skip the release check for a pawn that is gone (the respawn places it).
    holds::hold_end(w, f, false);
    w.scratch.pawn_gone = false;
    let victims = w.fighter(f).holds.hold_victims.clone();
    for v in victims {
        if w.fighter(v).holds.hold.as_ref().is_some_and(|h| h.bound) {
            holds::end_hold_buff(w, v);
        }
    }
    {
        let fm = w.fighter_mut(f);
        fm.holds.hold_hits.clear();
        fm.buffs.buff_stunned = false;
        fm.buffs.grappled = false;
        // Dead is MOVE_None, and the respawn sets Falling (ResetFighterLogic @392).
        fm.moves.move_none = false;
        fm.buffs.buff_stun = 0.0;
        fm.buffs.struggle = None;
        // DestroyBuffWhenOwnerDefeated.
        fm.buffs.buffs.clear();
        fm.buffs.speed_mod = 1.0;
        fm.moves.speed_override = None;
    }
    buffs::set_size_scale(w, f, 1);
    w.fighter_mut(f).abilities.cooldown_multiplier = 1.0;
    // The packs leave through their owners' ends, each a Comp_Armor RemoveArmor -> HandleRemoveArmorPack ->
    // RemoveArmorVisibility (@1607): AnimNotify_Armor's NotifyEnd at the stopMontage above, Buff_ArmorPack's and the
    // other buffs' EndPlay in the loop above (DestroyBuffWhenOwnerDefeated), so ArmorVisibilityCount is back at 0
    // here as in the build. Comp_Armor has no reset of its own (its remove-all loop U@574-897 is
    // ArmorBreakMulticast's). Deviation: a pack whose owner the port has not ended by now (an actor's, a class not
    // ported) is taken out here through the same HandleRemoveArmorPack, so the count follows the packs; the build's
    // would stay.
    while let Some(kind) = w.fighter(f).armor.armor_packs.first().map(|p| p.kind) {
        defense::remove_armor(w, f, kind);
    }
    // RespawnCharacter sets the location with no floor read; the CMC then finds the floor under him: the highest
    // walking box under the start (Trophy 2's Player2 is over Floor2, a stage solid), World.ground when none of the
    // solids is.
    let under = body::floor_under_base(w, f, x, y);
    w.fighter_mut(f).platforms.base = under;
    let grounded = y <= fighter::stand_y(w, f) + 1.0;
    fighter::set_grounded(w, f, grounded);
    if grounded {
        let sy = fighter::stand_y(w, f);
        let b = &mut w.fighter_mut(f).body;
        b.y = sy;
        b.prev_y = sy;
        b.ak_y = sy;
    }
    let stunned = {
        let fm = w.fighter_mut(f);
        let p = &mut fm.platforms;
        p.dropping_down = false;
        p.evading_through_platform = false;
        p.down_press_count = 0;
        p.down_press_active = false;
        p.down_window_tick = -1;
        // Until the next pawn tick: a spawn point is in the air over the stage.
        p.plat_ignored = -1;
        std::mem::replace(&mut fm.attackers.stun_source, false)
    };
    // Deviation: the hitstun source of a fighter that dies in hitstun is taken to end here (the build's
    // HitstunTimer outlives the ring-out and ends the source when it fires).
    if stunned {
        hit::stun_changed(w, f, false);
    }
    // ResetFighterLogic @773 RemoveHitstunFromKnockBack reaches the hitstun end with no source left (HitstunHandler
    // @7427-7563 -> @1132), whose broadcast runs a knockback hit's HitStunEnded binding: unbound (@12013), its
    // StopAnimMontage(null) (@12054) taken by the stopMontage above.
    w.fighter_mut(f).attackers.hit_stun_ended_bound = false;
    // The same broadcast's pawn bindings (CharHooks.hitStunEnded).
    if let Some(h) = w.fighter(f).hooks.char.hit_stun_ended {
        h(w, f);
    }
    {
        let fm = w.fighter_mut(f);
        let h = &mut fm.hit;
        h.hitpause = 0.0;
        h.hitstun = 0.0;
        h.true_hitstun = 0.0;
        h.hitstun_paused = false;
        h.hitstun_pending = false;
        h.hitstun_rate = 0.0;
        h.hitstun_counted = 0.0;
        h.kb_mode = false;
        h.can_bounce_no_hitstun = false;
        h.free_launch = false;
        // The mesh at (0, 0, MeshStartZLocation). At a respawn it is the build's too, a timer tick later:
        // ResetFighterLogic @732 Comp_HitPause.SetHitPauseTime(0.0) is a hit pause of 0.01 s (Comp_HitPause ubergraph
        // @1283-1368: SelectFloat(Time, 0.01, Time > 0) into SetHitPauseTimeMulticast), whose timer ends in
        // OnHitPauseEnd @514 -> BPI_HitPauseEnd -> BFHitPauseEnd @143454, the write of X 0 (not when bIsCrouched). A
        // new pawn (resetMatchState) has its CDO's X instead. Deviation: that 0.01 s pause itself is not played at a
        // respawn.
        h.mesh_x = 0.0;
        h.mesh_z = 0.0;
        h.bounce_z_offset = 0.0;
        h.bouncing = false;
        // That pause's end broadcasts OnIsBouncing(0).
        h.anim_bounce = None;
        h.floor_bounce_hurt = false;
        h.launch = None;
        h.di_stick = None;
        fm.react.bounce_pitch = 0.0;
        // Comp_Actor_MoveCommandManager is not reset (ResetFighterLogic calls nothing of it and it binds no reset): it
        // ticked through the death (duringPhysicsTick), and the end of a command the stop above completed (MoveEnd)
        // runs at its next tick (tickMoveCmds: the terminal velocity, the stop impulse, NetFriction, MaxAcceleration
        // 4096). SetMovementMode(Falling) @392 ends a flight.
        let m = &mut fm.moves;
        m.flying = false;
        m.fly_input = None;
        // The CMC's pending launch went with MOVE_None (PerformMovement's early exit, ClearAccumulatedForces); the
        // FMC's stored NetImpulse (+0xb64) and NetFriction stay for the first move after the respawn (nothing resets
        // them).
        m.impulse = None;
        m.hit_launch = false;
        m.ground_jump = None;
        let a = &mut fm.air;
        a.dash_tick = -1e9;
        a.last_direction = 0.0;
        a.move_in = 0.0;
        a.last_move_in = 0.0;
    }
    moves::reset_air(w, f, false, true);
    {
        let a = &mut w.fighter_mut(f).air;
        a.fall_lat_friction = 0.0;
        a.air_control_gate = true;
        a.dash_fall_gate = false;
        a.time_in_air = 0.0;
    }
    if grounded_now(w, f) {
        let idle = fighter::anim_set_def(w, f).idle.as_deref().map_or(Name::NONE, |s| common::lit(w, s));
        anim::set_loco(w, f, idle, 1.0, None, None);
    } else {
        let a = anim::fall_anim(w, f);
        let r = anim::fall_rate(w, f);
        anim::set_loco(w, f, a, r, None, None);
    }
    let g = grounded_now(w, f);
    let sm = &mut w.fighter_mut(f).sm;
    sm.gs = if g { GroundState::Idle } else { GroundState::Fall };
    sm.gs_time = 0.0;
    sm.sm_active.clear();
    sm.sm_times.clear();
    sm.gs_rel = 1.0;
}

pub(super) fn grounded_now(w: &World, f: FighterId) -> bool {
    fighter::grounded(w, f)
}

/// `resetMatchState`: a fresh fighter (`World.reset` stands in for a new match).
pub fn reset_match_state(w: &mut World, f: FighterId) {
    // ReadyForIntro's AddInvisibility, which World.reset has written before this call.
    let intro = w.fighter(f).vis.invisible;
    // ... and its mesh at the CDO's RelativeLocation. Unverified: `ch.meshX` of the fighter's
    // size-scaled definition copy may be the source; the character's own definition is read (the two agree at size
    // scale 1).
    let mesh_x = common::data_of(w, f).def.mesh_x;
    let (cap_half, cap_radius) = {
        let d = &common::char_data(w, w.fighter(f).base_ch).def;
        (d.cap_half, d.cap_radius)
    };
    let hold_pack = base_hold_pack(w, f);
    {
        let fm = w.fighter_mut(f);
        fm.jump.double_jump_gate = Default::default();
        fm.evade.gate = Default::default();
        fm.hit.in_hit_pause_pose = false;
        fm.hit.queued_hit_pause = 0.0;
        fm.air.air_attack_available = true;
        fm.air.air_attack_delay = 0.0;
        let e = &mut fm.evade;
        e.evade_count = 0.0;
        e.evade_invuln_time = C::EVADE_INVULN;
        e.evade_invuln = 0.0;
        e.last_evade_spent_meter = false;
        e.evade_regen_start = -1.0;
        e.evade_regen_once = false;
        e.evade_crouch_rate = false;
        // A reset stands for new pawns; the blast boxes' list held the old one ...
        fm.life.cant_die = false;
        // ... and a new pawn's capsule has its collision ...
        fm.capsule.capsule_off = false;
        // ... and CanWallBounce? at its class default (true) ...
        fm.hit.no_wall_bounce = false;
        // ... and the CMC's bCanWalkOffLedges at its template's (true) ...
        fm.platforms.no_walk_off_ledges = false;
        // ... and AirSpecialMax at its class default ...
        fm.air.air_special_max_set = None;
        fm.hit.mesh_x = crate::math::narrow(mesh_x);
        // ... and its ArmorShake timeline stopped ...
        fm.hit.armor_shake = None;
        // ... with the class defaults' navigation set (a character that swaps it sets its own in `matchReset`) and a
        // BranchManager that counts no active attack.
        fm.anim.nav = anim::SetRef::Base;
        fm.anim.hold_pack = hold_pack;
        fm.charge.attack_is_active = 0;
        fm.charge.anim_attack_off = 0;
        // ... and isCrouching / isCrouchingFX at their class defaults (false), no crouch owed to a dispatch.
        fm.crouch.crouching = false;
        fm.crouch.crouch_fx = false;
        fm.crouch.crouch_owed = false;
        // ... whose SameAttackBlocked is the class default, and an empty Comp_AbilityOverrideManager.OverridePacks.
        let b = &mut fm.branching;
        b.same_attack_blocked = false;
        b.button_states = None;
        b.override_packs = None;
        b.foreign_wins = None;
        // ... and no CurrentMontage.
        b.branch_montage = None;
        // ... with the CollisionCylinder template's size and BlockLandReset at its class default (a respawn writes
        // neither: the pawn is kept, and only AnimNotify_SupermanFlight's End puts them back).
        fm.capsule.cap_half_u = crate::math::narrow(cap_half);
        fm.capsule.cap_radius_u = crate::math::narrow(cap_radius);
        fm.capsule.cap_resized = false;
        fm.crouch.block_land_reset = false;
        // ... with an empty Comp_Spawner.IsEquippedComponents and no actor bound to its JumpPressedDispatch.
        // (CrouchLocked: `spawn` stops the montage and runs its notify ends, AnimNotify_Crouch's among them.)
        fm.pose.equipped.clear();
        fm.frame.jump_listeners.clear();
    }
    // ... and an anim instance with no active sequence state.
    anim::seq_reset(w, f);
    // A new pawn's Comp_FighterVisibilityManager, after the old anim instance's teardown (seqReset: its active states'
    // ends, a ReverseAtNotifyEnd sub-mesh end among them, belong to the old pawn):
    // Comp_Pawn_SkinManager.ApplySkinToPawn's SetupInitialVisibility (the skin's initial sub-mesh set,
    // InvisibilityCount 0) and an empty BlendOutDependentNotifies, then ReadyForIntro's AddInvisibility.
    // PandaGameMode SpawnCharacter's SetRotationLogic (@1812) comes after: the character's `matchReset`.
    {
        // A new pawn's ArmorVisibilityCount (class default 0).
        let a = &mut w.fighter_mut(f).armor;
        if a.armor_vis.is_some() {
            a.armor_vis = Some(0.0);
        }
    }
    anim::setup_initial_visibility(w, f);
    if intro {
        anim::add_invisibility(w, f);
    }
    w.fighter_mut(f).pose.blend_out_subs.clear();
    reset_combat_state(w, f);
    let fm = w.fighter_mut(f);
    // A new pawn's CDO value (the respawn leaves it).
    fm.attackers.zero_out_vel_for_kb = false;
    // A fresh fighter has not run UpdateAirControl: the stock AirControlBoostMultiplier 2 stays until the first
    // ResetAirControl (hitstun end, respawn). Read from game memory after a Lab reset.
    fm.air.air_control = C::AIR_CONTROL;
    fm.air.air_boost_mult = C::AIR_CONTROL_BOOST_MULT;
    fm.life.ko_hitstun = 0.0;
    // A fresh pawn's world-clock stamps are the class default 0 (none set in the class defaults).
    fm.hit.hitstun_end_time = 0.0;
    fm.hit.last_hitstun_time = 0.0;
    fm.evade.last_evade_time = 0.0;
    fm.jump.last_jump_time = 0.0;
    fm.air.dash_game_time = 0.0;
    fm.charge.charge_start_time = 0.0;
    fm.hit.prev_bounce_time = 0.0;
    fm.charge.set_charge_ui((0.0, 0.0));
    // Class default.
    fm.jump.jump_stop_gate = false;
    fm.jump.end_jump_latent = false;
    fm.moves.net_gravity = None;
    // A new movement component (resetForRespawn keeps it).
    fm.moves.gravity_override = false;
    // Class default.
    fm.moves.gravity_mod_count = 0;
    fm.moves.gravity_scale = C::GRAVITY_SCALE;
    // A new pawn's layer instance: the class default.
    fm.react.fall_lean = 0.0;
}

/// The room's protection includes the initial delay before attacks can cancel it.
pub(crate) fn protection_frames(w: &World) -> Real {
    match w.setup.physics.respawn_protection {
        0 => math::round((C::SPAWN_INVULN_DELAY + C::SPAWN_INVULN) * 60.0),
        n => Real::from(n - 1) * 60.0,
    }
}

/// SetInvulnerableCount(0), then SpawnInvulnerability: AddInvulnerability and the 0.03 s Delay, and
/// SpawnInvulnerabilityVisuals: PS_Invulnerability on the active mesh (CancelInvuln's DestroySpawnVFX ends it) and
/// sfx_shared_combat_invulnerability_alt on the fighter's Ak component. A respawn's, and a Waves enemy's at its spawn
/// (`modes::waves`).
pub fn spawn_invulnerability(w: &mut World, f: FighterId) {
    control::clear_invuln(w, f);
    let frames = protection_frames(w);
    if frames == 0.0 {
        return;
    }
    control::enable_invulnerability_raw(w, f);
    w.fighter_mut(f).invuln.invuln = frames;
    let fighter = fid(w, f);
    push(w, f, Event::SpawnFx { fighter, on: true });
    let ev = SFX_INVULNERABILITY;
    sound(w, f, ev, None);
}

/// `resetForRespawn`: after `spawn` at the Respawn point, ResetFighterLogic, a fast
/// downward launch and spawn invulnerability (SpawnInvulnerability after a 0.03 s delay).
pub fn reset_for_respawn(w: &mut World, f: FighterId) {
    // Read by PandaGameMode before RespawnCharacter.
    let killer = w.fighter(f).attackers.most_recent_attacker;
    hit::reset_damage(w.fighter_mut(f));
    // ResetFighterLogic @305 Comp_FighterVisibilityManager.Reset: SetupInitialVisibility again, the pawn's
    // non-primary sub-meshes hidden and InvisibilityCount 0, ahead of the pawn's own reset (OnFighterReset @1106,
    // `hooks.reset` below). RespawnCharacter's K2_SetActorTransform comes after BPI_ResetFighter (@432 / @1056) and
    // calls no SetRotationLogic: a sub-mesh a turn sets (Wonder Woman's LeftHair / RightHair, both primary) is shown
    // until the next turn.
    anim::setup_initial_visibility(w, f);
    // ResetFighterLogic: Comp_Armor.ClearTempHealth (Map_Clear @76), then @117.
    w.fighter_mut(f).stats.clear_temp_health();
    defense::temp_health_visuals(w, f);
    // Velocity set directly; the first NewFallVelocity clamps it to the terminal.
    w.fighter_mut(f).body.vy = C::RESPAWN_VELOCITY_Z;
    // RemoveHitstunFromKnockBack runs the HitstunHandler end sequence: BPI_SetTerminalVelocity(true, 0, false).
    // ResetFighterLogic -> ResetWallFatigue.
    if w.fighter(f).wall.wall_sliding {
        moves::wall_slide_off(w, f);
    }
    moves::set_terminal(w, f, true, 0.0, false);
    {
        // ResetFighterLogic 1047-1080.
        let fm = w.fighter_mut(f);
        fm.fast_fall.ff_mult = false;
        fm.jump.crouch_jump = false;
    }
    // IsFastFalling = false @1069 (the FastFallLanded broadcast's).
    moves::fast_fall_end(w, f);
    // ResetFighterLogic @447.
    control::reset_abilities(w, f);
    // (the port's own Parry: a KO ends a parry, its invulnerability with the count's 0 below)
    w.fighter_mut(f).evade.parry = crate::combat::parry::Parry::default();
    // SetInvulnerableCount(0) at the KO, then SpawnInvulnerability (@845).
    spawn_invulnerability(w, f);
    // @859 Comp_Pawn_PerkManager.ResetFighter -> Add: the perk buffs again, after SpawnInvulnerability and before the
    // DamageManager reset (@923, resetCombatState below), ResetWallFatigue (@1092) and OnFighterReset (@1106, the
    // character's reset hook). Deviation: the passives' reset (TeamIndexSetOnSpawn @633, before these) runs after
    // this call in the port (World.respawn).
    perks::add_perks(w, f, false);
    // @1092.
    moves::reset_wall_fatigue(w, f);
    // OnFighterReset (@1106): Pawn_C017 ResetFighterMulticast @21829 and the component's OnOwnerReset (fuel full,
    // ResetRage(true)); Comp_HoldCharge's OnOwnerReset (ClearCharges), bound at its BeginPlay ahead of the pawn's.
    hits::clear_charges(w, f);
    if let Some(h) = w.fighter(f).hooks.char.reset {
        h(w, f);
    }
    // The other pawns' bindings of this OnFighterReset (Comp_StevenShield OnAllyRespawn).
    let mut i = 0;
    while let Some(&o) = common::peers(w).get(i) {
        i += 1;
        if o != f
            && let Some(h) = w.fighter(o).hooks.char.other_reset
        {
            h(w, o, f);
        }
    }
    {
        // ResetFighterLogic @378 BFReset Gravity: NetGravity(BFDefaultGravityScale), GravityModifierCounter = 0. A
        // gravity override that stands (gravityOverride, kept) gives this NetGravity one move, then 1.0 again.
        let fm = w.fighter_mut(f);
        fm.moves.net_gravity = Some(C::GRAVITY_SCALE);
        fm.moves.gravity_mod_count = 0;
        fm.wall.no_wall_slide_until = -1;
    }
    // RemoveHitstunFromKnockBack runs the hitstun end path even with no hitstun left: BPI_ResetAirControl.
    moves::update_air_control(w, f, C::AIR_CONTROL);
    {
        let fm = w.fighter_mut(f);
        fm.evade.evade_count = 0.0;
        fm.evade.evade_invuln = 0.0;
        let b = &mut fm.branching;
        b.queued = None;
        b.late_branch = None;
        b.late_auto = None;
        // The maps' windows of another anim instance go with them (sameAttackBlocked stays).
        b.foreign_wins = None;
        fm.montages.dash_montage = None;
    }
    anim::clear_fading(w, f);
    anim::clear_grouped(w, f);
    {
        let fm = w.fighter_mut(f);
        fm.hit.in_hit_pause_pose = false;
        fm.hit.queued_hit_pause = 0.0;
    }
    reset_combat_state(w, f);
    // PandaGameMode SpawnAndInitPlayer after RespawnCharacter: pfgPlayVO(respawn, the killer's GetVOTagForEnemies
    // (@2299, LocalKiller.Comp_Actor_VO) or NoAttacker, AlwaysPlayVO true; @2366).
    let data = Arc::clone(&w.data);
    let tag = match killer {
        Some(k) => vo_tag_in(&data, w, k, false),
        None => "NoAttacker",
    };
    play_vo(w, f, crate::name!("respawn"), &[tag], true);
}

/// `resetCombatState`.
pub fn reset_combat_state(w: &mut World, f: FighterId) {
    {
        let fm = w.fighter_mut(f);
        fm.evade.dodged_successfully = false;
        let d = &mut fm.decay;
        d.attack_count = 0;
        d.landed_attack_ids.clear();
        d.has_hit_a_fighter = false;
        // BPI_ResetAttackData (ResetFighterLogic).
        d.attack_decay.clear();
        d.current_decay_sequence = 0;
        d.landed_decay_sequences.clear();
    }
    // The respawn's RemoveHitstunFromKnockBack runs the hitstun end sequence, which clears the combo resistance map.
    hit::reset_combo_res(w, f);
    let fm = w.fighter_mut(f);
    let a = &mut fm.attackers;
    a.di_combo = 0.0;
    a.combo_reset_tick = -1;
    a.most_recent_attacker = None;
    a.assist_attacker = None;
    // DamageManager ResetFighter @33.
    a.most_recent_friendly_fire = None;
    // ResetFighterLogic @773: RemoveHitstunFromKnockBack with no source left clears PreviousAttacker (HitstunHandler
    // ubergraph 7427-7530) and runs the hitstun end (1821-1908: HitByMultipleAttackers, ForceAdditiveKnockback);
    // DamageManager ResetFighter @44-55 clears HitStunnedBeforeHit and HitByMultipleAttackers. Neither writes
    // ZeroOutVelocityForKnockback.
    a.previous_attacker = None;
    a.hit_by_multiple_attackers = false;
    a.force_additive_kb = false;
    a.hit_stunned_before_hit = false;
    let h = &mut fm.hit;
    h.prev_bounce_time = 0.0;
    h.rapid_bounce_count = 0;
    h.base_vx = 0.0;
    h.base_vy = 0.0;
    h.add_kb_vx = 0.0;
    h.add_kb_vy = 0.0;
    h.bounce_fx_until = -1e9;
}
