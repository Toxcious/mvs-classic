//! Offline Lab pins share the wheel's rules, buffs and timers. A pin survives subsequent
//! spins. Only the Sandbox copy of the set-up and its respawn classes are edited.

use std::sync::Arc;

use super::{Command, Target};
use crate::combat::buffs;
use crate::events::Event;
use crate::fighter::FighterId;
use crate::names::Name;
use crate::setup::Wheel;
use crate::world::own_rules::Rule;
use crate::world::wheel_events::WheelEvent;
use crate::world::{bind, items, mutators, wheel};
use crate::{Real, World};

pub use mvs_mutators::keys;

#[derive(Clone, Debug, Default)]
pub struct State {
    ready: bool,
    manual: bool,
    off: u64,
    pub(crate) stopped: bool,
    /// A saved draw's recipient, only while applying that draw on the new Lab fork.
    pub(crate) underdog: Option<FighterId>,
    pub(crate) held: Vec<&'static str>,
    /// Silly's fighter class and how many world mutators preceded its own.
    silly: Option<(Name, usize)>,
    saved: Vec<(Name, FighterId, wheel::WheelSaved)>,
}

/// The same choices as the lobby's wheel. Bits refer to the mutator catalogue, even if a
/// Lab started with its own pool in a different order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WheelOptions {
    pub on: bool,
    pub seconds: u32,
    pub warn: u32,
    pub chaos: u8,
    pub two: bool,
    pub off: u64,
}

impl Default for WheelOptions {
    fn default() -> Self {
        Self { on: false, seconds: 20, warn: 3, chaos: 2, two: false, off: 0 }
    }
}

const POOL: u64 = u64::MAX >> (64 - mvs_mutators::ALL.len());
const WINDOWS: [u32; 6] = [10, 15, 20, 30, 45, 60];
const WARNINGS: [u32; 2] = [3, 5];

impl WheelOptions {
    pub fn valid(self) -> bool {
        WINDOWS.contains(&self.seconds)
            && WARNINGS.contains(&self.warn)
            && usize::from(self.chaos) < mvs_mutators::ChaosRate::ALL.len()
            && self.off & !POOL == 0
            && self.off != POOL
    }
}

impl State {
    /// Explicit Apply and pin commands may still name a key excluded from random draws.
    pub(crate) fn in_pool(&self, key: &str) -> bool {
        self.off == 0 || mvs_mutators::find(key).is_some_and(|i| self.off & (1 << i) == 0)
    }
}

pub fn options(w: &World) -> WheelOptions {
    let Some(setup) = &w.setup.wheel else { return WheelOptions::default() };
    let state = w.sandbox.as_ref().map(|s| &s.mutators);
    let off = if let Some(s) = state.filter(|s| s.ready) {
        s.off
    } else {
        // The first tool command extends the old Lab's pool so every explicit choice can run.
        let enabled = setup.pool.iter().filter_map(|k| mvs_mutators::find(k)).fold(0_u64, |mask, i| mask | (1 << i));
        if enabled == 0 { 0 } else { POOL & !enabled }
    };
    let defaults = WheelOptions::default();
    let seconds = WINDOWS.into_iter().find(|&n| crate::real(n) == setup.seconds).unwrap_or(defaults.seconds);
    let warn = WARNINGS.into_iter().find(|&n| crate::real(n) == setup.warn).unwrap_or(defaults.warn);
    let chaos = mvs_mutators::ChaosRate::ALL.into_iter().position(|v| v == setup.chaos).unwrap_or_default();
    WheelOptions {
        on: w.wheel.as_ref().is_some_and(|s| !s.over) && !state.is_some_and(|s| s.stopped),
        seconds,
        warn,
        chaos: u8::try_from(chaos).expect("four chaos rates"),
        two: setup.two,
        off,
    }
}

/// Keep active effects until the next change. Discard a pending draw if its pool, warning
/// or number of results changed. Changing the window length starts a new countdown.
pub fn configure(w: &mut World, next: WheelOptions) -> Result<(), String> {
    if !next.valid() {
        return Err("Invalid wheel settings".into());
    }
    let old = options(w);
    prepare(w)?;
    if old.on && !next.on {
        spin(w, "off")?;
    }
    let setup = Arc::make_mut(&mut w.setup).wheel.as_mut().expect("prepared wheel");
    setup.seconds = crate::real(next.seconds);
    setup.warn = crate::real(next.warn);
    setup.chaos = mvs_mutators::ChaosRate::ALL[usize::from(next.chaos)];
    setup.two = next.two;
    let s = state_mut(w);
    s.off = next.off;
    s.manual = true;
    s.stopped = !next.on;
    if old != next {
        let st = w.wheel.as_mut().expect("prepared wheel");
        if old.off != next.off || old.chaos != next.chaos {
            st.bag.clear();
            st.recent.clear();
        }
        st.next = -1;
        st.also_next = -1;
        w.events.retain(|e| !matches!(e, Event::WheelNext { .. }));
    }
    if next.on && (!old.on || old.seconds != next.seconds) {
        restart_clock(w);
    }
    Ok(())
}

const SHRINK: &str = "Mutator_ShrinkBlastBoxLastPoint";
pub const SILLY: &str = "Mutator_RandomMutatorSelector";
const DROPS: [&str; 4] = ["Mutator_RandomItemSpawns", "Chaos_BombRain", "Chaos_ProjectileParty", SILLY];
const WATER: [&str; 2] = ["Chaos_Flood", "Chaos_StormFlood"];

fn state(w: &World) -> &State {
    &w.sandbox.as_ref().expect("active Sandbox").mutators
}

fn state_mut(w: &mut World) -> &mut State {
    &mut w.sandbox.as_mut().expect("active Sandbox").mutators
}

/// Keep the original wheel indexes, including any result the player was watching at the fork.
fn prepare(w: &mut World) -> Result<(), String> {
    if w.sandbox.is_none() {
        return Err("Lab Tools are off".into());
    }
    if state(w).ready {
        return Ok(());
    }
    let off = options(w).off;
    state_mut(w).off = off;
    let setup = Arc::make_mut(&mut w.setup);
    let pool = &mut setup.wheel.get_or_insert_with(|| Wheel::of(Vec::new())).pool;
    for key in keys() {
        if !pool.iter().any(|k| k == key) {
            pool.push(key.to_owned());
        }
    }
    // A Lab without a wheel may lack the three local rule names used by hit packets.
    if [Rule::PressureCooker, Rule::HighRoller, Rule::TrickShot].iter().any(|r| w.names.get(r.key()).is_none()) {
        bind::intern_setup(Arc::make_mut(&mut w.names), setup);
    }
    if w.wheel.is_none() {
        w.wheel = wheel::new_state(setup, w.rng.s);
        state_mut(w).stopped = true;
    }
    if w.item_area.is_none() && !w.data.spawn_areas.is_empty() {
        w.item_area = Some(items::new_item_area(w));
    }
    state_mut(w).ready = true;
    Ok(())
}

pub fn active(w: &World, key: &str) -> bool {
    w.setup.mutators.iter().any(|m| m == key) || wheel::window_has(w, key)
}

/// The Pin checkbox stays clear for a timed roll until the player locks it.
pub fn pinned(w: &World, key: &str) -> bool {
    w.setup.mutators.iter().any(|m| m == key)
        || w.sandbox.as_ref().is_some_and(|s| s.mutators.stopped && current(w, key))
}

/// Sudden Death adds damage after a delay. A reloaded buff must still refund
/// that damage at the end of its window, without adding it again on the way in.
pub(super) fn restore_damage(
    w: &mut World,
    f: FighterId,
    sudden_death: bool,
    loan: Option<[Real; 2]>,
) -> Result<(), String> {
    if let Some([borrowed, debt]) = loan {
        if !wheel::window_has(w, Rule::BuyNowPayLater.key()) {
            return Err("No active loan".into());
        }
        let player = w
            .players
            .iter()
            .position(|&id| id == f)
            .and_then(|i| w.wheel.as_mut()?.risk.players.get_mut(i))
            .ok_or("No loan for this fighter")?;
        player.timed.borrowed = borrowed;
        player.timed.debt = debt;
    }
    if sudden_death {
        for buff in &mut w.fighter_mut(f).buffs.buffs {
            if let buffs::BuffExt::InstantKill(delay) = &mut buff.ext {
                delay.left = 0;
            }
        }
    }
    Ok(())
}

/// The saved damage includes settled bonuses and any healing that still has to be repaid.
fn damage_commands(w: &World, out: &mut Vec<Command>) {
    // A pin can coexist with the Lab's original wheel. Its inherited draw
    // has no matching setup command and may not be active on the next load.
    let s = state(w);
    let saved = |key| s.held.contains(&key) || (s.manual && current(w, key));
    let loan = saved(Rule::BuyNowPayLater.key());
    let sudden =
        saved("Mutator_InstantKill") || s.silly.is_some_and(|(cls, _)| w.names.str(cls) == "Mutator_InstantKill_C");
    for (i, f) in super::fighters(w).into_iter().enumerate() {
        let sudden_death = sudden && wheel::sudden_death_landed(w, f);
        let loan = w
            .wheel
            .as_ref()
            .filter(|_| loan)
            .and_then(|st| st.risk.players.get(i))
            .map(|p| [p.timed.borrowed, p.timed.debt]);
        if sudden_death || loan.is_some() {
            out.push(Command::WheelDamage { target: Target::One(i), sudden_death, loan });
        }
    }
}

pub(super) fn underdog_draw(w: &mut World, target: Target, key: &str) -> Result<(), String> {
    let Target::One(i) = target else { return Err("Invalid Underdog slot".into()) };
    let Some(&fighter) = w.players.get(i) else { return Err("Missing Underdog fighter".into()) };
    if !key.split('#').any(|k| k == WheelEvent::Underdog.key()) {
        return Err("Expected an Underdog draw".into());
    }
    state_mut(w).underdog = Some(fighter);
    let result = spin(w, key);
    state_mut(w).underdog = None;
    result
}

/// Save the player's changes by key. The next Lab may have a different wheel pool,
/// and inherited settings belong to that Lab rather than the preset.
pub fn commands(w: &World) -> Vec<Command> {
    let Some(s) = w.sandbox.as_ref().map(|s| &s.mutators) else { return Vec::new() };
    let mut out: Vec<_> = s
        .held
        .iter()
        .map(|&key| {
            let name = match (key, s.silly) {
                (SILLY, Some((cls, _))) => format!("{SILLY}#{}", w.names.str(cls)),
                _ => key.to_owned(),
            };
            Command::Mutator(name, true)
        })
        .collect();
    if !s.manual {
        if !out.is_empty() {
            damage_commands(w, &mut out);
        }
        return out;
    }
    out.push(Command::Wheel(options(w)));
    let (Some(st), Some(setup)) = (&w.wheel, &w.setup.wheel) else { return out };
    let key = |slot| setup.pool.get(usize::try_from(slot).ok()?);
    let recipient = usize::try_from(st.underdog).ok().map(Target::One);
    let draw = |result| match recipient {
        Some(target) => Command::UnderdogDraw(target, result),
        None => Command::Spin(result),
    };
    if s.stopped {
        match (key(st.current), key(st.also)) {
            (Some(first), Some(second)) => {
                // Pinning the event freezes the whole pair, even when the event came second.
                out.push(draw(format!("{first}#{second}")));
                let event = if WheelEvent::of_key(first).is_some() { first } else { second };
                out.push(Command::Mutator(event.clone(), true));
            }
            (Some(only), _) => {
                if recipient.is_some() {
                    out.push(draw(only.clone()));
                }
                out.push(Command::Mutator(only.clone(), true));
            }
            _ => out.push(Command::Spin("off".into())),
        }
    } else {
        for (prefix, slot, also) in [("", st.current, st.also), ("next:", st.next, st.also_next)] {
            if let Some(first) = key(slot) {
                let mut result = format!("{prefix}{first}");
                if let Some(second) = key(also) {
                    result.push('#');
                    result.push_str(second);
                }
                out.push(if prefix.is_empty() { draw(result) } else { Command::Spin(result) });
            }
        }
    }
    damage_commands(w, &mut out);
    out
}

fn current(w: &World, key: &str) -> bool {
    let (Some(st), Some(setup)) = (&w.wheel, &w.setup.wheel) else { return false };
    [st.current, st.also]
        .into_iter()
        .filter_map(|i| usize::try_from(i).ok())
        .any(|i| setup.pool.get(i).is_some_and(|k| k == key))
}

/// The item area has one list and the renderer and swimmers share a single water surface.
/// A manual selection gets a reason. Automatic draws filter the same conflicts.
pub(crate) fn conflict(w: &World, key: &str) -> Option<&'static str> {
    let has = |group: &[&str]| group.contains(&key) && w.setup.mutators.iter().any(|x| group.contains(&x.as_str()));
    if has(&DROPS) {
        Some("Only one item rain can run at a time")
    } else if has(&WATER) {
        Some("Only one flood can run at a time")
    } else {
        None
    }
}

fn playable(w: &World, key: &str) -> Result<usize, String> {
    let i = w
        .setup
        .wheel
        .as_ref()
        .and_then(|wheel| wheel.pool.iter().position(|k| k == key))
        .ok_or("Unknown wheel result")?;
    if w.setup.mutators.iter().any(|k| k == key) {
        return Err("Already on. Unpin it before rolling".into());
    }
    if let Some(reason) = conflict(w, key) {
        return Err(reason.into());
    }
    if !wheel::runnable(w, i) {
        let why = if DROPS.contains(&key) {
            "This stage has no free item area"
        } else if key == SHRINK {
            "This stage has no available smaller blast zone"
        } else if WheelEvent::of_key(key).is_some() {
            "Needs two Lab players and a free swap"
        } else {
            "Unavailable in this Lab setup"
        };
        return Err(why.into());
    }
    Ok(i)
}

fn restart_clock(w: &mut World) {
    let tick = w.flow.tick;
    let change_at = tick.saturating_add(wheel::window_ticks(w));
    let st = w.wheel.as_mut().expect("prepared wheel");
    st.from = tick;
    st.change_at = change_at;
    st.over = false;
}

/// "next:<key>" overrides the next draw, preserving the current result. A portable
/// setup can name both results of a double draw as "<first>#<second>".
pub fn spin(w: &mut World, key: &str) -> Result<(), String> {
    let next = key.strip_prefix("next:");
    let result = next.unwrap_or(key);
    let (key, paired) = result.split_once('#').map_or((result, None), |(first, second)| (first, Some(second)));
    if mvs_mutators::get(key).is_none() && (next.is_some() || paired.is_some() || !matches!(key, "random" | "off")) {
        return Err("Unknown wheel result".into());
    }
    if paired.is_some_and(|k| k == key || mvs_mutators::get(k).is_none() || DROPS.contains(&k) && DROPS.contains(&key))
    {
        return Err("Invalid wheel pair".into());
    }
    prepare(w)?;
    if key == "off" {
        state_mut(w).manual = true;
        w.events.retain(|e| !matches!(e, Event::WheelNext { .. } | Event::WheelChange { .. }));
        if !state(w).stopped || w.wheel.as_ref().is_some_and(|st| st.current >= 0) {
            wheel::change_to(w, None);
            state_mut(w).stopped = true;
        }
        return Ok(());
    }
    let index = if key == "random" {
        usize::try_from(wheel::draw(w, -1)).map_err(|_| "No more compatible results")?
    } else {
        playable(w, key)?
    };
    let slot = i32::try_from(index).map_err(|_| "Invalid wheel slot")?;
    let also = if let Some(second) = paired {
        Some(playable(w, second)?)
    } else if key == "random" && w.setup.wheel.as_ref().is_some_and(|s| s.two) {
        usize::try_from(wheel::draw(w, slot)).ok()
    } else {
        None
    };
    // A paused player can spin repeatedly before the next event flush.
    w.events.retain(|e| !matches!(e, Event::WheelNext { .. }));
    if next.is_some() {
        if state(w).stopped || w.wheel.as_ref().is_some_and(|s| s.from < 0) {
            restart_clock(w);
        }
        let st = w.wheel.as_mut().expect("prepared wheel");
        st.next = slot;
        st.also_next = also.map_or(-1, |i| i32::try_from(i).expect("a short pool"));
        w.events.push(Event::WheelNext { index: slot });
    } else {
        restart_clock(w);
        wheel::change_to_pair(w, Some(index), also);
        w.events.retain(|e| !matches!(e, Event::WheelChange { .. }));
        w.events.push(Event::WheelChange { index: slot });
    }
    state_mut(w).manual = true;
    state_mut(w).stopped = false;
    Ok(())
}

/// Pinned fighter classes enter the Lab copy's respawn list. Save the two pawn
/// overrides the original buffs leave behind, as the regular wheel does.
fn give(w: &mut World, cls: Name) {
    Arc::make_mut(&mut w.fixed).mutators.get_or_insert_default().fighter.insert(cls, -1);
    for f in super::fighters(w) {
        let fr = w.fighter(f);
        if fr.life.dead > 0.0 {
            continue;
        }
        if matches!(w.names.str(cls), "Mutator_LowGravity_C" | "Mutator_Boost_AdditionalAirSpecial_C") {
            let saved =
                wheel::WheelSaved { held: true, air: fr.air.air_special_max_set, gravity: fr.moves.gravity_override };
            state_mut(w).saved.push((cls, f, saved));
        }
        buffs::spawn_buff(w, f, cls, 0.0, Some(0), Some(f), true, None);
    }
}

fn take(w: &mut World, cls: Name) {
    if let Some(m) = Arc::make_mut(&mut w.fixed).mutators.as_mut() {
        m.fighter.shift_remove(&cls);
    }
    for f in super::fighters(w) {
        let refund = wheel::sudden_death_landed(w, f);
        buffs::remove_buff(w, f, Some(cls), None);
        // A bot added after the pin had the ordinary spawn defaults.
        let initial = wheel::WheelSaved { held: true, ..Default::default() };
        let saved = state(w).saved.iter().find(|(c, id, _)| *c == cls && *id == f).map_or(&initial, |s| &s.2).clone();
        wheel::tail(w, f, cls, &saved, refund);
    }
    state_mut(w).saved.retain(|(c, _, _)| *c != cls);
}

fn class(w: &World, key: &str) -> Option<Name> {
    let cls = w.data.mutators.map.get(key)?;
    if cls.is_empty() || w.data.mutators.world.contains(cls) {
        return None;
    }
    w.names.get(cls)
}

fn pin(w: &mut World, key: &'static str) -> Result<(), String> {
    let i = playable(w, key)?;
    let list = if DROPS.contains(&key) {
        Some(wheel::items_list(w, i).filter(|v| !v.is_empty()).ok_or("No items loaded")?)
    } else {
        None
    };
    // Finish the old window before promoting its effect to permanent. No upcoming
    // roll may reuse a newly claimed spawner, surface or fighter buff.
    let exclusive = |group: &[&str]| group.contains(&key) && group.iter().any(|k| current(w, k));
    let queued = w.wheel.as_ref().map(|s| (s.next, s.also_next));
    if current(w, key) || exclusive(&DROPS) || exclusive(&WATER) {
        wheel::change_to(w, None);
    }
    state_mut(w).held.push(key);
    Arc::make_mut(&mut w.setup).mutators.push(key.to_owned());
    if let Some((next, also)) = queued {
        let keep = |slot| usize::try_from(slot).is_ok_and(|idx| wheel::runnable(w, idx));
        let next = if keep(next) { next } else { -1 };
        let also = if next >= 0 && keep(also) { also } else { -1 };
        if let Some(st) = &mut w.wheel {
            st.next = next;
            st.also_next = also;
        }
    }
    if let Some(list) = list {
        wheel::start_items(w, &list);
    } else if key == SHRINK {
        wheel::start_shrink(w);
    } else if let Some(cls) = class(w, key) {
        give(w, cls);
    }
    Ok(())
}

/// Silly rolls one class for every fighter. Use a Lab pin for that class so extra bots
/// participate, alongside the selector's usual item spawner and final-point rule.
fn pin_silly(w: &mut World, saved: Option<&str>) -> Result<(), String> {
    if let Some(reason) = conflict(w, SILLY) {
        return Err(reason.into());
    }
    let cls = mutators::lab_selector_class(w, saved).ok_or("Unknown Silly mutator")?;
    if keys().any(|key| current(w, key) && (DROPS.contains(&key) || class(w, key) == Some(cls))) {
        wheel::change_to(w, None);
    }
    let prior = w.world_mutators.get_or_insert_default().buffs.len();
    state_mut(w).silly = Some((cls, prior));
    state_mut(w).held.push(SILLY);
    Arc::make_mut(&mut w.setup).mutators.push(SILLY.to_owned());
    mutators::begin_selector_world(w);
    if !w.fixed.mutators.as_ref().is_some_and(|m| m.fighter.contains_key(&cls)) {
        give(w, cls);
    }

    // A queued effect may now be held by the selector.
    let st = w.wheel.as_mut().expect("prepared wheel");
    st.next = -1;
    st.also_next = -1;
    w.events.retain(|e| !matches!(e, Event::WheelNext { .. }));
    Ok(())
}

fn unpin(w: &mut World, key: &str) {
    if DROPS.contains(&key) {
        wheel::stop_items(w);
    } else if key == SHRINK {
        wheel::stop_shrink(w);
    } else if let Some(cls) = class(w, key)
        && state(w).silly.is_none_or(|(chosen, _)| cls != chosen)
    {
        take(w, cls);
    }
    if key == SILLY
        && let Some((cls, prior)) = state_mut(w).silly.take()
    {
        if let Some(handler) = &mut w.world_mutators {
            handler.buffs.truncate(prior);
            if handler.buffs.is_empty() {
                w.world_mutators = None;
            }
        }
        // An independent pin of the same class must survive the selector.
        if !w.setup.mutators.iter().any(|k| class(w, k) == Some(cls)) {
            take(w, cls);
        }
    }
    state_mut(w).held.retain(|&k| k != key);
    Arc::make_mut(&mut w.setup).mutators.retain(|k| k != key);
}

/// Immediate one-shot events and body/control swaps own the wheel's current slot.
/// All other compatible pins stack independently and survive the next change.
pub fn set(w: &mut World, key: &str, on: bool) -> Result<(), String> {
    let saved = key.strip_prefix(SILLY).and_then(|k| k.strip_prefix('#'));
    let key = if on && saved.is_some() { SILLY } else { key };
    if key != "all" && key != SILLY && mvs_mutators::get(key).is_none() {
        return Err("Unknown mutator".into());
    }
    prepare(w)?;
    if on && w.setup.mutators.iter().any(|k| k == key) {
        return Ok(());
    }
    if !on && (key == SILLY || key == "all") && state(w).silly.is_some() {
        unpin(w, SILLY);
    }
    if key == SILLY {
        return if on { pin_silly(w, saved) } else { Ok(()) };
    }
    if WheelEvent::of_key(key).is_some() {
        if on {
            if !current(w, key) {
                spin(w, key)?;
            }
            if let Some(st) = &mut w.wheel {
                st.next = -1;
                st.also_next = -1;
            }
            state_mut(w).manual = true;
            state_mut(w).stopped = true;
        } else if current(w, key) {
            spin(w, "off")?;
        }
        return Ok(());
    }
    if !on && key == "all" && state(w).stopped && w.wheel.as_ref().is_some_and(|s| s.current >= 0) {
        spin(w, "off")?;
    }
    let mut refresh = false;
    for m in mvs_mutators::ALL {
        if (key != "all" && key != m.key) || WheelEvent::of_key(m.key).is_some() {
            continue;
        }
        let held = state(w).held.contains(&m.key);
        if !held && !on && key != "all" {
            if current(w, key) {
                spin(w, "off")?;
            } else if active(w, key) {
                return Err("Set by the original Lab rules".into());
            }
        }
        if held == on {
            continue;
        }
        if on {
            if let Err(reason) = pin(w, m.key) {
                if key != "all" {
                    return Err(reason);
                }
                continue;
            }
        } else {
            unpin(w, m.key);
        }
        refresh |= m.wheel_only && !DROPS.contains(&m.key);
    }
    // Combat and risk rules allocate their counters by original Lab player slot.
    // Rebuild once for a whole batch, after every fighter buff has landed.
    if refresh {
        wheel::wheel_reset(w);
    }
    if key == "all" && on {
        super::notice(w, format!("{} compatible mutators pinned", state(w).held.len()));
    }
    Ok(())
}

// A regular wheel closes the move ledger every window. A pinned Trick Shot can run
// forever. Keep a rolling tail so even a long rewind buffer has bounded copies.
fn trim(m: &mut crate::world::wheel_risk::Moves, attack: i32) {
    if m.casts.is_empty() {
        return;
    }
    let distance = attack.saturating_sub(m.first_cast);
    if distance < 0 {
        m.casts.clear();
    } else if distance > 2048 {
        let Some(drop) = usize::try_from(distance - 1024).ok().filter(|&count| count < m.casts.len()) else {
            m.casts.clear();
            return;
        };
        m.casts.drain(..drop);
        m.first_cast = attack - 1024;
    }
}

pub(super) fn before(w: &mut World) {
    if let Some(s) = &mut w.sandbox {
        s.mutators.saved.retain(|(_, f, _)| s.fighters.contains_key(f));
    }
    // A held Hot Potato does not expire. Keep its portrait meter full.
    if state(w).stopped && w.wheel.as_ref().is_some_and(|st| st.potato >= 0) {
        restart_clock(w);
    }
    if let Some(st) = &mut w.wheel {
        for (&f, player) in w.players.iter().zip(&mut st.risk.players) {
            if let Some(fr) = w.fighters.get(f) {
                trim(&mut player.moves, fr.decay.attack_count);
            }
        }
    }
}

pub(super) fn after(_w: &mut World) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::wheel_risk::Moves;

    #[test]
    fn a_long_running_pin_keeps_recent_attack_ids_and_drops_old_lives() {
        let mut moves = Moves { first_cast: 5, casts: vec![0; 2050], ..Moves::default() };
        moves.casts[2048] = 4;
        trim(&mut moves, 2054);
        assert_eq!(moves.first_cast, 1030);
        assert_eq!(moves.casts.len(), 1025);
        assert_eq!(moves.casts[1023], 4);
        trim(&mut moves, 0);
        assert!(moves.casts.is_empty());
    }
}
