//! The heal, the rescue and the fire buffs, and BuffParentActor's loop sound.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- the heal, the rescue, the fire

/// `healBegin`: Buff_HealOverTime ReceiveBeginPlay (ubergraph 489): FireVFXOn,
/// BPI_PopText('HEALING'), the heal loop at once (ApplyHealing(HealingOnInterval), Delay(HealingTickTime)), and
/// Delay(MaxLifetime) -> K2_DestroyActor beside the parent's life timer.
/// Unverified: the first Delay is taken to count the spawn frame; the negative damage is taken to pass Comp_Armor's
/// CalculateTempHealthDamage unchanged; RecordDamage is not fed.
pub fn heal_begin(w: &mut World, f: FighterId, b: BuffRef) {
    let tick = crate::real(w.fighter(f).clock.tick);
    let d = inst_view(w, b);
    let (on, every, life) =
        (d.num("HealingOnInterval").unwrap_or(0.0), d.num("HealingTickTime").unwrap_or(0.0), d.num("MaxLifetime"));
    if let Some(x) = buff_mut(w, b) {
        x.born = Some(tick);
    }
    let id = w.fighter(f).id;
    w.fighter_mut(f).events.push(Event::PopText {
        fighter: id,
        kind: PopKind::Healing,
        stacks: 0.0,
        gain: None,
        params: None,
    });
    apply_healing(w, f, on);
    let Some(x) = buff_mut(w, b) else { return };
    x.heal = Some(max(latent_frames(every) - 1.0, 1.0));
    if let Some(l) = life
        && l > 0.0
        && x.frames > latent_frames(l)
    {
        x.frames = latent_frames(l);
    }
}

/// `rescueBegin`: Buff_OnExitedArenaTeleportToAlly ReceiveBeginPlay (ubergraph 1825): the
/// rescue's Delay(Duration 4), taken to count the spawn frame as `heal_begin`'s.
pub fn rescue_begin(w: &mut World, f: FighterId, b: BuffRef, instigator: Option<FighterId>) {
    let tick = crate::real(w.fighter(f).clock.tick);
    let by = instigator.map_or(-1.0, |i| crate::real(w.fighter(i).id));
    let dur = inst_view(w, b).num("Duration").unwrap_or(0.0);
    let Some(x) = buff_mut(w, b) else { return };
    x.born = Some(tick);
    x.by = Some(by);
    x.rescue = Some(max(latent_frames(dur) - 1.0, 1.0));
}

/// `rescueEnd`: Buff_OnExitedArenaTeleportToAlly ReceiveDestroyed -> RemoveBuffVisuals:
/// sfx_cha_C019_teleport_ally_end at the owner.
pub fn rescue_end(w: &mut World, f: FighterId, b: Name) {
    if b != name!("Buff_OnExitedArenaTeleportToAlly_C") {
        return;
    }
    let (x, y, id) = (w.fighter(f).body.x, actor_y(w, f), w.fighter(f).id);
    w.fighter_mut(f).events.push(sound_at(id, name!("sfx_cha_C019_teleport_ally_end"), Some(x), Some(y)));
}

/// A `sound` event of the fighter.
pub(super) fn sound_at(fighter: i32, ev: Name, x: Option<Real>, y: Option<Real>) -> Event {
    Event::Sound { fighter, ev, x, y, hit: None, pooled: false, key: None }
}

/// A sound event of a class's data (`d.k`, posted when set).
pub(super) fn data_sound(w: &mut World, f: FighterId, ev: Option<Name>, at: bool) {
    let Some(ev) = ev.filter(|e| !e.is_none()) else { return };
    let id = w.fighter(f).id;
    let (x, y) = if at { (Some(w.fighter(f).body.x), Some(actor_y(w, f))) } else { (None, None) };
    w.fighter_mut(f).events.push(sound_at(id, ev, x, y));
}

/// A data string as a name (`d.k`, none when unset or empty).
pub(super) fn data_str(w: &World, d: Def, k: &str) -> Option<Name> {
    d.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).and_then(|s| data_name(w, s))
}

/// `endBuff`: K2_DestroyActor on one of this fighter's buffs from outside its own graph: its
/// EndPlay runs in the call.
pub fn end_buff(w: &mut World, f: FighterId, b: BuffRef) {
    let Some(x) = buff_mut(w, b) else { return };
    if x.frames <= 0.0 {
        return;
    }
    x.frames = 0.0;
    tick_buffs(w, f, true);
}

/// `HELD_GROUP`: StateGroups byte 11 (NewEnumerator12 is 11), the Held group.
pub const HELD_GROUP: &str = "StateGroups::NewEnumerator12";

/// The StateInfo.Group of a buff's class.
pub(super) fn group_of(w: &World, f: FighterId, cls: Name) -> Option<&str> {
    buff_def(w, ActorRef::Fighter(f), cls)
        .and_then(|d| d.get("StateInfo"))
        .and_then(Value::as_obj)
        .and_then(|s| s.get("Group"))
        .and_then(Value::as_str)
}

/// `removeBuff`: Comp_State_Manager.RemoveBuff(BuffToRemove, BuffGroupToRemove): every valid
/// Buff_Parent actor of the class or a child of it ([`is_buff_of_class`] @846) or (a group other than 0) of the group
/// gets K2_DestroyActor (@986), its EndPlay inside the call. True: one was destroyed.
pub fn remove_buff(w: &mut World, f: FighterId, cls: Option<Name>, group: Option<Name>) -> bool {
    if cls.is_none() && group.is_none() {
        return false;
    }
    let mut any = false;
    let list = refs(w, f);
    for &r in &list {
        let Some(b) = buff(w, r) else { continue };
        if b.frames <= 0.0 {
            continue;
        }
        let by_group = group.is_some_and(|g| group_of(w, f, b.cls) == Some(w.names.str(g)));
        let of_class = cls.is_some_and(|c| c == b.cls || is_buff_of_class(w, w.names.str(b.cls), w.names.str(c)));
        if of_class || by_group {
            end_buff(w, f, r);
            any = true;
        }
    }
    put_refs(w, list);
    any
}

/// `breakBuffStates`: Comp_State_Manager.BreakBuffStates(StateGroups, Buffs) @0-1124: every
/// valid Buff_Parent actor whose exact class is in Buffs or whose StateInfo.Group is in StateGroups gets
/// K2_DestroyActor (@978) inside the loop. True: one was destroyed.
pub fn break_buff_states(w: &mut World, f: FighterId, states: &[&str], buffs: &[Name]) -> bool {
    if states.is_empty() && buffs.is_empty() {
        return false;
    }
    let mut any = false;
    let list = refs(w, f);
    for &r in &list {
        let Some(b) = buff(w, r) else { continue };
        if b.frames <= 0.0 {
            continue;
        }
        let g = group_of(w, f, b.cls);
        if buffs.contains(&b.cls) || g.is_some_and(|g| states.contains(&g)) {
            end_buff(w, f, r);
            any = true;
        }
    }
    put_refs(w, list);
    any
}

/// `passiveFrom`: a live registered buff on this fighter whose Instigator is `o`.
pub fn passive_from(w: &World, f: FighterId, o: FighterId) -> bool {
    w.fighter(f).buffs.buffs.iter().any(|b| b.frames > 0.0 && b.src == Some(o) && kind_of(w, b.class).is_some())
}

/// `turnOffHitBoxes`: Comp_State_Manager.TurnOffHitboxCheck (@2166-2196): the first buff whose
/// DealtDamageMods.TurnOffHitBoxes is true (the live values).
pub fn turn_off_hit_boxes(w: &World, f: FighterId) -> bool {
    w.fighter(f).buffs.buffs.iter().any(|b| {
        b.frames > 0.0 && {
            let d = def_view(w, ActorRef::Fighter(f), b.cls, b.own.as_ref());
            truthy(d.obj("DealtDamageMods").and_then(|m| m.get("TurnOffHitBoxes")))
        }
    })
}

/// `buffOf`: the live buff of a class on this fighter.
pub fn buff_of(w: &World, f: FighterId, cls: Name) -> Option<BuffRef> {
    w.fighter(f)
        .buffs
        .buffs
        .iter()
        .find(|b| b.cls == cls && b.frames > 0.0)
        .map(|b| BuffRef { fighter: f, serial: b.serial })
}

/// `hitByAllyBound`: one of this fighter's live buffs has bound its
/// Comp_Pawn_HitBoxHandler.HitByAlly (`ally_hit`) or its Comp_Pawn_DamageManager.HitByAlly (BuffKind.damageHitByAlly).
pub fn hit_by_ally_bound(w: &World, f: FighterId) -> bool {
    w.fighter(f)
        .buffs
        .buffs
        .iter()
        .any(|b| b.frames > 0.0 && (b.ally_hit || kind_of(w, b.class).is_some_and(|e| e.damage_hit_by_ally)))
}

/// `lightHitRefused`: DamageAndLaunch @718 -> @8047 for a buff actor's own light hit on an
/// owner whose DamageDisabled makes CanBeHitBy refuse it: the DamageManager's HitByAlly, then nothing.
/// Deviation: CalculateArmor @7560, which runs ahead of the team test for a hit without Buff_Elemental_NoArmorDamage, is
/// not made for it.
pub(super) fn light_hit_refused(w: &mut World, f: FighterId, hit: HitPacket) {
    if hit_by_ally_bound(w, f) {
        let arg = BuffSignalArg { hit: Some(Box::new(hit)), ..BuffSignalArg::default() };
        buff_signal(w, f, BuffSignal::DamageHitByAlly, arg);
    }
}

/// `buffSignal`: a delegate of this fighter that a registered buff class has bound
/// (BuffKind.on), to the buffs there when the signal is sent. BuffParentActor's handler of the owner's DamageManager
/// KnockedBack @5633: DestroyOnOwnerInterrupt -> K2_DestroyActor, else the class's own.
pub fn buff_signal(w: &mut World, f: FighterId, sig: BuffSignal, arg: BuffSignalArg) {
    let mut any = false;
    let list = refs(w, f);
    for &r in &list {
        let Some(b) = buff(w, r) else { continue };
        if b.frames <= 0.0 {
            continue;
        }
        let (cls, class) = (b.cls, b.class);
        if sig == BuffSignal::KnockedBack
            && truthy(buff_def(w, ActorRef::Fighter(f), cls).and_then(|d| d.get("DestroyOnOwnerInterrupt")))
        {
            buff_mut(w, r).expect("found above").frames = 0.0;
            any = true;
            continue;
        }
        let Some(on) = kind_of(w, class).and_then(|e| e.hooks.on) else { continue };
        if !on(w, f, r, sig, &arg) {
            continue;
        }
        if let Some(x) = buff_mut(w, r) {
            x.frames = 0.0;
        }
        any = true;
    }
    put_refs(w, list);
    if any {
        tick_buffs(w, f, true);
    }
}

/// `buffTakeAnyDamage`: the owner's OnTakeAnyDamage to the buff actors whose class binds it.
/// Unverified: the buffs' place among the delegate's other bound functions is taken as first after
/// Comp_Actor_Damage's.
pub fn buff_take_any_damage(w: &mut World, f: FighterId, damage: Real, by: Option<FighterId>) {
    let mut any = false;
    let list = refs(w, f);
    for &r in &list {
        let Some(b) = buff(w, r) else { continue };
        if b.frames <= 0.0 {
            continue;
        }
        let Some(h) = kind_of(w, b.class).and_then(|e| e.hooks.take_any_damage) else { continue };
        if !h(w, f, r, damage, by) {
            continue;
        }
        if let Some(x) = buff_mut(w, r) {
            x.frames = 0.0;
        }
        any = true;
    }
    put_refs(w, list);
    if any {
        tick_buffs(w, f, true);
    }
}

/// `applyHealing`: ApplyDamage(owner, -FMin(CurrentDamage, HealAmount)); Comp_Actor_Damage
/// OnTakeAnyDamage passes the negative amount on to RecordDamage's BPI_UpdateFFATeamDamage (@549).
pub fn apply_healing(w: &mut World, f: FighterId, amount: Real) {
    let h = min(w.fighter(f).stats.damage, amount);
    let x = w.fighter_mut(f);
    x.stats.damage -= h; // CurrentDamage is a float
    ffa_damage(w, f, -h);
    if h != 0.0 {
        signal_bound(w, f, FighterSignal::TakeAnyDamage, false, -h, Name::NONE, None);
    }
}

/// `fireBegin`: Buff_Fire ReceiveBeginPlay (ubergraph 941): two looping timers of
/// DamageTickTime, InitialVisuals @1147, the parent's loop sound (StartLoopSoundMulticast @1593).
/// Unverified: the looping re-arm is ExpireTime += Rate (4.26 source, not read in the exe).
pub fn fire_begin(w: &mut World, f: FighterId, b: BuffRef, instigator: Option<FighterId>) {
    let tick = crate::real(w.fighter(f).clock.tick);
    let d = inst_view(w, b);
    let dmg = pnum(d.obj("HitDamageOnInterval"), "Damage").unwrap_or(0.0);
    let every = timer_frames(d.num("DamageTickTime"));
    let start = data_str(w, d, "SFX_Loop_Start");
    let Some(x) = buff_mut(w, b) else { return };
    x.born = Some(tick);
    x.src = instigator; // SpawnBuffActor @842: the actor's Instigator (RecordDamage credits it)
    x.fire_dmg = Some(dmg);
    x.fire = Some(every);
    data_sound(w, f, start, false);
    fire_visuals(w, f, b);
}

/// `fireVisuals`: InitialVisuals @1800 (also after every AddStack, @2844): SFX_Ignite.
/// Deviation: PS_HitImpact_TEMPLATE at the owner and the PS_Debuff_Fire_FOE loop on the mesh are not drawn.
pub(super) fn fire_visuals(w: &mut World, f: FighterId, b: BuffRef) {
    let ev = data_str(w, inst_view(w, b), "SFX_Ignite");
    data_sound(w, f, ev, false);
}

/// The respawn's end of a buff (`fireEnd`): BuffParentActor's StopLoopSound for a live
/// buff ([`parent_loop_end`]), then the Fire path's own ([`fire_loop_end`]).
pub fn fire_end(w: &mut World, f: FighterId, b: BuffRef) {
    if let Some(x) = buff(w, b)
        && x.frames > 0.0
    {
        let parent = !kind_of(w, x.class).is_some_and(|k| k.end_skips_parent);
        parent_loop_end(w, f, b, parent);
    }
    fire_loop_end(w, f, b);
}

/// `fireEnd`: BuffParentActor ReceiveEndPlay -> StopLoopSound: SFX_Loop_Stop on the buff
/// actor @4957, SFX_Loop_End at the owner's location @5132.
pub(super) fn fire_loop_end(w: &mut World, f: FighterId, b: BuffRef) {
    let Some(x) = buff(w, b) else { return };
    if x.fire.is_none() {
        return;
    }
    let d = inst_view(w, b);
    let (stop, end) = (data_str(w, d, "SFX_Loop_Stop"), data_str(w, d, "SFX_Loop_End"));
    data_sound(w, f, stop, false);
    data_sound(w, f, end, true);
}

// ---- BuffParentActor's loop sound (posted per class only: the classes below)

/// A class whose own code posts BuffParentActor's loop sound, each in its own form (its own key and kind of event):
/// the Fire path (`fire_begin` / `fire_loop_end`), Finn's shop buffs, Buff_HeldByPlasmaBall, C021's chain victim,
/// Buff_Damage_Electric and its child Buff_Low_Damage_Electric, the gauntlets and Garnet's bubbles, the polymorphs.
/// The shared post leaves it alone.
pub(super) fn own_loop_sound(w: &World, class: BuffClass, cls: Name, fire: bool) -> bool {
    use BuffClass as C;
    fire || matches!(
        class,
        C::FinnShopBootsBuff
            | C::FinnShopBootsBuffAlly
            | C::FinnShopArmorBunsBuff
            | C::BuffHeldByPlasmaBall
            | C::C021BuffElectricChainVictim
            | C::BuffDamageElectric
            | C::BuffLowDamageElectric
            | C::BuffSupermanAllyIceGauntlet
            | C::BuffAllyElectricGauntlets
            | C::BuffFireGauntlets
            | C::BuffGarnetElecInsideBubble
            | C::BuffGarnetElecOutsideBubble
            | C::BuffGarnetFullPowerGauntlets
    ) || w.registry.polymorph_children.get(w.names.str(cls)).is_some()
}

/// The key of what a buff actor posts on itself: its class and its owner (a fighter holds one live buff of a class).
pub(super) fn parent_loop_key(w: &World, f: FighterId, cls: Name) -> SoundKey {
    SoundKey { tag: cls, n: w.fighter(f).id }
}

fn parent_event(w: &World, _buff: &FighterBuff, d: Def<'_>, field: &str) -> Option<Name> {
    #[cfg(feature = "custom-fighters")]
    if _buff.class == BuffClass::PackageTransfer {
        return crate::package::full::status::grant_event(w, _buff, d, field);
    }
    data_str(w, d, field)
}

/// BuffParentActor ReceiveBeginPlay @1593 StartLoopSoundMulticast -> StartLoopSound @5219: SFX_Loop_Start, when
/// valid, on the buff actor (PF_Post_Event(SFX_Loop_Start, self, self) @5258), on the buff's key. `fire`: the class
/// takes the Fire path.
pub(super) fn parent_loop_begin(w: &mut World, f: FighterId, b: BuffRef, fire: bool) {
    let Some(x) = buff(w, b) else { return };
    let (class, cls) = (x.class, x.cls);
    if own_loop_sound(w, class, cls, fire) {
        return;
    }
    let Some(ev) = parent_event(w, x, inst_view(w, b), "SFX_Loop_Start") else { return };
    let (fighter, key) = (w.fighter(f).id, parent_loop_key(w, f, cls));
    w.fighter_mut(f).events.push(Event::SoundStart { fighter, ev, key });
}

/// BuffParentActor ReceiveEndPlay @4282 -> StopLoopSound @4301 (@4913): SFX_Loop_Stop, when valid, on the buff actor
/// (@4957), SFX_Loop_End, when valid, at the owner's location (PF_Post_Event_At_Location @5132); `parent` false for a
/// class whose EndPlay skips the parent's. Then the actor's destroy: PF_Post_Event set StopWhenOwnerDestroyed, so
/// what the actor posted on itself stops (StopAll), SFX_Loop_Stop's own play part with the loop (`cut`).
// Unverified: the destroy's stop is put here, ahead of the class's own EndPlay (it stops the buff's key alone), and
// taken as no fade.
pub(super) fn parent_loop_end(w: &mut World, f: FighterId, b: BuffRef, parent: bool) {
    let Some(x) = buff(w, b) else { return };
    let (class, cls, fire) = (x.class, x.cls, x.fire.is_some());
    if own_loop_sound(w, class, cls, fire) {
        return;
    }
    let d = inst_view(w, b);
    let [start, stop, end] = ["SFX_Loop_Start", "SFX_Loop_Stop", "SFX_Loop_End"].map(|k| parent_event(w, x, d, k));
    let (fighter, key) = (w.fighter(f).id, parent_loop_key(w, f, cls));
    let mut on_self = start.is_some();
    if parent {
        if let Some(ev) = stop {
            let e = Event::SoundStop { fighter, key, fade: None, ev: Some(ev), curve: None, cut: true };
            w.fighter_mut(f).events.push(e);
            on_self = true;
        }
        data_sound(w, f, end, true);
    }
    if on_self {
        let e = Event::SoundStop { fighter, key, fade: Some(0.0), ev: None, curve: None, cut: false };
        w.fighter_mut(f).events.push(e);
    }
}

/// A data enum value as the packet holds it: a number, or an enumerator's name.
pub(super) fn data_enum(w: &World, v: &Value) -> Option<crate::combat::DataEnum> {
    match v {
        #[allow(clippy::cast_possible_truncation, reason = "an enum's byte value")]
        Value::Num(n) => Some(crate::combat::DataEnum::Value(*n as i32)),
        Value::Str(s) => w.names.get(s).map(crate::combat::DataEnum::Name),
        _ => None,
    }
}

/// The fields of HitDamageOnInterval a pulse reads.
pub(super) struct Pulse {
    attack_id: Real,
    decay_type: Real,
    base_kb: Real,
    additive: Option<crate::combat::DataEnum>,
    scaling: Option<Real>,
    hit_stun: Option<Real>,
}

/// `firePulse`: DamageTickServer @2451: the buff actor's own HitBoxHandler.pfgDoDamage(owner,
/// HitDamageOnInterval, [Buff_Elemental_NoArmorDamage]) @2527, then Damage x PercentDecayPerTick @2631. The light path
/// of DamageAndLaunch with no armor, no hitstun, hitpause or knockback; HitByEnemy @3723 with the buff actor as the
/// DamageDealer. Then pfgDoDamage's NotifyAllyOfHit ([`buff_ally_hit`]), on either path of DamageAndLaunch.
/// An Instigator that is no fighter (a level actor's fire, `apply_level_hit`): DamageAndLaunch's LocalDmgDlrOwner is
/// the DamageDealer itself (@8521-8641), the buff actor, which becomes PreviousAttacker.
/// Unverified: HitStunMult as the broadcast passes it is the packet's.
pub(super) fn fire_pulse(w: &mut World, f: FighterId, b: BuffRef, d: &TickDef) {
    let Some(x) = buff_mut(w, b) else { return };
    let base = x.fire_dmg.unwrap_or(0.0);
    x.fire_dmg = Some(base * d.decay);
    let src = x.src;
    data_sound(w, f, d.sfx_damage, false); // DamageTickLocal @2727
    if w.fighter(f).invuln.invuln_count > 0 {
        return;
    }
    let h = &d.pulse;
    // pfgDoDamage's LocalHitInformation: HitDamageOnInterval with the pulse's Damage.
    let hit =
        HitPacket { damage: Some(base), base_knock_back: Some(h.base_kb), hit_stun_mult: h.hit_stun, ..d.packet() };
    if w.fighter(f).invuln.damage_disabled {
        light_hit_refused(w, f, hit.clone());
        buff_ally_hit(w, f, src, hit);
        return;
    }
    #[allow(clippy::cast_possible_truncation, reason = "the data's integers")]
    let dh = DecayHit {
        attack_id: h.attack_id as i32,
        decay_type: h.decay_type as i32,
        decay_name: name!("None"),
        combo_name: name!("None"),
        base_knock_back: h.base_kb,
        launch_knock_back: None,
        additive_kb_mode: h.additive,
        knock_back_scaling: h.scaling,
        hit_stun_mult: h.hit_stun,
    };
    // A fire lit by a level actor (the Elements tutorial's fire walls, no Instigator): the buff actor becomes
    // PreviousAttacker, as the decode above has it.
    note_attacker(w, f, src.map_or(ActorRef::Buff(b), ActorRef::Fighter), &dh);
    // Attacker: the buff actor, no hit box. Deviation: the build passes the buff actor as the attacker object; the
    // Rust attacker refs name no buff actor, so the conditions are given none.
    let hp = d.packet();
    let mut dmg = apply_taken_damage_mods(w, f, base, 0.0, 0.0, src, false, None, Some(&hp))[0];
    light_hit_tail(w, f, &mut dmg, src, h.base_kb, h.hit_stun.unwrap_or(0.0));
    buff_ally_hit(w, f, src, hit);
    // pfgDoDamage @22407-22653: BFHitPlayer on the handler owner's owner, the buff's wearer (SpawnBuffActor @5, @710)
    crate::world::catch_up::hit_player(w, f);
}

/// pfgDoDamage's NotifyAllyOfHit (@8400 -> @21344; Comp_Pawn_HitBoxHandler NotifyAllyOfHit @0-937) for a buff actor's
/// own handler on its owner: behind IsValid(Instigator), Victim != Instigator and the Instigator's TeamIndex the
/// owner's, the owner's handler broadcasts HitByAlly(LocalHitInformation, the dealer handler's owner) @584; the
/// dealer handler's owner is the buff actor, no fighter. An invulnerable owner gets none (the dodge branch @4682 ->
/// @7381 pops ahead of it), as the callers return before.
/// ElementalBuffHitAlly @472 with the call's ElementalBuffs does nothing: Buff_Elemental_NoArmorDamage's
/// ElementalHitAlly calls its parent's, whose entry @3531 is a pop_flow.
/// Not ported: TrackActorsHitByTag and MostRecentHitActor of the buff actor's handler, which the port keeps no state
/// for.
/// Unverified: the buff actor's handler's HitAlly @886 is taken as bound by nothing.
pub(super) fn buff_ally_hit(w: &mut World, f: FighterId, src: Option<FighterId>, hit: HitPacket) {
    let Some(s) = src else { return };
    if s == f || w.fighter(s).team.team != w.fighter(f).team.team {
        return;
    }
    if hit_by_ally_bound(w, f) {
        let arg = BuffSignalArg { hit: Some(Box::new(hit)), ..BuffSignalArg::default() };
        buff_signal(w, f, BuffSignal::HitByAlly, arg);
    }
}

/// The light hit's tail, from the combo decay to HitByEnemy, as the fire pulse and the buff actor's hit share it.
pub(super) fn light_hit_tail(
    w: &mut World,
    f: FighterId,
    dmg: &mut Real,
    src: Option<FighterId>,
    base_kb: Real,
    hit_stun: Real,
) {
    if w.sandbox.is_some() {
        *dmg = crate::sandbox::combat::damage(w, src, f, *dmg);
    }
    if w.fighter(f).decay.combo_resistance {
        *dmg *= DAMAGE_DECAY_MOD;
    }
    *dmg = min(max(*dmg, 0.0), 10000.0);
    let dmg = *dmg;
    let taken = absorb_temp_health(w, f, dmg);
    record_damage(w, f, taken, src);
    ffa_damage(w, f, taken);
    receive_light_hit(w, f, taken, 0.0, 0.0); // a pause of 0 leaves a running one alone (takeHitPause)
    if let Some(m) = w.fighter(f).attackers.most_recent_attacker {
        let (mx, my) = (w.fighter(m).body.x, actor_y(w, m));
        let off = !ground_trace(w, m, mx, my, false, OFF_LEDGE_TRACE_LENGTH);
        w.fighter_mut(f).attackers.last_attacker_off_ledge = off;
    }
    if dmg > 0.0 {
        let id = w.fighter(f).id;
        w.fighter_mut(f).events.push(Event::PulseHit { fighter: id, pain_damage: dmg }); // @3360
    }
    let hit = HitPacket {
        damage: Some(dmg),
        base_knock_back: Some(base_kb),
        hit_stun_mult: Some(hit_stun),
        ..HitPacket::default()
    };
    hit_by_enemy(w, f, None, dmg, Some(&hit), None, None);
}

/// `hitByEnemy`: Comp_Pawn_DamageManager HitByEnemy (DamageAndLaunch @3723) for the buffs
/// bound to it, the team's pawns that bound this fighter's delegate, and the run-time binders.
/// Unverified: the order of the delegate's bound functions is the binding order in the build and is not read.
/// Unverified: the packet's KnockBackDirectionVector at the broadcast is taken as the direction the port's knockback
/// computed.
pub fn hit_by_enemy(
    w: &mut World,
    f: FighterId,
    dealer: Option<FighterId>,
    damage: Real,
    hit: Option<&HitPacket>,
    by: Option<ActorRef>,
    dir: Option<V2>,
) {
    if !w.fighter(f).buffs.buffs.is_empty() {
        let by_ = by.map(|a| actor_by(w, a, dealer));
        let arg = BuffSignalArg { dealer, hit: hit.map(|h| Box::new(h.clone())), by: by_, ..BuffSignalArg::default() };
        buff_signal(w, f, BuffSignal::HitByEnemy, arg);
    }
    let team = w.fighter(f).team.team;
    for i in 0..peers(w).len() {
        let o = peers(w)[i];
        if o != f
            && w.fighter(o).team.team == team
            && let Some(h) = w.fighter(o).hooks.char.ally_hit_by_enemy
        {
            h(w, o, f, damage);
        }
    }
    // the run-time binders: KnockBackDirectionVector in UE axes (X = -x, Y = y), 0 for none
    if !w.fighter(f).delegates.hit_by_enemy.is_empty() {
        let (dir_x, dir_y) = dir.map_or((0.0, 0.0), |d| (-d.x, d.y));
        let call = DelegateCall::HitByEnemy { hit, dir_x, dir_y, dealer, by };
        broadcast_bound(w, DelegateList::Pawn(f, PawnList::HitByEnemy), &call);
    }
}

/// `buffActorLightHit`: a buff actor's own Comp_Pawn_HitBoxHandler.pfgDoDamage(null, this
/// fighter, a hit of Damage alone) (Buff_Thorns ProcBuff @1219), as the fire pulse with CalculateArmor (DamageAndLaunch
/// @7560). `pierce`: the packet's ArmorPierce; `no_armor`: Buff_Elemental_NoArmorDamage among its ElementalBuffs.
/// Then NotifyAllyOfHit ([`buff_ally_hit`]) on either path.
/// Deviation: as the fire pulse, the combo decay of such a hit is combo resistance alone.
/// `buff`: the buff actor whose handler deals the hit. With no fighter Instigator, LocalDmgDlrOwner is the buff actor
/// (@8521-8641), which becomes PreviousAttacker (@835-890, @8665-8728).
#[allow(clippy::too_many_arguments, reason = "the call's inputs, and the buff actor")]
pub fn buff_actor_light_hit(
    w: &mut World,
    wearer: FighterId,
    buff: BuffRef,
    f: FighterId,
    src: Option<FighterId>,
    damage: Real,
    pierce: bool,
    no_armor: bool,
) {
    if w.fighter(f).invuln.invuln_count > 0 {
        return;
    }
    let hit = HitPacket {
        damage: Some(damage),
        base_knock_back: Some(0.0),
        hit_stun_mult: Some(0.0),
        armor_pierce: Some(pierce),
        ..HitPacket::default()
    };
    if w.fighter(f).invuln.damage_disabled {
        light_hit_refused(w, f, hit.clone());
        buff_ally_hit(w, f, src, hit);
        return;
    }
    let dh = DecayHit {
        attack_id: 0,
        decay_type: 0,
        decay_name: name!("None"),
        combo_name: name!("None"),
        base_knock_back: 0.0,
        launch_knock_back: None,
        additive_kb_mode: None,
        knock_back_scaling: Some(0.0),
        hit_stun_mult: Some(0.0),
    };
    note_attacker(w, f, src.map_or(ActorRef::Buff(buff), ActorRef::Fighter), &dh);
    let ar = if no_armor { damage } else { calculate_armor(w, f, damage, 0.0, 0.0, 1.0, pierce, None, None).damage };
    let mut dmg = apply_taken_damage_mods(w, f, ar, 0.0, 0.0, src, false, None, None)[0];
    light_hit_tail(w, f, &mut dmg, src, 0.0, 0.0);
    buff_ally_hit(w, f, src, hit);
    // pfgDoDamage @22407-22653: BFHitPlayer on the handler owner's owner, the buff's wearer (SpawnBuffActor @5, @710)
    crate::world::catch_up::hit_player(w, wearer);
}

/// `defeatBuffs`: BaseFighter's defeat tail (ubergraph 18380-19022): K2_DestroyActor on every
/// buff child with DestroyBuffWhenOwnerDefeated, one at a time (each one's EndPlay inside the loop).
/// Unverified: the loop's order is the build's array of child actors; taken as the port's list order.
pub fn defeat_buffs(w: &mut World, f: FighterId) {
    let list = refs(w, f);
    for &r in &list {
        let Some(b) = buff(w, r) else { continue };
        let on = match buff_def(w, ActorRef::Fighter(f), b.cls).and_then(|d| d.get("DestroyBuffWhenOwnerDefeated")) {
            None | Some(Value::Null) => true,
            v => truthy(v),
        };
        if b.frames <= 0.0 || !on {
            continue;
        }
        buff_mut(w, r).expect("found above").frames = 0.0;
        tick_buffs(w, f, true);
    }
    put_refs(w, list);
}

/// What `tickBuffs` reads of a buff's values at the start of its turn (`const d = instDef(f, b) ?? {}`).
pub(super) struct TickDef {
    heal_on: Real,
    heal_every: Real,
    damage_tick: Option<Real>,
    decay: Real,
    sfx_damage: Option<Name>,
    pulse: Pulse,
    stack_rate: Option<Real>,
    stun: Real,
    armor: Option<Name>,
}

impl TickDef {
    fn of(w: &World, d: Def) -> Self {
        let h = d.obj("HitDamageOnInterval");
        TickDef {
            heal_on: d.num("HealingOnInterval").unwrap_or(0.0),
            heal_every: d.num("HealingTickTime").unwrap_or(0.0),
            damage_tick: d.num("DamageTickTime"),
            decay: d.num("PercentDecayPerTick").unwrap_or(1.0),
            sfx_damage: data_str(w, d, "SFX_Damage"),
            pulse: Pulse {
                attack_id: pnum(h, "AttackID").unwrap_or(0.0),
                decay_type: pnum(h, "AttackDecayType").unwrap_or(0.0),
                base_kb: pnum(h, "BaseKnockBack").unwrap_or(0.0),
                additive: h.and_then(|h| h.get("AdditiveKBMode")).and_then(|v| data_enum(w, v)),
                scaling: pnum(h, "KnockBackScaling"),
                hit_stun: pnum(h, "HitStunMult"),
            },
            stack_rate: d.num("StackDecayRate"),
            stun: stun_duration(d),
            armor: buff_armor(d).map(|a| armor_type(w, a)),
        }
    }

    /// The fields of HitDamageOnInterval a taken-mods condition may read.
    fn packet(&self) -> HitPacket {
        HitPacket {
            base_knock_back: Some(self.pulse.base_kb),
            knock_back_scaling: self.pulse.scaling,
            hit_stun_mult: self.pulse.hit_stun,
            ..HitPacket::default()
        }
    }
}

/// `tickBuffs`: the buffs' frame (their timers, the classes' latent actions, the heal and
/// fire loops, the stack timer, the life timer), then the EndPlay of each that ended. `sweep`: only the ends of the
/// buffs already ended (frames 0), without counting a frame.
#[allow(clippy::too_many_lines, reason = "one pass over the buffs, in their own order")]
pub fn tick_buffs(w: &mut World, f: FighterId, sweep: bool) {
    if w.fighter(f).buffs.buffs.is_empty() {
        return;
    }
    let own = ActorRef::Fighter(f);
    let mut recompute = false;
    let mut walk = Walk::new(w, f);
    while let Some(r) = walk.next(w, f) {
        // A walked entry no longer in the list was swept (its EndPlay ran in an outer pass).
        let Some(b) = buff(w, r) else { continue };
        if b.swept {
            continue;
        }
        let d = TickDef::of(w, def_view(w, own, b.cls, b.own.as_ref()));
        let (cls, class) = (b.cls, b.class);
        let mut end = false;
        if sweep {
            if b.frames > 0.0 {
                continue;
            }
            end = true;
        } else {
            {
                let x = buff_mut(w, r).expect("found above");
                if x.frames > 0.0 {
                    if let Some(g) = x.gate {
                        let g = g - 1.0;
                        x.gate = if g <= 0.0 { None } else { Some(g) }; // TimedMinStackGate: the gate opens
                    }
                    if let Some(a) = x.add_age {
                        x.add_age = Some(a + 1.0);
                    }
                }
                if let Some(s) = x.rescue {
                    x.rescue = Some(s - 1.0);
                    if s - 1.0 <= 0.0 {
                        end = true;
                    }
                }
            }
            let live = |w: &World| buff(w, r).is_some_and(|x| x.frames > 0.0);
            if live(w) && w.fighter(f).holds.hold.as_ref().is_some_and(|h| h.cls == class) && hold_tick(w, f) {
                end = true; // the buff actor's tick
            }
            if live(w)
                && let Some(t) = kind_of(w, class).and_then(|e| e.hooks.tick)
                && t(w, f, r)
            {
                end = true; // a registered class's latent actions
            }
            // The buff actor's latent Delay runs in its tick, ahead of the frame's timers.
            if let Some(x) = buff_mut(w, r)
                && let Some(h) = x.heal
            {
                x.heal = Some(h - 1.0);
                if h - 1.0 <= 0.0 {
                    let amt = x.heal_amt.unwrap_or(d.heal_on);
                    apply_healing(w, f, amt);
                    if let Some(x) = buff_mut(w, r) {
                        x.heal = Some(latent_frames(d.heal_every));
                    }
                }
            }
            // Buff_Fire's looping DamageTickServer timer, ahead of the stack timer.
            // Unverified: popped by expire time, as the 4.26 timer heap; a tie (one stack: both 1.0) is not settled.
            if let Some(x) = buff_mut(w, r)
                && let Some(fi) = x.fire
            {
                x.fire = Some(fi - 1.0);
                if fi - 1.0 <= 0.0 {
                    fire_pulse(w, f, r, &d);
                    if let Some(x) = buff_mut(w, r) {
                        x.fire = Some(timer_ticks(d.damage_tick));
                    }
                }
            }
            // The rest of the turn writes the walked entry while it is in the list.
            // An entry a handler above swept from the list (its EndPlay run) is passed over here: the build runs one
            // EndPlay per actor (status update, stun pick, recompute, the class's end).
            if let Some(x) = buff_mut(w, r) {
                x.stack_frames -= 1.0;
                if x.stack_frames <= 0.0 {
                    x.stacks -= 1.0;
                    let s = x.stacks;
                    buff_status_update(w, f, class, s, false, false); // RemoveStack: StatusUpdateMulticast(stacks)
                    if s <= 0.0 {
                        end = true;
                    } else {
                        update_states(w, f); // RemoveStack @938-1009, ahead of the timer
                        if let Some(x) = buff_mut(w, r) {
                            x.stack_frames = timer_ticks(d.stack_rate); // set inside the timer tick: active at once
                        }
                        // TimedRemoveStack @5570 calls the class's RemoveStack.
                        if let Some(h) = kind_of(w, class).and_then(|e| e.hooks.stacks)
                            && h(w, f, r, false)
                        {
                            end = true;
                        }
                    }
                }
            }
            if let Some(x) = buff_mut(w, r) {
                x.frames -= 1.0;
                if x.frames <= 0.0 {
                    end = true;
                }
            }
        }
        if !end {
            continue;
        }
        let Some(x) = buff_mut(w, r) else { continue };
        x.frames = 0.0;
        x.swept = true;
        // A class whose EndPlay skips the parent's (BuffKind.endSkipsParent, Buff_Educated): its own part alone.
        let kind = kind_of(w, class);
        let parent = !kind.is_some_and(|k| k.end_skips_parent);
        parent_loop_end(w, f, r, parent); // EndPlay @4301: StopLoopSound
        if parent {
            buff_status_update(w, f, class, 0.0, false, true); // EndPlay: StatusUpdateMulticast(0, removed)
            recompute = true;
        }
        let picks = w.fighter(f).buffs.stun_picks;
        rescue_end(w, f, cls);
        if w.fighter(f).holds.hold.as_ref().is_some_and(|h| h.cls == class) {
            hold_end(w, f, true);
        }
        if let Some(e) = kind.and_then(|k| k.hooks.end) {
            e(w, f, r);
        }
        // BuffParentActor ReceiveEndPlay @4611 UpdateCurrentStates -> UpdatePlayerStatus(null) -> ApplyStunBuffs (@345).
        if parent && picks == w.fighter(f).buffs.stun_picks {
            apply_stun_buffs(w, f, None, d.stun > 0.0);
        }
        fire_loop_end(w, f, r);
        if let Some(t) = d.armor {
            remove_armor(w, f, t);
        }
        // Buff_Enlarge ReceiveEndPlay (ubergraph @322-1683), for an owner that IsMovingOnGround.
        if is_enlarge(cls) && w.fighter(f).body.on_floor {
            let id = w.fighter(f).id;
            w.fighter_mut(f).events.push(Event::EnlargeFx { fighter: id, begin: false });
        }
    }
    walk.done(w);
    filter_live(w, f);
    // The recompute for the buffs whose EndPlay is the parent's.
    if recompute {
        recalc_speed_mod(w, f, None); // EndPlay -> UpdateCurrentStates -> UpdatePlayerStatus(null)
        recalc_move_folds(w, f, None);
        recalc_ability_mods(w, f, None);
        recalc_misc_movement(w, f, None);
        recalc_charge_mod(w, f, None);
        recalc_size_mod(w, f, None);
        recalc_head_size(w, f, None);
    }
}

/// A UI state of the buff classes (`AddStateForPlayer`'s params with the parent's constants).
#[allow(clippy::too_many_arguments, reason = "the struct's fields")]
pub(super) fn ui_add(
    id: Name,
    state_type: i32,
    display_type: i32,
    current: Real,
    maxv: Real,
    icon: Name,
    active: bool,
    pop: Name,
) -> UiStateOp {
    UiStateOp::Add(UiStateParams {
        id,
        state_type,
        display_type,
        current_value: current,
        max_value: maxv,
        timer: -1.0,
        icon_material: icon,
        active,
        pop_text: pop,
        auto_remove_time: -1.0,
        subicon: None,
    })
}

/// `buffStatusUpdate`: BuffParentActor StatusUpdateMulticast -> BPI After Status Update
/// Multicast(NewStackCount, BuffApplied, BuffRemoved, BuffRefreshed), the children's UI broker (the class's own hook,
/// Buff_Weakened's among them); Buff_SlowDown's here.
pub fn buff_status_update(w: &mut World, f: FighterId, class: BuffClass, stacks: Real, applied: bool, removed: bool) {
    if let Some(s) = kind_of(w, class).and_then(|e| e.hooks.status) {
        s(w, f, class, stacks, applied, removed);
    }
    let cls = class.registered_name();
    if cls.is_none() && matches!(class, BuffClass::Data(n) if n == name!("Buff_SlowDown_C")) {
        let ops = &mut w.fighter_mut(f).controls.ui_state_ops;
        if removed {
            ops.push(UiStateOp::Remove(name!("SlowDown")));
        } else if applied {
            ops.push(UiStateOp::Remove(name!("SlowDown")));
            ops.push(ui_add(name!("SlowDown"), 1, 0, -1.0, -1.0, name!("MI_State_Slow"), true, Name::NONE));
        }
    }
}
