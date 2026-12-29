//! Apply a power through the owning character's equipment, buff, actor or ability code.
use super::super::{Effect, combat::refill, effects::effect, fighters};
use crate::actors::{
    ActorRef, WorldActorState,
    world_actor::{actor_cls, actor_dead},
};
use crate::chars::{
    CharState, arya, finn, iron_giant, lebron, marvin, rick, shaggy, tom_and_jerry as tom, velma, wonder_woman,
};
use crate::combat::buffs::{buff, buff_of, remove_buff, spawn_buff, stack_buff};
use crate::combat::defense::{enable_rage, end_rage};
use crate::events::NotifyRef;
use crate::fighter::match_side::{Foreign, SpawnRequest};
use crate::fighter::{FighterId, actor_y, common::actor_def, equip_object, unequip_object};
use crate::math::to_int32;
use crate::name;
use crate::names::Name;
use crate::world::{World, spawning};

const BOMB: Name = name!("Buff_BatmanOnHitApplyBuff_C");
const SONG: Name = name!("Buff_GarnetStackingSinging_C");
const WALLET: Name = name!("FinnTreasureBuff_C");
const SHOP: [(Name, i32); 3] =
    [(name!("Finn_Shop_Boots_Buff_C"), 1), (name!("Finn_Shop_ArmorBuns_Buff_C"), 3), (name!("Bmo_Chop_Buff_C"), 1)];

fn stacks(w: &World, f: FighterId, cls: Name) -> Option<i32> {
    Some(to_int32(buff(w, buff_of(w, f, cls)?)?.stacks))
}

fn supply(w: &mut World, f: FighterId, cls: Name, amount: i32) -> Result<(), String> {
    if let Some(b) = buff_of(w, f, cls) {
        let n = amount - stacks(w, f, cls).unwrap_or(0);
        if n > 0 {
            stack_buff(w, f, b, crate::real(n));
        }
    } else {
        spawn_buff(w, f, cls, 0.0, Some(amount), Some(f), true, Some(f)).ok_or("Buff unavailable")?;
    }
    Ok(())
}

pub(super) fn clear(w: &mut World, f: FighterId, key: &str) {
    // Removing a lock on an ordinary ability leaves it ready for its next natural use.
    match key {
        "rage" => end_rage(w, f),
        "sandwich" => unequip_object(w, f, name!("RockMesh")),
        "bomb" | "song" => {
            remove_buff(w, f, Some(if key == "bomb" { BOMB } else { SONG }), None);
        }
        "shop" => {
            for (cls, _) in SHOP {
                remove_buff(w, f, Some(cls), None);
            }
        }
        "bracer" => {
            wonder_woman::state::clear_meter(w, f);
            if let CharState::WonderWoman(s) = &mut w.fighter_mut(f).cs {
                s.bracer_charge = 0.0;
            }
        }
        _ => {}
    }
}

pub(super) fn apply(w: &mut World, f: FighterId, key: &str) -> Result<(), String> {
    match key {
        "rage" => {
            if !w.fighter(f).rage.rage_enabled {
                enable_rage(w, f, false);
            }
        }
        "sandwich" => {
            if !shaggy::state::rock(w, f) {
                equip_object(w, f, name!("RockMesh"));
            }
        }
        "wallet" => supply(w, f, WALLET, 100)?,
        "coins" => {
            let count = stacks(w, f, WALLET).unwrap_or(0);
            supply(w, f, WALLET, (count + 1).min(100))?;
        }
        "spend" => {
            crate::combat::buffs::remove_buff_stack(w, f, WALLET, 1);
        }
        "shop" => {
            for (cls, n) in SHOP {
                supply(w, f, cls, n)?;
            }
        }
        "bomb" => supply(w, f, BOMB, 1)?,
        "song" => supply(w, f, SONG, 3)?,
        "verse" => {
            let count = stacks(w, f, SONG).unwrap_or(0);
            if count >= 3 {
                remove_buff(w, f, Some(SONG), None);
            } else {
                supply(w, f, SONG, count + 1)?;
            }
        }
        "giant_rage" => {
            if let CharState::IronGiant(s) = &mut w.fighter_mut(f).cs {
                let h = s.hover_rage.as_mut().ok_or("Rage unavailable")?;
                h.rage = iron_giant::hover_rage::RAGE_MAX;
                if !h.using_weapon_mode {
                    s.is_max_rage = true;
                }
            }
        }
        "ball" | "return_ball" => {
            if !lebron::state::has_ball_buff(w, f) {
                // A catch animation would cancel the throw. The ball buff queues the same state update.
                supply(w, f, lebron::state::BALL, 0)?;
            }
        }
        "jerry" => recall_jerry(w, f)?,
        "tom_ammo" => supply_tom(w, f)?,
        "dagger" => {
            if let Some(id) = arya::knife::listed_knife(w, f) {
                spawning::k2_destroy_actor(w, ActorRef::Projectile(id));
            }
            refill(w, f, Some(2), false)?;
        }
        "bugs" => supply_acme(w, f)?,
        "shields" => {
            let slot = crate::chars::steven::shield::ability_index(w, f);
            supply_slot(w, f, usize::try_from(slot).map_err(|_| "Shield unavailable")?)?;
        }
        "field" => restore_field(w, f)?,
        "ufo" => call_ufo(w, f)?,
        "meeseeks" => send_meeseeks(w, f)?,
        "ice" | "tasty" => affect_enemies(w, f, key)?,
        "evidence" => {
            let n = velma::evidence::evidence_count(w, f).ok_or("Evidence meter unavailable")?;
            velma::evidence::increment_evidence(w, f, (5 - n).clamp(0, 5));
        }
        "bracer" => {
            wonder_woman::state::add_meter(w, f, 1.0);
            if let CharState::WonderWoman(s) = &mut w.fighter_mut(f).cs {
                s.bracer_charge = wonder_woman::state::BRACER_CHARGE_MAX;
            }
        }
        "bracer_step" => {
            if wonder_woman::state::meter_of(w, f) >= 1.0 {
                wonder_woman::state::clear_meter(w, f);
            } else {
                wonder_woman::state::add_meter(w, f, wonder_woman::state::METER_PER_BUFF_BLOCK);
            }
        }
        "bolt_gate" | "volley" | "stretch" => {}
        "resources" => {
            for slot in 0..w.fighter(f).abilities.abilities.len() {
                supply_slot(w, f, slot)?;
            }
        }
        _ => {
            let ids = slots(key);
            if ids.is_empty() {
                return Err("Power unavailable".into());
            }
            for &slot in ids {
                supply_slot(w, f, slot)?;
            }
        }
    }
    Ok(())
}

// Editing a ready slot would pulse its HUD and repeat cooldown events every tick.
fn supply_slot(w: &mut World, f: FighterId, slot: usize) -> Result<(), String> {
    let a = w.fighter(f).abilities.abilities.get(slot).ok_or("Ability unavailable")?;
    let row =
        crate::fighter::control::ability_row(w, f, i32::try_from(slot).unwrap_or(-1)).ok_or("Ability unavailable")?;
    if a.cooldown || a.ammo_cooldown || a.ammo < row.max_count {
        refill(w, f, Some(slot), false)?;
    }
    Ok(())
}

/// Ability indices come from the character's own spawner or pawn. Tom's slot 4 owns Jerry himself.
fn slots(key: &str) -> &'static [usize] {
    match key {
        "batarang" | "bolts" | "arrows" => &[0],
        "field" | "gun" | "grenades" | "reindog" => &[1],
        "popcorn" => &[2],
        "harley" => &[0, 1],
        _ => &[],
    }
}

pub(super) fn value(w: &World, f: FighterId, key: &str) -> Option<i32> {
    let me = w.fighters.get(f)?;
    let v = match (key, &me.cs) {
        ("rage", _) => i32::from(me.rage.rage_enabled),
        ("sandwich", _) => i32::from(shaggy::state::rock(w, f)),
        ("wallet", _) => to_int32(finn::coins::wallet_stacks(w, f)) * 100,
        ("shop", _) => i32::try_from(SHOP.iter().filter(|(cls, _)| buff_of(w, f, *cls).is_some()).count()).ok()?,
        ("bomb", _) => i32::from(buff_of(w, f, BOMB).is_some()),
        ("giant_rage", CharState::IronGiant(s)) => to_int32(s.hover_rage.as_ref()?.rage),
        ("ball" | "return_ball", _) => i32::from(lebron::state::has_ball_buff(w, f)),
        ("jerry", CharState::TomAndJerry(s)) => i32::from(s.jerry_attached),
        ("tom_ammo", CharState::TomAndJerry(s)) if s.jerry_actor.is_some() => s.cork_ammo,
        ("dagger", _) => i32::from(arya::knife::listed_knife(w, f).is_none()),
        ("song", _) => stacks(w, f, SONG).unwrap_or(0),
        ("ufo", CharState::Marvin(s)) => i32::from(s.ufo.is_some_and(|a| !actor_dead(w, a))),
        ("meeseeks", _) => live_count(w, f, &[rick::meeseeks::MEESEEKS_SUMMON]),
        ("bugs", _) => live_count(
            w,
            f,
            &[
                name!("BugsBunnyRocketFProjectile_C"),
                name!("BugsBunnyRocketUpProjectile_C"),
                name!("BugsBunnySafe_C"),
                name!("BugsBunnyNeutralSafe_C"),
            ],
        ),
        ("harley", _) => live_count(w, f, &[name!("HarleyBomb_C"), name!("HarleyJackInTheBox_C")]),
        ("reindog", _) => live_count(w, f, &[name!("Firebolt_C"), w.names.get("SeismicReactor_C")?]),
        ("evidence", _) => velma::evidence::evidence_count(w, f)?,
        ("bracer", CharState::WonderWoman(s)) => to_int32(100.0 * s.meter),
        ("shields", CharState::Steven(s)) => to_int32(s.shield.charges),
        _ => {
            let &[slot] = slots(key) else { return None };
            let row = crate::fighter::control::ability_row(w, f, i32::try_from(slot).ok()?)?;
            let a = me.abilities.abilities.get(slot)?;
            if row.max_count > 0.0 { to_int32(a.ammo) } else { i32::from(!a.cooldown) }
        }
    };
    Some(v)
}

// Use the spawned classes' own cooldown slots so the tunnel and pie still follow their own rules.
fn supply_acme(w: &mut World, f: FighterId) -> Result<(), String> {
    let own = ActorRef::Fighter(f);
    for cls in [name!("BugsBunnySafe_C"), name!("BugsBunnyRocketFProjectile_C"), name!("BugsBunnyRocketUpProjectile_C")]
    {
        let p = &actor_def(w, own, cls).ok_or("ACME object unavailable")?.p;
        let slot = crate::registry::props::num(p, "TriggerAbilityIndex").map_or(0, to_int32);
        supply_slot(w, f, usize::try_from(slot).map_err(|_| "ACME ability unavailable")?)?;
    }
    Ok(())
}

fn supply_tom(w: &mut World, f: FighterId) -> Result<(), String> {
    if let Some(ActorRef::Actor(id)) = tom::tj(w, f).jerry_actor
        && w.actors.actors.get(id).is_some_and(|a| a.owner == f && !a.dead)
        && let Some(n) =
            crate::registry::props::num(crate::actors::world_actor::actor_p(w, ActorRef::Actor(id)), "CorkStartingAmmo")
        && tom::tj(w, f).cork_ammo < to_int32(n)
    {
        tom::champagne::set_cork_ammo(w, id, to_int32(n));
    }
    for slot in 0..4 {
        supply_slot(w, f, slot)?;
    }
    Ok(())
}

/// Use the owner's pickup path even while following an ally. It detaches the cheese buff and marks the
/// original actor for EndPlay. Only the cooldown case, with no Jerry in play, needs a direct reattach.
fn recall_jerry(w: &mut World, f: FighterId) -> Result<(), String> {
    if let Some(ActorRef::Actor(id)) = tom::tj(w, f).jerry_actor
        && w.actors.actors.get(id).is_some_and(|a| a.owner == f && !a.dead)
        && tom::jerry::jerry_of(w, id).is_some()
    {
        tom::jerry::attach_to(w, id, f);
    }
    refill(w, f, Some(4), false)?;
    if !tom::tj(w, f).jerry_attached {
        tom::pawn::set_is_jerry_attached(w, f, true);
    }
    Ok(())
}

fn call_ufo(w: &mut World, f: FighterId) -> Result<(), String> {
    let cls = name!("C018_Platform_C");
    if marvin::marvin(w, f).ufo.is_some_and(|a| !actor_dead(w, a)) {
        return Err("UFO already in play".into());
    }
    if actor_def(w, ActorRef::Fighter(f), cls).is_none() {
        return Err("UFO unavailable".into());
    }
    let r = SpawnRequest {
        cls,
        n: NotifyRef { montage: Name::NONE, index: 0 },
        attack_id: w.fighter(f).decay.attack_count,
        foreign: Foreign::None,
        copy: None,
        charge: None,
        aim: None,
        props: Some(Default::default()),
        instigator: None,
        origin: None,
    };
    spawning::spawn_world_actor(w, f, &r).ok_or("Cannot fit another UFO")?;
    Ok(())
}

fn live_count(w: &World, f: FighterId, classes: &[Name]) -> i32 {
    let count = w
        .fighter(f)
        .items
        .spawned_actors
        .iter()
        .filter(|&&a| !actor_dead(w, a) && actor_cls(w, a).is_some_and(|cls| classes.contains(&cls)))
        .count();
    i32::try_from(count).unwrap_or(i32::MAX)
}

fn restore_field(w: &mut World, f: FighterId) -> Result<(), String> {
    refill(w, f, Some(1), false)?;
    // The Bubble perk replaces the grounded field with a moving, smaller one.
    // Restore the actual class's values and let its usual growth timeline resume.
    for a in w.fighter(f).items.spawned_actors.clone() {
        let ActorRef::Actor(id) = a else { continue };
        let Some(actor) = w.actors.actors.get(id) else { continue };
        if actor.dead || actor.owner != f {
            continue;
        }
        let Some(p) = actor_def(w, ActorRef::Fighter(f), actor.cls).map(|d| &d.p) else { continue };
        let Some(health) = crate::registry::props::num(p, "MaxHealth") else { continue };
        let Some(radius) = crate::registry::props::num(p, "Radius") else { continue };
        let Some(actor) = w.actors.actors.get_mut(id) else { continue };
        let s = match &mut actor.state {
            WorldActorState::ForceField(s) => s,
            WorldActorState::PerkForceField(s) => &mut s.base,
            _ => continue,
        };
        s.health = health;
        s.radius = radius;
        s.life_left = 0;
        s.t0.on = true;
        s.t1 = Default::default();
        s.t2 = Default::default();
    }
    Ok(())
}

fn send_meeseeks(w: &mut World, f: FighterId) -> Result<(), String> {
    let (x, y) = (w.fighter(f).body.x, actor_y(w, f));
    let id = spawning::comp_spawn_projectile(w, f, rick::meeseeks::MEESEEKS_SUMMON, x, y, [None; 3], 0.0, 0.0, None)
        .ok_or("Meeseeks unavailable")?;
    if !actor_dead(w, ActorRef::Projectile(id)) {
        rick::meeseeks::set_condition(w, id, 0, true);
        spawning::activate_actor(w, id);
    }
    Ok(())
}

fn affect_enemies(w: &mut World, f: FighterId, key: &str) -> Result<(), String> {
    let mut applied = false;
    let status = Effect {
        key: key.to_owned(),
        stacks: if key == "ice" { 14 } else { 15 },
        ticks: 600,
        permanent: false,
        remove: false,
    };
    for other in fighters(w) {
        if w.fighter(other).team.team != w.fighter(f).team.team && w.fighter(other).life.dead == 0.0 {
            effect(w, other, &status)?;
            applied = true;
        }
    }
    if !applied {
        return Err("No enemy in play".into());
    }
    Ok(())
}
