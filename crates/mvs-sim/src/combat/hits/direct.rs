//! A fighter's own hits: the direct hit, the hit box handler's, a refused hit and the hit's direction.

#[allow(clippy::wildcard_imports)]
use super::*;

/// `directHit`: a fighter's pfgDoDamage called by a notify with its own packet and no
/// hit box: no charged time, the packet's AttackID and AttackTag None, at the victim.
pub fn direct_hit(w: &mut World, att: FighterId, vic: FighterId, p: &HitPacket) {
    let at = V2 { x: w.fighter(vic).body.x, y: w.fighter(vic).body.y };
    let none = crate::name!("None");
    apply_hit(w, att, vic, p, 0.0, p.attack_id.unwrap_or(0), none, at, false, None);
}

/// `handlerHit`: a fighter's pfgDoDamage through another actor's hit box component (the
/// driver's handler with the car's HitCollision): the fighter is the dealer, with a hit box, no charged time, the
/// packet's AttackID, at `at`.
pub fn handler_hit(w: &mut World, att: FighterId, vic: FighterId, p: &HitPacket, name: Name, at: V2) {
    w.fighter_mut(att).frame.hit_this_frame = true;
    w.fighter_mut(vic).frame.hit_this_frame = true;
    apply_hit(w, att, vic, p, 0.0, p.attack_id.unwrap_or(0), name, at, true, None);
}

/// `refusedAllyHit`: a fighter's pfgDoDamage with its own packet and no hit box on a team
/// mate: DamageAndLaunch's refused path (refused_damage_and_launch), then NotifyAllyOfHit (the ally's HitByAlly and
/// the dealer's HitAlly). `wall_bounce`: pfgDoDamage's IsWallBounce; `dealer`: the DamageDealer actor when it is not
/// `att`.
pub fn refused_ally_hit(
    w: &mut World,
    att: FighterId,
    vic: FighterId,
    p: &HitPacket,
    wall_bounce: bool,
    dealer: ActorRef,
) {
    if invulnerable(w.fighter(vic)) {
        crate::fighter::common::warn_once(w, crate::name!("refusedAllyHit: an invulnerable ally is not ported"));
        return;
    }
    let p = buff::apply_dealt_damage_mods(w, att, ActorRef::Fighter(vic), p, false);
    let at = V2 { x: w.fighter(vic).body.x, y: w.fighter(vic).body.y };
    refused_damage_and_launch(w, att, vic, &p, at, false, None, wall_bounce, dealer);
    // NotifyAllyOfHit needs Victim != Instigator (@21344).
    if vic == att {
        return;
    }
    w.fighter_mut(att).decay.recent_hit_actor = Some(ActorRef::Fighter(vic)); // @433
    if buff::hit_by_ally_bound(w, vic) {
        let arg = BuffSignalArg { hit: Some(Box::new(p.as_ref().clone())), dealer: Some(att), ..Default::default() };
        buff::buff_signal(w, vic, BuffSignal::HitByAlly, arg);
    }
    // The HitAlly broadcast @886 of att's own handler: its Comp_Actor_VO, then the pawn's listeners.
    if dealer == ActorRef::Fighter(att) {
        crate::fighter::match_side::set_help_vo_tags(w, att, vic);
    }
    if let Some(h) = w.fighter(att).hooks.char.hit_ally {
        h(w, att, vic);
    }
}

/// `refusedDamageAndLaunch`: DamageAndLaunch @15630 of a fighter's handler on a victim
/// CanBeHitBy refuses (@718 -> @8047), with the packet after the dealt mods: CalculateArmor @7560, the
/// DamageManager's HitByAlly broadcast @8047, then with ForceKnockback @8093 the taken pass and the knockback path
/// @3222; without, nothing more (pop_flow @8140).
/// Not ported: VacuumInfo is not taken here (warned; no such packet reaches a team mate).
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub fn refused_damage_and_launch(
    w: &mut World,
    att: FighterId,
    vic: FighterId,
    p: &HitPacket,
    at: V2,
    hit_box: bool,
    open: Option<&OpenPose>,
    wall_bounce: bool,
    dealer: ActorRef,
) {
    let lv =
        if p.vacuum_knockback.unwrap_or(false) { Some(legacy_vacuum(w, att, body_at(w, vic), p, open)) } else { None };
    let mut q = p.clone();
    if let Some(l) = &lv {
        q.base_knock_back = Some(l.bkb);
        q.knock_back_scaling = Some(1.0);
    }
    let p = &q;
    let ca = &w.fighter(att).charge;
    let charge_dmg_mult = if wall_bounce { 1.0 } else { ca.charge_dmg_mult };
    let charge_mult = if wall_bounce { 1.0 } else { ca.charge_mult };
    let ar = crate::combat::defense::calculate_armor(
        w,
        vic,
        p.damage.unwrap_or(0.0) * charge_dmg_mult,
        p.base_knock_back.unwrap_or(0.0),
        p.hit_stun_mult.unwrap_or(1.0),
        charge_mult,
        p.armor_pierce.unwrap_or(false),
        Some(att),
        Some(at),
    );
    // @8047: the DamageManager's HitByAlly, LocalHitInformation as CalculateArmor left it.
    if buff::hit_by_ally_bound(w, vic) {
        let mut hit = p.clone();
        hit.damage = Some(ar.damage);
        hit.base_knock_back = Some(ar.kb);
        hit.hit_stun_mult = Some(ar.hs);
        let d = if dealer == ActorRef::Fighter(att) { Some(att) } else { None };
        let by = crate::fighter::common::actor_by(w, dealer, Some(att));
        let arg = BuffSignalArg { hit: Some(Box::new(hit)), dealer: d, by: Some(by), ..Default::default() };
        buff::buff_signal(w, vic, BuffSignal::DamageHitByAlly, arg);
    }
    if !p.force_knockback.unwrap_or(false) {
        return;
    }
    let feedback = HitScope::begin(w, Some(att), vic);
    if p.vacuum_info.as_ref().is_some_and(|v| v.use_vacuum_knock_back.unwrap_or(false)) {
        crate::fighter::common::warn_once(w, crate::name!("refusedDamageAndLaunch: a VacuumInfo packet is not ported"));
    }
    // pfgDoDamage's direction, as apply_hit's: HitBoxDamage names it KnockBackDirectionVector, a Hitframe
    // KnockBackDirection.
    let d = p.knock_back_direction_vector.or(p.knock_back_direction);
    let lvd = lv.as_ref().map(|l| (l.dx, l.dy));
    let d0 = fighter_hit_dir(w, att, vic, p, d, at, hit_box, lvd, open);
    // No charged time here: HitPauseTime is the packet's.
    let x = taken_in(ar.damage, p.knock_back_scaling.unwrap_or(0.0), ar.hs, p.hit_pause_time.unwrap_or(0.0), d0, p);
    let t = self_taken_mods(w, vic, att, x, hit_box, p, dealer);
    let (bscale, bhs) = (t.scaling, t.hit_stun);
    let hp = fh::HitParams {
        damage: p.damage.unwrap_or(0.0),
        base_knock_back: ar.kb,
        knock_back_scaling: bscale,
        scaling_start_dmg: p.kb_scaling_starting_dmg.unwrap_or(0.0),
        hit_pause_time: p.hit_pause_time.unwrap_or(0.0),
        hit_stun_mult: bhs,
        charge_kb_mult: charge_mult,
        charge_hit_pause_mult: p.charge_hit_pause_mult.unwrap_or(0.0),
        total_charged_time: 0.0,
        weight: fighter::weight(w, vic),
    };
    let (mut k, _) = knock_pair(&hp, w.fighter(vic).stats.damage, t.hit_pause);
    if w.sandbox.is_some() {
        let factor = crate::sandbox::combat::launch(w, Some(att), vic, &mut k);
        k.speed *= factor;
    }
    let V2 { x: dx, y: dy } = taken_dir(&t, d0);
    let light = ar.kb <= 0.0 && bhs <= 0.0;
    #[cfg(feature = "custom-fighters")]
    let k = ar.with_pause(light, k);
    if light {
        fh::receive_light_hit(w, vic, 0.0, crate::real(k.hitpause_frames), k.hitpause_sec);
    } else {
        let (nx, ny) = fh::knockback_dir(dx, dy);
        let mut vx = nx * k.speed;
        let mut vy = ny * k.speed;
        if vy == 0.0 && vx != 0.0 {
            vy = 0.001;
        }
        (vx, vy) = keep_pending_launch(w, vic, vx, vy);
        (vx, vy) = buff::apply_knock_back_multipliers(w, att, vx, vy, false);
        (vx, vy) = buff::apply_knock_back_multipliers(w, vic, vx, vy, true);
        vx *= k.tier;
        vy *= k.tier;
        let kbi = if p.ignore_kbi.unwrap_or(false) { 0.0 } else { p.kbi_multiplier.unwrap_or(1.0) };
        let r = crate::fighter::tick::hit_rumble(enum_real(p.hit_reaction));
        crate::fighter::tick::controller_rumble(w, vic, r);
        let hs = fh::timer_count(k.hitstun);
        let o = fh::ReceiveHitO {
            damage: 0.0,
            vx,
            vy,
            hitpause_frames: crate::real(k.hitpause_frames),
            hitpause_sec: Some(k.hitpause_sec),
            hitstun_frames: crate::real(hs),
            hitstun_sec: Some(k.hitstun),
            kb_stun_frames: crate::real(k.kb_stun_frames),
            kb_stun_sec: Some(k.kb_stun_sec),
            kbi,
            dir_x: Some(dx),
            dir_y: Some(dy),
            att: Some(att),
            dealer: Some(ActorRef::Fighter(att)),
            raw_damage: Some(hp.damage),
            base_kb: Some(ar.kb),
            kb_dist: k.dist,
            hit_stun_mult: bhs,
            hit_pause_time: k.hit_pause_time,
        };
        fh::receive_hit(w, vic, &o);
        if wall_bounce {
            if let Some(l) = &mut w.fighter_mut(vic).hit.launch {
                l.wall = true; // KnockbackFromWallBounce @8872
            }
        } else {
            push_hit_vfx(w, vic, p, t.effect, at, vx, vy, k.dist);
            crate::fighter::control::replenish_evade(w, vic, C::EVADE_HIT_REFUND);
            let pct = w.fighter(att).charge.charge_pct;
            charge_hit_sound(w, vic, pct);
        }
        // HitReactionMulticast's view side (the hit flash, PlayHitSound's pain line), as apply_hit's event.
        let hp_f = crate::real(k.hitpause_frames);
        let (aid, v) = (w.fighter(att).id, w.fighter(vic));
        let e = Event::Hit {
            attacker: aid,
            victim: v.id,
            damage: 0.0,
            pain_damage: hp.damage,
            speed: ue::size2d([vx, vy]),
            hitpause: hp_f,
            lockout: hp_f + crate::real(hs),
            x: v.body.x,
            y: v.body.y,
            light: false,
        };
        w.events.push(e);
    }
    crate::fighter::tick::controller_rumble(w, att, p.controller_rumble);
    let hb = light_packet(if light { 0.0 } else { hp.damage }, ar.kb, bhs);
    buff::hit_by_enemy(w, vic, Some(att), 0.0, Some(&hb), Some(ActorRef::Fighter(att)), Some(V2 { x: dx, y: dy }));
    feedback.finish(w);
}

/// `chargeHitSound`: Comp_Pawn_DamageManager HitReactionMulticast @2560-2981:
/// ChargePercent >= 1.0: the large sound behind DoOnce gate 2 (@4584); else > 0.5: the small one behind gate 1
/// (@2827), each reopened by Delay(1.0); posted at the victim's Mesh component.
pub(super) fn charge_hit_sound(w: &mut World, vic: FighterId, pct: Real) {
    let tick = crate::real(w.flow.tick);
    let ev = if pct >= 1.0 {
        if tick < w.fighter(vic).charge.charge_hit_large_at {
            return;
        }
        let t = tick + crate::fighter::common::latent_frames(1.0);
        w.fighter_mut(vic).charge.charge_hit_large_at = t;
        crate::name!("sfx_shared_combat_charge_hit_large")
    } else if pct > 0.5 {
        if tick < w.fighter(vic).charge.charge_hit_small_at {
            return;
        }
        let t = tick + crate::fighter::common::latent_frames(1.0);
        w.fighter_mut(vic).charge.charge_hit_small_at = t;
        crate::name!("sfx_shared_combat_charge_hit_small")
    } else {
        return;
    };
    let v = w.fighter(vic);
    let (x, y) = (mesh_wx(v), mesh_wy(v) + crate::math::narrow(char_data(w, v).boxes.mesh_z));
    let id = v.id;
    w.events.push(Event::Sound { fighter: id, ev, x: Some(x), y: Some(y), hit: None, pooled: true, key: None });
}

/// pfgDoDamage's direction for a fighter's handler up to its socket step, for any HitActor (@8525-12094). `d`: the
/// packet's direction; `vic`: the HitActor's location, which is its BPI_GetRootCapsule's too (a fighter's capsule
/// and SpawnedActorParent's Capsule are the root); `at`: LocalHitLocation, `None` for a call without a HitBox.
/// @10359-11499: X x LocalLeftRightModifier (the facing); IgnoreFacing takes -1 for either facing. DirectionalKnockback
/// (@8525-8996) takes the vector from the hit to the HitActor in the (Y, Z) plane in their place, zero without a
/// HitBox. Then KnockBackMirror.
/// Deviation: on a projectile, an item, a damage box or a world or stage actor (`melee_actors`)
/// VelocityInsteadOfFacing is left out.
/// Deviation: a capsule hit shape's `at` is its first end, not the component's centre (no capsule hit shape of the
/// ported data has the DirectionalKnockback flag).
pub fn fighter_base_dir(
    w: &World,
    att: FighterId,
    p: &HitPacket,
    d: Option<crate::combat::DataVec>,
    vic: V2,
    at: Option<V2>,
) -> V2 {
    let (ddx, ddy) = d.map_or((1.0, 0.0), |d| (d.x.unwrap_or(Real::NAN), d.y.unwrap_or(Real::NAN)));
    let a = w.fighter(att);
    let mut dx = ddx * if p.ignore_facing.unwrap_or(false) { -1.0 } else { a.body.facing_dir };
    let mut dy = ddy;
    if p.directional_knockback.unwrap_or(false) {
        (dx, dy) = at.map_or((0.0, 0.0), |at| (vic.x - at.x, vic.y - at.y));
    }
    if p.knock_back_mirror.unwrap_or(false) {
        // @11535-12094: the horizontal direction flips when the HitActor is behind the attacker.
        let behind = if a.body.facing_dir < 0.0 { vic.x >= a.body.x } else { vic.x <= a.body.x };
        if behind {
            dx = -dx;
        }
    }
    V2 { x: dx, y: dy }
}

/// `fighterHitDir`: pfgDoDamage's direction for a fighter's handler on a fighter. `d`, `at`, `hit_box`: as
/// [`fighter_base_dir`]'s; `lv`: the legacy vacuum's direction. The socket direction and the legacy vacuum each
/// overwrite what is before them.
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub(super) fn fighter_hit_dir(
    w: &World,
    att: FighterId,
    vic: FighterId,
    p: &HitPacket,
    d: Option<crate::combat::DataVec>,
    at: V2,
    hit_box: bool,
    lv: Option<(Real, Real)>,
    open: Option<&OpenPose>,
) -> V2 {
    let place = V2 { x: w.fighter(vic).body.x, y: fighter::actor_y(w, vic) };
    let V2 { x: mut dx, y: mut dy } = fighter_base_dir(w, att, p, d, place, hit_box.then_some(at));
    // @12462-12649: "Direct Knockback Toward Socket" with VacuumKnockback off and DoesSocketExist.
    if let Some(ds) = socket_step(w, att, body_at(w, vic), p, open) {
        dx = ds.x;
        dy = ds.y;
    }
    if let Some((lx, ly)) = lv {
        dx = lx;
        dy = ly;
    }
    V2 { x: dx, y: dy }
}

/// `selfTakenMods`: DamageAndLaunch's taken pass behind GetOwner() != DamageDealer: a hit
/// whose DamageDealer is the victim itself keeps its LocalHitInformation.
pub(super) fn self_taken_mods(
    w: &mut World,
    vic: FighterId,
    att: FighterId,
    x: buff::TakenHit,
    hit_box: bool,
    p: &HitPacket,
    dealer: ActorRef,
) -> buff::TakenHit {
    if ActorRef::Fighter(vic) == dealer {
        return x;
    }
    buff::apply_taken_hit_mods(w, vic, x, Some(att), hit_box, Some(ActorRef::Fighter(att)), Some(p))
}

/// DamageAndLaunch's LocalHitInformation as its taken pass reads it: after CalculateArmor (Damage, HitStunMult), with
/// pfgDoDamage's direction (`dir`, the port's terms: x along the world's sim x; UE's KnockBackDirectionVector.X is
/// the world's Y = -sim x) and the hit's HitPauseTime (`pause`: the Hitframe's charged sum) and OnHitEffectOverride.
pub(super) fn taken_in(damage: Real, scaling: Real, hs: Real, pause: Real, dir: V2, p: &HitPacket) -> buff::TakenHit {
    buff::TakenHit {
        damage,
        scaling,
        hit_stun: hs,
        hit_pause: pause,
        dir: (-dir.x, dir.y),
        effect: p.on_hit_effect_override,
    }
}

/// The two floats are one value (NaN and NaN alike, -0 and +0 alike).
pub(super) fn same(a: Real, b: Real) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

/// The taken pass's KnockBackDirectionVector back in the port's terms (`taken_in`); the hit's own `dir` as it was when
/// the pass left the value alone (an Add of zero writes +0 for -0, which the port does not carry into the launch).
pub(super) fn taken_dir(t: &buff::TakenHit, dir: V2) -> V2 {
    if same(t.dir.0, -dir.x) && same(t.dir.1, dir.y) {
        return dir;
    }
    V2 { x: -t.dir.0, y: t.dir.1 }
}

/// Calculate Knock Back's result for the victim (DamageAndLaunch @4559: the hit pause of the taken pass's
/// HitPauseTime, `pause`) and for the dealer (pfgDoDamage @16603-17442 reads its own LocalHitInformation, from before
/// DamageAndLaunch): one result when the pass left HitPauseTime as it was.
pub(super) fn knock_pair(hp: &fh::HitParams, post: Real, pause: Real) -> (fh::KnockResult, fh::KnockResult) {
    let own = fh::compute_knock(hp, post);
    if same(pause, own.hit_pause_time) {
        return (own, own);
    }
    let v = fh::compute_knock(&fh::HitParams { hit_pause_time: pause, total_charged_time: 0.0, ..*hp }, post);
    (v, own)
}

/// `applyHit`: a fighter's pfgDoDamage: the entry rows (hit_buffs_call), then
/// apply_hit_behind_entry. `hit_box`: the call has a hit box component.
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub fn apply_hit(
    w: &mut World,
    att: FighterId,
    vic: FighterId,
    p: &HitPacket,
    charged_time: Real,
    attack_id: i32,
    attack_name: Name,
    at: V2,
    hit_box: bool,
    open: Option<&OpenPose>,
) {
    // The port's own spare switch, behind the tests that pick the victim: a fighter's hit on an opponent is no hit.
    if crate::combat::phases::spares(w, att, vic) {
        return;
    }
    if !p.on_hit_buffs.is_empty() {
        hit_buffs_call(w, att, &p.on_hit_buffs);
    }
    apply_hit_behind_entry(
        w,
        att,
        vic,
        p,
        #[cfg(feature = "custom-fighters")]
        None,
        charged_time,
        attack_id,
        attack_name,
        at,
        hit_box,
        open,
    );
}

/// `applyHitBehindEntry`: apply_hit behind pfgDoDamage's entry rows, for a caller that
/// ran them at the call's entry itself (the hit box overlap: the melee test).
/// Unverified: a buff an entry row has just given the dealer takes part in this same hit here.
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub fn apply_hit_behind_entry(
    w: &mut World,
    att: FighterId,
    vic: FighterId,
    p: &HitPacket,
    #[cfg(feature = "custom-fighters")] cast: Option<i32>,
    charged_time: Real,
    attack_id: i32,
    attack_name: Name,
    at: V2,
    hit_box: bool,
    open: Option<&OpenPose>,
) {
    if crate::combat::phases::spares(w, att, vic) {
        return; // the port's own spare switch (as apply_hit)
    }
    // pfgDoDamage @5617-5904: the dealer's State Manager rewrites the hit (ApplyBuffDamageMods, DamageTaken false).
    #[cfg(feature = "custom-fighters")]
    let event = crate::package::script::attribution::melee(w, att, vic, p, cast);
    #[cfg(feature = "custom-fighters")]
    let Some(proposal) = crate::package::script::contact(w, Some(att), vic, None, p, event) else {
        return;
    };
    #[cfg(feature = "custom-fighters")]
    let p = proposal.as_ref();
    let feedback = HitScope::begin(w, Some(att), vic);
    let mut p = buff::apply_dealt_damage_mods(w, att, ActorRef::Fighter(vic), p, hit_box);
    // (the port's own Friendly Fire) A team mate hit as an enemy: pfgDoDamage's rows for a hit ally (@5931-6835, the
    // raw TeamIndex test @6352) still apply, behind the dealt mods and ahead of DamageAndLaunch.
    let ff = crate::combat::phases::friendly_by(w, att, vic);
    if ff {
        let mult = w.fighter(att).charge.charge_buff_mult;
        hit_buffs_ally(w, att, vic, &p.on_hit_buffs, mult);
    }
    // pfgDoDamage ahead of DamageAndLaunch: the legacy vacuum rewrites the packet's knockback.
    let lv =
        if p.vacuum_knockback.unwrap_or(false) { Some(legacy_vacuum(w, att, body_at(w, vic), &p, open)) } else { None };
    if let Some(l) = &lv {
        let q = p.to_mut();
        q.base_knock_back = Some(l.bkb);
        q.knock_back_scaling = Some(1.0);
    }
    let p = p;
    let (charge_dmg_mult, charge_mult, charge_buff_mult) = {
        let c = &w.fighter(att).charge;
        (c.charge_dmg_mult, c.charge_mult, c.charge_buff_mult)
    };
    // DamageAndLaunch: armor sees the charged damage; Calculate Knock Back uses the unmodified hit damage.
    let ar = crate::combat::defense::calculate_armor(
        w,
        vic,
        p.damage.unwrap_or(0.0) * charge_dmg_mult,
        p.base_knock_back.unwrap_or(0.0),
        p.hit_stun_mult.unwrap_or(1.0),
        charge_mult,
        p.armor_pierce.unwrap_or(false),
        Some(att),
        Some(at),
    );
    // CalculateArmor @7560, RegisterHitFromFighter @732 (the forced additive knockback test reads the armor's
    // HitStunMult), ApplyBuffDamageMods @1621-1960, GetHitStunDecay @2059.
    let dt = enum_int(p.attack_decay_type);
    let dh = DecayHit {
        attack_id,
        decay_type: dt,
        decay_name: if [1, 2, 3, 6].contains(&dt) {
            p.attack_decay_name.unwrap_or(crate::name!("None"))
        } else {
            attack_name
        },
        combo_name: attack_name,
        base_knock_back: p.base_knock_back.unwrap_or(0.0),
        launch_knock_back: Some(ar.kb * charge_mult),
        additive_kb_mode: p.additive_kb_mode,
        knock_back_scaling: Some(p.knock_back_scaling.unwrap_or(0.0)),
        hit_stun_mult: Some(ar.hs),
    };
    fh::register_hit_from(w, vic, att, &dh, true, att);
    // pfgDoDamage's direction (@10359-12649), in the hit ahead of DamageAndLaunch.
    let lvd = lv.as_ref().map(|l| (l.dx, l.dy));
    let d0 = fighter_hit_dir(w, att, vic, &p, p.knock_back_direction, at, hit_box, lvd, open);
    // The victim's taken mods (skipped when the victim is the DamageDealer itself).
    let pause = p.hit_pause_time.unwrap_or(0.0) + charged_time * p.charge_hit_pause_mult.unwrap_or(0.0);
    let x = taken_in(ar.damage, p.knock_back_scaling.unwrap_or(0.0), ar.hs, pause, d0, &p);
    let t = self_taken_mods(w, vic, att, x, hit_box, &p, ActorRef::Fighter(att));
    let (bdmg, bscale, bhs) = (t.damage, t.scaling, t.hit_stun);
    let hp = fh::HitParams {
        damage: p.damage.unwrap_or(0.0),
        base_knock_back: ar.kb,
        knock_back_scaling: bscale,
        // HitInfo.KBScalingStartingDmg (Calculate Knock Back @794-1116), the Hitframe's own property.
        scaling_start_dmg: p.kb_scaling_starting_dmg.unwrap_or(0.0),
        hit_pause_time: p.attacker_pause_time(),
        hit_stun_mult: bhs,
        charge_kb_mult: charge_mult,
        charge_hit_pause_mult: p.charge_hit_pause_mult.unwrap_or(0.0),
        total_charged_time: charged_time,
        weight: fighter::weight(w, vic),
    };
    let pre = combo_decay_pre(w, Some(att), vic, &dh, bdmg, true);
    // Comp_Armor CalculateTempHealthDamage: the victim's temp health packs take their share first.
    let taken = crate::combat::defense::absorb_temp_health(w, vic, pre.dmg);
    let post = taken + w.fighter(vic).stats.damage; // CurrentDamage after ApplyDamage, a float32
    let (mut k, kd) = knock_pair(&hp, post, t.hit_pause);
    let V2 { x: mut dx, y: mut dy } = taken_dir(&t, d0);
    // Calculate Knock Back with VacuumInfo.UseVacuumKnockBack: the vacuum velocity replaces the hit's direction, and
    // after the multipliers and the tier the distance (hitstun) and the launch are lerped toward the vacuum.
    let mut vac = match &p.vacuum_info {
        Some(v) if v.use_vacuum_knock_back.unwrap_or(false) => Some(vacuum_knockback(w, att, vic, v, open)),
        _ => None,
    };
    let alpha = p.vacuum_info.as_ref().and_then(|v| v.vacuum_strength_alpha).unwrap_or(0.0);
    if let Some(v) = &vac {
        dx = v.vx;
        dy = v.vy;
        k.dist += (v.dist - k.dist) * alpha;
        k.hitstun = fh::knockback_to_hitstun(k.dist, hp.hit_stun_mult);
        let t = fh::kb_stun_times(k.dist, hp.hit_stun_mult);
        set_kb_stun(&mut k, t);
    }
    let factor = if w.sandbox.is_some() { crate::sandbox::combat::launch(w, Some(att), vic, &mut k) } else { 1.0 };
    let fr = combo_decay_frames(&pre, k.hitstun);
    let (nx, ny) = fh::knockback_dir(dx, dy);
    let mut vx = nx * k.speed;
    let mut vy = ny * k.speed;
    if vy == 0.0 && vx != 0.0 {
        vy = 0.001; // Calculate Knock Back: a flat launch gets Z 0.001
    }
    if hit_box && taken > 0.0 {
        if crate::world::wheel_combat::struck(w, att, vic, true) {
            boost_launch(&mut vx, &mut vy, &mut vac, 3.0);
        }
        if crate::world::wheel_risk::moves::struck(w, att, vic, attack_id, None) {
            boost_launch(&mut vx, &mut vy, &mut vac, 2.0);
        }
    }
    if factor != 1.0 {
        boost_launch(&mut vx, &mut vy, &mut vac, factor);
    }
    (vx, vy) = keep_pending_launch(w, vic, vx, vy);
    // Path A (the dealer has a DamageManager): attacker's dealt buff mods, victim's taken mods, then the tier.
    (vx, vy) = buff::apply_knock_back_multipliers(w, att, vx, vy, false);
    (vx, vy) = buff::apply_knock_back_multipliers(w, vic, vx, vy, true);
    vx *= k.tier;
    vy *= k.tier;
    if let Some(v) = &vac {
        vx += (v.vx - vx) * alpha;
        vy += (v.vy - vy) * alpha;
    }
    // Light path when both are zeroed (armor): damage and the scaled hitpause, no launch or hitstun.
    let light = ar.kb <= 0.0 && bhs <= 0.0;
    #[cfg(feature = "custom-fighters")]
    let k = ar.with_pause(light, k);
    #[cfg(feature = "custom-fighters")]
    let kd = ar.with_pause(light, kd);
    fh::record_damage(w, vic, taken, Some(att));
    crate::world::flow::update_ffa_team_damage(w, vic, taken);
    crate::world::flow::broadcast_take_any_damage(w, ActorRef::Fighter(vic), pre.dmg, Some(ActorRef::Fighter(att)));
    if light {
        fh::receive_light_hit(w, vic, taken, crate::real(k.hitpause_frames), k.hitpause_sec);
    } else {
        // The victim keeps its facing. KBI: RageUppercut's Hitframes set IgnoreKBI.
        let kbi = if p.ignore_kbi.unwrap_or(false) { 0.0 } else { p.kbi_multiplier.unwrap_or(1.0) };
        // Calculate Knock Back @4341-4461: the hit fighter's BPI_ControllerRumble(GetHitRumble(HitReaction)).
        let r = crate::fighter::tick::hit_rumble(enum_real(p.hit_reaction));
        crate::fighter::tick::controller_rumble(w, vic, r);
        let o = fh::ReceiveHitO {
            damage: taken,
            vx,
            vy,
            hitpause_frames: crate::real(k.hitpause_frames),
            hitpause_sec: Some(k.hitpause_sec),
            hitstun_frames: crate::real(fr.hitstun_frames),
            hitstun_sec: Some(fr.hitstun_sec),
            kb_stun_frames: crate::real(k.kb_stun_frames),
            kb_stun_sec: Some(k.kb_stun_sec),
            kbi,
            dir_x: Some(dx),
            dir_y: Some(dy),
            att: Some(att),
            dealer: Some(ActorRef::Fighter(att)),
            raw_damage: Some(hp.damage),
            base_kb: Some(ar.kb),
            kb_dist: k.dist,
            hit_stun_mult: bhs,
            hit_pause_time: k.hit_pause_time,
        };
        fh::receive_hit(w, vic, &o);
    }
    if !light {
        push_hit_vfx(w, vic, &p, t.effect, at, vx, vy, k.dist);
    }
    // DamageAndLaunch @3589-3668: the DamageDealer gets BPI_ControllerRumble(the packet's ControllerRumble).
    crate::fighter::tick::controller_rumble(w, att, p.controller_rumble);
    // DamageAndLaunch @3723, inside pfgDoDamage: ahead of the dealer's own hit pause.
    let hb = light_packet(if light { fr.dmg } else { hp.damage }, ar.kb, bhs);
    #[cfg(feature = "custom-fighters")]
    let event = crate::package::script::resolved(
        event,
        ar.armor_flags,
        false,
        pre.dmg > taken,
        !light && (vx != 0.0 || vy != 0.0),
    );
    #[cfg(feature = "custom-fighters")]
    crate::package::slots::hit(w, Some(att), vic, taken, event);
    #[cfg(feature = "custom-fighters")]
    crate::package::script::outcome(w, Some(att), vic, i32::from(taken > 0.), event);
    buff::hit_by_enemy(
        w,
        vic,
        Some(att),
        hb_dmg(&hb),
        Some(&hb),
        Some(ActorRef::Fighter(att)),
        Some(V2 { x: dx, y: dy }),
    );
    let queue = p.queue_hit_pause_until_pose.unwrap_or(false);
    fh::on_dealt_hit(w, att, crate::real(kd.hitpause_frames), kd.hit_pause_time, queue, kd.hitpause_sec);
    crate::combat::defense::dealt_rage(w, att, vic, hp.damage);
    // HitBoxHandler OnHitBuffs (after the hitpause): round(StackCount x GetChargeBuffStackMultiplier).
    if !p.on_hit_buffs.is_empty() {
        hit_buffs_hit(w, att, vic, &p.on_hit_buffs, charge_buff_mult, false);
    }
    if ff {
        friendly_notify_ally(w, att, vic, &p);
    }
    // The dealer's handler's HitEnemyPlayer(HitActor, owner) @22770: the attacker's Comp_Actor_VO, then the
    // attacker's buffs that answer it.
    crate::fighter::match_side::set_attack_vo_tags(w, att, vic);
    // Not ported: BlockHitEnemyDispatch of the victim's DamageManager (pfgDoDamage @21741): no class writes it.
    buff::buff_signal(w, att, BuffSignal::HitEnemy, BuffSignalArg { victim: Some(vic), ..Default::default() });
    // Deviation: the build calls the listeners of one broadcast in bind order (ProcessMulticastDelegate
    // 14079aa20); the port runs the attacker's buffs first, then its character's own listeners.
    if let Some(h) = w.fighter(att).hooks.char.hit_enemy {
        h(w, att, vic);
    }
    // then the actors that bound it at their BeginPlay (after the pawn's own bind)
    crate::fighter::owner_hit_enemy(w, att, vic);
    // HitEnemyMulticastDispatch (attacker) and HitDispatchMulticast (victim, knockback path only) refund dodge meter.
    crate::fighter::control::replenish_evade(w, att, C::EVADE_HIT_REFUND);
    if !light {
        crate::fighter::control::replenish_evade(w, vic, C::EVADE_HIT_REFUND);
    }
    // HitEnemyMulticastDispatch @9653: HitEnemyMulticast(owner), an AnimNotify_LaunchSelf with LaunchOnHit.
    crate::fighter::moves::launch_on_hit(w, att);
    // HitEnemyMulticastDispatch @9619-9681: HitEnemyPlayerLight, light hit or not.
    crate::fighter::anim::cond_signal(w, att, CondSignal::HitEnemyLight);
    let pct = w.fighter(att).charge.charge_pct;
    if !light {
        charge_hit_sound(w, vic, pct);
    }
    if let Some(ev) = p.on_hit_sound
        && !in_hitstun(w.fighter(att))
    {
        let zf = if light { None } else { Some(fighter::actor_y(w, vic) + fighter::capsule_half(w, vic) * 0.5) };
        let v = w.fighter(vic);
        let hit = SoundHit { victim: v.id, z_floor: zf, charge: Some(pct), surface: None, instigator: None };
        let aid = w.fighter(att).id;
        w.events.push(Event::Sound {
            fighter: aid,
            ev,
            x: Some(at.x),
            y: Some(at.y),
            hit: Some(hit),
            pooled: false,
            key: None,
        });
    }
    let aid = w.fighter(att).id;
    push_hit_event(w, aid, vic, &fr, &p, &k, light, vx, vy);
    crate::world::catch_up::hit_player(w, att); // pfgDoDamage @22038: BFHitPlayer on the handler's owner
    fighter_hit_anything(w, att, ActorRef::Fighter(vic), &p, hit_box); // @22208
    feedback.finish(w);
}

/// (the port's own Friendly Fire) NotifyAllyOfHit (@0-923) of a fighter's handler on a team mate it hit as an enemy
/// (pfgDoDamage @8400 -> @21344, behind the body and its enemy rows @18293, ahead of HitEnemyPlayer @22770): the team
/// test @183 is the raw TeamIndex one, so it runs for the damaged team mate as for a refused one (`run_ally_melee`):
/// MostRecentHitActor @433, the ally's HitByAlly @584 with the hit (`p`: the dealt mods and the legacy vacuum on it),
/// the HitAlly broadcast @886 (the VO's help tags, the character's `hit_ally`). The DamageManager's HitByAlly @8047 is
/// not made: CanBeHitBy passed, so DamageAndLaunch broadcast HitByEnemy @3723 instead.
/// Not here, as for a refused ally: ElementalBuffHitAlly @472 (a Hitframe hands no elemental buffs).
pub fn friendly_notify_ally(w: &mut World, att: FighterId, vic: FighterId, p: &HitPacket) {
    w.fighter_mut(att).decay.recent_hit_actor = Some(ActorRef::Fighter(vic));
    if buff::hit_by_ally_bound(w, vic) {
        let arg = BuffSignalArg { hit: Some(Box::new(p.clone())), dealer: Some(att), ..Default::default() };
        buff::buff_signal(w, vic, BuffSignal::HitByAlly, arg);
    }
    crate::fighter::match_side::set_help_vo_tags(w, att, vic);
    if let Some(h) = w.fighter(att).hooks.char.hit_ally {
        h(w, att, vic);
    }
}

/// `fighterHitAnything`: the dealer fighter's handler broadcasts HitAnything(HitBoxInfo,
/// HitActor) (pfgDoDamage @22088-22208) once its hit went through: MostRecentHitActor = HitActor (@21532) first, the
/// pawn's binds, the buffs', then a running tutorial actor's.
pub fn fighter_hit_anything(w: &mut World, att: FighterId, victim: ActorRef, hit: &HitPacket, hit_box: bool) {
    w.fighter_mut(att).decay.recent_hit_actor = Some(victim);
    if let Some(h) = w.fighter(att).hooks.char.hit_anything {
        h(w, att, victim, hit, hit_box);
    }
    if !w.fighter(att).buffs.buffs.is_empty() {
        let arg =
            BuffSignalArg { hit_actor: Some(victim), damage: Some(hit.damage.unwrap_or(0.0)), ..Default::default() };
        buff::buff_signal(w, att, BuffSignal::HitAnything, arg);
    }
    // A running tutorial actor's OnHitAnything (bound after the pawn's BeginPlay, so last).
    if crate::modes::tutorial::running(w) {
        crate::modes::tutorial::run::hit_anything(w, att);
    }
}
