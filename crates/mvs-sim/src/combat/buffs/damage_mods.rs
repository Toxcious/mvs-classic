//! The damage mods the buffs give.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- the damage mods

/// The float mods GetDamageMod scales per stack, in `MOD_FIELDS`' order.
pub(super) const MOD_FIELDS: [&str; 7] = [
    "HorizontalKnockBackMod",
    "UpwardKnockBackMod",
    "DownwardKnockBackMod",
    "DamageMod",
    "KnockBackMod",
    "HitStunMod",
    "HitPauseMod",
];
pub(super) const MOD_TYPES: [&str; 7] = [
    "HorizontalKnockBackModType",
    "UpwardKnockBackModType",
    "DownwardKnockBackModType",
    "DamageModType",
    "KnockBackModType",
    "HitStunModType",
    "HitPauseModType",
];
pub(super) const H_KB: usize = 0;
pub(super) const UP_KB: usize = 1;
pub(super) const DOWN_KB: usize = 2;
pub(super) const DAMAGE: usize = 3;
pub(super) const KB: usize = 4;
pub(super) const HIT_STUN: usize = 5;
pub(super) const HIT_PAUSE: usize = 6;

/// A buff's damage mod struct as GetDamageMod returns it (`buffDamageMod`): the seven float mods (none: undefined)
/// and their types, the direction mod, the flags.
#[derive(Clone, Debug, Default)]
pub struct DamageMod {
    pub v: [Option<Real>; 7],
    pub t: [Real; 7],
    pub dir: (Option<Real>, Option<Real>),
    pub dir_t: Real,
    pub armor_break: bool,
    pub destroy_projectiles: bool,
    pub reflect_projectiles: bool,
    pub effect: Option<Name>,
}

/// `buffDamageMod`: BuffParentActor GetDamageMod: Dealt/TakenDamageMods, plus
/// GetStackModifier of the per-stack mods when CanStack (type 0: 0, 1: Value ^ stacks, 2/3: stacks x Value); the
/// KnockBDirMod of a stacking buff by its own rule (@1435-2281); a stacking buff's ReflectProjectiles is false
/// (@3780).
pub fn buff_damage_mod(w: &World, d: Def, taken: bool, n: Real) -> Option<DamageMod> {
    let base = d.obj(if taken { "TakenDamageMods" } else { "DealtDamageMods" })?;
    let b = Some(base);
    let dir = base.get("KnockBDirMod").and_then(Value::as_obj);
    let mut m = DamageMod {
        v: MOD_FIELDS.map(|k| pnum(b, k)),
        t: MOD_TYPES.map(|k| mod_type(base.get(k))),
        dir: (pnum(dir, "X"), pnum(dir, "Y")),
        dir_t: mod_type(base.get("KnockBDirModType")),
        armor_break: truthy(base.get("ArmorBreak")),
        destroy_projectiles: truthy(base.get("DestroyProjectiles")),
        reflect_projectiles: truthy(base.get("ReflectProjectiles")),
        effect: match base.get("HitEffectOverride") {
            Some(v) if truthy(Some(v)) => {
                // Unverified: the data holds the override as its object name; another kind of value is taken as none.
                v.as_str().and_then(|s| data_name(w, s))
            }
            _ => None,
        },
    };
    if !d.flag("CanStack") {
        return Some(m);
    }
    let per = d.obj(if taken { "TakenDamageModPerStack" } else { "DealtDamageModPerStack" });
    for (i, k) in MOD_FIELDS.iter().enumerate() {
        let v = pnum(per, k).unwrap_or(0.0);
        let t = mod_type(per.and_then(|p| p.get(MOD_TYPES[i])));
        let s = if t == 0.0 {
            0.0
        } else if t == 1.0 {
            ue::powf(v, n)
        } else {
            n * v
        };
        m.v[i] = Some(m.v[i].unwrap_or(0.0) + s);
    }
    let dt = mod_type(per.and_then(|p| p.get("KnockBDirModType")));
    if dt != 0.0 {
        let pd = per.and_then(|p| p.get("KnockBDirMod")).and_then(Value::as_obj);
        let px = pnum(pd, "X").unwrap_or(0.0) * n;
        let py = pnum(pd, "Y").unwrap_or(0.0) * n;
        let (sx, sy) = if dt == 1.0 { (ue::powf(px, n), ue::powf(py, n)) } else { (px, py) };
        m.dir = (Some(m.dir.0.unwrap_or(0.0) + sx), Some(m.dir.1.unwrap_or(0.0) + sy));
    }
    m.reflect_projectiles = false;
    Some(m)
}

/// The classes of the build with a TakenDamageModCondition of their own (`TAKEN_COND_OWN`), and the children that
/// inherit one with no graph of their own.
pub(super) const TAKEN_COND_OWN: [&str; 24] = [
    "Buff_AttachToAlly_C",
    "Buff_C015AttachToDogpile_C",
    "Buff_VelmaAttachToAlly_C",
    "Buff_HeldByEnemy_C",
    "Buff_HeldByEnemyArya_C",
    "Buff_JakEat_C",
    "Buff_EatenByC015_C",
    "Buff_EatenByC015InAir_C",
    "Buff_HeldBy_C017_C",
    "Buff_Held_By_C021_C",
    "Buff_HeldByEnemyGarnet_C",
    "Buff_Light_C",
    "Buff_ProjectileBarrierDefense_C",
    "Buff_Weakened_C",
    "Buff_C018BubbleHandleIncomingDamage_C",
    "Buff_C021_ShockProjectile_C",
    "Buff_C021_SlowReflectProjectile_C",
    "Buff_HeldByChainsawActor_C",
    "Buff_GarnetGauntletsEquipped_C",
    "Buff_GarnetStopProjectile_C",
    "Buff_BackToBack_C",
    "Buff_DetonateFromMelee_C",
    "Buff_Garnet_Slow_C",
    "Buff_Perk_Tank_C",
];

/// `TAKEN_COND_SHARED`'s Buff_HeldByEnemy family (TakenDamageModCondition @0-129): Attacker.GetInstigator() != the
/// buff's Instigator, so the holder's own hits take none of the hold's mods.
pub(super) const HELD_TAKEN: [&str; 8] = [
    "Buff_HeldByEnemy_C",
    "Buff_HeldByEnemyArya_C",
    "Buff_JakEat_C",
    "Buff_EatenByC015_C",
    "Buff_EatenByC015InAir_C",
    "Buff_HeldBy_C017_C",
    "Buff_Held_By_C021_C",
    "Buff_HeldByEnemyGarnet_C",
];

/// `takenCond`: the class's own condition (its entry's, or a shared one), else the parent's
/// true; a class of `TAKEN_COND_OWN` without one warns and takes no part.
pub(super) fn taken_cond(
    w: &mut World,
    own: FighterId,
    (serial, class, cls): (u32, BuffClass, Name),
    attacker: Option<ActorRef>,
    boxed: bool,
    hit: &HitPacket,
    by: Option<FighterId>,
) -> bool {
    let r = BuffRef { fighter: own, serial };
    if let Some(c) = kind_of(w, class).and_then(|e| e.hooks.taken_cond) {
        return c(w, own, r, attacker, boxed, hit, by);
    }
    let cls = w.names.str(cls);
    if HELD_TAKEN.contains(&cls) {
        let h = w.fighter(own).holds.hold.as_ref();
        return !(by.is_some() && h.is_some_and(|h| Some(h.by) == by && h.cls == class));
    }
    if !TAKEN_COND_OWN.contains(&cls) {
        return true;
    }
    warn_once(w, name!("a buff's TakenDamageModCondition is not ported"));
    false
}

/// The fields of DamageAndLaunch's LocalHitInformation the taken pass changes: Damage, KnockBackScaling, HitStunMult,
/// HitPauseTime, KnockBackDirectionVector (in UE terms: X the horizontal axis Y of the world, Y up) and
/// OnHitEffectOverride.
#[derive(Clone, Copy, Debug)]
pub struct TakenHit {
    pub damage: Real,
    pub scaling: Real,
    pub hit_stun: Real,
    pub hit_pause: Real,
    pub dir: (Real, Real),
    pub effect: Option<Name>,
}

/// `applyTakenDamageMods` for a caller that reads Damage, KnockBackScaling and HitStunMult
/// alone ([`apply_taken_hit_mods`] with no hit pause, direction or effect of its own).
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub fn apply_taken_damage_mods(
    w: &mut World,
    own: FighterId,
    damage: Real,
    scaling: Real,
    hit_stun: Real,
    by: Option<FighterId>,
    boxed: bool,
    attacker: Option<ActorRef>,
    packet: Option<&HitPacket>,
) -> [Real; 3] {
    let x = TakenHit { damage, scaling, hit_stun, hit_pause: 0.0, dir: (0.0, 0.0), effect: None };
    let t = apply_taken_hit_mods(w, own, x, by, boxed, attacker, packet);
    [t.damage, t.scaling, t.hit_stun]
}

/// The four float fields of the taken pass, by `MOD_FIELDS` index, in [`TakenHit`]'s order.
pub(super) const TAKEN: [usize; 4] = [DAMAGE, KB, HIT_STUN, HIT_PAUSE];

/// `applyTakenDamageMods`: Comp_State_Manager ApplyBuffDamageMods(DamageTaken) on the
/// victim (DamageAndLaunch @1878 and @8407): ApplyDamageBuffsOfType for BuffModType 1, 2 and 3 over its buff actors,
/// behind the class's TakenDamageModCondition (@901, the gate @1101-1244). Per field whose type is the pass's: Damage
/// @1375, KnockBackScaling @2646, KnockBackDirectionVector @3208, HitPauseTime @3770, HitStunMult @4332. Override (3)
/// writes the hit at once; Multiply (1) and Add (2) put (In x mod - In) or (mod) in AccumulatedMods, added after the
/// loop of passes 1 and 2 (@1641-2540; the direction per component). A valid HitEffectOverride of a taking-part buff
/// (@5082-5238, the last one wins) becomes OnHitEffectOverride after passes 1 and 2. Then ApplyElementalDamageMods
/// @318: every Buff_ElementalParent child's ApplyElementalDamageMod, which the parent and all seven overrides of the
/// build return as given: nothing.
/// ArmorBreak @4894, DestroyProjectiles @4988 and ReflectProjectiles @5276 of a taking-part buff are ORed into
/// LocalHitInformation too, but nothing reads them there: CalculateArmor @7560 has run, the projectile tests read the
/// dealer's own packet (pfgDoDamage @15158, @15491), and no HitByEnemy listener reads them.
/// Deviation: ArmorBreak, DestroyProjectiles and ReflectProjectiles of the taken pass are not carried into the hit.
/// One GetDamageMod per buff actor (@1254), its mods scaled by the actor's stack count (buffDamageMod).
/// GetDamageMod reads the actor's own TakenDamageMods: an instance whose graph has written the struct to zeroes
/// (every type 0, DoNothing: Buff_NullifyNextHit ProcBuff @3885) has `mods_off` and takes part in nothing here.
/// The condition's arguments (BuffHooks::taken_cond): `by` Attacker.GetInstigator() (the hold test's), `boxed`
/// IsValid(HitCollision), `attacker` the dealing actor, `packet` the hit (a stand-in of the three fields when the
/// caller has none). The condition is asked per pass ahead of the mod read (@901 before GetDamageMod @1254).
/// Deviation: the build adds the pass's accumulator to every field whatever took part; the port adds it only when a
/// buff of the pass changed a field (a zero sum turns only a -0 into +0).
/// Unverified: HitPauseMod's branch (@3770-4295) is ported from the bytecode alone, not checked against a capture.
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub fn apply_taken_hit_mods(
    w: &mut World,
    own: FighterId,
    hit: TakenHit,
    by: Option<FighterId>,
    boxed: bool,
    attacker: Option<ActorRef>,
    packet: Option<&HitPacket>,
) -> TakenHit {
    let mut x = [hit.damage, hit.scaling, hit.hit_stun, hit.hit_pause];
    let mut dir = hit.dir;
    let mut effect = hit.effect;
    // `hp ??= { Damage, KnockBackScaling, HitStunMult }`: the call's own arguments, whenever it is made.
    let stand_in = HitPacket {
        damage: Some(hit.damage),
        knock_back_scaling: Some(hit.scaling),
        hit_stun_mult: Some(hit.hit_stun),
        ..HitPacket::default()
    };
    let hp = packet.unwrap_or(&stand_in);
    for t in [1.0, 2.0, 3.0] {
        let mut acc = [0.0; 4];
        let mut acc_dir = (0.0, 0.0);
        let mut changed = false;
        let mut a_effect: Option<Name> = None;
        // `for (const b of f.buffs)`: by index over the live list, as a class's condition may write the World.
        let mut i = 0;
        while i < w.fighter(own).buffs.buffs.len() {
            i += 1;
            let b = &w.fighter(own).buffs.buffs[i - 1];
            let cls = w.names.str(b.cls);
            if TAKEN_COND_OWN.contains(&cls) || kind_of(w, b.class).is_some_and(|e| e.hooks.taken_cond.is_some()) {
                let key = (b.serial, b.class, b.cls);
                if !taken_cond(w, own, key, attacker, boxed, hp, by) {
                    continue;
                }
            }
            let Some(b) = w.fighter(own).buffs.buffs.get(i - 1) else { continue };
            if b.mods_off == Some(true) {
                continue;
            }
            let d = def_view(w, ActorRef::Fighter(own), b.cls, b.own.as_ref());
            if !d.some() {
                continue;
            }
            let Some(m) = buff_damage_mod(w, d, true, b.stacks) else { continue };
            for (i, fi) in TAKEN.iter().enumerate() {
                if m.t[*fi] != t {
                    continue;
                }
                let v = m.v[*fi].unwrap_or(0.0);
                if t == 3.0 {
                    x[i] = v;
                } else {
                    changed = true;
                    let r = if t == 1.0 { x[i] * v } else { x[i] + v };
                    acc[i] += r - x[i];
                }
            }
            if m.dir_t == t {
                let (mx, my) = (m.dir.0.unwrap_or(0.0), m.dir.1.unwrap_or(0.0));
                if t == 3.0 {
                    dir = (mx, my);
                } else {
                    changed = true;
                    let rx = if t == 1.0 { dir.0 * mx } else { dir.0 + mx };
                    let ry = if t == 1.0 { dir.1 * my } else { dir.1 + my };
                    acc_dir.0 += rx - dir.0;
                    acc_dir.1 += ry - dir.1;
                }
            }
            if m.effect.is_some() {
                a_effect = m.effect;
            }
        }
        if t == 3.0 {
            break;
        }
        if changed {
            for i in 0..4 {
                x[i] += acc[i];
            }
            dir = (dir.0 + acc_dir.0, dir.1 + acc_dir.1);
        }
        if a_effect.is_some() {
            effect = a_effect;
        }
    }
    TakenHit { damage: x[0], scaling: x[1], hit_stun: x[2], hit_pause: x[3], dir, effect }
}

/// The classes of the build with a DealtDamageModCondition of their own (`DEALT_COND_OWN`), and the children that
/// inherit one with no graph of their own.
pub(super) const DEALT_COND_OWN: [&str; 44] = [
    "Buff_AryaAllySetup_C",
    "Buff_AryaBackStab_C",
    "Buff_BackStab_C",
    "Buff_BatmanOnHitApplyBuff_C",
    "Buff_PassiveApplyBuffonHit_C",
    "Buff_C015Eating_C",
    "Buff_MeeseeksDamageWithHitstun_C",
    "Buff_C021_Shocked_C",
    "Buff_ClearHeadspace_C",
    "Buff_CullTheWeak_C",
    "Buff_DamageBoostOnDebuffHit_C",
    "Buff_Finn_GemOnCharge_C",
    "Buff_Garnet_Slow_C",
    "Buff_IceProjectile_C",
    "Buff_Inevitable_C",
    "Buff_InMemoriam_C",
    "Buff_LastStand_C",
    "Buff_PaintedTarget_C",
    "Buff_Perk_AirMeleeDamageBoost_Small_C",
    "Buff_Perk_AirMeleeKnockbackBoost_Small_C",
    "Buff_Perk_ChargeArmorBreak_C",
    "Buff_Perk_GroundMeleeDamageBoost_Small_C",
    "Buff_Perk_GroundMeleeKnockbackBoost_Small_C",
    "Buff_Perk_KBAngleDependent_C",
    "Buff_Perk_ProjectileDamageBoost_Small_C",
    "Buff_Perk_ProjectileKnockbackBoost_Small_C",
    "Buff_ProjectileApplyBuff_C",
    "Buff_ProjectileGrayHealth_C",
    "Buff_Sniper_C",
    "Buff_Superman_IceBreaker_C",
    "Buff_Perk_AirMeleeDamageBoost_Medium_C",
    "Buff_Perk_AirMeleeDamageBoost_Large_C",
    "Buff_Perk_AirMeleeKnockbackBoost_Medium_C",
    "Buff_Perk_AirMeleeKnockbackBoost_Large_C",
    "Buff_Perk_GroundMeleeDamageBoost_Medium_C",
    "Buff_Perk_GroundMeleeDamageBoost_Large_C",
    "Buff_Perk_GroundMeleeKnockbackBoost_Medium_C",
    "Buff_Perk_GroundMeleeKnockbackBoost_Large_C",
    "Buff_Perk_HorizontalDamageBoost_C",
    "Buff_Perk_UpwardDamageBoost_C",
    "Buff_ProjectileToMeleeFire_C",
    "Buff_Perk_ProjectileDamageBoost_Medium_C",
    "Buff_Perk_ProjectileDamageBoost_Large_C",
    "Buff_Perk_ProjectileKnockbackBoost_Large_C",
];

/// `applyDealtDamageMods`: Comp_State_Manager ApplyBuffDamageMods(hit, DamageTaken false) on
/// the dealer's State Manager (pfgDoDamage @5617-5904): the packet, or a copy with the fields a buff changed.
/// `hit_box`: IsValid(HitCollision). A class's condition may write the World (a buff's own Active, as
/// Buff_PassiveApplyBuffonHit's): it is called with the World in the pass's order, as the actor side's.
pub fn apply_dealt_damage_mods<'a>(
    w: &mut World,
    own: FighterId,
    victim: ActorRef,
    p: &'a HitPacket,
    hit_box: bool,
) -> Cow<'a, HitPacket> {
    let wr: &World = w;
    let bs = &wr.fighter(own).buffs.buffs;
    if bs.is_empty() {
        return Cow::Borrowed(p);
    }
    let list: Vec<DealtBuff> = bs
        .iter()
        .map(|b| {
            let d = def_view(wr, ActorRef::Fighter(own), b.cls, b.own.as_ref());
            let mods = if d.some() { buff_damage_mod(wr, d, false, b.stacks) } else { None };
            DealtBuff { serial: b.serial, cls: b.cls, class: b.class, mods: std::cell::RefCell::new(mods) }
        })
        .collect();
    // The condition's view of the hit once a buff changed a field, built in a packet of the World's pool.
    let mut buf = w.scratch.hit_packets.pop().unwrap_or_default();
    let out = dealt_mods_over_in(
        &list,
        |b| b.mods.borrow().clone(),
        |b, view| match kind_of(w, b.class).and_then(|e| e.hooks.dealt_cond) {
            Some(c) => {
                let r = c(w, victim, own, own, view.packet(), BuffRef { fighter: own, serial: b.serial }, hit_box);
                // The mods are read after the condition (`def(b)` follows `cond`): a condition that writes
                // the instance's mods (Buff_Superman_IceBreaker's DamageMod) is read as written.
                let wr: &World = w;
                if let Some(x) = wr.fighter(own).buffs.buffs.iter().find(|x| x.serial == b.serial) {
                    let d = def_view(wr, ActorRef::Fighter(own), x.cls, x.own.as_ref());
                    *b.mods.borrow_mut() = if d.some() { buff_damage_mod(wr, d, false, x.stacks) } else { None };
                }
                r
            }
            None => dealt_cond_of(w, w.names.str(b.cls)),
        },
        p,
        &mut buf,
    );
    if w.scratch.hit_packets.len() < 32 {
        w.scratch.hit_packets.push(buf);
    }
    out
}

/// A buff of the dealt pass: its place, its class and its mod (as at the pass's start, re-read after its condition).
pub(super) struct DealtBuff {
    serial: u32,
    cls: Name,
    class: BuffClass,
    /// Re-read behind its condition (`apply_dealt_damage_mods`).
    mods: std::cell::RefCell<Option<DamageMod>>,
}

/// `dealtCondDefault`: a class's part in the dealt pass without a condition of its own:
/// BuffParentActor's true, unless the build gives the class one the port lacks: warned, and no part.
pub fn dealt_cond_default(w: &World, cls: Name) -> bool {
    dealt_cond_of(w, w.names.str(cls))
}

pub(super) fn dealt_cond_of(w: &World, cls: &str) -> bool {
    if !DEALT_COND_OWN.contains(&cls) {
        return true;
    }
    warn_once(w, name!("a buff's DealtDamageModCondition is not ported"));
    false
}

/// The four float fields of ApplyDamageBuffsOfType: the mod and the packet field it changes.
pub(super) const DEALT: [usize; 4] = [DAMAGE, KB, HIT_PAUSE, HIT_STUN];

/// `dealtModsOver`: ApplyDamageBuffsOfType's three passes over a State Manager's buff
/// children (`list`, in their order) with their mods (`mods`: GetDamageMod(false)) and the condition (`cond`: the
/// class's DealtDamageModCondition; its `view` the hit as the pass has it): the fighter's and a spawned actor's alike.
/// Override (3) writes the hit at once; Multiply (1) and Add (2) accumulate (In x mod - In) or (mod), added after the
/// loop of passes 1 and 2; ArmorBreak, DestroyProjectiles, HitEffectOverride and ReflectProjectiles of a taking-part
/// buff are ORed in. The packet comes back as it was when no buff changed a field.
/// Deviation: the order is the buff list's; the build's is Map_Keys of the Children map, which reuses the slot of a
/// destroyed actor. It matters between a Multiply and an Override of one field in one pass only, which no class of the
/// ported data has.
pub fn dealt_mods_over<'a, B>(
    list: &[B],
    mods: impl Fn(&B) -> Option<DamageMod>,
    cond: impl FnMut(&B, &mut DealtView) -> bool,
    p: &'a HitPacket,
) -> Cow<'a, HitPacket> {
    dealt_mods_over_in(list, mods, cond, p, &mut HitPacket::default())
}

/// The hit as a condition of the dealt pass reads it ([`DealtView::packet`]): the packet itself until a buff has changed
/// a field, then the packet with the changes, written into a buffer reused across the conditions' calls.
pub struct DealtView<'p, 'b> {
    p: &'p HitPacket,
    x: [Real; 7],
    set: [bool; 7],
    dir: (Real, Real),
    dir_set: bool,
    flags: (bool, bool, bool),
    effect: Option<Name>,
    buf: &'b mut HitPacket,
}

impl DealtView<'_, '_> {
    /// The hit as the pass has it now.
    pub fn packet(&mut self) -> &HitPacket {
        let changed = self.set.iter().any(|s| *s)
            || self.dir_set
            || self.effect.is_some()
            || self.flags.0
            || self.flags.1
            || self.flags.2;
        if !changed {
            return self.p;
        }
        HitPacket::clone_from(&mut *self.buf, self.p);
        self.write_changes_into_buf();
        self.buf
    }

    fn write_changes_into_buf(&mut self) {
        write_dealt_changes(self.buf, &self.x, &self.set, self.dir, self.dir_set, self.flags, self.effect);
    }
}

/// The fields the dealt pass changed, written into `o` (a copy of the packet).
pub(super) fn write_dealt_changes(
    o: &mut HitPacket,
    x: &[Real; 7],
    set: &[bool; 7],
    dir: (Real, Real),
    dir_set: bool,
    fl: (bool, bool, bool),
    effect: Option<Name>,
) {
    for i in DEALT {
        if set[i] {
            let v = Some(x[i]);
            match i {
                DAMAGE => o.damage = v,
                KB => o.knock_back_scaling = v,
                HIT_PAUSE => o.hit_pause_time = v,
                _ => o.hit_stun_mult = v,
            }
        }
    }
    if dir_set {
        // The vector is `{ X, Y }`: no Z.
        o.knock_back_direction = Some(DataVec { x: Some(dir.0), y: Some(dir.1), z: None });
    }
    if effect.is_some() {
        o.on_hit_effect_override = effect;
    }
    if fl.0 {
        o.armor_pierce = Some(true);
    }
    if fl.1 {
        o.destroy_projectiles = Some(true);
    }
    if fl.2 {
        o.reflect_projectiles = Some(true);
    }
}

/// [`dealt_mods_over`] with the conditions' view built in `buf` (a packet of the World's pool).
pub fn dealt_mods_over_in<'a, B>(
    list: &[B],
    mods: impl Fn(&B) -> Option<DamageMod>,
    mut cond: impl FnMut(&B, &mut DealtView) -> bool,
    p: &'a HitPacket,
    buf: &mut HitPacket,
) -> Cow<'a, HitPacket> {
    let mut x = [0.0; 7];
    x[DAMAGE] = p.damage.unwrap_or(0.0);
    x[KB] = p.knock_back_scaling.unwrap_or(0.0);
    x[HIT_PAUSE] = p.hit_pause_time.unwrap_or(0.0);
    x[HIT_STUN] = p.hit_stun_mult.unwrap_or(1.0);
    let mut set = [false; 7];
    let kd = p.knock_back_direction.as_ref();
    let mut dir = (kd.and_then(|v| v.x).unwrap_or(1.0), kd.and_then(|v| v.y).unwrap_or(0.0));
    let mut dir_set = false;
    let (mut pierce, mut destroy, mut reflect) = (false, false, false);
    let mut effect: Option<Name> = None;
    for t in [1.0, 2.0, 3.0] {
        let mut acc = [0.0; 7];
        let mut hit = [false; 7];
        let (mut acc_x, mut acc_y, mut acc_dir) = (0.0, 0.0, false);
        let (mut a_pierce, mut a_destroy, mut a_reflect) = (false, false, false);
        let mut a_effect: Option<Name> = None;
        for b in list {
            let take = {
                let mut view =
                    DealtView { p, x, set, dir, dir_set, flags: (pierce, destroy, reflect), effect, buf: &mut *buf };
                cond(b, &mut view)
            };
            if !take {
                continue;
            }
            let Some(m) = mods(b) else { continue };
            for i in DEALT {
                if m.t[i] != t {
                    continue;
                }
                let v = m.v[i].unwrap_or(0.0);
                if t == 3.0 {
                    x[i] = v;
                    set[i] = true;
                } else {
                    let r = if t == 1.0 { x[i] * v } else { x[i] + v };
                    acc[i] += r - x[i];
                    hit[i] = true;
                }
            }
            if m.dir_t == t {
                let (mx, my) = (m.dir.0.unwrap_or(0.0), m.dir.1.unwrap_or(0.0));
                if t == 3.0 {
                    dir = (mx, my);
                    dir_set = true;
                } else {
                    let rx = if t == 1.0 { dir.0 * mx } else { dir.0 + mx };
                    let ry = if t == 1.0 { dir.1 * my } else { dir.1 + my };
                    acc_x += rx - dir.0;
                    acc_y += ry - dir.1;
                    acc_dir = true;
                }
            }
            a_pierce |= m.armor_break;
            a_destroy |= m.destroy_projectiles;
            if m.effect.is_some() {
                a_effect = m.effect;
            }
            a_reflect |= m.reflect_projectiles;
        }
        if t == 3.0 {
            break;
        }
        for i in DEALT {
            if hit[i] {
                x[i] += acc[i];
                set[i] = true;
            }
        }
        if acc_dir {
            dir = ((dir.0 + acc_x), (dir.1 + acc_y));
            dir_set = true;
        }
        if a_effect.is_some() {
            effect = a_effect;
        }
        pierce |= a_pierce;
        destroy |= a_destroy;
        reflect |= a_reflect;
    }
    if !(set.iter().any(|s| *s) || dir_set || effect.is_some() || pierce || destroy || reflect) {
        return Cow::Borrowed(p);
    }
    let mut o = p.clone();
    write_dealt_changes(&mut o, &x, &set, dir, dir_set, (pierce, destroy, reflect), effect);
    Cow::Owned(o)
}

/// `applyKnockBackMultipliers`: Comp_State_Manager ApplyKnockBackMultipliers over this
/// fighter's buff actors (GetDamageMod with DamageTaken): the three knockback axes of the struct alone (@957-2171; no
/// condition). In UE axes: horizontal = Y = -sim x, vertical = Z = sim y.
pub fn apply_knock_back_multipliers(w: &World, f: FighterId, vx: Real, vy: Real, taken: bool) -> (Real, Real) {
    let mut h = -vx;
    let mut v = vy;
    for b in &w.fighter(f).buffs.buffs {
        if taken && b.mods_off == Some(true) {
            continue;
        }
        let d = def_view(w, ActorRef::Fighter(f), b.cls, b.own.as_ref());
        if !d.some() {
            continue;
        }
        let Some(m) = buff_damage_mod(w, d, taken, b.stacks) else { continue };
        if h != 0.0 {
            h = apply_mod(h, m.v[H_KB], m.t[H_KB], false);
        }
        if v > 0.0 {
            v = apply_mod(v, m.v[UP_KB], m.t[UP_KB], false);
        }
        if v < 0.0 {
            v = apply_mod(v, m.v[DOWN_KB], m.t[DOWN_KB], true);
        }
    }
    if taken {
        // the port's own Featherweight and Heavyweight (`own_rules`)
        let k = crate::world::own_rules::taken_knockback(w, f);
        h *= k;
        v *= k;
    }
    (if h == 0.0 { 0.0 } else { -h }, v)
}

/// `modType`: BuffModType as ApplyDamageBuffsOfType switches on it: 0 DoNothing, 1 Multiply,
/// 2 Add, 3 Override (NewEnumerator3, 2, 1, 0); a number is taken as it is.
pub fn mod_type(t: Option<&Value>) -> Real {
    let s = match t {
        Some(Value::Num(n)) => return crate::math::narrow(*n),
        Some(Value::Str(s)) => s.as_str(),
        _ => return 0.0,
    };
    // The first `NewEnumerator\d+` of the text.
    const P: &str = "NewEnumerator";
    let mut rest = s;
    while let Some(i) = rest.find(P) {
        let tail = &rest[i + P.len()..];
        let n = tail.bytes().take_while(u8::is_ascii_digit).count();
        if n > 0 {
            return match &tail[..n] {
                "3" => 0.0,
                "2" => 1.0,
                "1" => 2.0,
                "0" => 3.0,
                _ => 0.0,
            };
        }
        rest = &rest[i + 1..];
    }
    0.0
}

/// `applyMod`: ApplyKnockBackMultipliers' switch: 0 keep, 1 multiply, 2 add (downward:
/// Mod - V), 3 set. An unset mod is NaN, as `undefined` is in JavaScript's arithmetic.
pub(super) fn apply_mod(x: Real, m: Option<Real>, t: Real, down: bool) -> Real {
    let m = m.unwrap_or(Real::NAN);
    if t == 1.0 {
        x * m
    } else if t == 2.0 {
        if down { m - x } else { x + m }
    } else if t == 3.0 {
        m
    } else {
        x
    }
}
