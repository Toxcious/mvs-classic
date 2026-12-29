//! The Lab's optional, offline rule set. Commands only mutate a detached world at a tick boundary.
//! Standard play has no session, no extra pawns, no command log and no Sandbox clock.
use crate::World;
use crate::fighter::FighterId;
use indexmap::IndexMap;
use std::mem::discriminant;
use std::sync::Arc;

pub mod build;
pub mod combat;
pub mod crowd;
pub mod defense;
pub mod effects;
pub mod mutators;
pub mod physics;
pub mod powers;
pub mod prepare;
pub mod shots;
pub mod stream;
mod types;
mod validate;
pub use types::*;
pub use validate::validate;

#[derive(Clone, Debug, Default)]
pub struct Sandbox {
    pub controlled: Option<FighterId>,
    pub message: String,
    pub environment: Environment,
    defense: Option<defense::Defense>,
    pub fighters: IndexMap<FighterId, Settings>,
    // At most one entry per target and slider. Later group edits take precedence, then individual edits.
    groups: Vec<(Target, Setting)>,
    individual: Vec<(FighterId, Setting)>,
    build: build::State,
    pub combat: combat::State,
    pub crowd: crowd::State,
    pub effects: effects::State,
    pub physics: physics::State,
    pub shots: shots::State,
    pub powers: powers::State,
    pub mutators: mutators::State,
    stream: Option<stream::Stream>,
}

/// A script failure in a disposable experiment must not poison the parked game.
pub fn fork(w: &World) -> World {
    let mut copy = w.clone();
    copy.script_failed = Arc::new(w.script_failed().into());
    copy
}

pub fn enable(w: &mut World) {
    if w.sandbox.is_some() {
        return;
    }
    effects::intern(Arc::make_mut(&mut w.names));
    let mut sandbox = Sandbox::default();
    sandbox.environment.friendly_fire = w.setup.friendly_fire;
    sandbox.environment.hazards = w.setup.allow_hazards;
    for &f in &w.players {
        let options = Settings {
            cooldown: if w.fighter(f).abilities.instant_cooldowns && !w.fighter(f).controls.bot_controlled {
                0.0
            } else {
                1.0
            },
            no_decay: !w.flow.same_attack_penalty,
            ..Settings::default()
        };
        sandbox.fighters.insert(f, options);
    }
    // The global switch would override an individual fighter re-enabling decay.
    w.flow.same_attack_penalty = true;
    w.sandbox = Some(Box::new(sandbox));
}

pub fn notice(w: &mut World, msg: impl Into<String>) {
    if let Some(s) = &mut w.sandbox {
        s.message = msg.into();
    }
}

/// Summons still belong to their creators. Only independently controllable actors are targets.
pub fn fighters(w: &World) -> Vec<FighterId> {
    let mut ids = w.players.clone();
    if w.sandbox.is_some() {
        ids.extend(crowd::extras(w));
    }
    ids
}

fn guest_slot(w: &World, slot: usize) -> bool {
    slot > 0 && w.setup.players.get(slot).is_some_and(|p| !p.bot)
}

/// The Lab seat stays with its player even when a temporary rule redirects a device.
pub fn guest(w: &World, f: FighterId) -> bool {
    w.players.iter().position(|&id| id == f).is_some_and(|slot| guest_slot(w, slot))
}

/// Protect both the guest's own fighter and the device driving another body during Body Swap.
pub fn guest_controlled(w: &World, f: FighterId) -> bool {
    w.players
        .iter()
        .position(|&id| id == f)
        .is_some_and(|slot| guest_slot(w, slot) || guest_slot(w, crate::world::wheel_events::input_slot(w, slot)))
}

/// The body the host currently steers, including possession and Body Swap.
pub fn me(w: &World) -> Option<FighterId> {
    w.sandbox
        .as_ref()
        .and_then(|s| s.controlled)
        .filter(|&f| w.fighters.contains(f))
        // Explicit possession takes precedence over the wheel's temporary input routing.
        .or_else(|| w.players.first().map(|_| crate::world::wheel_events::controlled(w, 0)))
}

fn selected(w: &World, f: FighterId, t: Target) -> bool {
    let Some(player) = me(w) else {
        return false;
    };
    match t {
        Target::Me => f == player,
        Target::One(i) => fighters(w).get(i) == Some(&f),
        Target::Bots => {
            // The bot thinks for its current body. Possession can temporarily clear
            // bot_controlled on the fighter originally assigned to that device.
            f != player
                && w.players.iter().position(|&id| id == f).is_none_or(|slot| {
                    let driver = crate::world::wheel_events::input_slot(w, slot);
                    !guest_slot(w, slot) && w.setup.players.get(driver).is_some_and(|p| p.bot)
                })
        }
        Target::Allies => f != player && w.fighter(f).team.team == w.fighter(player).team.team,
        Target::Enemies => w.fighter(f).team.team != w.fighter(player).team.team,
        Target::Team(team) => w.fighter(f).team.team == team,
        Target::All => true,
    }
}

pub fn targets(w: &World, t: Target) -> Vec<FighterId> {
    let mut ids = fighters(w);
    if let Target::One(i) = t {
        return ids.get(i).copied().into_iter().collect();
    }
    ids.retain(|&f| selected(w, f, t));
    ids
}

pub fn settings(w: &World, f: FighterId) -> Settings {
    w.sandbox.as_ref().and_then(|s| s.fighters.get(&f)).copied().unwrap_or_default()
}

/// The menu edits the group itself even when its first member has a personal exception.
pub fn group_settings(w: &World, target: Target) -> Settings {
    let mut result = Settings::default();
    if let Some(s) = &w.sandbox {
        for &(t, value) in &s.groups {
            if t == target {
                value.write(&mut result);
            }
        }
    }
    result
}

fn group(t: Target) -> bool {
    !matches!(t, Target::Me | Target::One(_))
}

fn remember<T: Eq>(edits: &mut Vec<(T, Setting)>, t: T, v: Setting) {
    edits.retain(|(id, value)| *id != t || discriminant(value) != discriminant(&v));
    edits.push((t, v));
}

fn inherited(w: &World, f: FighterId) -> Settings {
    let mut s = Settings::default();
    for &(t, value) in &w.sandbox.as_ref().unwrap().groups {
        if selected(w, f, t) {
            value.write(&mut s);
        }
    }
    s
}

/// A setup can contain a group rule and an explicit exception set to its default.
/// Preserve both even if all the current fighters happen to use the same value.
pub fn saved(w: &World) -> Vec<Command> {
    let Some(s) = &w.sandbox else { return Vec::new() };
    let mut out: Vec<_> = s.groups.iter().map(|&(t, v)| Command::Set(t, v)).collect();
    out.extend(s.defense.map(Command::Defense));
    for (i, f) in fighters(w).into_iter().enumerate() {
        let t = Target::One(i);
        if let Some(b) = crowd::player_behavior(w, f) {
            out.push(Command::Behavior(t, b));
        }
        let mut current = inherited(w, f);
        for &(id, v) in &s.individual {
            if id == f {
                v.write(&mut current);
                out.push(Command::Set(t, v));
            }
        }
        out.extend(types::differences(settings(w, f), current).into_iter().map(|v| Command::Set(t, v)));
        // A group lock captures a different damage value for every fighter.
        if let Some(value) = physics::locked_damage(w, f) {
            out.push(Command::Damage(t, value));
        }
    }
    out
}

/// New lives in an endless wave pick up the current group settings.
pub fn new_fighter(w: &mut World, f: FighterId) {
    let defaults = inherited(w, f);
    w.sandbox.as_mut().unwrap().fighters.insert(f, defaults);
}

pub fn forget(w: &mut World, f: FighterId) {
    combat::clear(w, f);
    powers::forget(w, f);
    effects::restore(w, f);
    let s = w.sandbox.as_mut().unwrap();
    s.fighters.shift_remove(&f);
    s.individual.retain(|&(id, _)| id != f);
    if s.controlled == Some(f) {
        s.controlled = None;
    }
    physics::sync(w, f);
    physics::forget(w, f);
}

fn edit(w: &mut World, t: Target, v: Setting) -> Result<(), String> {
    let ids = targets(w, t);
    let s = w.sandbox.as_mut().unwrap();
    if group(t) {
        remember(&mut s.groups, t, v);
    } else {
        let &f = ids.first().ok_or("Fighter unavailable")?;
        remember(&mut s.individual, f, v);
    }
    for &f in &ids {
        let overrides = |&(id, prev): &(FighterId, Setting)| {
            id == f
                && (discriminant(&prev) == discriminant(&v)
                    || matches!(
                        (v, prev),
                        (Setting::EmptyDodge(true), Setting::InfiniteDodge(true))
                            | (Setting::InfiniteDodge(true), Setting::EmptyDodge(true))
                    ))
        };
        if !group(t) || !s.individual.iter().any(overrides) {
            v.write(s.fighters.entry(f).or_default());
        }
    }
    for f in ids {
        physics::sync(w, f);
    }
    Ok(())
}

fn restore(w: &mut World, t: Target) -> Result<(), String> {
    let ids = targets(w, t);
    if ids.is_empty() && !group(t) {
        return Err("Fighter unavailable".into());
    }
    let s = w.sandbox.as_mut().unwrap();
    s.groups.retain(|&(g, _)| t != Target::All && t != g);
    for f in ids {
        let active = w.sandbox.as_ref().unwrap().controlled;
        forget(w, f);
        w.sandbox.as_mut().unwrap().controlled = active;
        new_fighter(w, f);
        physics::sync(w, f);
    }
    Ok(())
}

fn each(w: &mut World, t: Target, op: impl FnMut(&mut World, FighterId) -> Result<(), String>) -> Result<(), String> {
    let ids = targets(w, t);
    apply_to(w, &ids, op)
}

fn apply_to(
    w: &mut World,
    ids: &[FighterId],
    mut op: impl FnMut(&mut World, FighterId) -> Result<(), String>,
) -> Result<(), String> {
    let mut first = None;
    let mut skipped = 0;
    if ids.is_empty() {
        return Err("No matching fighters".into());
    }
    for &f in ids {
        if let Err(e) = op(w, f) {
            first.get_or_insert(e);
            skipped += 1;
        }
    }
    if let Some(e) = first {
        if skipped == ids.len() {
            return Err(e);
        }
        notice(w, format!("{} applied, {skipped} skipped. {e}", ids.len() - skipped));
    }
    Ok(())
}

pub fn apply(w: &mut World, cmd: &Command) -> Result<(), String> {
    if w.sandbox.is_none() {
        return Err("Lab Tools are off".into());
    }
    validate(cmd)?;
    use Command::*;
    match cmd {
        Set(t, v) => edit(w, *t, *v),
        Restore(t) => restore(w, *t),
        Damage(t, d) => each(w, *t, |w, f| {
            physics::set_damage(w, f, *d);
            Ok(())
        }),
        Turn(t) => each(w, *t, |w, f| {
            let facing = -crate::fighter::facing(w, f);
            crate::fighter::set_facing(w, f, facing);
            Ok(())
        }),
        ToSpawn(t) => each(w, *t, physics::to_spawn),
        World(e) => physics::environment(w, *e),
        Defense(d) => defense::configure(w, *d),
        Wheel(o) => mutators::configure(w, *o),
        Build(layout) => build::replace(w, layout),
        Stream(s, period, quota) => stream::set(w, s, *period, *quota),
        Spawn(s) => match &s.kind {
            SpawnKind::Bot(_) => crowd::spawn(w, s),
            _ => {
                let owner = targets(w, s.owner).first().copied().ok_or("Choose a fighter to own the projectile.")?;
                shots::spawn(w, owner, s)
            }
        },
        Remove(t) => {
            let ids = crowd::removable(w, *t);
            if ids.is_empty() {
                return Err("Select an extra bot".into());
            }
            for f in ids {
                crowd::remove(w, f)?;
            }
            Ok(())
        }
        Clear { bots, items, shots: projectiles } => {
            stream::clear(w, *bots, *items, *projectiles);
            if *items || *projectiles {
                shots::clear(w, *items, *projectiles);
            }
            if *bots {
                crowd::clear(w);
            }
            Ok(())
        }
        Launch { target, position, velocity } => each(w, *target, |w, f| physics::launch(w, f, *position, *velocity)),
        Refill { target, slot, empty } => each(w, *target, |w, f| combat::refill(w, f, *slot, *empty)),
        Ability { target, slot, scale, seconds, lock } => {
            each(w, *target, |w, f| combat::ability(w, f, *slot, *scale, *seconds, *lock))
        }
        Power(t, i, on) => each(w, *t, |w, f| powers::set(w, f, *i, *on)),
        Behavior(t, b) => {
            let mut ids = targets(w, *t);
            let matched = !ids.is_empty();
            ids.retain(|&f| !guest_controlled(w, f));
            if matched && ids.is_empty() {
                // A preset can name a slot that a guest has taken since it was saved.
                notice(w, crowd::GUEST_CONTROL);
                return Ok(());
            }
            apply_to(w, &ids, |w, f| crowd::behavior(w, f, *b))
        }
        Effect(t, r) => each(w, *t, |w, f| effects::effect(w, f, r)),
        Perk(t, r) => each(w, *t, |w, f| effects::perk(w, f, r)),
        Mutator(key, on) => mutators::set(w, key, *on),
        Spin(key) => mutators::spin(w, key),
        UnderdogDraw(target, key) => mutators::underdog_draw(w, *target, key),
        WheelDamage { target, sudden_death, loan } => {
            each(w, *target, |w, f| mutators::restore_damage(w, f, *sudden_death, *loan))
        }
        Reset => Err("Reset needs a saved Lab".into()),
    }
}

pub(crate) fn before(w: &mut World) {
    build::before(w);
    shots::before(w);
    stream::before(w);
    crowd::before(w);
    mutators::before(w);
    powers::before(w);
    effects::before(w);
    combat::before(w);
    physics::before(w);
}

pub(crate) fn after(w: &mut World) {
    physics::after(w);
    combat::after(w);
    powers::after(w);
    effects::after(w);
    mutators::after(w);
    shots::after(w);
    crowd::after(w);
}
