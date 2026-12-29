//! The hit routes of the dealers that are no fighter's hit box: projectiles, actors, items, the level.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- the call surface of the hit routes

/// A reflection target needs IsProjectile on the component (pfgDoDamage @15084).
pub fn reflectable_projectile(w: &World, pr: &Dealer) -> bool {
    pr.is_item || class_is_projectile(w, pr.owner.or(pr.lookup_fighter), pr.cls)
}

/// DamageAndLaunch @6238-6327 and @7067-7156 also accept BPI_Projectiles on the dealer, as on
/// Velma's beam. Thrown items have IsProjectile from the throw on (Item @10289).
pub fn dealer_is_projectile(w: &World, pr: &Dealer) -> bool {
    pr.is_item
        || class_def(w, pr.owner.or(pr.lookup_fighter), pr.cls).is_some_and(crate::fighter::common::def_is_projectile)
}

/// `dealerIsProjectile` of a dealer given by its class and owner alone (a struct literal, no Item): its
/// class's Comp_Actor_Destructible has IsProjectile.
pub fn class_is_projectile(w: &World, owner: Option<FighterId>, cls: Name) -> bool {
    class_def(w, owner, cls)
        .and_then(|d| obj(&d.components, "Comp_Actor_Destructible"))
        .is_some_and(|c| truthy(c, "IsProjectile"))
}

/// `reflectingProjectiles`: one of the handler's active Hitframes has ReflectProjectiles.
pub fn reflecting_projectiles(w: &World, f: FighterId) -> bool {
    w.fighter(f)
        .montages
        .active_hits
        .values()
        .any(|h| notify_of(w, f, h.n).is_some_and(|n| truthy(&n.p, "ReflectProjectiles")))
}

/// `allyObserved`: the pawn binds HitAlly or reads MostRecentHitActor.
pub fn ally_observed(w: &World, f: FighterId) -> bool {
    let c = w.fighter(f).hooks.char;
    c.hit_ally.is_some() || c.reads_recent_hit_actor
}

/// `fighterAllyActorHit`: NotifyAllyOfHit (Comp_Pawn_HitBoxHandler fn @0-923) of a
/// fighter's handler on a HitActor that is no fighter: a team mate's spawned actor hit by a packet with
/// DestroyProjectiles or ReflectProjectiles takes MostRecentHitActor (@433) and HitAllyProjectile @657.
/// Not here: ElementalBuffHitAlly @472 and the victim handler's HitByAlly @584 (the DamageManager's broadcast).
pub fn fighter_ally_actor_hit(
    w: &mut World,
    att: FighterId,
    vic: ActorRef,
    vic_owner: Option<FighterId>,
    p: &HitPacket,
) {
    let Some(o) = vic_owner else { return };
    if w.fighter(o).team.team != w.fighter(att).team.team {
        return;
    }
    if !(p.destroy_projectiles.unwrap_or(false) || p.reflect_projectiles.unwrap_or(false)) {
        return;
    }
    w.fighter_mut(att).decay.recent_hit_actor = Some(vic);
    buff::buff_signal(
        w,
        att,
        BuffSignal::HitAllyProjectile,
        BuffSignalArg { ally_actor: Some(vic), ..Default::default() },
    );
    if let Some(h) = w.fighter(att).hooks.char.hit_ally_projectile {
        h(w, att, vic);
    }
}

/// `hitBy`: a projectile's own OnHitByAlly / OnHitByEnemy. SpawnedActorParent's OnHitByEnemy (@24333) does nothing,
/// so a class without the hook gets no call; its OnHitByAlly is [`ally_deflect`], a fighter's hit's alone.
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub fn hit_by(
    w: &mut World,
    g: crate::actors::ProjectileId,
    ally: bool,
    dx: Real,
    dy: Real,
    bkb: Real,
    attack_type: i32,
    by: Option<ActorRef>,
) {
    let cls = w.actors.projectiles.get(g).expect("a live projectile").cls;
    let hook = w.registry.actors.get(w.names.str(cls)).and_then(|e| match &e.hooks {
        ActorHooks::Projectile(h) => h.hit_by,
        _ => None,
    });
    if let Some(h) = hook {
        h(w, g, ally, dx, dy, bkb, attack_type, by);
    }
}

/// SpawnedActorParent OnHitByAlly (@24031) with a fighter as the Attacker (@24144): a projectile with
/// AlliesCanDeflectMoveDirection and EnableProjectileMovement goes on in the hit's direction at the speed it has
/// (`dx`, `dy`: the hit's, in the sim's axes; zero stops it), for a packet with neither DirectKnockbackTowardsSocket
/// nor VacuumKnockback (@24154-24268), once in AllyDeflectBufferDuration (the DoOnce @3829-3844, Delay @4122 ->
/// @3138). MulticastDeflectVelocity (@24283) writes ProjectileMovement.Velocity alone: GetVelocity keeps the velocity
/// of the movement's last tick, as in `projectile::launch_from_hit`.
// Unverified: the Delay is counted in the projectile's pass, as `reflect_tick`'s, and held in its own hit pause;
// whether the build counts the hit's own frame is not read.
// PieProjectile alone has the flag, and no class that overrides OnHitByAlly does.
pub fn ally_deflect(w: &mut World, pr: crate::actors::ProjectileId, p: &HitPacket, dx: Real, dy: Real) {
    let Some(x) = w.actors.projectiles.get(pr) else { return };
    if x.dead || x.deflect_left != 0 {
        return;
    }
    let c = crate::actors::projectile::class_p(w, x);
    if !truthy(c, "AlliesCanDeflectMoveDirection") || !truthy(c, "EnableProjectileMovement") {
        return;
    }
    let direct = p.direct_knockback_toward_socket.or(p.direct_knockback_towards_socket).unwrap_or(false);
    if direct || p.vacuum_knockback.unwrap_or(false) {
        return;
    }
    let delay = crate::registry::props::num(c, "AllyDeflectBufferDuration").unwrap_or(0.0);
    let [_, nx, ny] = ue::normal([0.0, dx, dy], ue::KINDA_SMALL_NUMBER); // @3952
    let speed = ue::size2d([x.vx, x.vy]); // @3994
    let x = w.actors.projectiles.get_mut(pr).expect("a live projectile");
    x.deflect_left = crate::math::to_int32(crate::fighter::common::latent_frames(delay));
    if x.comp_v.is_none() {
        x.comp_v = Some(if x.age == 0 { (0.0, 0.0) } else { (x.vx, x.vy) });
    }
    x.vx = nx * speed;
    x.vy = ny * speed;
}

/// `projectileHitDir`: pfgDoDamage's direction for a hitbox owned by a spawned actor
/// (ubergraph 9032-11499). VelocityInsteadOfFacing with a velocity whose Normal2D in (Y, Z) is not zero (@9468-9505
/// EqualEqual_Vector2DVector2D(.., (0, 0), 0.0001)): the direction is that normal, and BaseKnockBack = Lerp(BKB,
/// BKB x (normal.Z < 0 ? 0.7 : 1.2), clamp(|normal.Z|, 0, 1)). Otherwise the hit's vector with X flipped when the dealer comes from the left. Then KnockBackMirror
/// (projectile_mirror) on either branch.
pub fn projectile_hit_dir(w: &World, pr: &Dealer, p: &HitPacket, vic: Option<Real>) -> ProjectileHitDirOut {
    let (dxv, dyv) =
        p.knock_back_direction_vector.map_or((1.0, 0.0), |d| (d.x.unwrap_or(Real::NAN), d.y.unwrap_or(Real::NAN)));
    let bkb = p.base_knock_back.unwrap_or(0.0);
    let hv = if p.velocity_instead_of_facing.unwrap_or(false) { pr.hit_velocity } else { None };
    if let Some([hx, hy]) = hv {
        let [nx, ny] = ue::safe_normal2d([hx, hy]);
        if !(nx.abs() <= 1e-4 && ny.abs() <= 1e-4) {
            let b = bkb + (bkb * (if ny < 0.0 { 0.7 } else { 1.2 }) - bkb) * min(ny.abs(), 1.0);
            return ProjectileHitDirOut { x: projectile_mirror(w, pr, p, vic, nx), y: ny, bkb: b };
        }
    }
    let s = pr.yaw_x.unwrap_or_else(|| sign(if pr.vx != 0.0 && !pr.vx.is_nan() { pr.vx } else { pr.facing }));
    ProjectileHitDirOut { x: projectile_mirror(w, pr, p, vic, dxv * s), y: dyv, bkb }
}

/// `projectileMirror`: pfgDoDamage @11535-12094 (KnockBackMirror): X x -1 when the hit
/// actor's location is behind the dealer actor (HitBoxHandlerFacingLeft ? HitActor.Y <= Owner.Y : HitActor.Y >=
/// Owner.Y; the handler's facing is false for every ported dealer). Without `vic` X stays.
pub fn projectile_mirror(w: &World, pr: &Dealer, p: &HitPacket, vic: Option<Real>, x: Real) -> Real {
    let Some(vx) = vic else { return x };
    if !p.knock_back_mirror.unwrap_or(false) {
        return x;
    }
    // Projectile.handlerFacingLeft; every other dealer kind writes no such field (false)
    let left = match pr.a {
        Some(ActorRef::Projectile(id)) => {
            w.actors.projectiles.get(id).is_some_and(crate::actors::projectile::handler_facing_left)
        }
        _ => false,
    };
    let behind = if left { vx >= pr.x } else { vx <= pr.x };
    if behind { -x } else { x }
}

/// `allyHit`: NotifyAllyOfHit for a spawned actor's handler, at the end of pfgDoDamage:
/// a victim that is not the Instigator, of its TeamIndex, a fighter. The victim's handler broadcasts HitByAlly
/// @584; then the dealer's own HitAlly @886 (its passive elemental's ElementalHitAlly), then the class's own.
/// Not here: ElementalBuffHitAlly @472; a fighter dealer; a victim that is no fighter; ItemActorParent's HitAlly
/// (`item_ally_hit`).
pub fn ally_hit(w: &mut World, pr: &Dealer, vic: FighterId, p: &HitPacket) {
    notify_ally_of_hit(w, pr, vic, p, false, true);
}

/// [`ally_hit`] of an item's handler, whose HitAlly @886 also reaches ItemActorParent's HitAlly ->
/// ItemThrowHit(true, false) @7501 while that is bound: SpawnedActorParent's UpdateHitbox binds it to the item's
/// Comp_Pawn_HitBoxHandler.HitAlly with HitBoxOn? (@8122-8303, after the elemental's: behind it here) and unbinds it
/// without (@15111-15292), so an item whose hit box is off (`Item::hit_on`: Item_Dynamite's blast, behind the
/// HitBoxOn? = false + UpdateHitbox of every path into its ItemThrowHit, @4890 / @7314 / @8470 / @9329; an armed
/// Item_ProximityMine's) has no HitAlly of its own.
pub fn item_ally_hit(w: &mut World, pr: &Dealer, vic: FighterId, p: &HitPacket) {
    notify_ally_of_hit(w, pr, vic, p, true, true);
}

/// NotifyAllyOfHit for a spawned actor's handler. `refused`: DamageAndLaunch refused the team mate (CanBeHitBy @718),
/// so its DamageManager's HitByAlly @8047 comes with the handler's @584; false for a team mate the Friendly Fire rule
/// let it hit (DamageAndLaunch broadcast HitByEnemy @3723 instead).
pub(super) fn notify_ally_of_hit(
    w: &mut World,
    pr: &Dealer,
    vic: FighterId,
    p: &HitPacket,
    item_hit_ally: bool,
    refused: bool,
) {
    let Some(att) = pr.owner else { return };
    if vic == att || w.fighter(vic).team.team != w.fighter(att).team.team {
        return;
    }
    if buff::hit_by_ally_bound(w, vic) {
        // KnockbackTargetSocket's fighter: the dealer's Instigator; the rest GetOwner.
        let vacuum = p.vacuum_knockback.unwrap_or(false);
        let bkb = if vacuum {
            legacy_vacuum(w, pr.inst.unwrap_or(att), body_at(w, vic), p, None).bkb
        } else {
            projectile_hit_dir(w, pr, p, None).bkb
        };
        let mut hit = p.clone();
        if vacuum {
            hit.base_knock_back = Some(bkb);
            hit.knock_back_scaling = Some(1.0);
        } else if bkb != p.base_knock_back.unwrap_or(0.0) {
            hit.base_knock_back = Some(bkb);
        }
        // Unverified: LocalHitInformation is taken as the packet after the direction step; CalculateArmor @7560 and
        // the ForceKnockback launch @8093 are not made for a spawned actor's hit on a team mate.
        if refused {
            let a = pr.a.expect("a dealer of a list: a PerkDealer's hit on a team mate is refused nowhere");
            let by = crate::fighter::common::actor_by(w, a, None);
            let arg = BuffSignalArg { hit: Some(Box::new(hit.clone())), by: Some(by), ..Default::default() };
            buff::buff_signal(w, vic, BuffSignal::DamageHitByAlly, arg);
        }
        let arg = BuffSignalArg { hit: Some(Box::new(hit)), dealer: Some(att), ..Default::default() };
        buff::buff_signal(w, vic, BuffSignal::HitByAlly, arg);
    }
    if let Some(a) = pr.a
        && pr.has_elem_now(w)
    {
        elem::elem_hit_ally(w, a, vic);
    }
    // The dealer's own HitAlly override (C021_ElectricChain @5273), behind its passive elemental's.
    if let Some(ActorRef::Projectile(id)) = pr.a
        && !pr.is_dead(w)
    {
        let hook = crate::combat::phases::projectile_hooks(w, id).and_then(|h| h.hit_ally);
        if let Some(h) = hook {
            h(w, id, vic);
        }
    }
    if item_hit_ally
        && let Some(ActorRef::Item(it)) = pr.a
        && !pr.is_dead(w)
        && w.actors.items.get(it).is_some_and(|i| i.hit_on)
    {
        crate::actors::item::item_throw_hit(w, it, true, false);
    }
}

/// pfgDoDamage of a spawned actor's handler on a team mate, behind the gates its caller tested (the overlap, the
/// DoLOSCheck, the projectile block, the invulnerable pop @4608 -> @7381, HitEachActorOnlyOnce's TrackActorsHitByTag
/// @5290): the On Hit Buffs rows for an ally (@5931-6835, `hit_buffs_ally`, Round(StackCount x `mult`)), then
/// NotifyAllyOfHit @21344 (`ally_hit`). DamageAndLaunch between them refuses the team mate (CanBeHitBy @718); its
/// HitByAlly broadcast @8047 is `ally_hit`'s DamageHitByAlly. The ally path of the World's projectile test
/// (`combat::phases` PendingHit::ProjectileAlly, behind the entry rows) and of the actors that test their own shape
/// (WonderWoman_BracerClash and Steven_BubbleCharge's `clash_allies`, C016_SassBubble's box).
pub fn actor_ally_hit(w: &mut World, d: &Dealer, vic: FighterId, p: &HitPacket, rows: &[OnHitBuffRow], mult: Real) {
    let Some(att) = d.owner else { return };
    hit_buffs_ally(w, att, vic, rows, mult);
    ally_hit(w, d, vic, p);
}

/// `projectileBlocks`: pfgDoDamage @4300-4598: a projectile dealer against a victim
/// whose IsInvulnerableToProjectiles holds pops the call; the same pop @4145-4471 for a dealer whose
/// BPI_CanBeReflected holds against a victim whose handler IsReflectingProjectiles.
/// Deviation: one variable per handler, the last HitBoxesOn's; the port reads "one of the active Hitframes has
/// it".
pub fn projectile_blocks(w: &World, pr: &Dealer, vic: FighterId) -> bool {
    blocks(w, pr, None, vic)
}

/// `projectileBlocks` of a dealer or of a dealer no list holds (`lit`: its class data's CanBeReflected, as
/// `canBeReflected` reads an actor with no class hook).
pub(super) fn blocks(w: &World, pr: &Dealer, lit: Option<&PerkDealer>, vic: FighterId) -> bool {
    if crate::actors::smoke_bomb::projectile_blocked(w, vic) && dealer_is_projectile(w, pr) {
        return true;
    }
    reflecting_projectiles(w, vic)
        && match (pr.a, lit) {
            (Some(a), _) => crate::combat::reflect::can_be_reflected(w, a),
            (None, Some(l)) => truthy(&l.p, "CanBeReflected"),
            (None, None) => false,
        }
}

/// `pr.p`: the class data of a dealer, or of a dealer no list holds.
pub(super) fn dealer_p<'a>(w: &'a World, pr: &Dealer, lit: Option<&'a PerkDealer>) -> Option<&'a Props> {
    match lit {
        Some(l) => Some(&l.p),
        None => pr.p(w),
    }
}

/// `projectileShielded`: DamageAndLaunch @6113-6966: HasProjectileArmor against a
/// projectile dealer whose attack type is not 4.
pub(super) fn projectile_shielded(
    w: &World,
    pr: &Dealer,
    lit: Option<&PerkDealer>,
    vic: FighterId,
    elementals: &[Name],
) -> bool {
    if elementals.contains(&crate::name!("Buff_Elemental_NoArmorDamage_C")) || !w.fighter(vic).invuln.projectile_armor {
        return false;
    }
    let at = dealer_p(w, pr, lit).and_then(|p| p.get("ProjectileAttackType")).and_then(Value::as_f64).unwrap_or(0.0);
    dealer_is_projectile(w, pr) && at != 4.0
}

/// `lightArmorFails`: DamageAndLaunch @6494 -> @7067-7268: Light Projectile Armor
/// against a projectile dealer, when HasProjectileArmor did not take it.
pub fn light_armor_fails(w: &World, pr: &Dealer, vic: FighterId, elementals: &[Name]) -> bool {
    armor_fails(w, pr, None, vic, elementals)
}

pub(super) fn armor_fails(
    w: &World,
    pr: &Dealer,
    lit: Option<&PerkDealer>,
    vic: FighterId,
    elementals: &[Name],
) -> bool {
    if elementals.contains(&crate::name!("Buff_Elemental_NoArmorDamage_C"))
        || w.fighter(vic).invuln.light_projectile_armor != Some(true)
    {
        return false;
    }
    dealer_is_projectile(w, pr) && !projectile_shielded(w, pr, lit, vic, elementals)
}

/// `actorHitEnemy`: pfgDoDamage's HitEnemyPlayer broadcast for a spawned actor whose hit
/// the port deals on its own path: its elementals, the buffs granted to it ('hitEnemyPlayerFirst', then
/// 'hitEnemyPlayer'). Nothing for an actor without a buff list.
/// Unverified: the late bindings are signalled ahead of the class's own part on these paths.
pub fn actor_hit_enemy(w: &mut World, pr: &Dealer, vic: FighterId) {
    let team = pr.owner.map_or(-1, |o| w.fighter(o).team.team);
    // (a dealer no list holds has no buff list)
    let Some(a) = pr.a.filter(|_| pr.has_elem_now(w)) else { return };
    // HitEnemyPlayer is behind LocalHasHit (@21522), not a team test: the port's fold of DamageAndLaunch's CanBeHitBy.
    if !crate::combat::phases::can_be_hit_by(w, team, pr.owner, vic) {
        return;
    }
    elem::elem_hit_enemy(w, a, vic);
    let arg = ActorBuffArg { by: vic, kx: 0.0, ky: 0.0 };
    if pr.has_elem_now(w) {
        elem::actor_buff_signal(w, a, ActorBuffSignal::HitEnemyPlayerFirst, Some(&arg));
    }
    if pr.has_elem_now(w) {
        elem::actor_buff_signal(w, a, ActorBuffSignal::HitEnemyPlayer, Some(&arg));
    }
}

/// `applyProjectileHit`: HitBoxHandler for a spawned actor. The dealer is the
/// projectile, and SpawnedActorParent carries a Comp_State_Manager, so Calculate Knock Back takes path A like a
/// fighter's hit: the dealer's dealt KB mods (none), the victim's taken mods, then the damage tiers. The charge is
/// the dealer actor's own Comp_Pawn_ChargeAttack values; no dealer hitpause and no dealer evade refund. AttackID
/// and combo attribution go to the projectile's owner. `p`: the packet (the dealer's `hit` by default); `buffs`:
/// the OnHitBuffs rows (the class's by default); `at`: HitLocation; `dir`: a world direction for an IgnoreFacing
/// packet an actor built; `elementals`: pfgDoDamage's ElementalBuffsParam; `charge_percent`: DamageAndLaunch's
/// ChargePercentParam (the dealer's PercentCharged by default). True: Hit.
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub fn apply_projectile_hit(
    w: &mut World,
    pr: &Dealer,
    vic: FighterId,
    p: &HitPacket,
    buffs: &[OnHitBuffRow],
    at: V2,
    dir: Option<V2>,
    elementals: &[Name],
    charge_percent: Real,
) -> bool {
    spawned_hit(w, pr, None, vic, p, buffs, at, dir, elementals, charge_percent)
}

/// `applyProjectileHit` with a dealer no list holds (`lit`: a literal dealer: the perks'
/// BlastBoxExitKnockbackExplosion, Buff_C016_DistanceShot's explosion and a stage's electric
/// pulse): its class data and charge values are the literal's own; it carries no buff
/// list, no class hook and no collision of its own (HitCollision none: `boxed` false); a buff actor's handler
/// (`buff_actor`) has no attack decay. No OnHitBuffs rows. `dir` is the world direction
/// of the IgnoreFacing packet the caller built; ChargePercentParam the literal's PercentCharged.
/// Deviation: the build hands the dealer actor itself to the victim's taken conditions (their Attacker), to the
/// KnockedBack broadcast (its DamageDealer, and `actorBy` of it for the buffs) and to HitByEnemy (`by`); it is in no
/// list, so the port has no `ActorRef` for it: the taken conditions get no Attacker, the KnockedBack buffs no argument
/// and the pawn's KnockedBack hooks the Instigator, the HitByEnemy buffs no `by`.
pub fn apply_dealer_hit(w: &mut World, d: &PerkDealer, vic: FighterId, p: &HitPacket, at: V2, dir: V2) -> bool {
    let pr = Dealer {
        a: None,
        cls: d.cls,
        owner: Some(d.owner),
        lookup_fighter: None,
        inst: None,
        x: d.x,
        y: d.y,
        vx: 0.0,
        vy: 0.0,
        facing: d.facing,
        yaw_x: None,
        hit_velocity: None,
        is_item: false,
        has_elem: false,
        charged: d.charge.is_some(),
        attack_id: d.attack_id,
        dead: false,
        age: 0,
        has_hit_a_fighter: false,
    };
    let pct = d.charge.map_or(0.0, |c| c.pct);
    spawned_hit(w, &pr, Some(d), vic, p, &[], at, Some(dir), &[], pct)
}

/// The dealer is an item the stage dropped (`Item::spawner` none), whoever threw it.
pub(super) fn stage_item(w: &World, pr: &Dealer) -> bool {
    match pr.a {
        Some(ActorRef::Item(id)) => w.actors.items.get(id).is_some_and(|i| i.spawner.is_none()),
        _ => false,
    }
}

/// The port's own spare switch spares `vic` what the dealer deals: its owner's opponent, unless the dealer is an item
/// the stage dropped.
pub(super) fn dealer_spares(w: &World, pr: &Dealer, vic: FighterId) -> bool {
    w.setup.spare_opponents && !stage_item(w, pr) && pr.owner.is_some_and(|o| crate::combat::phases::spares(w, o, vic))
}

/// Reflection transfers damage credit. The detached hit sound still reads
/// a local event from the creator's sample bank. Qualified events already
/// identify their bank, and shared sounds follow the attacker.
#[cfg(feature = "custom-fighters")]
pub(crate) fn script_hit_bank(w: &World, causer: Option<ActorRef>, ev: Name) -> Option<FighterId> {
    let event = w.names.str(ev);
    if !event.starts_with("pkg_") || event.contains('#') {
        return None;
    }
    let creator = crate::package::full::entities::state(w, causer?)?.creator;
    w.fighters.contains(creator).then_some(creator)
}

/// The body of `applyProjectileHit`, for a dealer of a list (`lit` none) or one no list holds.
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub(super) fn spawned_hit(
    w: &mut World,
    pr: &Dealer,
    lit: Option<&PerkDealer>,
    vic: FighterId,
    p: &HitPacket,
    buffs: &[OnHitBuffRow],
    at: V2,
    dir: Option<V2>,
    elementals: &[Name],
    charge_percent: Real,
) -> bool {
    // The port's own spare switch, behind the tests that pick the victim: no hit, so a projectile is not spent.
    if dealer_spares(w, pr, vic) {
        return false;
    }
    // Not ported: the Lab reset's pass (its end paths act on the old pawns) has no World flag;
    // no match of the sim's reaches it.
    // HitOnlyOneFighter (@3236-3288), ahead of the projectile block (HasHitAFighter, set on the Hit @16069-16144).
    if p.hit_only_one_fighter.unwrap_or(false) && pr.has_hit_a_fighter {
        return false;
    }
    if blocks(w, pr, lit, vic) {
        #[cfg(feature = "custom-fighters")]
        {
            let event = crate::package::script::event(w, pr.owner, vic, pr.a, p);
            crate::package::script::outcome(w, pr.owner, vic, 0, crate::package::script::blocked(event));
        }
        return false;
    }
    let Some(att) = pr.owner else {
        // An actor with no owner deals pfgDoDamage with no Instigator and no owner, as a level actor's hit.
        // Unverified: the projectile armor, the light armor and the shield tests of DamageAndLaunch (@6113-7268) are
        // not run for it; its knockback direction is the packet's as projectile_hit_dir makes it.
        let vx = w.fighter(vic).body.x;
        let d = dir.unwrap_or_else(|| {
            let hd = projectile_hit_dir(w, pr, p, Some(vx));
            V2 { x: hd.x, y: hd.y }
        });
        let a = pr.a.expect("a dealer no list holds has an owner");
        return apply_level_hit(w, a, pr.cls, vic, p, at, d, elementals);
    };
    #[cfg(feature = "custom-fighters")]
    let event = crate::package::script::event(w, Some(att), vic, pr.a, p);
    #[cfg(feature = "custom-fighters")]
    let Some(proposal) = crate::package::script::contact(w, Some(att), vic, pr.a, p, event) else {
        return false;
    };
    #[cfg(feature = "custom-fighters")]
    let p = proposal.as_ref();
    let inst = pr.inst.unwrap_or(att);
    let feedback = HitScope::begin(w, Some(att), vic);
    hit_buffs_call(w, att, buffs); // pfgDoDamage's entry: the OnHitBuffs rows that need no hit
    // pfgDoDamage @5617-5904: the dealer actor's own ApplyBuffDamageMods over the buffs it carries.
    let mut p = match pr.a {
        Some(a) if pr.has_elem_now(w) => elem::actor_dealt_damage_mods_hit(w, a, ActorRef::Fighter(vic), p, true),
        _ => p.clone(),
    };
    // (the port's own Friendly Fire) A team mate hit as an enemy: pfgDoDamage's rows for a hit ally (@5931-6835, the
    // raw TeamIndex test @6352) still apply, behind the dealt mods and ahead of DamageAndLaunch.
    let ff = crate::combat::phases::friendly_by(w, att, vic);
    if ff {
        let held = match (pr.a, lit) {
            (Some(a), _) => elem::charge_vals(w, a),
            (None, l) => l.and_then(|l| l.charge),
        };
        hit_buffs_ally(w, att, vic, buffs, held.map_or(1.0, |c| c.buff));
    }
    let no_armor = elementals.contains(&crate::name!("Buff_Elemental_NoArmorDamage_C"));
    let shielded = projectile_shielded(w, pr, lit, vic, elementals);
    let failed = armor_fails(w, pr, lit, vic, elementals);
    if shielded && w.fighter(att).team.team != w.fighter(vic).team.team {
        match (pr.a, lit) {
            (Some(a), _) => blocked(w, a, ActorRef::Fighter(vic)),
            // `blocked` of the literal: no class hook, and DestroyOnBlocked is in neither class's data.
            (None, Some(l)) if truthy(&l.p, "DestroyOnBlocked") => {
                crate::fighter::common::warn_once(w, crate::name!("a PerkDealer with DestroyOnBlocked: not ported"));
            }
            _ => {}
        }
    }
    if shielded || failed {
        p.damage = Some(0.0);
        p.base_knock_back = Some(0.0);
        p.hit_pause_time = Some(0.0);
        p.hit_stun_mult = Some(0.0);
    }
    let vic_x = w.fighter(vic).body.x;
    let hd = projectile_hit_dir(w, pr, &p, Some(vic_x));
    // The charge: the actor's own Comp_Pawn_ChargeAttack values, or the literal's (`receiveCharge`).
    let held = match (pr.a, lit) {
        (Some(a), _) => elem::charge_vals(w, a),
        (None, l) => l.and_then(|l| l.charge),
    };
    let ckb = held.map_or(1.0, |c| c.kb);
    let pdmg = p.damage.unwrap_or(0.0);
    let charged = if pr.charged { pdmg * held.map_or(1.0, |c| c.dmg) } else { pdmg };
    let phs = p.hit_stun_mult.unwrap_or(1.0);
    let ar = if shielded || failed {
        crate::combat::defense::CalculateArmorOut::plain(0.0, 0.0, 0.0)
    } else if no_armor || ff {
        // (and a team mate's hit under the Friendly Fire rule: CalculateArmor @237-428 passes through for the
        // DamageDealer's TeamIndex, the actor's, its owner's team)
        crate::combat::defense::CalculateArmorOut::plain(charged, hd.bkb, phs)
    } else {
        crate::combat::defense::calculate_armor(
            w,
            vic,
            charged,
            hd.bkb,
            phs,
            ckb,
            p.armor_pierce.unwrap_or(false),
            None,
            Some(at),
        )
    };
    // GetAttackDecayFromHitbox / GetComboResAttackNameFromHitbox: the projectile's class name.
    let dt = enum_int(p.attack_decay_type);
    let dh = DecayHit {
        attack_id: pr.attack_id,
        decay_type: dt,
        decay_name: if [1, 2, 3, 6].contains(&dt) {
            p.attack_decay_name.unwrap_or(crate::name!("None"))
        } else {
            pr.cls
        },
        combo_name: pr.cls,
        base_knock_back: hd.bkb,
        launch_knock_back: Some(ar.kb * ckb),
        additive_kb_mode: p.additive_kb_mode,
        knock_back_scaling: Some(p.knock_back_scaling.unwrap_or(0.0)),
        hit_stun_mult: Some(ar.hs),
    };
    // A buff actor's handler (DealerActor.buffActor) has no attack decay.
    let from_hitbox = !matches!(pr.a, Some(ActorRef::Buff(_))) && !lit.is_some_and(|l| l.buff_actor);
    fh::register_hit_from(w, vic, inst, &dh, from_hitbox, att);
    // The taken conditions' Attacker is the actor; HitCollision its own collision, none for a buff actor's handler
    // and none for a dealer no list holds (a plain packet).
    // Unverified: every class instance is taken as hitting through its own collision.
    let boxed = from_hitbox && lit.is_none();
    // The hit's direction ahead of DamageAndLaunch: the socket step, the caller's, DirectionalKnockback, else
    // projectile_hit_dir (the vacuum replaces it in Calculate Knock Back, below).
    let ds = if !p.vacuum_knockback.unwrap_or(false)
        && p.direct_knockback_towards_socket.unwrap_or(false)
        && socket_exists(w, inst, p.knockback_target_socket)
    {
        Some(direct_socket_dir(
            w,
            inst,
            body_at(w, vic),
            &p,
            p.account_for_velocity_with_vacuum_knockback.unwrap_or(true),
            None,
        ))
    } else {
        None
    };
    let vic_ay = fighter::actor_y(w, vic);
    let directional = p.directional_knockback.unwrap_or(false);
    let d0 = if let Some(d) = ds {
        d
    } else if let Some(d) = dir {
        d
    } else if directional {
        V2 { x: projectile_mirror(w, pr, &p, Some(vic_x), vic_x - pr.x), y: vic_ay - pr.y }
    } else {
        V2 { x: hd.x, y: hd.y }
    };
    let x = taken_in(ar.damage, p.knock_back_scaling.unwrap_or(0.0), ar.hs, p.hit_pause_time.unwrap_or(0.0), d0, &p);
    let t = buff::apply_taken_hit_mods(w, vic, x, Some(inst), boxed, pr.a, Some(&p));
    let (bdmg, bscale, bhs) = (t.damage, t.scaling, t.hit_stun);
    let hp = fh::HitParams {
        damage: pdmg,
        base_knock_back: ar.kb,
        knock_back_scaling: bscale,
        scaling_start_dmg: p.kb_scaling_starting_dmg.unwrap_or(0.0),
        hit_pause_time: p.hit_pause_time.unwrap_or(0.0),
        hit_stun_mult: bhs,
        charge_kb_mult: ckb,
        charge_hit_pause_mult: 0.0,
        total_charged_time: 0.0,
        weight: fighter::weight(w, vic),
    };
    let pre = combo_decay_pre(w, Some(att), vic, &dh, bdmg, from_hitbox);
    // Comp_Armor CalculateTempHealthDamage: the victim's temp health packs take their share first.
    let taken = crate::combat::defense::absorb_temp_health(w, vic, pre.dmg);
    let post = taken + w.fighter(vic).stats.damage; // CurrentDamage after ApplyDamage, a float32
    let (mut k, kd) = knock_pair(&hp, post, t.hit_pause);
    // VacuumInfo.UseVacuumKnockBack: as in apply_hit, from the dealer actor.
    let mut vac = match &p.vacuum_info {
        Some(v) if v.use_vacuum_knock_back.unwrap_or(false) => Some(actor_vacuum(w, pr, vic, v)),
        _ => None,
    };
    let alpha = p.vacuum_info.as_ref().and_then(|v| v.vacuum_strength_alpha).unwrap_or(0.0);
    if let Some(v) = &vac {
        k.dist += (v.dist - k.dist) * alpha;
        k.hitstun = fh::knockback_to_hitstun(k.dist, hp.hit_stun_mult);
        let t = fh::kb_stun_times(k.dist, hp.hit_stun_mult);
        set_kb_stun(&mut k, t);
    }
    let factor = if w.sandbox.is_some() { crate::sandbox::combat::launch(w, Some(att), vic, &mut k) } else { 1.0 };
    let fr = combo_decay_frames(&pre, k.hitstun);
    // The hit's direction: the vacuum, else the taken pass's.
    let V2 { x: dx, y: dy } = match &vac {
        Some(v) => V2 { x: v.vx, y: v.vy },
        None => taken_dir(&t, d0),
    };
    let (nx, ny) = fh::knockback_dir(dx, dy);
    let mut vx = nx * k.speed;
    let mut vy = ny * k.speed;
    if vy == 0.0 && vx != 0.0 {
        vy = 0.001;
    }
    if boxed
        && taken > 0.0
        && inst == att
        && pr.a.is_some()
        && crate::world::wheel_risk::moves::struck(w, inst, vic, pr.attack_id, pr.a)
    {
        boost_launch(&mut vx, &mut vy, &mut vac, 2.0);
    }
    if factor != 1.0 {
        boost_launch(&mut vx, &mut vy, &mut vac, factor);
    }
    (vx, vy) = keep_pending_launch(w, vic, vx, vy);
    (vx, vy) = buff::apply_knock_back_multipliers(w, vic, vx, vy, true);
    vx *= k.tier;
    vy *= k.tier;
    if let Some(v) = &vac {
        vx += (v.vx - vx) * alpha;
        vy += (v.vy - vy) * alpha;
    }
    let light = ar.kb <= 0.0 && bhs <= 0.0;
    #[cfg(feature = "custom-fighters")]
    let k = ar.with_pause(light, k);
    if boxed && taken > 0.0 {
        crate::world::wheel_combat::struck(w, inst, vic, false);
    }
    fh::record_damage(w, vic, taken, Some(inst));
    crate::world::flow::update_ffa_team_damage(w, vic, taken);
    // DamageAndLaunch's ApplyDamage (@2591): OnTakeAnyDamage after Comp_Actor_Damage's own handler; the causer is the
    // spawned actor whose hit box hit (its own Comp_Pawn_HitBoxHandler's GetOwner).
    let causer = pr.a.or(pr.owner.map(ActorRef::Fighter));
    crate::world::flow::broadcast_take_any_damage(w, ActorRef::Fighter(vic), pre.dmg, causer);
    if light {
        fh::receive_light_hit(w, vic, taken, crate::real(k.hitpause_frames), k.hitpause_sec);
    } else {
        let kbi = if p.ignore_kbi.unwrap_or(false) { 0.0 } else { p.kbi_multiplier.unwrap_or(1.0) };
        let r = crate::fighter::tick::hit_rumble(enum_real(p.hit_reaction));
        crate::fighter::tick::controller_rumble(w, vic, r); // Calculate Knock Back @4461, as in apply_hit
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
            att: Some(inst),
            dealer: pr.a,
            raw_damage: Some(hp.damage),
            base_kb: Some(ar.kb),
            kb_dist: k.dist,
            hit_stun_mult: bhs,
            hit_pause_time: k.hit_pause_time,
        };
        fh::receive_hit(w, vic, &o);
        push_hit_vfx(w, vic, &p, t.effect, at, vx, vy, k.dist);
    }
    // DamageAndLaunch @3723: the DamageDealer is the spawned actor.
    let hb = light_packet(if light { fr.dmg } else { hp.damage }, ar.kb, bhs);
    #[cfg(feature = "custom-fighters")]
    let event = crate::package::script::resolved(
        event,
        ar.armor_flags,
        shielded || failed,
        pre.dmg > taken,
        !light && (vx != 0.0 || vy != 0.0),
    );
    #[cfg(feature = "custom-fighters")]
    crate::package::slots::hit(w, Some(att), vic, taken, event);
    #[cfg(feature = "custom-fighters")]
    crate::package::script::outcome(w, Some(att), vic, i32::from(taken > 0.), event);
    buff::hit_by_enemy(w, vic, None, hb_dmg(&hb), Some(&hb), pr.a, Some(V2 { x: dx, y: dy }));
    if !light {
        crate::fighter::control::replenish_evade(w, vic, C::EVADE_HIT_REFUND);
    }
    // Hit false (Light Projectile Armor): pfgDoDamage stops at @15812.
    if failed {
        feedback.finish(w);
        return false;
    }
    #[cfg(feature = "custom-fighters")]
    let suppress = ar.suppresses_pause(light);
    #[cfg(not(feature = "custom-fighters"))]
    let suppress = false;
    if let (Some(a), None, false) = (pr.a, lit, suppress) {
        crate::combat::spawned_hits::dealer_hit_pause(w, a, &p, kd.hitpause_sec); // @16860-17442
    }
    if !suppress && dealer_p(w, pr, lit).is_some_and(|q| truthy(q, "ApplyHitPauseToOwner")) {
        let (raw, sec, frames) = (p.hit_pause_time.unwrap_or(0.0), kd.hitpause_sec, kd.hitpause_frames);
        // Keep the projectile's own clock separate. A blocked hit has already lost its pause.
        #[cfg(feature = "custom-fighters")]
        let (raw, sec, frames) = if !shielded
            && !failed
            && let Some(s) = dealer_p(w, pr, lit).and_then(|q| q.get("@owner_pause")).and_then(Value::as_f64)
        {
            let raw = crate::math::narrow(s);
            let sec = raw * fh::hitpause_scale(post) * C::HIT_PAUSE_MULT;
            (raw, sec, fh::timer_count(sec))
        } else {
            (raw, sec, frames)
        };
        fh::owner_hit_pause(w, att, crate::real(frames), sec, raw);
    }
    // HitBoxHandler OnHitBuffs (after the hitpause), then the rows that go to the Instigator on a hit.
    let mult = held.map_or(1.0, |c| c.buff);
    hit_buffs_hit(w, att, vic, buffs, mult, stage_item(w, pr));
    if !light {
        charge_hit_sound(w, vic, charge_percent);
    }
    if let Some(ev) = p.on_hit_audio {
        let zf = if light { None } else { Some(vic_ay + fighter::capsule_half(w, vic) * 0.5) };
        let hit = SoundHit { victim: w.fighter(vic).id, z_floor: zf, charge: None, surface: None, instigator: None };
        let sound_owner = att;
        #[cfg(feature = "custom-fighters")]
        let sound_owner = script_hit_bank(w, pr.a, ev).unwrap_or(sound_owner);
        w.events.push(Event::Sound {
            fighter: w.fighter(sound_owner).id,
            ev,
            x: Some(at.x),
            y: Some(at.y),
            hit: Some(hit),
            pooled: false,
            key: None,
        });
    }
    // ShaggySandwichProjectile HitPlayer: HitEnemyPlayer, then PF_Post_VO_Event(Instigator, ability_sandwich_hit,
    // the hit player as context actor, 0.2).
    if w.names.str(pr.cls).contains("SandwichProjectile") {
        let alias = crate::name!("ability_sandwich_hit");
        crate::fighter::match_side::post_vo(w, att, alias, Some(vic), 0.2);
    }
    #[cfg(feature = "custom-fighters")]
    if matches!(crate::actors::classes::registered_role(w.names.str(pr.cls)), "@throw" | "@heavy")
        && let Some(data) = class_def(w, pr.owner.or(pr.lookup_fighter), pr.cls)
        && let Some(alias) = crate::registry::props::name_of(w, &data.p, "@hit_voice")
        && let Some(chance) = crate::registry::props::num(&data.p, "@voice_chance")
    {
        crate::fighter::match_side::post_vo(w, att, alias, Some(vic), chance);
    }
    push_hit_event(w, w.fighter(att).id, vic, &fr, &p, &k, light, vx, vy);
    if p.hit_only_one_fighter.unwrap_or(false) {
        pr.set_has_hit_a_fighter(w); // @16069-16144
    }
    // (the port's own Friendly Fire) NotifyAllyOfHit @21344 (its team test @183 is raw) for the team mate the hit
    // damaged, behind the body and ahead of BFHitPlayer @22038; the handler's HitEnemyPlayer is the caller's, after.
    // An item's HitAlly reaches its ItemThrowHit only with its hit box on (`item_ally_hit`).
    if ff {
        let item = matches!(pr.a, Some(ActorRef::Item(_)));
        notify_ally_of_hit(w, pr, vic, &p, item, false);
    }
    // pfgDoDamage @22407-22653: BFHitPlayer on the handler's owner's owner, ahead of HitAnything: for a buff actor its
    // wearer (SpawnBuffActor @5 LocalBuffOwner = Owner, @710), else the fighter that owns the actor.
    // Unverified: an actor owned by another spawned actor is taken as owned by its fighter (the Dealer's owner).
    // A stage buff credits the instigator but belongs to the stage. There is no fighter to receive BFHitPlayer.
    let owner = match pr.a {
        Some(ActorRef::Buff(b)) => Some(b.fighter),
        None if matches!(pr.cls, crate::combat::electric::ELECTRIC | crate::combat::electric::LOW_ELECTRIC) => None,
        _ => Some(att),
    };
    if let Some(owner) = owner {
        crate::world::catch_up::hit_player(w, owner);
    }
    match (pr.a, lit) {
        (Some(a), _) => hit_anything(w, a, ActorRef::Fighter(vic)),
        // `hitAnything` of the literal: no buff list, no class hook, and DestroyedOnHit is in neither class's data
        // as true.
        (None, Some(l)) if truthy(&l.p, "DestroyedOnHit") => {
            crate::fighter::common::warn_once(w, crate::name!("a PerkDealer with DestroyedOnHit: not ported"));
        }
        _ => {}
    }
    feedback.finish(w);
    true
}

/// The hit packet `hitByEnemy` passes (BuffSignalArg.hit): Damage, BaseKnockBack and HitStunMult.
pub(super) fn light_packet(damage: Real, bkb: Real, hs: Real) -> HitPacket {
    HitPacket { damage: Some(damage), base_knock_back: Some(bkb), hit_stun_mult: Some(hs), ..HitPacket::default() }
}

/// The Damage HitByEnemy's packet carries to the team's pawns (Comp_C017_Hover_Rage AllyHitRageBuild): the light
/// path's damage after the mods and the clamp (@2499), a launching hit's LocalUnmodifiedDamage (@8777, set @7398
/// ahead of the charge multiplier and CalculateArmor).
pub(super) fn hb_dmg(hb: &HitPacket) -> Real {
    hb.damage.unwrap_or(0.0)
}

pub(super) fn set_kb_stun(k: &mut fh::KnockResult, t: fh::KbStunTimesOut) {
    // Object.assign(k, kbStunTimes(..)): the frames are a timer count (an integer)
    k.kb_stun_frames = crate::math::to_int32(t.kb_stun_frames);
    k.kb_stun_sec = t.kb_stun_sec;
}

/// The `hit` event (HitReactionMulticast's view side, or LightHitReactionMulticast's).
#[allow(clippy::too_many_arguments, reason = "the call carries every field of the hit event")]
pub(super) fn push_hit_event(
    w: &mut World,
    attacker: i32,
    vic: FighterId,
    fr: &DecayFrames,
    p: &HitPacket,
    k: &fh::KnockResult,
    light: bool,
    vx: Real,
    vy: Real,
) {
    let v = w.fighter(vic);
    let hp = crate::real(k.hitpause_frames);
    let e = Event::Hit {
        attacker,
        victim: v.id,
        damage: fr.dmg,
        // PlayHitSound: the light path passes the applied damage, the launch path the hit's own
        pain_damage: if light { fr.dmg } else { p.damage.unwrap_or(0.0) },
        speed: if light { 0.0 } else { ue::size2d([vx, vy]) },
        hitpause: hp,
        lockout: hp + if light { 0.0 } else { crate::real(fr.hitstun_frames) },
        x: v.body.x,
        y: v.body.y,
        light,
    };
    w.events.push(e);
}

/// `applyLevelHit`: a level actor's own pfgDoDamage(null, vic, p, null, elementals) with
/// no Instigator behind it: DamageAndLaunch with the actor as DamageDealer, with what a fighter behind the dealer
/// would add left out (no RegisterHitFromFighter decay, no attack decay, no DamageDealt, no dealt multipliers, no
/// OnHitBuffs, no dealer hit pause). `dir`: the packet's direction in world terms; `at`: the hit location. True:
/// Hit. Then the packet's ElementalBuffs: each class's ElementalHitEnemy on the victim.
/// Unverified: Buff_Fire's Instigator is taken as none; only Buff_Elemental_Fire is ported here.
#[allow(clippy::too_many_arguments, reason = "the call's inputs")]
pub fn apply_level_hit(
    w: &mut World,
    dealer: ActorRef,
    cls: Name,
    vic: FighterId,
    p: &HitPacket,
    at: V2,
    dir: V2,
    elementals: &[Name],
) -> bool {
    #[cfg(feature = "custom-fighters")]
    let event = crate::package::script::event(w, None, vic, Some(dealer), p);
    #[cfg(feature = "custom-fighters")]
    let Some(proposal) = crate::package::script::contact(w, None, vic, Some(dealer), p, event) else {
        return false;
    };
    #[cfg(feature = "custom-fighters")]
    let p = proposal.as_ref();
    let feedback = HitScope::begin(w, None, vic);
    // Not ported: the Lab reset's pass (as apply_projectile_hit).
    let bkb = p.base_knock_back.unwrap_or(0.0);
    let pdmg = p.damage.unwrap_or(0.0);
    let ar = crate::combat::defense::calculate_armor(
        w,
        vic,
        pdmg,
        bkb,
        p.hit_stun_mult.unwrap_or(1.0),
        1.0,
        p.armor_pierce.unwrap_or(false),
        None,
        Some(at),
    );
    let dt = enum_int(p.attack_decay_type);
    let dh = DecayHit {
        attack_id: p.attack_id.unwrap_or(0),
        decay_type: dt,
        decay_name: if [1, 2, 3, 6].contains(&dt) { p.attack_decay_name.unwrap_or(crate::name!("None")) } else { cls },
        combo_name: cls,
        base_knock_back: bkb,
        launch_knock_back: Some(ar.kb),
        additive_kb_mode: p.additive_kb_mode,
        knock_back_scaling: Some(p.knock_back_scaling.unwrap_or(0.0)),
        hit_stun_mult: Some(ar.hs),
    };
    fh::register_level_hit(w, vic, dealer, &dh);
    let x = taken_in(ar.damage, p.knock_back_scaling.unwrap_or(0.0), ar.hs, p.hit_pause_time.unwrap_or(0.0), dir, p);
    let t = buff::apply_taken_hit_mods(w, vic, x, None, false, Some(dealer), Some(p));
    let (bdmg, bscale, bhs) = (t.damage, t.scaling, t.hit_stun);
    let dir = taken_dir(&t, dir);
    let hp = fh::HitParams {
        damage: pdmg,
        base_knock_back: ar.kb,
        knock_back_scaling: bscale,
        scaling_start_dmg: p.kb_scaling_starting_dmg.unwrap_or(0.0),
        hit_pause_time: p.hit_pause_time.unwrap_or(0.0),
        hit_stun_mult: bhs,
        charge_kb_mult: 1.0,
        charge_hit_pause_mult: 0.0,
        total_charged_time: 0.0,
        weight: fighter::weight(w, vic),
    };
    let pre = combo_decay_pre(w, None, vic, &dh, bdmg, false);
    let taken = crate::combat::defense::absorb_temp_health(w, vic, pre.dmg);
    let post = taken + w.fighter(vic).stats.damage;
    let (mut k, _) = knock_pair(&hp, post, t.hit_pause);
    if w.sandbox.is_some() {
        let factor = crate::sandbox::combat::launch(w, None, vic, &mut k);
        k.speed *= factor;
    }
    let fr = combo_decay_frames(&pre, k.hitstun);
    let (nx, ny) = fh::knockback_dir(dir.x, dir.y);
    let mut vx = nx * k.speed;
    let mut vy = ny * k.speed;
    if vy == 0.0 && vx != 0.0 {
        vy = 0.001;
    }
    (vx, vy) = keep_pending_launch(w, vic, vx, vy);
    (vx, vy) = buff::apply_knock_back_multipliers(w, vic, vx, vy, true);
    vx *= k.tier;
    vy *= k.tier;
    let light = ar.kb <= 0.0 && bhs <= 0.0;
    #[cfg(feature = "custom-fighters")]
    let k = ar.with_pause(light, k);
    fh::record_damage(w, vic, taken, None);
    crate::world::flow::update_ffa_team_damage(w, vic, taken);
    crate::world::flow::broadcast_take_any_damage(w, ActorRef::Fighter(vic), pre.dmg, Some(dealer));
    if light {
        fh::receive_light_hit(w, vic, taken, crate::real(k.hitpause_frames), k.hitpause_sec);
    } else {
        let kbi = if p.ignore_kbi.unwrap_or(false) { 0.0 } else { p.kbi_multiplier.unwrap_or(1.0) };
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
            dir_x: Some(dir.x),
            dir_y: Some(dir.y),
            att: None,
            dealer: Some(dealer),
            raw_damage: Some(hp.damage),
            base_kb: Some(ar.kb),
            kb_dist: k.dist,
            hit_stun_mult: bhs,
            hit_pause_time: k.hit_pause_time,
        };
        fh::receive_hit(w, vic, &o);
        push_hit_vfx(w, vic, p, t.effect, at, vx, vy, k.dist);
    }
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
    crate::package::slots::hit(w, None, vic, taken, event);
    #[cfg(feature = "custom-fighters")]
    crate::package::script::outcome(w, None, vic, i32::from(taken > 0.), event);
    buff::hit_by_enemy(w, vic, None, hb_dmg(&hb), Some(&hb), Some(dealer), Some(dir));
    if !light {
        crate::fighter::control::replenish_evade(w, vic, C::EVADE_HIT_REFUND);
    }
    push_hit_event(w, -1, vic, &fr, p, &k, light, vx, vy);
    let fire = crate::name!("Buff_Elemental_Fire_C");
    for &e in elementals {
        if e != fire {
            crate::fighter::common::warn_once(w, crate::name!("level actor hit: ElementalBuffs not ported"));
        } else {
            let cls = crate::name!("Buff_Fire_C");
            let stacks = crate::fighter::common::buff_def(w, ActorRef::Fighter(vic), fire)
                .and_then(|d| d.get("SpawnedStackCount"))
                .and_then(Value::as_f64)
                .unwrap_or(1.0);
            // spawnBuff(vic, 'Buff_Fire_C', 0, stacks): no Instigator, no caller
            buff::spawn_buff(w, vic, cls, 0.0, Some(crate::math::dbl::to_int32(stacks)), None, false, None);
        }
    }
    feedback.finish(w);
    true
}

/// `hitAnything`: the dealer's handler broadcasts HitAnything (pfgDoDamage @22208) once a
/// hit went through: what a buff child of the actor has bound (Buff_SlowProjectile ends, the projectile buffs that
/// bound it), then the actor's own OnHitAnything: the class's override, else the parent's (@18379: with
/// DestroyedOnHit, Delay(0.033) -> DestroySpawnedActor(false)), which the override may call first.
/// The Delay counts the hit's frame when the hit came ahead of the actor's tick, not when it came from the world's
/// test behind a projectile's tick.
/// Unverified: an item's or a World.actors actor's Delay counts from its next tick whatever the hit's place in the
/// frame; the order between the buff children's binds and the actor's own on the one delegate is not read.
pub fn hit_anything(w: &mut World, a: ActorRef, victim: ActorRef) {
    let (has_elem, dead, cls, age) = match a {
        ActorRef::Projectile(id) => w
            .actors
            .projectiles
            .get(id)
            .map_or((false, true, Name::NONE, 0), |p| (p.elem.is_some(), p.dead, p.cls, p.age)),
        ActorRef::Item(id) => {
            w.actors.items.get(id).map_or((false, true, Name::NONE, 0), |i| (i.elem.is_some(), i.dead, i.cls, i.age))
        }
        ActorRef::Actor(id) => {
            w.actors.actors.get(id).map_or((false, true, Name::NONE, 0), |x| (x.elem.is_some(), x.dead, x.cls, 0))
        }
        ActorRef::Fighter(_) => return,
        // A buff actor's own handler (DealerActor.buffActor): no buff list, no class override; the data of the
        // classes ported (`buff_actor_dealer`) has no DestroyedOnHit.
        ActorRef::Buff(b) => {
            if crate::combat::buffs::buff(w, b).is_some_and(|x| !buff_actor_dealer(x.cls)) {
                crate::unported!("hits: hitAnything of this buff actor class", w, a, victim);
            }
            return;
        }
        // Morty's marker and mortar aim: no own hook (their classes have no DestroyedOnHit either).
        ActorRef::Marker(id) => {
            w.actors.markers.get(id).map_or((false, true, Name::NONE, 0), |x| (x.elem.is_some(), x.dead, x.cls, x.age))
        }
        ActorRef::Mortar(id) => {
            w.actors.mortars.get(id).map_or((false, true, Name::NONE, 0), |x| (x.elem.is_some(), x.dead, x.cls, x.age))
        }
        _ => crate::unported!("hits: hitAnything of World.actors or a typed list", w, a, victim),
    };
    if has_elem {
        elem::slow_hit_anything(w, a);
        elem::actor_buff_signal(w, a, ActorBuffSignal::HitAnything, None);
    }
    let dead = dead
        || match a {
            ActorRef::Projectile(id) => w.actors.projectiles.get(id).is_none_or(|p| p.dead),
            ActorRef::Item(id) => w.actors.items.get(id).is_none_or(|i| i.dead),
            ActorRef::Actor(id) => w.actors.actors.get(id).is_none_or(|x| x.dead),
            ActorRef::Marker(id) => w.actors.markers.get(id).is_none_or(|x| x.dead),
            ActorRef::Mortar(id) => w.actors.mortars.get(id).is_none_or(|x| x.dead),
            _ => false,
        };
    if dead {
        return;
    }
    // The class's own OnHitAnything: a World actor's, a projectile's or an item's kind hook. A projectile or item
    // class listed in OWN_HIT_ANYTHING overrides it and has no hook yet.
    let kind = w.registry.actors.get(w.names.str(cls));
    let own = kind.and_then(|e| match &e.hooks {
        ActorHooks::World(h) => h.on_hit_anything.map(OwnHitAnything::World),
        ActorHooks::Projectile(h) => h.hit_anything.map(OwnHitAnything::Projectile),
        ActorHooks::Item(h) => h.hit_anything.map(OwnHitAnything::Item),
    });
    if own.is_none()
        && matches!(a, ActorRef::Projectile(_) | ActorRef::Item(_))
        && OWN_HIT_ANYTHING.contains(&w.names.str(cls))
    {
        crate::unported!("hits: hitAnything: a projectile or item kind's onHitAnything", w, a, victim)
    }
    let calls_parent = kind.is_some_and(|e| e.calls_parent_hit_anything);
    let owner = match a {
        ActorRef::Projectile(id) => w.actors.projectiles.get(id).and_then(|p| p.owner.or(p.lookup_fighter)),
        ActorRef::Item(id) => w.actors.items.get(id).and_then(|i| i.owner.or(i.lookup_fighter)),
        ActorRef::Actor(id) => w.actors.actors.get(id).map(|x| x.owner),
        ActorRef::Marker(id) => w.actors.markers.get(id).map(|x| x.owner),
        ActorRef::Mortar(id) => w.actors.mortars.get(id).map(|x| x.owner),
        _ => None,
    };
    let destroyed_on_hit = class_def(w, owner, cls).is_some_and(|d| truthy(&d.p, "DestroyedOnHit"));
    if (own.is_none() || calls_parent) && destroyed_on_hit {
        let behind = matches!(a, ActorRef::Projectile(_)) && !w.overlap_mid_frame && age > 0;
        let frames = crate::fighter::common::latent_frames(0.033) - if behind { 1.0 } else { 0.0 };
        crate::world::spawning::destroy_spawned_actor(w, a, frames);
    }
    match (own, a) {
        (Some(OwnHitAnything::World(h)), ActorRef::Actor(id)) => h(w, id, victim),
        (Some(OwnHitAnything::Projectile(h)), ActorRef::Projectile(id))
            if w.actors.projectiles.get(id).is_some_and(|p| !p.dead) =>
        {
            h(w, id, victim);
        }
        (Some(OwnHitAnything::Item(h)), ActorRef::Item(id)) if w.actors.items.get(id).is_some_and(|i| !i.dead) => {
            h(w, id, victim);
        }
        _ => {}
    }
}

/// A kind's own OnHitAnything, by the family of its hooks.
#[derive(Clone, Copy)]
pub(super) enum OwnHitAnything {
    World(fn(&mut World, ActorId, ActorRef)),
    Projectile(fn(&mut World, ProjectileId, ActorRef)),
    Item(fn(&mut World, ItemId, ActorRef)),
}

/// The projectile and item classes whose OnHitAnything overrides SpawnedActorParent's (Dynamite and CantSplitDynamite, JerryCork).
pub(super) const OWN_HIT_ANYTHING: [&str; 3] =
    ["Dynamite_SpawnedActor_C", "CantSplitDynamite_SpawnedActor_C", "JerryCork_C"];

/// `pushHitVfx`: HitReactionMulticast's PlayHitVFX inputs (knockback path only).
/// HitLocation is the overlapping hitbox sphere's centre (a projectile: its location), with Z raised to at least
/// actorZ + CapsuleHalfHeight * 0.5. The trail block: |launch| > 1000 and not ForceSmallHitEffects with
/// KnockBackDistance >= 3800 and the victim in hitstun enables HitSmokeTrail. `effect`: OnHitEffectOverride as the
/// taken pass left it (HitReactionMulticast @9984).
#[allow(clippy::too_many_arguments, reason = "the multicast's inputs")]
pub(super) fn push_hit_vfx(
    w: &mut World,
    vic: FighterId,
    p: &HitPacket,
    effect: Option<Name>,
    at: V2,
    vx: Real,
    vy: Real,
    dist: Real,
) {
    let force_small = p
        .vacuum_info
        .as_ref()
        .is_some_and(|v| v.use_vacuum_knock_back.unwrap_or(false) && v.force_small_hit_effects.unwrap_or(false));
    let id = w.fighter(vic).id;
    if ue::size2d([vx, vy]) > 1000.0 && !force_small && dist >= 3800.0 && w.fighter(vic).hit.hitstun > 0.0 {
        w.events.push(Event::SmokeTrail { fighter: id, on: true });
        let ev = crate::name!("sfx_shared_combat_smoketrail_start");
        w.events.push(Event::Sound { fighter: id, ev, x: None, y: None, hit: None, pooled: false, key: None });
    }
    if !p.play_on_hit_effects.unwrap_or(true) {
        return;
    }
    let z_floor = fighter::actor_y(w, vic) + fighter::capsule_half(w, vic) * 0.5;
    let v = w.fighter(vic);
    let decay_stacks = v.attackers.last_decay_stacks;
    let override_vfx = effect.filter(|n| *n != Name::NONE && !w.names.str(*n).is_empty());
    w.events.push(Event::HitVfx {
        victim: id,
        x: at.x,
        y: at.y,
        z_floor,
        vx,
        vy,
        dist,
        decay_stacks,
        override_vfx,
        force_small,
    });
}

/// `actorVacuum`: CalculateVacuumKnockback with a spawned actor as the dealer
/// (VacuumTowardsInstigatingFighter off): target = the actor location + (0, offset X, offset Y) [+ its velocity x
/// VacuumDuration with AccountForAttackerVelocity]. With the flag the Instigator's fighter rule (vacuum_knockback).
pub(super) fn actor_vacuum(w: &mut World, pr: &Dealer, vic: FighterId, v: &VacuumInfo) -> VacuumKnockbackOut {
    if v.vacuum_towards_instigating_fighter.unwrap_or(false) {
        if let Some(o) = pr.owner {
            return vacuum_knockback(w, pr.inst.unwrap_or(o), vic, v, None); // DamageDealer.Instigator
        }
        crate::fighter::common::warn_once(w, crate::name!("vacuum toward a missing instigator"));
    }
    let dur = v.vacuum_duration.unwrap_or(0.0);
    let (ox, oy) = v.vacuum_socket_offset.map_or((0.0, 0.0), |o| (o.x.unwrap_or(0.0), o.y.unwrap_or(0.0)));
    let mut tx = pr.x - ox;
    let mut ty = pr.y + oy;
    if v.account_for_attacker_velocity.unwrap_or(false) {
        tx += pr.vx * dur;
        ty += pr.vy * dur;
    }
    let vb = &w.fighter(vic).body;
    let (ex, ey) = (tx - vb.x, ty - vb.y);
    VacuumKnockbackOut {
        dist: ue::size2d([ex, ey]),
        vx: if dur != 0.0 { ex / dur } else { 0.0 },
        vy: if dur != 0.0 { ey / dur } else { 0.0 },
    }
}

#[cfg(all(test, feature = "custom-fighters"))]
#[test]
#[ignore = "needs MVS_STORE"]
fn reflected_hit_uses_the_shot_creators_local_bank_only() {
    use crate::{
        MatchSetup,
        actors::{Projectile, ProjectileClass, ProjectileExt, scripted::ScriptedShot},
        package::{Definition, lab_world},
        setup::MatchPlayer,
    };
    const ID: &str = "mod.test.shot_audio";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let def = Definition::new(ID, Default::default()).unwrap();
    let players = vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2];
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
    let (creator, reflector) = (w.players[0], w.players[1]);
    let names = std::sync::Arc::make_mut(&mut w.names);
    let local = names.intern("pkg_impact");
    let shared = names.intern("sfx_shared_hit");
    let qualified = names.intern("pkg_1#pkg_impact");
    let mut p = Projectile::new(Name::NONE, ProjectileClass::ScriptedShot, Some(creator), w.fighter(creator).id, 1);
    p.ext = ProjectileExt::ScriptedShot(Box::new(ScriptedShot::new(creator, 0)));
    let id = w.actors.projectiles.insert(p);
    let actor = Some(ActorRef::Projectile(id));
    w.actors.projectiles.get_mut(id).unwrap().owner = Some(reflector);
    assert_eq!(script_hit_bank(&w, actor, local), Some(creator));
    assert_eq!(script_hit_bank(&w, actor, shared), None);
    assert_eq!(script_hit_bank(&w, actor, qualified), None);
    assert_eq!(script_hit_bank(&w, Some(ActorRef::Fighter(reflector)), local), None);
    assert_eq!(w.actors.projectiles.get(id).unwrap().owner, Some(reflector));
    w.actors.projectiles.retain(|p, _| p != id);
    assert_eq!(script_hit_bank(&w, actor, local), None);
}
