//! Extra Sandbox fighters. Players keep their ordinary slots, inputs and Lab settings.
//! A summoned bot has a separate controller, owns its attacks and keeps its identity on respawn.

use super::{BATCH_LIMIT, Behavior, Facing, Formation, MAX_TARGETS, Side, Spawn, SpawnKind, Target};
use crate::ai::bt::{BtBot, LAB_BOTS};
use crate::ai::expert::EXPERT_LEVEL;
use crate::combat::{buffs, holds, perks};
use crate::fighter::{FighterId, anim, match_side};
use crate::input::{InputState, NO_INPUT, canon_input};
use crate::names::Name;
use crate::rng::Rng;
use crate::world::pawns::{self, FirstTicks, PawnCtl, PawnSpawn};
use crate::world::{World, blast, mutators, reset, spawning, wheel};
use crate::{Real, math, real};
use indexmap::IndexMap;
use std::sync::Arc;

/// An Expert retains its own look-ahead worlds. Never nest two such controllers in a crowd.
pub const MAX_EXPERTS: usize = 1;
/// Keep retired owners until Reset. Timers, hit lists and reflected actors may still refer to
/// them. An endless bot respawns as itself and spends no additional entries.
pub const MAX_LIFETIMES: usize = 256;
/// Summons and free bots have separate budgets. Even together they leave room in the
/// shared actor ID range for a Lab already in progress.
pub const MAX_MINIONS: usize = 32;
pub const MAX_SUMMONS: usize = 256;

#[derive(Clone, Debug)]
struct Extra {
    number: u32,
    start: [Real; 2],
    facing: Real,
    behavior: Behavior,
    endless: bool,
    replacements: usize,
    waiting: bool,
    last_eruption: Option<i32>,
    next: Option<InputState>,
    last: InputState,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    bots: IndexMap<FighterId, Extra>,
    players: IndexMap<FighterId, Behavior>,
    planning: bool,
    // Actor IDs also key hit sets, independently of the fighter arena's generation.
    ids: Vec<i32>,
    summons: Vec<i32>,
}

impl State {
    pub(crate) fn reserved(&self, id: i32) -> bool {
        self.ids.contains(&id) || self.summons.contains(&id)
    }

    pub(crate) fn summoned(&mut self, id: i32) {
        self.summons.push(id);
    }

    fn expert_slots(&self) -> usize {
        MAX_EXPERTS.saturating_sub(self.bots.values().filter(|b| b.behavior == Behavior::Expert).count())
    }
}

/// One Expert decision replays many candidate futures. A projectile storm would repeat the
/// whole pair scan for each candidate. Keep the bot's normal tree active without forecasting
/// until the scene clears. Use only deterministic counters so a drill still replays exactly.
pub fn busy(w: &World) -> bool {
    w.sandbox.as_ref().is_some_and(|s| {
        w.players.len() + s.crowd.bots.len() > 4
            || w.fighters.len() > 24
            || w.actors.projectiles.len() + w.actors.items.len() + w.actors.actors.len() > 12
            || s.fighters.values().any(|v| v.shots > 4)
            || s.stream.is_some()
    })
}

/// Called before constructing a minion. Its owner can still decline cleanly here.
pub(crate) fn minion_room(w: &mut World) -> bool {
    let Some(s) = &w.sandbox else { return true };
    if s.crowd.summons.len() >= MAX_SUMMONS {
        super::notice(w, "Reset Lab Tools to free retired summons");
        return false;
    }
    let live = w.pawns.iter().flatten().filter(|&&m| w.fighter(m).life.is_minion).count();
    if live >= MAX_MINIONS {
        super::notice(w, format!("All {MAX_MINIONS} summon slots are in use"));
        return false;
    }
    true
}

fn extra(w: &World, f: FighterId) -> Option<&Extra> {
    w.sandbox.as_ref()?.crowd.bots.get(&f)
}

fn extra_mut(w: &mut World, f: FighterId) -> Option<&mut Extra> {
    w.sandbox.as_mut()?.crowd.bots.get_mut(&f)
}

/// Geysers track extra bots by identity. Removing a bot can change every later slot during a burst.
pub(crate) fn first_geyser_launch(w: &mut World, f: FighterId, eruption: i32) -> bool {
    extra_mut(w, f).is_some_and(|b| b.last_eruption.replace(eruption) != Some(eruption))
}

/// In creation order, including a bot waiting for its next life.
pub fn extras(w: &World) -> Vec<FighterId> {
    w.sandbox.as_ref().map(|s| s.crowd.bots.keys().copied().collect()).unwrap_or_default()
}

pub fn generation(w: &World, f: FighterId) -> Option<u32> {
    extra(w, f).map(|b| b.number)
}

/// Extra fighters have no stage slot. Their initial placement is also their respawn point.
pub(super) fn start(w: &World, f: FighterId) -> Option<([Real; 2], Real)> {
    let b = extra(w, f)?;
    Some((b.start, b.facing))
}

/// Export a literal single bot even when the original request picked a random group.
pub fn describe(w: &World, f: FighterId) -> Option<Spawn> {
    let b = extra(w, f)?;
    let fr = w.fighter(f);
    let facing = if b.waiting { b.facing } else { fr.body.facing_dir };
    Some(Spawn {
        kind: SpawnKind::Bot(w.names.str(fr.base_ch).to_owned()),
        side: Side::Team(fr.team.team),
        position: Some(if b.waiting { b.start } else { [fr.body.x, fr.body.y] }),
        behavior: b.behavior,
        damage: if b.waiting { fr.stats.starting_damage } else { fr.stats.damage },
        size: super::settings(w, f).size,
        endless: b.endless,
        replacements: b.replacements,
        facing: if facing < 0.0 { Facing::Left } else { Facing::Right },
        ..Spawn::default()
    })
}

/// The prepared roster. A data-only minion has no fighter controller. Package fighters need
/// their own player slot for script binding and may still enter through the Lab lineup.
pub fn roster(w: &World) -> Vec<String> {
    w.registry
        .chars
        .names()
        .filter(|&key| key != crate::chars::velma::police::POLICE_DATA && !mvs_data::is_package_key(key))
        .filter(|&key| {
            w.data.chars.contains_key(key) && w.names.get(key).is_some_and(|k| w.fixed.samplers.contains_key(&k))
        })
        .map(str::to_owned)
        .collect()
}

fn axis(x: Real, lo: Real, hi: Real) -> Real {
    let inset = math::min(80.0, math::max(0.0, (hi - lo) * 0.1));
    math::max(lo + inset, math::min(x, hi - inset))
}

/// Shared by fighter, item and projectile batches. Scatter consumes no match RNG, so a
/// frozen preview and the confirmed placement can ask for individual points in any order.
pub fn position(w: &World, request: &Spawn, owner: FighterId, index: usize) -> [Real; 2] {
    let body = &w.fighter(owner).body;
    let [x, y] = request.position.unwrap_or_else(|| {
        if request.formation == Formation::Above {
            [body.x, body.y + 600.0]
        } else {
            [body.x + body.facing_dir * 420.0, body.y + 100.0]
        }
    });
    let count = real(u32::try_from(request.count).unwrap_or(u32::MAX));
    let i = u32::try_from(index).unwrap_or(u32::MAX);
    let half = (count - 1.0) * 0.5;
    let offset = real(i) - half;
    let step = request.spacing;
    let (dx, dy) = match request.formation {
        Formation::Line | Formation::Above => (offset * step, 0.0),
        Formation::Arc if half > 0.0 => {
            let t = offset / half;
            (offset * step, (1.0 - t * t) * step * count * 0.25)
        }
        Formation::Arc | Formation::Stack => (0.0, 0.0),
        Formation::Scatter => {
            let mut rng = Rng::new(w.flow.tick.wrapping_mul(31_337).wrapping_add(i.cast_signed()));
            let radius = math::min(half + 1.0, 5.0) * step;
            ((rng.next() * 2.0 - 1.0) * radius, rng.next() * radius)
        }
    };
    let bounds = w.stage.blast;
    [axis(x + dx, bounds.left, bounds.right), axis(y + dy, bounds.bottom, bounds.top)]
}

fn team(w: &World, side: Side, offset: usize) -> i32 {
    let mine = w.fighter(super::me(w).unwrap_or(w.players[0])).team.team;
    match side {
        Side::Ally => mine,
        Side::Enemy => w.players.iter().map(|&f| w.fighter(f).team.team).find(|&t| t != mine).unwrap_or(if mine == 0 {
            1
        } else {
            0
        }),
        Side::Team(t) => t,
        Side::FreeForAll => {
            // Keep the first four team numbers for the starting lineup when possible.
            // A full crowd can use any unclaimed ones, including in a one-player Lab.
            let mut used = [false; MAX_TARGETS];
            for f in super::fighters(w) {
                if let Ok(i) = usize::try_from(w.fighter(f).team.team)
                    && let Some(slot) = used.get_mut(i)
                {
                    *slot = true;
                }
            }
            (4..MAX_TARGETS)
                .chain(0..4)
                .filter(|&i| !used[i])
                .nth(offset)
                .and_then(|i| i32::try_from(i).ok())
                .expect("one team available per free fighter slot")
        }
    }
}

/// One controller owns each bot. Recorded clips and possession supply an override for a single
/// step, leaving its former controller in place for when it is released.
pub fn drive(w: &mut World, f: FighterId, input: InputState) -> bool {
    let Some(b) = extra_mut(w, f) else { return false };
    b.next = Some(canon_input(&input));
    true
}

pub fn input(w: &World, f: FighterId) -> Option<InputState> {
    extra(w, f).map(|b| b.last)
}

/// Repeated pressure aimed specifically at the local player, even among many opponents.
pub fn chase(w: &World, f: FighterId) -> InputState {
    let me = &w.fighter(f).body;
    let p = &w.fighter(super::me(w).unwrap_or(w.players[0])).body;
    let (dx, dy) = (p.x - me.x, p.y - me.y);
    let near = dx.abs() < 290.0 && dy.abs() < 325.0;
    let press = w.flow.tick % 8 == 0;
    InputState {
        x: if near && dy.abs() > 150.0 { 0.0 } else { math::sign(dx) },
        y: if near && dy.abs() > 150.0 { math::sign(dy) } else { 0.0 },
        jump: press && !near && dy > 180.0,
        attack: press && near,
        ..NO_INPUT
    }
}

/// Copy the pilot after possession and Body Swap redirect the input device.
fn pilot_input(w: &World, inputs: &[InputState]) -> InputState {
    let Some(f) = super::me(w) else { return NO_INPUT };
    if let Some(b) = extra(w, f) {
        return b.next.unwrap_or(NO_INPUT);
    }
    let Some(slot) = w.players.iter().position(|&id| id == f) else { return NO_INPUT };
    inputs.get(crate::world::wheel_events::input_slot(w, slot)).copied().unwrap_or(NO_INPUT)
}

pub(crate) fn read_driver(w: &mut World, f: FighterId, inputs: &[InputState]) -> Option<InputState> {
    let b = extra(w, f)?;
    // A scratch world simulating candidate plans has its own driver.
    let PawnCtl::Bot(ctl) = w.pawn_ctl.ctl.get(&f)? else { return None };
    let next = if b.waiting {
        NO_INPUT
    } else if let Some(i) = b.next {
        i
    } else {
        match b.behavior {
            Behavior::Copy => pilot_input(w, inputs),
            Behavior::AttackPlayer => chase(w, f),
            Behavior::Idle | Behavior::Recorded => NO_INPUT,
            _ => ctl.last,
        }
    };
    let next = canon_input(&next);
    extra_mut(w, f)?.last = next;
    Some(next)
}

pub(crate) fn skip_ai(w: &World, f: FighterId) -> bool {
    extra(w, f).is_some_and(|b| {
        b.next.is_some()
            || b.waiting
            || matches!(b.behavior, Behavior::Copy | Behavior::Recorded | Behavior::Idle | Behavior::AttackPlayer)
    })
}

/// Ordinary slots and spawned pawns share controller setup. Their input routes differ.
pub fn controller(w: &mut World, f: FighterId, behavior: Behavior) -> BtBot {
    let seed = w.rng.s.wrapping_add(w.fighter(f).id.wrapping_mul(104_729));
    let trees = w.bot_trees.get_or_insert_with(|| Arc::new(w.data.bot_trees.clone()));
    let mut bot = match behavior {
        Behavior::Expert => BtBot::match_bot(seed, trees, EXPERT_LEVEL),
        Behavior::Fight => BtBot::match_bot(seed, trees, 2),
        behavior => {
            let entry = match behavior {
                Behavior::Recover => 0,
                Behavior::Jump => 6,
                Behavior::Dodge => 7,
                _ => 5,
            };
            BtBot::lab_bot(seed, trees, &LAB_BOTS[entry])
        }
    };
    let clock = &w.fighter(f).clock;
    bot.ticks = 1;
    bot.now = clock.time;
    bot.fighter_born = clock.creation_time;
    bot
}

/// Every planned input comes from the Expert or a stand-in. Never retain real controllers
/// in a scratch copy. Cloning another Expert each tick would also copy its pending job.
pub(crate) fn plan_inputs(w: &mut World, src: &World) {
    let Some(s) = &mut w.sandbox else { return };
    s.crowd.planning = true;
    let dst = &mut w.pawn_ctl;
    dst.new_pawns.clone_from(&src.pawn_ctl.new_pawns);
    dst.ctl.clear();
    for (&f, ctl) in &src.pawn_ctl.ctl {
        let c = if s.crowd.bots.contains_key(&f) { PawnCtl::Fed(NO_INPUT) } else { ctl.clone() };
        dst.ctl.insert(f, c);
    }
}

fn install(w: &mut World, f: FighterId, behavior: Behavior) {
    // A replacement may enter a look-ahead world mid-step, after the stand-ins gave inputs.
    let controller = if w.sandbox.as_ref().is_some_and(|s| s.crowd.planning) {
        PawnCtl::Fed(NO_INPUT)
    } else {
        let bot = controller(w, f, behavior);
        PawnCtl::Bot(Box::new(pawns::bot_ctl(bot, None, None)))
    };
    if let Some(prev) = w.pawn_ctl.ctl.get_mut(&f) {
        *prev = controller;
    } else {
        pawns::possess(w, f, controller);
    }
}

pub(super) const GUEST_CONTROL: &str = "Guests keep their controls";

/// The app owns Lab slot drivers. An explicit Sandbox override travels with history.
/// Preserve a bot's saved behavior across Body Swap but never export one for a guest seat.
pub fn player_behavior(w: &World, f: FighterId) -> Option<Behavior> {
    if super::guest(w, f) {
        return None;
    }
    w.sandbox.as_ref()?.crowd.players.get(&f).copied()
}

pub fn behavior(w: &mut World, f: FighterId, behavior: Behavior) -> Result<(), String> {
    if super::guest_controlled(w, f) {
        return Err(GUEST_CONTROL.into());
    }
    if w.players.contains(&f) {
        let s = w.sandbox.as_mut().ok_or("Lab Tools are off")?;
        s.crowd.players.insert(f, behavior);
        return Ok(());
    }
    let Some(b) = extra(w, f) else { return Err("Select a spawned bot".into()) };
    if behavior == b.behavior {
        return Ok(());
    }
    if behavior == Behavior::Expert && w.sandbox.as_ref().is_some_and(|s| s.crowd.expert_slots() == 0) {
        return Err("One spawned Expert at a time".into());
    }
    let b = extra_mut(w, f).expect("checked bot");
    b.behavior = behavior;
    b.last = NO_INPUT;
    install(w, f, behavior);
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum SpawnBlock {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("Select a fighter to spawn from")]
    NoTarget,
    #[error("All {MAX_TARGETS} fighter slots are in use")]
    Full,
    #[error("One spawned Expert at a time")]
    Expert,
    #[error("Reset Lab Tools to free retired bots")]
    Retired,
}

/// Let the editor explain a blocked placement without constructing a whole preview.
pub fn placement_count(w: &World, r: &Spawn) -> Result<usize, SpawnBlock> {
    validate(w, r).map(|(_, count)| count)
}

fn validate(w: &World, r: &Spawn) -> Result<(FighterId, usize), SpawnBlock> {
    let c = &w.sandbox.as_ref().ok_or(SpawnBlock::Invalid("Lab Tools are off"))?.crowd;
    if w.players.is_empty() || w.setup.rules.is_some() || w.mode.is_some() {
        return Err(SpawnBlock::Invalid("Open the offline Lab to add bots"));
    }
    if !(1..=BATCH_LIMIT).contains(&r.count)
        || r.replacements > 9999
        || !matches!(r.kind, SpawnKind::Bot(_))
        || !(0.1..=10.0).contains(&r.size)
        || !(0.0..=9999.0).contains(&r.damage)
        || !(0.0..=1000.0).contains(&r.spacing)
        || r.position.is_some_and(|p| p.iter().any(|v| !v.is_finite() || v.abs() > 100_000.0))
        || matches!(r.side, Side::Team(t) if !super::valid_team(t))
    {
        return Err(SpawnBlock::Invalid("Invalid bot settings"));
    }
    let owner = super::targets(w, r.owner).first().copied().ok_or(SpawnBlock::NoTarget)?;
    let mut count = r.count.min(MAX_TARGETS.saturating_sub(w.players.len() + c.bots.len()));
    if count == 0 {
        return Err(SpawnBlock::Full);
    }
    if r.behavior == Behavior::Expert {
        count = count.min(c.expert_slots());
        if count == 0 {
            return Err(SpawnBlock::Expert);
        }
    }
    count = count.min(MAX_LIFETIMES.saturating_sub(c.ids.len()));
    if count == 0 {
        return Err(SpawnBlock::Retired);
    }
    Ok((owner, count))
}

pub(super) fn available(w: &World, r: &Spawn, owner: FighterId) -> Result<(), String> {
    choices(w, r, owner).map(drop)
}

fn choices(w: &World, r: &Spawn, owner: FighterId) -> Result<Vec<Name>, String> {
    let SpawnKind::Bot(key) = &r.kind else { return Err("Choose a bot".into()) };
    let wanted = match key.as_str() {
        "" | "copy" => w.names.str(w.fighter(owner).base_ch),
        key => key,
    };
    if mvs_data::is_package_key(wanted) {
        return Err("This fighter needs a starting Lab slot".into());
    }
    let pool: Vec<_> = roster(w)
        .iter()
        .filter(|k| wanted == "random" || k.as_str() == wanted)
        .filter_map(|k| w.names.get(k))
        .collect();
    if pool.is_empty() {
        return Err("Fighter is not prepared for this Lab".into());
    }
    Ok(pool)
}

/// Size the box buffers before the first overlap. A direct, headless Lab can already have
/// all the characters loaded but still have scratch space sized for its two starters.
pub(super) fn prepare_boxes(w: &mut World) -> Result<(), String> {
    let stride = w.data.chars.values().map(|c| c.boxes.stride).max().unwrap_or_default();
    let stride = usize::try_from(stride).map_err(|_| "Invalid fighter collision data")?;
    for buf in [&mut w.scratch.buf, &mut w.scratch.vbuf, &mut w.scratch.obuf] {
        buf.resize(buf.len().max(stride), 0.0);
    }
    Ok(())
}

fn layout(w: &World, request: &Spawn, owner: FighterId, count: usize) -> Vec<[Real; 2]> {
    let batch = Spawn { count, ..request.clone() };
    (0..count).map(|i| position(w, &batch, owner, i)).collect()
}

/// Return only the positions a batch can actually fill, without changing its random stream.
pub fn preview(w: &World, r: &Spawn) -> Vec<[Real; 2]> {
    if matches!(r.kind, SpawnKind::Bot(_)) {
        let Ok((owner, count)) = validate(w, r) else { return Vec::new() };
        return layout(w, r, owner, count);
    }
    let Some(owner) = super::targets(w, r.owner).first().copied() else { return Vec::new() };
    layout(w, r, owner, r.count.min(BATCH_LIMIT))
}

pub fn facing_left(w: &World, r: &Spawn, owner: FighterId, x: Real) -> bool {
    match r.facing {
        Facing::Toward => x >= w.fighter(owner).body.x,
        Facing::Away => x < w.fighter(owner).body.x,
        Facing::Left => true,
        Facing::Right => false,
    }
}

fn spawn_size(w: &World, team: i32, requested: Real) -> Real {
    if requested != 1.0 {
        return requested;
    }
    let mine = w.fighter(super::me(w).expect("Lab player")).team.team;
    let s = w.sandbox.as_ref().expect("active Sandbox");
    for &(target, setting) in s.groups.iter().rev() {
        if let super::Setting::Size(size) = setting
            && match target {
                Target::All | Target::Bots => true,
                Target::Team(t) => team == t,
                Target::Enemies => team != mine,
                Target::Allies => team == mine,
                _ => false,
            }
        {
            return size;
        }
    }
    1.0
}

pub fn spawn(w: &mut World, request: &Spawn) -> Result<(), String> {
    let (owner, count) = validate(w, request).map_err(|why| why.to_string())?;
    let mut choices = choices(w, request, owner)?;
    prepare_boxes(w)?;
    let points = layout(w, request, owner, count);
    if points.iter().flatten().any(|v| !v.is_finite()) {
        return Err("Choose a point inside the arena".into());
    }
    if !super::build::blocks(w).is_empty() {
        // Check the whole formation before drawing characters or spending bot slots.
        // A random group draws only from characters that fit all its spawn points.
        for (i, &[x, y]) in points.iter().enumerate() {
            let team = team(w, request.side, i);
            let scale = spawn_size(w, team, request.size);
            choices.retain(|&key| {
                let def = &crate::fighter::common::char_data(w, key).def;
                !super::build::spawn_blocked(
                    w,
                    x,
                    y,
                    math::narrow(def.cap_radius) * scale,
                    math::narrow(def.cap_half) * scale,
                )
            });
            if choices.is_empty() {
                return Err("Move the spawn clear of the blocks".into());
            }
        }
    }
    for [x, y] in points {
        let index = if choices.len() == 1 { 0 } else { crate::modes::crowd::pick(w, choices.len()) };
        let facing_left = facing_left(w, request, owner, x);
        let team = team(w, request.side, 0);
        let spawn = PawnSpawn { character: choices[index], x, y, facing_left, at: FirstTicks::Leftover };
        let f = pawns::spawn_extra(w, spawn, team, request.damage);
        let id = w.fighter(f).id;
        let state = &mut w.sandbox.as_mut().expect("active Sandbox").crowd;
        state.ids.push(id);
        state.bots.insert(
            f,
            Extra {
                number: u32::try_from(state.ids.len()).expect("bounded bot count"),
                start: [x, y],
                facing: if facing_left { -1.0 } else { 1.0 },
                behavior: request.behavior,
                endless: request.endless,
                replacements: request.replacements,
                waiting: false,
                last_eruption: None,
                next: None,
                last: NO_INPUT,
            },
        );
        install(w, f, request.behavior);
        reset::passive_buffs(w, f, &[f]);
        perks::add_perks(w, f, true);
        mutators::apply_mutators_to_fighter(w, f);
        wheel::wheel_fighter_spawned(w, f);
        super::new_fighter(w, f);
        if request.size != 1.0 {
            let s = w.sandbox.as_mut().expect("active Sandbox");
            s.fighters.entry(f).or_default().size = request.size;
        }
        super::physics::sync(w, f);
    }
    if count < request.count {
        super::notice(w, format!("Spawned {count} of {} bots", request.count));
    }
    Ok(())
}

fn can_remove(w: &World, f: FighterId) -> bool {
    !w.players.contains(&f) && extra(w, f).is_some()
}

/// A group can include original Lab bots. Only fighters added by Lab Tools are removable.
pub fn removable(w: &World, target: Target) -> Vec<FighterId> {
    let mut ids = super::targets(w, target);
    ids.retain(|&f| can_remove(w, f));
    ids
}

/// End both sides of a grab. Use the fighter's own death and item release paths. Reflected
/// shots and held items can outlive a fighter's list of objects, so the Sandbox also clears
/// its shot sources before releasing the pawn.
pub fn remove(w: &mut World, f: FighterId) -> Result<(), String> {
    if !can_remove(w, f) {
        return Err("Only extra bots can be removed".into());
    }
    // Capture summons before ending effects or releasing the owner can destroy them.
    let minions: Vec<_> = w
        .pawns
        .iter()
        .flatten()
        .copied()
        .filter(|&m| !w.players.contains(&m) && w.fighter(m).life.minion_creator == Some(f))
        .collect();
    for &id in std::iter::once(&f).chain(&minions) {
        if w.fighter(id).life.dead == 0.0 {
            blast::release_target_references(w, id);
        }
    }
    super::forget(w, f);
    if w.pawns.as_ref().is_some_and(|ps| ps.contains(&f)) {
        holds::end_hold_buff(w, f);
        holds::holder_interrupted(w, f);
        if w.fighter(f).life.dead == 0.0 {
            buffs::defeat_buffs(w, f);
            anim::stop_anim_montage(w, f);
            blast::defeat_releases(w, f);
        }
        super::shots::remove_owner(w, f);
        // The owner's death handlers can already have removed a summon.
        for m in minions {
            if w.pawns.as_ref().is_some_and(|ps| ps.contains(&m)) {
                holds::end_hold_buff(w, m);
                holds::holder_interrupted(w, m);
                super::shots::remove_owner(w, m);
                spawning::destroy_all_spawned(w, m);
                // An end callback may already have removed the summoned pawn.
                if w.pawns.as_ref().is_some_and(|ps| ps.contains(&m)) {
                    pawns::destroy_minion(w, m);
                }
            }
        }
        crate::modes::crowd::despawn(w, f);
    }
    if let Some(s) = &mut w.sandbox {
        s.crowd.bots.shift_remove(&f);
    }
    Ok(())
}

pub fn clear(w: &mut World) {
    for f in extras(w) {
        let _ = remove(w, f);
    }
}

/// A continuing bot, as with a Lab player, keeps its pawn across lives. Reset before its
/// death timer runs out. The normal respawn pass only visits the original players and its
/// stage starts are indexed by player slot.
fn respawn(w: &mut World, f: FighterId) {
    let b = extra_mut(w, f).expect("a waiting bot");
    b.waiting = false;
    if !b.endless {
        b.replacements = b.replacements.saturating_sub(1);
    }
    b.last = NO_INPUT;
    let [x, y] = b.start;
    let facing = b.facing;
    let id = w.fighter(f).id;
    let tick = w.flow.tick;
    let fr = w.fighter_mut(f);
    fr.life.dead = 0.0;
    fr.vis.invisible = false;
    fr.vis.on_camera = true;
    fr.team.joined = tick;
    fr.events.push(crate::Event::Respawn { fighter: id });
    match_side::spawn(w, f, x, y, facing);
    match_side::reset_for_respawn(w, f);
    reset::passive_buffs(w, f, &[f]);
    mutators::world_mutators_fighter_reset(w, f);
    mutators::apply_mutators_to_fighter(w, f);
    wheel::wheel_fighter_spawned(w, f);
    let inside = blast::blast_overlaps(w, f);
    let fr = w.fighter_mut(f);
    fr.life.blast_in = inside;
    fr.life.blast_listed = false;
    spawning::destroy_with_instigator(w, f);
    mutators::world_mutators_respawned(w, f);
    super::physics::sync(w, f);
    if let Some(PawnCtl::Bot(c)) = w.pawn_ctl.ctl.get_mut(&f) {
        c.bot.respawned();
        c.last = NO_INPUT;
    }
}

pub(super) fn before(w: &mut World) {
    for f in extras(w) {
        if !w.pawns.as_ref().is_some_and(|ps| ps.contains(&f)) {
            let _ = remove(w, f);
        } else if extra(w, f).is_some_and(|b| b.waiting) && w.fighter(f).life.dead <= 1.0 {
            respawn(w, f);
        }
    }
}

pub(super) fn after(w: &mut World) {
    for f in extras(w) {
        let dead = w.fighter(f).life.dead > 0.0;
        let Some(b) = extra_mut(w, f) else { continue };
        let overridden = b.next.take().is_some();
        let defeat = dead && !b.waiting;
        let replace = b.endless || b.replacements > 0;
        b.waiting |= dead;
        if overridden && let Some(PawnCtl::Bot(c)) = w.pawn_ctl.ctl.get_mut(&f) {
            c.last = NO_INPUT;
        }
        if defeat && !replace {
            let _ = remove(w, f);
        }
    }
}

#[test]
fn removing_a_bot_releases_targets_and_rescues_before_the_next_tick() {
    use crate::actors::ActorRef;
    use crate::chars::{morty, stripe};
    use crate::setup::{MatchPlayer, MatchSetup};

    let path = mvs_store::dev_store_dir();
    let Ok(store) = mvs_store::Store::open(&path) else {
        eprintln!("no store at {}: skipped", path.display());
        return;
    };
    let cast = [stripe::KEY, morty::KEY];
    let data = mvs_data::GameData::load(&store, &cast, "trainingroomsmall").unwrap();
    let players =
        cast.into_iter().map(|key| MatchPlayer { character: Some(key.into()), ..Default::default() }).collect();
    let mut w = World::new(data.into(), 7, &MatchSetup { players, ..Default::default() }).unwrap();
    super::enable(&mut w);
    let (player, ally) = (w.players[0], w.players[1]);
    let request = Spawn { kind: SpawnKind::Bot(morty::KEY.into()), ..Spawn::default() };
    for target_minion in [false, true] {
        spawn(&mut w, &request).unwrap();
        let owner = extras(&w)[0];
        let target = if target_minion {
            let summon = pawns::MinionSpawn {
                character: w.fighter(owner).base_ch,
                owner,
                x: 500.0,
                y: 800.0,
                facing: -1.0,
                tree: None,
                at: FirstTicks::Leftover,
            };
            pawns::spawn_minion(&mut w, summon)
        } else {
            owner
        };
        stripe::gun::tracker_hit_enemy(&mut w, player, target);
        assert_eq!(stripe::gun::find_target(&mut w, player), Some(ActorRef::Fighter(target)));
        let rescue = crate::name!("Buff_OnExitedArenaTeleportToAlly_C");
        buffs::spawn_buff(&mut w, ally, rescue, 4.0, Some(1), Some(owner), false, None).unwrap();
        assert_eq!(crate::fighter::rescue_by(&w, ally), w.fighter(owner).id);
        w.events.clear();

        remove(&mut w, owner).unwrap();
        assert!(stripe::gun::find_target(&mut w, player).is_none());
        assert_eq!(crate::fighter::rescue_by(&w, ally), -1);
        assert!(!w.events.iter().any(|e| matches!(e, crate::Event::Ko { .. })));
    }
}
