//! The mods of a fighter's live buffs (Comp_State_Manager CalculateBuffValues).

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- the mods of the live buffs (Comp_State_Manager CalculateBuffValues)

/// The buffs CalculateBuffValues walks: the new buff first, then the owner's live buff children.
pub(super) fn calc_order(w: &mut World, f: FighterId, first: Option<BuffRef>) -> Vec<BuffRef> {
    let mut v = w.scratch.buff_refs.pop().unwrap_or_default();
    v.clear();
    if let Some(b) = first
        && buff(w, b).is_some()
    {
        v.push(b);
    }
    for b in &w.fighter(f).buffs.buffs {
        if Some(b.serial) != first.map(|x| x.serial) && b.frames > 0.0 {
            v.push(BuffRef { fighter: f, serial: b.serial });
        }
    }
    v
}

/// `recalcSpeedMod`: CalculateBuffValues' speed part: LocalCumulativeSpeedMod from 1 by each
/// buff's GetMoveMod by its SpeedModType (Multiply, Add, Override, DoNothing); a buff with UseSpeedOverride gives
/// LocalUseSpeedOverride and its SpeedFlatOverride (@11025-11172), and ApplyMovementSpeedBuffs then takes
/// CharacterSpeedModifier 1 (@246).
pub fn recalc_speed_mod(w: &mut World, f: FighterId, first: Option<BuffRef>) {
    let mut m = 1.0;
    let mut over = None;
    let order = calc_order(w, f, first);
    for &b in &order {
        let d = inst_view(w, b);
        if d.flag("UseSpeedOverride") {
            over = Some(d.num("SpeedFlatOverride").unwrap_or(0.0));
        }
        let t = mod_type(d.get("SpeedModType"));
        if t == 0.0 {
            continue;
        }
        let mm = move_mod_of(d, buff(w, b).map_or(0.0, |x| x.stacks));
        m = if t == 1.0 {
            m * mm
        } else if t == 2.0 {
            m + mm
        } else {
            mm
        };
    }
    put_refs(w, order);
    let x = w.fighter_mut(f);
    match over {
        None => {
            x.buffs.speed_mod = m;
            x.moves.speed_override = None;
        }
        Some(o) => {
            x.buffs.speed_mod = 1.0;
            x.moves.speed_override = Some(o);
        }
    }
}

/// `moveMod`: BuffParentActor GetMoveMod: SpeedMod, with CanStack by SpeedModPerStackType.
pub fn move_mod(d: &Props, stacks: i32) -> Real {
    move_mod_of(Def::of(Some(d)), crate::real(stacks))
}

/// GetMoveMod over a buff's values.
pub fn move_mod_of(d: Def, stacks: Real) -> Real {
    let base = d.num("SpeedMod").unwrap_or(1.0);
    if d.flag("CanStack") {
        per_stack_mod(base, base, d.num("SpeedModPerStack").unwrap_or(0.0), d.get("SpeedModPerStackType"), stacks)
    } else {
        base
    }
}

/// `chargeModOf`: BuffParentActor GetChargeMod (@0-397): GetMoveMod's shape over ChargeMod,
/// but its Multiply case adds the power to ChargeModPerStack (@170).
pub fn charge_mod_of(d: Def, stacks: Real) -> Real {
    let base = d.num("ChargeMod").unwrap_or(1.0);
    let per = d.num("ChargeModPerStack").unwrap_or(0.0);
    if d.flag("CanStack") { per_stack_mod(base, per, per, d.get("ChargeModPerStackType"), stacks) } else { base }
}

/// The per-stack switch of GetMoveMod and GetChargeMod: 0 the base; 1 `pow` + per ** stacks; 2 base + stacks x per;
/// 3 stacks x per (float32 steps).
pub(super) fn per_stack_mod(base: Real, pw: Real, per: Real, t: Option<&Value>, stacks: Real) -> Real {
    let t = mod_type(t);
    if t == 1.0 {
        pw + ue::powf(per, stacks)
    } else if t == 2.0 {
        base + (stacks * per)
    } else if t == 3.0 {
        stacks * per
    } else {
        base
    }
}

/// `recalcChargeMod`: CalculateBuffValues' charge part (@184, @8363-8875); ApplyChargeBuffs
/// (@483) hands it on.
pub fn recalc_charge_mod(w: &mut World, f: FighterId, first: Option<BuffRef>) {
    let mut m = 1.0;
    let order = calc_order(w, f, first);
    for &b in &order {
        let d = inst_view(w, b);
        let t = mod_type(d.get("ChargeModType"));
        if t == 0.0 {
            continue;
        }
        let c = charge_mod_of(d, buff(w, b).map_or(0.0, |x| x.stacks));
        m = if t == 1.0 {
            c * m
        } else if t == 2.0 {
            c + m
        } else {
            c
        };
    }
    put_refs(w, order);
    apply_charge_buffs(w, f, m);
}

/// `recalcSizeMod`: CalculateBuffValues' size part (@8876-10476); ApplySizeBuffs (@2461)
/// hands a value that differs by more than 1e-4 to Comp_SizeManager.SetSizeScale. One axis is kept (the build's
/// size buffs are uniform).
pub fn recalc_size_mod(w: &mut World, f: FighterId, first: Option<BuffRef>) {
    let mut m = 1.0;
    let order = calc_order(w, f, first);
    for &b in &order {
        let d = inst_view(w, b);
        m = size_mod_step_of(m, d, buff(w, b).map_or(0.0, |x| x.stacks));
    }
    put_refs(w, order);
    if (m - size_manager_scale(w, f)).abs() > 1e-4 {
        set_size_scale_to(w, f, m);
    }
}

/// Comp_SizeManager GetSizeScale (@0): CurrentSizeScale, which only SetSizeScale writes.
pub fn size_manager_scale(w: &World, f: FighterId) -> Real {
    let b = &w.fighter(f).body;
    b.size_set.unwrap_or(b.size_scale)
}

/// NormalizeMultiplierFloats' percent change of one value.
pub(super) fn size_pct(x: Real) -> Real {
    if x < 0.0 { -(100.0 - (x * 100.0)) } else { (x * 100.0) - 100.0 }
}

/// `sizeModStep`: one buff of CalculateBuffValues' size loop: its GetSizeMod X (with CanStack
/// + stacks x SizeModsPerStack) joins the cumulative value by NormalizeMultiplierFloats unless it is 1 within 1e-6.
pub fn size_mod_step(modifier: Real, d: &Props, stacks: i32) -> Real {
    size_mod_step_of(modifier, Def::of(Some(d)), crate::real(stacks))
}

/// The X of a SizeMods struct's MultSizeMod.
pub(super) fn mult_size_x(d: Def, k: &str) -> Option<Real> {
    pnum(d.obj(k).and_then(|s| s.get("MultSizeMod")).and_then(Value::as_obj), "X")
}

/// `sizeModStep` over a buff's values.
pub fn size_mod_step_of(modifier: Real, d: Def, stacks: Real) -> Real {
    let mut v = mult_size_x(d, "SizeMods").unwrap_or(1.0);
    if d.flag("CanStack") {
        v += mult_size_x(d, "SizeModsPerStack").unwrap_or(0.0) * stacks;
    }
    if (v - 1.0).abs() <= 1e-6 {
        return modifier;
    }
    normalize_multiplier_floats(modifier, v)
}

/// `normalizeMultiplierFloats`: Comp_State_Manager NormalizeMultiplierFloats (@0-979): 0 when
/// either is 0 within 1e-6, else the two percent changes added (A + B - 1), never below 0, in float32 steps.
pub fn normalize_multiplier_floats(a: Real, b: Real) -> Real {
    if a.abs() <= 1e-6 || b.abs() <= 1e-6 {
        return 0.0;
    }
    max(((100.0 + size_pct(a)) + size_pct(b)) / 100.0, 0.0)
}

/// `setSizeScale`: Comp_SizeManager SetSizeScale: SetActorScale3D(scale) and
/// OnSizeScaleChanged. The capsule keeps its centre; a walking capsule is put back at its walking height (Buff_Enlarge
/// EndPlay @503-1173 sweeps the owner down to the floor when it IsMovingOnGround).
/// Deviation: the game resolves the grown capsule's floor penetration in the next movement tick and the EndPlay sweep
/// uses the scaled capsule times the size mod again; walls, ceilings and platforms the grown capsule reaches into are
/// not pushed out of here. The mesh offsets and actor-space spawn offsets are not scaled.
pub fn set_size_scale(w: &mut World, f: FighterId, k: i32) {
    set_size_scale_to(w, f, crate::real(k));
}

/// `setSizeScale` with a scale that is no whole number (the size mods'): CurrentSizeScale = k (@15), then the
/// actor's SetActorScale3D(k) (@566).
pub fn set_size_scale_to(w: &mut World, f: FighterId, k: Real) {
    #[cfg(feature = "custom-fighters")]
    let combined = k * crate::package::script::scale(w, f);
    #[cfg(not(feature = "custom-fighters"))]
    let combined = k;
    let combined = if w.sandbox.is_some() { crate::sandbox::physics::size(w, f, combined) } else { combined };
    w.fighter_mut(f).body.size_set = (combined != k).then_some(k);
    set_actor_scale_to(w, f, combined);
}

/// SetActorScale3D(k) on a fighter outside its size manager (Buff_Steven_GreenThumbDamageBoost @1054): the actor's
/// scale, while Comp_SizeManager keeps its CurrentSizeScale, so the next ApplySizeBuffs compares with that.
pub fn set_actor_scale_outside_manager(w: &mut World, f: FighterId, k: Real) {
    let current = size_manager_scale(w, f);
    let k = if w.sandbox.is_some() { crate::sandbox::physics::size(w, f, k) } else { k };
    w.fighter_mut(f).body.size_set = if current == k { None } else { Some(current) };
    set_actor_scale_to(w, f, k);
}

/// SetActorScale3D(k), uniform: the capsule and mesh scale of the base definition times k.
fn set_actor_scale_to(w: &mut World, f: FighterId, k: Real) {
    let x = w.fighter_mut(f);
    if k == x.body.size_scale {
        return;
    }
    x.body.size_scale = k;
    // SetActorScale3D(k) writes over a Polymorph's non-uniform scale.
    x.body.actor_scale = None;
    // `f.ch`: the base definition's capsule and mesh scale, times k.
    let mut base = crate::fighter::ScaledDef::of(crate::combat::hit::def_of(w, w.fighter(f).ch));
    if let Some(m) = w.fighter(f).base_mesh_scale {
        base.mesh_scale = m;
    }
    w.fighter_mut(f).scaled = if k == 1.0 {
        base
    } else {
        crate::fighter::ScaledDef {
            cap_half: (base.cap_half * k),
            cap_radius: (base.cap_radius * k),
            crouched_half: (base.crouched_half * k),
            mesh_scale: (base.mesh_scale * k),
        }
    };
    if w.fighter(f).body.on_floor {
        let y = stand_y(w, f);
        w.fighter_mut(f).body.y = y;
    }
    let id = w.fighter(f).id;
    w.fighter_mut(f).events.push(Event::SizeScale { fighter: id, scale: k });
}

/// `recalcHeadSize`: CalculateBuffValues' LocalHeadSizeMultiplier (@276 1.0, @10787-10921:
/// times each buff's HeadSizeMultiplier that is not exactly 1); UpdatePlayerStatus @555-725 writes a new value and
/// hands it to BPI_SetHeadScale.
pub fn recalc_head_size(w: &mut World, f: FighterId, first: Option<BuffRef>) {
    let mut m = 1.0;
    let order = calc_order(w, f, first);
    for &b in &order {
        let v = inst_view(w, b).num("HeadSizeMultiplier").unwrap_or(1.0);
        if v != 1.0 {
            m *= v;
        }
    }
    put_refs(w, order);
    let a = &mut w.fighter_mut(f).pose;
    if m != a.head_scale.unwrap_or(1.0) {
        a.head_scale = Some(m);
    }
}

/// `recalcAbilityMods`: CalculateBuffValues' LocalAbilityMods (@6948..7225), then
/// ApplyAbilityBuffs.
pub fn recalc_ability_mods(w: &mut World, f: FighterId, first: Option<BuffRef>) {
    let mut mult = 1.0;
    let order = calc_order(w, f, first);
    for &b in &order {
        let d = inst_view(w, b);
        let base = pnum(d.obj("AbilityMods"), "AbilityCooldownMultiplier").unwrap_or(1.0);
        // BuffParentActor.GetAbilityMods
        let m = if d.flag("CanStack") {
            let per = pnum(d.obj("AbilityModsPerStack"), "AbilityCooldownMultiplier").unwrap_or(0.0);
            base + (buff(w, b).map_or(0.0, |x| x.stacks) * per)
        } else {
            base
        };
        if (m - 1.0).abs() > 1e-6 {
            mult *= m;
        }
    }
    put_refs(w, order);
    apply_ability_buffs(w, f, mult);
}
