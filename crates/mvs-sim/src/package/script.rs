//! Rollback state for an optional package program. Only the match's immutable
//! binding is shared. VM instances never enter this structure.
use crate::{
    State, World,
    actors::ActorRef,
    chars::CharState,
    combat::HitPacket,
    fighter::FighterId,
    state::{StateHash, StateHasher},
};
use mvs_script::{Budget, Event, Program};
pub(crate) mod attribution;
pub(crate) mod bodies;
mod borrow;
pub(super) use borrow::Borrowed;
pub use borrow::{borrowed_details, presented_montage};
pub(crate) mod clocks;
pub use clocks::view as clock;
pub mod history;
pub(crate) mod portals;
pub use portals::view as portal;
mod forms;
mod full;
pub(super) mod marks;
mod retire;
mod signals;
pub(crate) use signals::{key, move_event, queue};
pub(crate) mod helpers;
pub(crate) mod links;
pub mod time;
pub use forms::{Display, display};
use forms::{Form, Meter, transform};
pub(crate) use forms::{advance, air_control, gravity, hurt, jump, revert, scale, speed};
use std::sync::Arc;

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub abi: u32,
    pub words: u32,
    pub reset: String,
    /// Full simulations bind their installed attack rows. Short form order
    /// has already been resolved by the author loader before this point.
    #[serde(default)]
    moves: Vec<String>,
    #[serde(default)]
    forms: Vec<Form>,
    #[serde(default)]
    meter: Option<Meter>,
}

#[derive(Clone, Debug)]
pub(super) struct Binding {
    pub(super) timelines: Vec<time::Track>,
    templates: Vec<helpers::Definition>,
    summoners: bool,
    forms: Vec<Form>,
    meter: Option<Meter>,
    pub(super) program: Arc<dyn Program>,
    pub(super) borrowed: Vec<Borrowed>,
    stock: bool,
    pub(super) words: usize,
    pub(super) moves: Vec<Option<Move>>,
    pub(super) names: Vec<String>,
}

#[derive(Clone, Debug)]
pub(super) struct Move {
    pub air: bool,
    pub script_only: bool,
    pub row: mvs_data::fighter::AttackEntry,
}

#[derive(Debug, State)]
struct Instance {
    #[state(skip)]
    binding: Arc<Binding>,
    borrowed_as: Option<borrow::Alias>,
    timeline: Option<time::Active>,
    stop: Option<time::Stop>,
    generation: u32,
    clock: Option<clocks::Active>,
    history: history::History,
    portal: portals::Pair,
    bodies: [bodies::Slot; 2],
    helpers: Vec<helpers::Slot>,
    marks: Vec<marks::Mark>,
    link: Option<links::Active>,
    swapped: Option<FighterId>,
    seed: i32,
    form: u32,
    left: u16,
    duration: u16,
    words: Vec<i32>,
    disabled: bool,
    strikes: Vec<u32>,
    tick: u32,
    fuel: u32,
    queries: u32,
    commands: u32,
    pending: signals::Pending,
    diagnostics: Diagnostics,
}

// Save what the inspector saw with the frame. The text and call count
// never affect gameplay and must not enter the desync hash.
#[derive(Clone, Debug, Default)]
struct Diagnostics {
    calls: u32,
    notice: Option<String>,
    notice_tick: u32,
}

impl StateHash for Diagnostics {
    fn hash_state(&self, _: &mut StateHasher) {}
}

impl Binding {
    fn budget(&self) -> Budget {
        // Both sides pay for contact, outcome and damage, including a
        // defender with no helpers or actor decisions. Leave room for 32 contacts each way.
        if self.summoners { Budget { fuel: 393216, queries: 2048, commands: 256 } } else { Budget::default() }
    }
}

impl Instance {
    fn new(binding: Arc<Binding>) -> Self {
        let b = binding.budget();
        Self {
            clock: None,
            history: Default::default(),
            portal: Default::default(),
            bodies: Default::default(),
            marks: Vec::new(),
            helpers: if binding.templates.is_empty() {
                vec![]
            } else {
                vec![helpers::Slot::default(); super::LIVE_ACTORS]
            },
            link: None,
            borrowed_as: None,
            timeline: None,
            stop: None,
            generation: 0,
            swapped: None,
            seed: 1,
            form: 0,
            left: 0,
            duration: 0,
            words: vec![0; binding.words],
            binding,
            disabled: false,
            strikes: Vec::with_capacity(3),
            tick: 0,
            fuel: b.fuel,
            queries: b.queries,
            commands: b.commands,
            pending: Default::default(),
            diagnostics: Diagnostics::default(),
        }
    }
}

/// Keep the old 16 values available to data rules and the trace adapter.
/// The optional pointer fits inside the existing character union.
#[derive(Debug, Default)]
pub struct Values {
    slots: [i32; 16],
    instance: Option<Box<Instance>>,
    pub(super) mix: Option<Box<crate::fighter::anim::SlotMix>>,
    pub(super) alternate: bool,
    /// None without a rescue perk, otherwise whether this stock's save was spent.
    pub(super) rescue: Option<bool>,
    pub(super) decisions: Option<Box<super::full::decisions::Context>>,
    pub(super) capture: Option<Box<super::full::capture::CarryState>>,
    pub(super) empower: Option<Box<super::full::empower::Context>>,
    pub(super) travel: Option<Box<super::full::travel::Windows>>,
    retire_actors: bool,
    pub(super) overlay: Option<Box<crate::fighter::anim::SlotBlend>>,
}
#[cfg(feature = "package-parity")]
impl Values {
    pub fn companion_pose(
        &self,
    ) -> (Option<&crate::fighter::anim::SlotMix>, Option<&crate::fighter::anim::SlotBlend>, bool) {
        (self.mix.as_deref(), self.overlay.as_deref(), self.alternate)
    }
}
impl Clone for Values {
    fn clone(&self) -> Self {
        Self {
            slots: self.slots,
            instance: self.instance.clone(),
            mix: self.mix.clone(),
            overlay: self.overlay.clone(),
            decisions: self.decisions.clone(),
            capture: self.capture.clone(),
            empower: self.empower.clone(),
            travel: self.travel.clone(),
            retire_actors: self.retire_actors,
            alternate: self.alternate,
            rescue: self.rescue,
        }
    }
    fn clone_from(&mut self, src: &Self) {
        self.slots = src.slots;
        self.instance.clone_from(&src.instance);
        self.mix.clone_from(&src.mix);
        self.overlay.clone_from(&src.overlay);
        self.decisions.clone_from(&src.decisions);
        self.capture.clone_from(&src.capture);
        self.empower.clone_from(&src.empower);
        self.travel.clone_from(&src.travel);
        self.retire_actors = src.retire_actors;
        self.alternate = src.alternate;
        self.rescue = src.rescue;
    }
}
impl StateHash for Values {
    fn hash_state(&self, h: &mut StateHasher) {
        self.slots.hash_state(h);
        if let Some(s) = &self.instance {
            s.hash_state(h);
        }
        // Leave the original data-only and script-only state streams intact.
        if let Some(m) = &self.mix {
            m.hash_state(h);
        }
        if let Some(overlay) = &self.overlay {
            overlay.hash_state(h);
        }
        if let Some(empower) = &self.empower {
            empower.hash_state(h);
        }
        if let Some(decisions) = &self.decisions {
            decisions.hash_state(h);
            self.retire_actors.hash_state(h);
        }
        if let Some(travel) = &self.travel {
            travel.hash_state(h);
        }
        if self.rescue.is_some() {
            self.rescue.hash_state(h);
        }
        if let Some(capture) = &self.capture {
            capture.hash_state(h);
        }
        if self.alternate {
            self.alternate.hash_state(h);
        }
    }
}
impl std::ops::Deref for Values {
    type Target = [i32; 16];
    fn deref(&self) -> &Self::Target {
        &self.slots
    }
}
impl std::ops::DerefMut for Values {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.slots
    }
}

fn summons(d: &super::Definition) -> bool {
    // The higher contact allowance applies to both sides of the match.
    // A marker-only guest has no extra bodies or shots to make contact.
    d.1.as_ref().is_some_and(|b| !b.templates.is_empty())
        || d.0.fighter.actors.iter().flatten().any(|(key, _)| crate::actors::classes::scripted_role(key).is_some())
}

pub(super) fn bind(w: &mut World, defs: &[super::Definition], seed: i32) {
    let summoners =
        defs.iter().any(|d| summons(d) && w.players.iter().any(|&id| w.names.str(w.fighter(id).ch) == d.0.key));
    for (slot, f) in w.players.clone().into_iter().enumerate() {
        let key = w.names.str(w.fighter(f).ch);
        let Some(binding) = defs.iter().find(|d| d.0.key == key).and_then(|d| d.1.clone()) else { continue };
        let cs = &mut w.fighter_mut(f).cs;
        if !matches!(cs, CharState::Package(_)) {
            *cs = CharState::Package(Values::default());
        }
        let CharState::Package(values) = cs else { unreachable!() };
        let mut binding = binding;
        if summoners {
            Arc::make_mut(&mut binding).summoners = true;
        }
        let mut s = Instance::new(binding);
        // Separate starting points without consuming the match RNG.
        s.seed = seed.wrapping_add(i32::try_from(slot + 1).expect("player slot").wrapping_mul(-1640531527)) | 1;
        values.instance = Some(Box::new(s));
    }
}

pub(super) fn reset(cs: &mut CharState, stock: bool) {
    if let CharState::Package(v) = cs
        && let Some(s) = v.instance.as_mut()
    {
        if let Some(decisions) = &mut v.decisions {
            decisions.clear_pending();
        }
        if !stock {
            v.retire_actors = false;
            let seed = s.seed;
            **s = Instance::new(s.binding.clone());
            s.seed = seed;
        } else {
            s.borrowed_as = None;
            if s.binding.stock {
                s.words.fill(0);
            }
        }
    }
}

pub struct Reading<'a> {
    pub words: &'a [i32],
    pub disabled: bool,
    pub strikes: u32,
    pub fuel: u32,
    pub calls: u32,
    pub notice: Option<&'a str>,
    pub notice_tick: u32,
}

fn tick(w: &World) -> u32 {
    w.flow.tick.unsigned_abs()
}

fn instance(w: &World, f: FighterId) -> Option<&Instance> {
    let CharState::Package(v) = &w.fighter(f).cs else { return None };
    v.instance.as_deref()
}

pub(super) fn word(w: &World, f: FighterId, i: usize) -> i32 {
    instance(w, f).and_then(|s| s.words.get(i)).copied().unwrap_or_default()
}

pub(crate) fn scripted(w: &World, f: FighterId) -> bool {
    instance(w, f).is_some()
}

pub(in crate::package) fn disabled(w: &World, f: FighterId) -> bool {
    let Some(owner) = w.fighters.get(f) else { return true };
    matches!(&owner.cs, CharState::Package(v) if v.instance.as_ref().is_some_and(|s| s.disabled))
}

/// The displayed snapshot can select a body even without a HUD meter.
pub fn active_form(w: &World, f: FighterId) -> u32 {
    instance(w, f).map_or(0, |s| s.form)
}

impl Config {
    pub fn form_count(&self) -> usize {
        self.forms.len()
    }
}

pub fn inspect(w: &World, f: FighterId) -> Option<Reading<'_>> {
    let s = instance(w, f)?;
    let now = tick(w);
    let strikes = s.strikes.iter().filter(|&&t| now.saturating_sub(t) < 60).count();
    Some(Reading {
        words: &s.words,
        disabled: s.disabled,
        strikes: u32::try_from(strikes).expect("three strikes"),
        fuel: if now == s.tick { s.binding.budget().fuel - s.fuel } else { 0 },
        calls: s.diagnostics.calls,
        notice: s.diagnostics.notice.as_deref(),
        notice_tick: s.diagnostics.notice_tick,
    })
}

use crate::{
    fighter::{self, control},
    input::{AttackBtn, Btn},
};
use mvs_script::{Commands, Fault, Phase};

impl super::Definition {
    pub fn with_script(mut self, config: Config, bytes: &[u8]) -> Result<Self, String> {
        let simulation = super::has_simulation(&self.0);
        if self.1.is_some() || self.2.is_some() || (!simulation && !self.0.fighter.montages.is_empty()) {
            return Err("bind script once before moves".into());
        }
        if !simulation && !config.moves.is_empty() {
            return Err("script.moves needs installed simulation attack rows".into());
        }
        if config.abi != 1 {
            return Err(format!("script.abi {} expected 1", config.abi));
        }
        if config.words > 1024 {
            return Err(format!("script.words {} exceeds 4 KiB", config.words));
        }
        let stock = match config.reset.as_str() {
            "stock" => true,
            "match" => false,
            other => return Err(format!("script.reset {other:?} expected stock or match")),
        };
        let def = &self.0.def;
        for (i, form) in config.forms.iter().enumerate() {
            form.validate([
                def.jump_velocity,
                def.max_jump_height,
                def.max_double_jump_height,
                def.max_wall_jump_height,
            ])
            .map_err(|why| format!("script.forms[{i}].{why}"))?;
            // Apply the same numeric bounds as a base movement profile.
            let size = f64::from(form.scale) * def.cap_half;
            let valid_walk = [def.max_walk, def.max_walk_crouched]
                .into_iter()
                .all(|v| (0.0..=65535.).contains(&(v * f64::from(form.speed))));
            if !(def.cap_half..=65535.).contains(&size) || !valid_walk {
                return Err(format!(
                    "script.forms[{i}] needs scale >= 1 and scaled half height and walk speeds in 0..65535"
                ));
            }
        }
        if config.meter.is_some_and(|m| m.word >= config.words || m.max <= 0) {
            return Err("script.meter needs an allocated word and positive max".into());
        }
        let moves = full::moves(&self.0, &config.moves)?;
        let program = mvs_script::compile(bytes)?;
        self.1 = Some(Arc::new(Binding {
            timelines: vec![],
            templates: vec![],
            summoners: false,
            forms: config.forms,
            meter: config.meter,
            program,
            stock,
            words: config.words as usize,
            moves,
            borrowed: Vec::new(),
            names: config.moves,
        }));
        Ok(self)
    }
}

fn state(w: &mut World, f: FighterId) -> &mut Instance {
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { unreachable!() };
    v.instance.as_deref_mut().expect("script owner")
}

// Advance public effects together before any controller can read them.
// A mark created this tick starts counting down on the next one.
pub(crate) fn advance_marks(w: &mut World) {
    for i in 0..w.players.len() {
        let f = w.players[i];
        let Some(s) = instance(w, f) else { continue };
        if s.disabled {
            retire::advance(w, f);
        } else if !s.marks.is_empty() {
            marks::tick(w, f);
        }
    }
}

pub(crate) fn before_control(w: &mut World, f: FighterId) {
    if w.scratch.closed || w.fighter(f).life.dead > 0. {
        return;
    }
    if instance(w, f).is_none() {
        if w.fighter(f).life.is_minion {
            bodies::start(w, f);
        }
        return;
    }
    if instance(w, f).is_some_and(|s| !s.disabled && s.binding.program.needs_history()) {
        history::record(w, f);
    }
    let mut pressed = 0;
    for (i, key) in [Btn::Attack, Btn::Special, Btn::Jump, Btn::Dodge, Btn::Item].into_iter().enumerate() {
        if control::pressed(w, f, key) {
            pressed |= 1 << i;
        }
    }
    let fi = w.fighter(f);
    let input = &fi.controls.inp;
    let held = u32::from(input.attack)
        | (u32::from(input.special) << 1)
        | (u32::from(input.jump) << 2)
        | (u32::from(input.dodge) << 3);
    let active = fi.montages.montage.as_ref().and_then(|m| signals::index(w, f, m.montage.name)).unwrap_or(-1);
    let s = instance(w, f).expect("script");
    let mut frame = -1.;
    let mut section = -1;
    let mut cast = -1;
    if active >= 0
        && let Some(m) = &fi.montages.montage
    {
        cast = m.montage.uid.cast_signed();
        frame = crate::math::narrow(m.pos * 60.);
        if let Some(md) = fighter::anim::montages::instance_data(&w.data, w, f, m.montage.uid) {
            let i = m.section_index_at(md, crate::math::dbl::max(m.pos, 0.));
            if i < md.sections.len() {
                section = i32::try_from(i).expect("bounded sections");
            }
        }
    }
    let phase = Phase::BeforeControl {
        frame,
        section,
        cast,
        form: i32::try_from(s.form).expect("form"),
        seed: s.seed,
        link: links::kind(w, f),
        touching: links::touching(w, f),
        pressed,
        held,
        axes: [input.x, input.y],
        air: fighter::in_air(w, f),
        active,
    };
    dispatch(w, f, phase, None, None);
}

// Resolve before contact edits, counters, ownership changes or stock cleanup.
// Never guess the source from the current move when a delayed shot lands.
pub(crate) fn event(
    w: &World,
    owner: Option<FighterId>,
    vic: FighterId,
    actor: Option<ActorRef>,
    p: &HitPacket,
) -> Event {
    let mut e = Event {
        owner: owner.map_or(-1, |f| w.fighter(f).id),
        victim: w.fighter(vic).id,
        owner_stock: owner.map_or(-1, |f| w.fighter(f).stats.kos),
        victim_stock: w.fighter(vic).stats.kos,
        creator: -1,
        kind: 0,
        action: -1,
        index: -1,
        cast: -1,
        projectile: -1,
        generation: -1,
        resolution: 0,
    };
    if let Some(ActorRef::Projectile(id)) = actor {
        e.kind = 2;
        if let Some(shot) = w.actors.projectiles.get(id) {
            e.projectile = shot.seq;
            if let Some(src) = attribution::origin(&shot.ext) {
                if src.generation != -1 {
                    e.kind = 3;
                }
                e.creator = src.creator;
                e.action = src.action;
                e.index = src.index;
                e.cast = src.cast;
                e.generation = src.generation;
            }
        }
    } else if actor.is_none()
        && let Some(f) = owner
        && matches!(w.fighter(f).cs, CharState::Package(_))
        && !super::has_simulation(w.char_data(f))
        && let Some(n) = p.from
        && let Some(nt) = crate::combat::hits::notify_of(w, f, n)
        && let Some((action, index)) = super::actors::origin(&nt.p)
    {
        e.kind = 1;
        e.creator = e.owner;
        e.action = if action == -1 { signals::index(w, f, n.montage).unwrap_or(-1) } else { action };
        e.index = index;
        if let Some(m) = &w.fighter(f).montages.montage
            && m.montage.name == n.montage
        {
            e.cast = m.montage.uid.cast_signed();
        }
    }
    e
}

// Record the actual combat decisions, independent of the legacy damage result.
pub(crate) fn resolved(mut event: Event, armor: i32, blocked: bool, absorbed: bool, launch: bool) -> Event {
    use mvs_script::resolution;
    event.resolution = resolution::RESOLVED | armor;
    if blocked {
        event.resolution |= resolution::BLOCKED;
    }
    if absorbed {
        event.resolution |= resolution::TEMP_ABSORBED;
    }
    if launch {
        event.resolution |= resolution::LAUNCH;
    }
    event
}

pub(crate) fn blocked(event: Event) -> Event {
    resolved(event, 0, true, false, false)
}

pub(super) fn given(w: &mut World, f: FighterId, damage: f32, event: Event) {
    dispatch(w, f, Phase::HitGiven { damage }, None, Some(event));
}

pub(super) fn taken(w: &mut World, f: FighterId, damage: f32, event: Event) {
    dispatch(w, f, Phase::HitTaken { damage }, None, Some(event));
}

// Outcome callbacks can update private state or impulse the owner. No command in this
// phase can create another contact or invoke the other script recursively.
pub(crate) fn outcome(w: &mut World, owner: Option<FighterId>, vic: FighterId, result: i32, event: Event) {
    if let Some(f) = owner.filter(|&o| o != vic) {
        dispatch(w, f, Phase::Outcome { defending: false, result }, None, Some(event));
    }
    dispatch(w, vic, Phase::Outcome { defending: true, result }, None, Some(event));
    // A player's summoned body is another combat participant even in a duel.
    // Keep attribution on that body. Its controller observes as a teammate.
    if let Some(att) = owner
        && (w.players.len() > 2 || bodies::authored(w, att) || bodies::authored(w, vic))
    {
        observe_teams(w, att, vic, result, event);
    }
}

// Deliver in combat order, then player order. Only private words can be
// changed by observers. No lifecycle queue, polling or new snapshot state.
fn observe_teams(w: &mut World, att: FighterId, vic: FighterId, result: i32, event: Event) {
    let attack = w.fighter(att).team.team;
    let defense = w.fighter(vic).team.team;
    if attack == defense {
        return;
    }
    for i in 0..w.players.len() {
        let f = w.players[i];
        if f == att || f == vic || instance(w, f).is_none() || w.fighter(f).life.dead > 0. {
            continue;
        }
        let team = w.fighter(f).team.team;
        if team == attack || team == defense {
            let phase = Phase::TeamOutcome { defending: team == defense, result, tick: tick(w) };
            dispatch(w, f, phase, None, Some(event));
        }
    }
}

/// Both parties read the original packet. Apply independent edits in
/// order, with defense last. An intercept replaces native damage only
/// after the move or ownership change has succeeded.
pub(crate) fn contact<'a>(
    w: &mut World,
    owner: Option<FighterId>,
    vic: FighterId,
    actor: Option<ActorRef>,
    p: &'a HitPacket,
    event: Event,
) -> Option<std::borrow::Cow<'a, HitPacket>> {
    let mut packet = std::borrow::Cow::Borrowed(p);
    if owner == Some(vic) || (instance(w, vic).is_none() && owner.and_then(|f| instance(w, f)).is_none()) {
        return Some(packet);
    }
    for (defending, slot) in [(false, owner), (true, Some(vic))] {
        let Some(f) = slot else { continue };
        if w.fighter(f).life.dead > 0. {
            continue;
        }
        let phase = Phase::Contact {
            defending,
            projectile: matches!(actor, Some(ActorRef::Projectile(_))),
            damage: p.damage.unwrap_or(0.),
        };
        let cmd = dispatch(w, f, phase, actor, Some(event));
        if cmd.counter || cmd.reflect {
            let event = resolved(event, 0, false, false, false);
            outcome(w, owner, vic, if cmd.reflect { 3 } else { 2 }, event);
            return None;
        }
        if let Some(amount) = cmd.damage {
            packet.to_mut().damage = Some(amount);
        }
        if let Some(pierce) = cmd.pierce {
            packet.to_mut().armor_pierce = Some(pierce);
        }
    }
    Some(packet)
}

fn dispatch(w: &mut World, f: FighterId, phase: Phase, actor: Option<ActorRef>, event: Option<Event>) -> Commands {
    transaction(w, f, phase, actor, event, None)
}

/// The caller resolves the accepted choice against the actor's current state.
pub(in crate::package) fn actor_decision(
    w: &mut World,
    f: FighterId,
    phase: Phase,
    snapshot: [i32; 32],
    allowed: u32,
) -> Option<u32> {
    transaction(w, f, phase, None, None, Some((&snapshot, allowed))).act
}

// Check native programs as well as Wasm guests before any orders or words commit.
fn check_choice(cmd: Commands, allowed: Option<u32>) -> Result<Commands, Fault> {
    if let Some(count) = allowed {
        if cmd.act.is_some_and(|i| i >= count) {
            return Err(Fault::Invalid("invalid actor action"));
        }
        if cmd != (Commands { act: cmd.act, ..Default::default() }) {
            return Err(Fault::Invalid("actor command phase"));
        }
    } else if cmd.act.is_some() {
        return Err(Fault::Invalid("actor command phase"));
    }
    Ok(cmd)
}

fn transaction(
    w: &mut World,
    f: FighterId,
    phase: Phase,
    actor: Option<ActorRef>,
    event: Option<Event>,
    decision: Option<(&[i32; 32], u32)>,
) -> Commands {
    if matches!(phase, Phase::Actor { .. }) != decision.is_some() {
        return Commands::default();
    }
    let Some(s) = instance(w, f) else { return Commands::default() };
    if s.disabled || !s.binding.program.listens(phase) {
        return Commands::default();
    }
    let now = tick(w);
    if s.strikes.last() == Some(&now) {
        return Commands::default();
    }
    let mut budget = if s.tick == now {
        Budget { fuel: s.fuel, queries: s.queries, commands: s.commands }
    } else {
        s.binding.budget()
    };
    let before = budget;
    let Ok(owner) = u32::try_from(crate::world::pawns::slot_of(w, f)) else { return Commands::default() };
    let mut staged = [0i32; 1024];
    let words = &mut staged[..s.words.len()];
    words.copy_from_slice(&s.words);
    let binding = s.binding.clone();
    let mut slots = if matches!(phase, Phase::BeforeControl { .. }) { helpers::views(w, s) } else { Vec::new() };
    // The opposing participant can be farther away than the nearest enemy.
    let mut view = signals::view(w, f, phase, event);
    view.actor = decision.map(|(snapshot, _)| *snapshot);
    view.clock = clocks::view(w, f);
    if binding.program.reads_history() {
        view.history = history::samples(w, f);
    }
    view.portal = portals::view(w, f);
    if binding.program.reads_bodies() {
        signals::body_views(w, f, &mut view);
    }
    if binding.program.reads_marks() {
        view.marks = marks::views(w, f);
    }
    let result = binding
        .program
        .with_view(owner, phase, words, &mut budget, &mut slots, (event, view))
        .and_then(|cmd| check_choice(cmd, decision.map(|(_, count)| count)));
    let s = state(w, f);
    s.tick = now;
    s.diagnostics.calls = s.diagnostics.calls.saturating_add(1);
    s.fuel = budget.fuel;
    s.queries = budget.queries;
    s.commands = budget.commands;
    s.strikes.retain(|&t| now.saturating_sub(t) < 60);
    let label = match phase {
        Phase::Actor { .. } => "on_actor",
        Phase::Signal { .. } => "on_signal",
        Phase::BeforeControl { .. } => "before_control",
        Phase::HitGiven { .. } => "hit_given",
        Phase::HitTaken { .. } => "hit_taken",
        Phase::Contact { defending: true, .. } => "defend",
        Phase::Contact { .. } => "attack",
        Phase::Outcome { .. } => "outcome",
        Phase::TeamOutcome { .. } => "team_outcome",
    };
    // A public order takes the same transactional start path and uses
    // the local fallback as its guest-visible move and presentation.
    let result = result.map(|mut cmd| {
        if let Some(order) = cmd.borrow {
            cmd.start = Some(order.fallback);
        }
        cmd
    });
    let cmd_index = result.as_ref().ok().and_then(|cmd| cmd.start);
    let mut accepted = Commands::default();
    let issue = match result {
        Ok(cmd) => match apply(w, f, &binding, cmd, words, actor, &slots) {
            Ok(()) => {
                if cmd.clock.is_some() {
                    clocks::commit(w, f, &cmd);
                }
                if cmd.portal.is_some() {
                    portals::commit(w, f, &cmd);
                }
                if cmd.bodies.iter().any(Option::is_some) {
                    bodies::commit(w, f, &cmd);
                }
                helpers::commit(w, f, &slots);
                if let Some(order) = cmd.mark {
                    marks::commit(w, f, order);
                }
                if cmd.rewind.is_some() {
                    history::finish(w, f);
                }
                accepted = cmd;
                if cmd.start.is_some()
                    || cmd.transform.is_some()
                    || cmd.link.is_some()
                    || cmd.rewind.is_some()
                    || cmd.clock.is_some()
                {
                    state(w, f).diagnostics.notice = None;
                }
                None
            }
            Err(Refusal::Busy(reason)) => Some(reason),
            Err(Refusal::Invalid) => {
                state(w, f).disabled = true;
                Some(if cmd.transform.is_some() {
                    "invalid form index, script disabled"
                } else {
                    "invalid move index, script disabled"
                })
            }
        },
        Err(Fault::Overrun) => {
            let s = state(w, f);
            if s.strikes.last() != Some(&now) {
                s.strikes.push(now);
            }
            s.disabled = s.strikes.len() >= 3;
            Some(if s.disabled { "three overruns, script disabled" } else { "overrun, call dropped" })
        }
        Err(e) => {
            if e == Fault::Unavailable {
                w.script_failed.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            state(w, f).disabled = true;
            Some(match e {
                Fault::Trap => "guest trap",
                Fault::Invalid(reason) => reason,
                Fault::Unavailable => "runtime unavailable",
                Fault::Overrun => unreachable!(),
            })
        }
    };
    if instance(w, f).is_some_and(|s| s.disabled) {
        state(w, f).pending = Default::default();
        retire::queue(w, f);
        time::clear(w, f);
        clocks::disable(w, f);
        history::clear(w, f);
        portals::clear(w, f);
        bodies::clear(w, f);
        helpers::disable(w, f);
        marks::clear(w, f);
        links::interrupt(w, f);
        revert(w, f);
        let kind = w.fighter(f).ch;
        if w.fighter(f).armor.armor_packs.iter().any(|pack| pack.kind == kind) {
            crate::combat::defense::remove_armor(w, f, kind);
        }
    }
    if instance(w, f).is_some_and(|s| s.disabled)
        && let Some(m) = &w.fighter(f).montages.montage
        && binding
            .moves
            .iter()
            .flatten()
            .chain(binding.borrowed.iter().map(|b| &b.entry))
            .any(|entry| entry.script_only && entry.row.attack_montage == w.names.str(m.montage.name))
    {
        fighter::anim::stop_montage(w, f, Some(0.), None);
    }
    let issue = diagnostic(issue, cmd_index, &binding, before, budget);
    if let Some(reason) = &issue {
        let s = state(w, f);
        s.diagnostics.notice_tick = now;
        s.diagnostics.notice = Some(format!("{label}: {reason}"));
    }
    super::debug::note(w, f, || super::debug::Event::Script {
        phase: label.into(),
        fuel: before.fuel - budget.fuel,
        issue,
    });
    accepted
}

fn diagnostic(issue: Option<&str>, index: Option<u32>, binding: &Binding, a: Budget, b: Budget) -> Option<String> {
    let max = binding.budget();
    let mut text = issue.map(|reason| match index {
        Some(i) => {
            let name = binding
                .moves
                .get(i as usize)
                .and_then(Option::as_ref)
                .and_then(|entry| entry.row.attack_montage.rsplit('.').next())
                .unwrap_or("?");
            format!("start_move({i}) {name} {reason}, no change")
        }
        None => reason.to_owned(),
    });
    for (name, old, new, n) in [
        ("fuel", a.fuel, b.fuel, max.fuel),
        ("queries", a.queries, b.queries, max.queries),
        ("commands", a.commands, b.commands, max.commands),
    ] {
        if old > n / 2 && new <= n / 2 {
            let warning = text.get_or_insert_with(String::new);
            if !warning.is_empty() {
                warning.push_str(", ");
            }
            warning.push_str(&format!("{name} {}/{n}", n - new));
        }
    }
    text
}

enum Refusal {
    Busy(&'static str),
    Invalid,
}

fn validate_orders(w: &World, f: FighterId, cmd: &Commands, slots: &[mvs_script::Helper]) -> Result<(), Refusal> {
    if cmd.clock.is_some() {
        clocks::validate(w, f, cmd)?;
    }
    if cmd.portal.is_some() {
        portals::validate(w, f, cmd)?;
    }
    if cmd.bodies.iter().any(Option::is_some) {
        bodies::validate(w, f, cmd)?;
    }
    helpers::validate(w, f, slots)?;
    if let Some(order) = &cmd.mark {
        marks::validate(w, f, order, slots)?;
    }
    Ok(())
}

fn apply(
    w: &mut World,
    f: FighterId,
    binding: &Binding,
    cmd: Commands,
    words: &mut [i32],
    actor: Option<ActorRef>,
    slots: &[mvs_script::Helper],
) -> Result<(), Refusal> {
    validate_orders(w, f, &cmd, slots)?;
    if cmd.reflect
        && (cmd.start.is_some()
            || cmd.consume != 0
            || cmd.link.is_some()
            || cmd.timeline.is_some()
            || cmd.transform.is_some())
    {
        return Err(Refusal::Busy("reflection conflicts with another action"));
    }
    if let Some(order) = cmd.rewind {
        if cmd.link.is_some() || cmd.start.is_some() || cmd.transform.is_some() || cmd.timeline.is_some() || cmd.reflect
        {
            return Err(Refusal::Busy("rewind conflicts with another action"));
        }
        history::rewind(w, f, order)?;
    }
    if let Some(index) = cmd.timeline {
        if cmd.link.is_some() || cmd.start.is_some() || cmd.transform.is_some() {
            return Err(Refusal::Busy("timeline conflicts with another action"));
        }
        time::schedule(w, f, index)?;
    }
    if let Some(action) = cmd.link {
        links::apply(w, f, action, cmd.link_target)?;
    } else if (cmd.start.is_some() || cmd.transform.is_some()) && links::kind(w, f) != 0 {
        return Err(Refusal::Busy("release link first"));
    }
    if let Some((form, ticks)) = cmd.transform {
        transform(w, f, binding, form, ticks)?;
    }
    if cmd.reflect {
        let Some(target @ ActorRef::Projectile(id)) = actor else { return Err(Refusal::Busy("requires a projectile")) };
        let Some(pr) = w.actors.projectiles.get(id) else { return Err(Refusal::Busy("projectile expired")) };
        let dir = fighter::moves::V2 { x: pr.vx, y: -pr.vy };
        if pr.owner.is_none_or(|o| w.fighter(o).team.team == w.fighter(f).team.team) {
            return Err(Refusal::Busy("cannot reflect projectile"));
        }
        // A shot reflected back to its creator can synchronously call on_actor
        // on this same instance. Publish the new words first. Reflection can
        // refuse only before those callbacks, so the staging slice doubles as
        // the undo buffer without copying the world on every contact.
        state(w, f).words.swap_with_slice(words);
        if !crate::combat::reflect::reflect_projectile(w, f, target, dir, None) {
            state(w, f).words.swap_with_slice(words);
            return Err(Refusal::Busy("cannot reflect projectile"));
        }
    } else if let Some(i) = cmd.start {
        let Some(Some(local)) = binding.moves.get(i as usize) else { return Err(Refusal::Invalid) };
        let alias = cmd.borrow.and_then(|order| borrow::select(w, f, binding, order));
        let Move { air, row, .. } = alias.map_or(local, |a| &binding.borrowed[a.entry].entry);
        if *air != fighter::in_air(w, f) {
            return Err(Refusal::Busy(if *air { "requires air" } else { "requires ground" }));
        }
        // Dodge blend-out can outlast the evading flag. Full montages
        // have local navigation names and also include non-attack actions.
        // Only an active attack can be replaced by a scripted branch.
        let d = w.char_data(f);
        let simulation = super::has_simulation(d);
        let dodge = w.fighter(f).montages.montage.as_ref().is_some_and(|m| {
            let name = w.names.str(m.montage.name);
            if simulation { full::dodge(d, name) } else { super::dodge_clip(name).is_some() }
        });
        let attack = fighter::has_attack_inst(w, f) && !dodge;
        let branch = cmd.branch || (cmd.counter && attack);
        if fighter::mode(w, f) != fighter::tick::FrameMode::Normal
            || fighter::in_hitstun(w, f)
            || (simulation && (dodge || (branch && !fighter::is_attacking(w, f))))
            || (attack != branch)
            || !fighter::moves::attack_enabled(w, f)
        {
            return Err(Refusal::Busy("busy or stunned"));
        }
        // ForceAttack writes the branch buffer before it checks every condition.
        // Speculate only on a requested start. Discard its side effects on refusal.
        let mut candidate = w.clone();
        // Stopping the old montage can itself send an end marker. Both this
        // callback and the new attack's start see the proposed words.
        commit(&mut candidate, f, words, cmd.consume);
        if branch {
            fighter::anim::stop_montage(&mut candidate, f, Some(0.), None);
        }
        if alias.is_some() {
            state(&mut candidate, f).borrowed_as = alias;
        }
        if !control::force_attack(&mut candidate, f, row)
            || !candidate
                .fighter(f)
                .montages
                .montage
                .as_ref()
                .is_some_and(|s| candidate.names.str(s.montage.name) == row.attack_montage)
        {
            return Err(Refusal::Busy("move unavailable"));
        }
        // A start notify may have reflected or destroyed the helper or used the
        // last projectile reservation. Reject the entire speculative action.
        if cmd.portal.is_some()
            || cmd.clock.is_some()
            || cmd.bodies.iter().any(Option::is_some)
            || cmd.mark.is_some()
            || slots.iter().any(|h| h.order.is_some())
        {
            if instance(&candidate, f).is_none_or(|s| s.disabled) || candidate.fighter(f).life.dead != 0. {
                return Err(Refusal::Busy("owner unavailable after move start"));
            }
            validate_orders(&candidate, f, &cmd, slots)?;
        }
        *w = candidate;
    } else {
        commit(w, f, words, cmd.consume);
    }
    if let Some([x, y]) = cmd.impulse {
        let body = &mut w.fighter_mut(f).body;
        body.vx = crate::math::max(-65535., crate::math::min(65535., body.vx + x));
        body.vy = crate::math::max(-65535., crate::math::min(65535., body.vy + y));
    }
    if let Some((amount, ticks)) = cmd.armor {
        let pack =
            crate::combat::defense::ArmorPack { kind: w.fighter(f).ch, amount, dmg_res: 1., ..Default::default() };
        crate::combat::defense::add_timed_armor_pack(w, f, &pack, f32::from(ticks) / 60.);
    }
    Ok(())
}

fn commit(w: &mut World, f: FighterId, words: &[i32], mask: u32) {
    state(w, f).words.copy_from_slice(words);
    consume(&mut w.fighter_mut(f).controls, mask);
}

fn consume(c: &mut fighter::Controls, mask: u32) {
    // Consume an edge, not the held level. A held press cannot retrigger next tick.
    // A second binding can press an already held button through the ordered edges alone.
    if mask & 3 != 0
        && let Some(old) = c.inp.order
    {
        let mut order = crate::input::Order::default();
        for b in old.iter() {
            if (b == Btn::Attack && mask & 1 != 0) || (b == Btn::Special && mask & 2 != 0) {
                continue;
            }
            order.btns[usize::from(order.len)] = Some(b);
            order.len += 1;
        }
        for (button, bit) in [(AttackBtn::Attack, 1), (AttackBtn::Special, 2)] {
            if old.repressed(button) {
                if mask & bit == 0 {
                    order.repress(button);
                } else {
                    // The release still reaches the pawn even if the script took the following press.
                    c.inp.release(button);
                }
            }
        }
        c.inp.order = Some(order);
    }
    if mask & 1 != 0 {
        c.prev.attack = true;
    }
    if mask & 2 != 0 {
        c.prev.special = true;
    }
    if mask & 3 != 0
        && let Some(first) = c.inp.force_press
    {
        let (bit, other) = match first {
            AttackBtn::Attack => (1, AttackBtn::Special),
            AttackBtn::Special => (2, AttackBtn::Attack),
        };
        if mask & bit != 0 {
            // Only a surviving second press can supply a direction to the remaining handlers.
            c.inp.force_dir = c.inp.other_force_dir.filter(|_| mask & 3 != 3);
            c.inp.force_press = c.inp.force_dir.map(|_| other);
            c.inp.force = c.inp.force_dir.is_some() && c.inp.other_force;
        }
        c.inp.other_force_dir = None;
        c.inp.other_force = false;
    }
    if mask & 4 != 0 {
        c.prev.jump = true;
    }
    if mask & 8 != 0 {
        c.prev.dodge = true;
        c.inp.neutral_evade = false;
    }
    if mask & 16 != 0 {
        c.prev.item = true;
    }
}

#[cfg(all(test, feature = "package-parity"))]
mod atomic;

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_script::{Commands, Fault, Phase};

    #[test]
    fn consuming_one_attack_keeps_the_other_direction_and_both_releases() {
        use crate::input::Order;
        let mut order =
            Order { len: 2, btns: [Some(Btn::Special), Some(Btn::Attack), None, None, None], ..Order::default() };
        order.repress(AttackBtn::Attack);
        order.repress(AttackBtn::Special);
        for (mask, taken, kept, dir) in [
            (1, AttackBtn::Attack, AttackBtn::Special, (3, false)),
            (2, AttackBtn::Special, AttackBtn::Attack, (0, true)),
        ] {
            let mut c = fighter::Controls::default();
            c.inp.order = Some(order);
            c.inp.attack = true;
            c.inp.special = true;
            c.inp.set_press_dir(AttackBtn::Special, 3, false);
            c.inp.set_press_dir(AttackBtn::Attack, 0, true);
            consume(&mut c, mask);
            assert!(!c.inp.attack_press(taken));
            assert_eq!(c.inp.press_dir(kept), Some(dir));
            assert!(c.inp.released_last(taken));
            assert!(c.inp.order.unwrap().repressed(kept));
        }
    }

    #[derive(Debug)]
    struct Native;
    impl Program for Native {
        fn call(&self, _owner: u32, phase: Phase, words: &mut [i32], _: &mut Budget) -> Result<Commands, Fault> {
            match phase {
                Phase::HitGiven { damage: 8. } => return Err(Fault::Trap),
                Phase::HitGiven { damage: 9. } => return Err(Fault::Unavailable),
                _ => {}
            }
            words[17] += 1;
            Ok(Commands::default())
        }
    }
    fn native_world(program: Arc<dyn Program>) -> World {
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
        let mut def = crate::package::Definition::new("mod.test.native", Default::default()).unwrap();
        def.1 = Some(Arc::new(Binding {
            borrowed: Vec::new(),
            names: Vec::new(),
            timelines: vec![],
            templates: vec![],
            summoners: false,
            forms: vec![],
            meter: None,
            program,
            stock: true,
            words: 18,
            moves: vec![],
        }));
        let setup = crate::MatchSetup {
            players: vec![
                crate::setup::MatchPlayer { character: Some("mod.test.native".into()), ..Default::default() };
                2
            ],
            ..Default::default()
        };
        crate::package::lab_world(data, 7, &setup, &[def]).unwrap()
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn native_callback_uses_the_same_dispatch() {
        let mut w = native_world(Arc::new(Native));
        let (a, b) = (w.players[0], w.players[1]);
        let before = w.clone();
        given(&mut w, a, 5., Event::default());
        assert_eq!(inspect(&w, a).unwrap().words[17], 1);
        assert_eq!(inspect(&w, b).unwrap().words[17], 0);
        assert_ne!(crate::state::hash_of(&w), crate::state::hash_of(&before));
        w.clone_from(&before);
        assert_eq!(inspect(&w, a).unwrap().words[17], 0);
        given(&mut w, a, 8., Event::default());
        assert!(inspect(&w, a).unwrap().disabled && !w.script_failed());
        // A rollback brings the script back, but the match has to know.
        given(&mut w, b, 9., Event::default());
        assert!(inspect(&w, b).unwrap().disabled);
        w.clone_from(&before);
        assert!(!inspect(&w, b).unwrap().disabled && w.script_failed());
    }

    #[test]
    fn empty_decisions_do_not_raise_the_contact_budget() {
        let mut d = crate::package::Definition::new("mod.test.empty", Default::default()).unwrap();
        Arc::make_mut(&mut d.0).fighter.pawn.insert("@decisions".into(), mvs_data::Value::Obj(Default::default()));
        assert!(!summons(&d));
    }

    #[test]
    fn only_a_local_choice_is_allowed_in_actor_callbacks() {
        let cmd = Commands { act: Some(0), ..Default::default() };
        assert_eq!(check_choice(cmd, Some(1)), Ok(cmd));
        assert!(check_choice(cmd, Some(0)).is_err());
        assert!(check_choice(cmd, None).is_err());
        assert!(check_choice(Commands { consume: 1, ..cmd }, Some(1)).is_err());
        assert!(check_choice(Commands { start: Some(0), ..Default::default() }, Some(1)).is_err());
        assert_eq!(check_choice(Commands::default(), Some(0)), Ok(Commands::default()));
    }

    #[derive(Debug)]
    struct ActorGuest;
    impl Program for ActorGuest {
        fn listens(&self, phase: Phase) -> bool {
            matches!(phase, Phase::Actor { .. })
        }
        fn call(&self, _: u32, _: Phase, _: &mut [i32], _: &mut Budget) -> Result<Commands, Fault> {
            unreachable!()
        }
        fn with_view(
            &self,
            _: u32,
            _: Phase,
            words: &mut [i32],
            budget: &mut Budget,
            slots: &mut [mvs_script::Helper],
            (event, view): (Option<Event>, mvs_script::View),
        ) -> Result<Commands, Fault> {
            assert!(event.is_none() && slots.is_empty());
            budget.fuel -= 1;
            words[17] += 1;
            let act = u32::try_from(view.actor.unwrap()[31]).ok();
            Ok(Commands { act, ..Default::default() })
        }
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn actor_choices_share_fuel_and_commit_words_only_on_success() {
        let mut w = native_world(Arc::new(ActorGuest));
        let f = w.players[0];
        let phase = Phase::Actor { kind: 1, role: 2, slot: 3, generation: 4 };
        assert_eq!(actor_decision(&mut w, f, phase, [0; 32], 1), Some(0));
        assert_eq!(actor_decision(&mut w, f, phase, [-1; 32], 0), None);
        let before = w.clone();
        assert_eq!(actor_decision(&mut w, f, phase, [1; 32], 1), None);
        let s = instance(&w, f).unwrap();
        assert!(s.disabled);
        assert!(s.diagnostics.notice.as_deref().unwrap().starts_with("on_actor:"));
        assert_eq!(s.words[17], 2);
        assert_eq!(s.fuel, Budget::default().fuel - 3);
        w.clone_from(&before);
        assert_eq!(actor_decision(&mut w, f, phase, [1; 32], 2), Some(1));
        assert_eq!(instance(&w, f).unwrap().words[17], 3);
    }

    #[test]
    fn report_the_first_crossing_of_each_limit() {
        let binding = Binding {
            borrowed: Vec::new(),
            names: Vec::new(),
            timelines: vec![],
            templates: vec![],
            summoners: false,
            forms: vec![],
            meter: None,
            program: Arc::new(Native),
            stock: true,
            words: 18,
            moves: vec![],
        };
        let a = Budget::default();
        let b = Budget { fuel: 16_384, queries: 127, ..a };
        let c = Budget { fuel: 16_300, queries: 100, commands: 128 };
        assert_eq!(diagnostic(None, None, &binding, a, b).as_deref(), Some("fuel 16384/32768, queries 129/256"));
        assert_eq!(diagnostic(None, None, &binding, b, c).as_deref(), Some("commands 128/256"));
        assert_eq!(diagnostic(None, None, &binding, c, c), None);
    }

    #[test]
    fn only_the_owner_changes() {
        let binding = Arc::new(Binding {
            borrowed: Vec::new(),
            names: Vec::new(),
            timelines: vec![],
            templates: vec![],
            summoners: false,
            forms: vec![],
            meter: None,
            program: Arc::new(Native),
            stock: true,
            words: 18,
            moves: vec![],
        });
        let mut a = Instance::new(binding);
        let b = a.clone();
        a.diagnostics.calls = 4;
        a.diagnostics.notice = Some("old notice".into());
        assert_eq!(crate::state::hash_of(&a), crate::state::hash_of(&b));
        a.binding.program.call(0, Phase::HitGiven { damage: 5. }, &mut a.words, &mut Budget::default()).unwrap();
        assert_ne!(crate::state::hash_of(&a), crate::state::hash_of(&b));
        a.clone_from(&b);
        assert_eq!(a.words[17], 0);
        assert!(a.diagnostics.notice.is_none());
        assert_eq!(a.diagnostics.calls, 0);
        assert_eq!(crate::state::hash_of(&a), crate::state::hash_of(&b));
    }
}
