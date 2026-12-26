//! A guest sees an immutable event and picks one local response. Each response
//! is a bounded list of checked engine operations. A callback has returned before
//! the first operation executes, even when that operation causes another event.
use super::{body_motion, child, entities, equipment, flight, follow, hazard, spread, status, steering, tether};
use super::{life, pilot, relay, strike, supply, volley};
use crate::{
    Real, State, World,
    actors::{ActorRef, actor_montage, classes::scripted_role, projectile::ProjectileExt},
    chars::CharState,
    fighter::FighterId,
    names::Name,
    package::script,
    state::{StateHash, StateHasher},
};
use mvs_data::{CharData, Value};
use mvs_script::Phase;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const KEY: &str = "@decisions";
const LIMIT: usize = 64;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(super) struct Rules {
    pub(super) follow: BTreeMap<u8, follow::Follow>,
    pub(super) body_motion: BTreeMap<u8, body_motion::BodyMotion>,
    pub(super) hazard: BTreeMap<u8, hazard::Hazard>,
    pub(super) tether: BTreeMap<u8, tether::Tether>,
    pub(super) fuse: BTreeMap<u8, flight::Fuse>,
    pub(super) spread: BTreeMap<String, spread::Spread>,
    pub(super) blasts: BTreeMap<String, Vec<spread::Blast>>,
    pub(super) strike: BTreeMap<u8, strike::Strike>,
    pub(super) life: BTreeMap<u8, life::Life>,
    pub(super) supply: BTreeMap<u8, supply::Supply>,
    pub(super) volley: BTreeMap<u8, volley::Volley>,
    pub(super) pilot: BTreeMap<u8, pilot::Pilot>,
    pub(super) relay: BTreeMap<u8, relay::Relay>,
    pub(super) cues: Vec<String>,
    pub(super) events: Vec<Listener>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Listener {
    role: Option<u8>,
    kind: u8,
    #[serde(default)]
    choices: Vec<Vec<Op>>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Target {
    #[default]
    Event,
    Owner,
    Saved(u8),
    Latest(u64),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "do", rename_all = "snake_case")]
enum Op {
    Volley,
    Pulse,
    Supply {
        action: supply::Action,
    },
    Spent {
        shot: supply::Spent,
    },
    Flight {
        flight: flight::Flight,
    },
    Remember {
        slot: u8,
    },
    Forget {
        slot: u8,
    },
    Word {
        index: u8,
        value: i32,
    },
    Steer {
        steering: steering::Steering,
        #[serde(default)]
        target: Target,
    },
    Spawn {
        child: child::Child,
        #[serde(default)]
        target: Target,
    },
    Launch {
        velocity: [Real; 2],
    },
    SpeedLimit {
        speed: Real,
    },
    Attach,
    Release,
    Pickup,
    SetEquipment {
        attached: bool,
    },
    Cooldown,
    Play {
        montage: String,
    },
    Fan,
    Blast {
        index: u8,
        #[serde(default)]
        ignore: bool,
    },
    Destroy,
}

impl Listener {
    // A contact can still lose its target before delivery. These are the
    // only callbacks that can carry one in the first place.
    fn carries_target(&self) -> bool {
        matches!(
            i32::from(self.kind),
            entities::REFLECT | entities::BLOCKED | entities::HIT | entities::DAMAGED | 15 | 16
        )
    }

    fn supplies(&self, target: Target) -> bool {
        !matches!(target, Target::Event) || self.carries_target()
    }

    fn supplies_actor(&self, target: Target, rules: &Rules) -> bool {
        match target {
            Target::Owner => false,
            Target::Event => {
                // Reflections name the new fighter owner. Tethers report
                // HitEnemyPlayer instead of the broad HitAnything event.
                self.carries_target()
                    && i32::from(self.kind) != entities::REFLECT
                    && !(i32::from(self.kind) == entities::HIT
                        && self.role.is_some_and(|i| rules.tether.contains_key(&i)))
            }
            Target::Saved(_) | Target::Latest(_) => true,
        }
    }
}

impl Rules {
    fn event_source(&self, d: &CharData, e: &Listener, roles: &BTreeSet<u8>) -> bool {
        let Some(role) = e.role else { return matches!(e.kind, 10 | 11) };
        if !roles.contains(&role) {
            return false;
        }
        let shot = d.fighter.actors.as_ref().and_then(|a| a.get(&format!("@shot:{role}")));
        match i32::from(e.kind) {
            entities::REFLECT => shot.is_some_and(|s| s.p.get("CanBeReflected") == Some(&Value::Bool(true))),
            // A world body's strike publishes the movement pass's impacts.
            entities::BOUNCE => shot.is_some() || self.strike.contains_key(&role),
            10..=14 => d.fighter.actor_montages.as_ref().is_some_and(|m| !m.is_empty()),
            15..=17 => self.hazard.contains_key(&role),
            entities::BEGIN
            | entities::STEP
            | entities::ACTIVATE
            | entities::BLOCKED
            | entities::HIT
            | entities::DAMAGED
            | entities::END => true,
            _ => false,
        }
    }

    pub(super) fn install(mut self, d: &mut CharData) -> Result<(), String> {
        if d.fighter.actors.iter().flatten().any(|(_, a)| super::probes::enabled(&a.p))
            && serde_json::to_value(&self).map_err(|e| e.to_string())?
                != serde_json::to_value(Self::default()).expect("empty decisions")
        {
            return Err("ContactProbe requires empty decisions".into());
        }
        let declared = |name: &str| d.fighter.actors.as_ref().is_some_and(|actors| actors.contains_key(name));
        let body = |role: u8| declared(&format!("@body:{role}"));
        let shot = |role: u8| declared(&format!("@shot:{role}"));
        let mut roles = BTreeSet::new();
        for name in d.fighter.actors.iter().flatten().map(|(k, _)| k) {
            if let Some((_, role)) = scripted_role(name)
                && !roles.insert(role)
            {
                return Err(format!("decisions: ambiguous actor role {role}"));
            }
        }
        for (&i, c) in &self.follow {
            if !body(i) || (c.ally_after_bounce && !self.body_motion.contains_key(&i)) {
                return Err(format!("decisions.follow[{i}] needs body and matching movement"));
            }
            c.validate(d)?;
        }
        for (&i, c) in &self.body_motion {
            if !body(i) {
                return Err(format!("decisions.body_motion[{i}] needs body"));
            }
            c.validate(d)?;
        }
        for (&i, c) in &self.hazard {
            if !body(i) || self.follow.contains_key(&i) || (c.ground.is_some() && self.body_motion.contains_key(&i)) {
                return Err(format!("decisions.hazard[{i}] needs independent body"));
            }
            c.validate(d)?;
        }
        for (&i, c) in &self.tether {
            if !shot(i) || c.bodies.iter().any(|b| !self.follow.contains_key(b) || !self.body_motion.contains_key(b)) {
                return Err(format!("decisions.tether[{i}] needs shot"));
            }
            c.validate(d)?;
        }
        for (&i, c) in &self.strike {
            if !self.body_motion.contains_key(&i) || self.hazard.contains_key(&i) {
                return Err(format!("decisions.strike[{i}] needs a moving body without a hazard"));
            }
            c.validate(d)?;
        }
        for (&i, c) in &self.life {
            if !body(i) || self.hazard.contains_key(&i) || (c.counter_on_break && !self.strike.contains_key(&i)) {
                return Err(format!("decisions.life[{i}] incompatible body or missing counter"));
            }
            c.validate(d)?;
        }
        for (&i, c) in &self.supply {
            if !self.follow.contains_key(&i) {
                return Err(format!("decisions.supply[{i}] needs follow"));
            }
            c.validate(d)?;
        }
        for (&i, c) in &self.volley {
            if !shot(i)
                || self.tether.contains_key(&i)
                || self
                    .volley
                    .values()
                    .any(|o| o.windows != c.windows && c.bodies.iter().any(|id| o.bodies.contains(id)))
                || c.bodies.iter().any(|b| !self.follow.contains_key(b))
            {
                return Err(format!("decisions.volley[{i}] needs a shot with a linked follower"));
            }
            c.validate(d)?;
        }
        for (&i, c) in &self.relay {
            if !shot(i) || self.tether.contains_key(&i) || self.volley.contains_key(&i) {
                return Err(format!("decisions.relay[{i}] needs an independent shot"));
            }
            c.validate(d)?;
        }
        for (&i, c) in &self.pilot {
            if !shot(i) || self.tether.contains_key(&i) || self.volley.contains_key(&i) || self.relay.contains_key(&i) {
                return Err(format!("decisions.pilot[{i}] needs an independent shot"));
            }
            c.validate(d, i)?;
        }
        let mut names = BTreeSet::new();
        if self.cues.len() > 256
            || self.cues.iter().any(|key| {
                key.is_empty() || key.len() > 256 || key.chars().any(char::is_control) || !names.insert(key.as_str())
            })
        {
            return Err("decisions.cues needs up to 256 distinct local names".into());
        }
        let mut pairs = BTreeSet::new();
        if self.events.len() > 512 {
            return Err("decisions.events exceeds 512 bindings".into());
        }
        // The guest may choose not to initialize a particular shot, but it
        // must have a way to initialize the state that later events need.
        // Look up declarations once, independent of listener ordering.
        let starts = |accepts: fn(&Op) -> bool| {
            self.events
                .iter()
                .filter(|e| i32::from(e.kind) == entities::BEGIN && e.choices.iter().flatten().any(accepts))
                .filter_map(|e| e.role)
                .collect::<BTreeSet<_>>()
        };
        let armed = starts(|op| matches!(op, Op::Spent { shot: supply::Spent::Arm { .. } }));
        let volleys = starts(|op| matches!(op, Op::Volley));
        for (i, e) in self.events.iter().enumerate() {
            let at = format!("decisions.events[{i}]");
            if !self.event_source(d, e, &roles) || !pairs.insert((e.role, e.kind)) || e.choices.len() > 256 {
                return Err(format!("{at}: invalid, duplicate or unbound event"));
            }
            for (j, ops) in e.choices.iter().enumerate() {
                if ops.is_empty() || ops.len() > 8 {
                    return Err(format!("{at}.choices[{j}] needs 1..8 operations"));
                }
                let role = e.role.unwrap_or(u8::MAX);
                let key = format!("@shot:{role}");
                let actor = e.role.is_some();
                // EndPlay can still use the final transform for a child or
                // blast. Movement, pickup and animation need a live actor.
                let live = actor && i32::from(e.kind) != entities::END;
                let motion = self.body_motion.contains_key(&role);
                for (k, op) in ops.iter().enumerate() {
                    let last = k + 1 == ops.len();
                    let v = match op {
                        Op::Flight { flight } => {
                            flight.validate(d)?;
                            live && shot(role)
                                && (!matches!(flight, flight::Flight::StopAndDestroy {}) || last)
                                && (!matches!(flight, flight::Flight::Block {}) || e.carries_target())
                        }
                        Op::Remember { slot } => actor && *slot < 4 && e.carries_target(),
                        Op::Forget { slot } => actor && *slot < 4,
                        Op::Word { index, .. } => actor && *index < 6,
                        Op::Steer { steering, target } => {
                            steering.check(d)?;
                            live && target.valid(&roles, actor)
                                && steering.supports_target(e.supplies(*target), e.supplies_actor(*target, &self))
                                && (!steering.must_be_last() || last)
                                && if shot(role) { steering.supports_shot() } else { steering.supports_body(motion) }
                        }
                        Op::Spawn { child, target } => {
                            child.validate(d)?;
                            child.motion_role().is_none_or(|i| self.body_motion.contains_key(&i))
                                && target.valid(&roles, actor)
                                && child.supports_source(actor, e.supplies(*target))
                        }
                        Op::Launch { velocity } => {
                            live && motion && velocity.iter().all(|v| (-65535.0..=65535.0).contains(v))
                        }
                        Op::SpeedLimit { speed } => live && motion && (0.0..=65535.).contains(speed),
                        Op::Attach => live && self.follow.contains_key(&role) && e.carries_target(),
                        Op::Release => live && self.follow.contains_key(&role),
                        Op::Pickup => live && last && self.follow.contains_key(&role),
                        Op::SetEquipment { .. } => equipment::installed(d),
                        Op::Cooldown => equipment::has_cooldown(d),
                        Op::Play { montage } => {
                            live && d.fighter.actor_montages.as_ref().is_some_and(|table| table.contains_key(montage))
                        }
                        Op::Fan => self.spread.contains_key(&key),
                        Op::Blast { index, .. } => {
                            self.blasts.get(&key).is_some_and(|rows| usize::from(*index) < rows.len())
                        }
                        Op::Supply { action } => self.supply.contains_key(&role) && action.accepts(e.kind),
                        Op::Spent { shot: cfg } => {
                            cfg.validate()?;
                            cfg.accepts(e.kind) && shot(role) && armed.contains(&role)
                        }
                        Op::Volley => {
                            self.volley.contains_key(&role)
                                && volleys.contains(&role)
                                && matches!(e.kind, 1 | 6 | 8 | 9)
                        }
                        Op::Pulse => self.relay.contains_key(&role) && i32::from(e.kind) == entities::END,
                        Op::Destroy => live && last,
                    };
                    if !v {
                        return Err(format!("{at}.choices[{j}][{k}] incompatible operation or missing component"));
                    }
                }
            }
        }
        for (&i, c) in &self.hazard {
            c.bind(d, i)?;
        }
        for (&i, c) in &self.strike {
            c.bind(d, i)?;
        }
        for (&i, c) in &self.life {
            c.bind(d, i)?;
        }
        for c in self.supply.values() {
            c.bind(d)?;
        }
        for (&i, c) in &self.tether {
            c.bind(d, i)?;
        }
        for (i, cfg) in std::mem::take(&mut self.fuse) {
            if self.tether.contains_key(&i)
                || self.pilot.contains_key(&i)
                || self.relay.contains_key(&i)
                || self.volley.contains_key(&i)
            {
                return Err(format!("decisions.fuse[{i}] needs an independent shot"));
            }
            cfg.bind(d, i)?;
        }
        let keys: BTreeSet<_> = self.spread.keys().chain(self.blasts.keys()).cloned().collect();
        for key in keys {
            spread::install(d, &key, self.spread.remove(&key), self.blasts.remove(&key).unwrap_or_default())?;
        }
        // Keep strings visible to the normal intern pass. Deserialize once for
        // each new owner. Rollback snapshots share the immutable rules.
        let data = serde_json::to_vec(&self).map_err(|why| why.to_string())?;
        let val = serde_json::from_slice(&data).map_err(|why| format!("decisions: {why}"))?;
        let _: Rules = decode(&val)?;
        d.fighter.pawn.insert(KEY.into(), val);
        Ok(())
    }
}

fn decode(data: &Value) -> Result<Rules, String> {
    // The shared property tree stores all numbers as f64. Typed ids and
    // counters must arrive as integers, including in tagged variants.
    fn numbers(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(o) => o.values_mut().for_each(numbers),
            serde_json::Value::Array(a) => a.iter_mut().for_each(numbers),
            serde_json::Value::Number(n) => {
                if let Some(x) = n.as_f64()
                    && x.to_bits() != (-0.0_f64).to_bits()
                    && let Ok(i) = x.to_string().parse::<i64>()
                {
                    *n = i.into();
                }
            }
            _ => {}
        }
    }
    let mut value = serde_json::to_value(data).map_err(|e| e.to_string())?;
    numbers(&mut value);
    serde_json::from_value(value).map_err(|e| format!("decisions: {e}"))
}

pub(in crate::package) fn configured(d: &CharData) -> bool {
    d.fighter.pawn.contains_key(KEY)
}
pub(super) fn check(d: &CharData, scripted: bool) -> Result<(), String> {
    let actors = d.fighter.actors.iter().flatten().any(|(s, _)| scripted_role(s).is_some());
    if actors && !configured(d) {
        return Err("scripted actors require decisions".into());
    }
    // Component-only actors never call a guest. Requiring a stub module
    // would make even a simple projectile carry an unused script instance.
    if !scripted
        && let Some(data) = d.fighter.pawn.get(KEY)
        && !decode(data)?.events.is_empty()
    {
        return Err("decisions requires on_actor in fighter.wasm".into());
    }
    Ok(())
}

#[derive(State, Debug)]
struct Pending {
    actor: ActorRef,
    kind: i32,
    target: Option<ActorRef>,
    cue: Option<Name>,
}

#[derive(Clone)]
pub(in crate::package) struct Context {
    rules: Arc<Rules>,
    depth: u8,
    // Synchronous Comp_Spawner callbacks return before the next snapshot.
    end_spawns: u8,
    pending: Vec<Pending>,
}
impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context").field("pending", &self.pending).finish_non_exhaustive()
    }
}
impl Context {
    pub(in crate::package) fn clear_pending(&mut self) {
        self.pending.clear();
    }
}
impl StateHash for Context {
    fn hash_state(&self, h: &mut StateHasher) {
        self.depth.hash_state(h);
        self.pending.hash_state(h);
    }
}
pub(super) fn initial(d: &CharData) -> Option<Box<Context>> {
    let data = d.fighter.pawn.get(KEY)?;
    Some(Box::new(Context {
        rules: Arc::new(decode(data).expect("checked actor rules")),
        depth: 0,
        end_spawns: 0,
        pending: Vec::new(),
    }))
}
fn context(w: &World, f: FighterId) -> Option<&Context> {
    let CharState::Package(s) = &w.fighters.get(f)?.cs else { return None };
    s.decisions.as_deref()
}
fn context_mut(w: &mut World, f: FighterId) -> Option<&mut Context> {
    let CharState::Package(s) = &mut w.fighters.get_mut(f)?.cs else { return None };
    s.decisions.as_deref_mut()
}

/// Spawn overlap or an actor cap can retire another actor while its
/// replacement is still being inserted. Bound these nested calls even
/// when they visit independent chains of checked end spawns.
pub(super) fn end_spawn(w: &mut World, creator: FighterId, run: impl FnOnce(&mut World)) {
    let Some(cx) = context_mut(w, creator) else { return };
    if cx.end_spawns >= super::payload::DEPTH {
        return;
    }
    cx.end_spawns += 1;
    run(w);
    if let Some(cx) = context_mut(w, creator) {
        cx.end_spawns = cx.end_spawns.saturating_sub(1);
    }
}
fn rules(w: &World, a: ActorRef) -> Option<(&Rules, u8)> {
    let s = entities::state(w, a)?;
    Some((&context(w, s.creator)?.rules, s.role))
}
pub(super) fn follow(w: &World, a: ActorRef) -> Option<follow::Follow> {
    let (r, i) = rules(w, a)?;
    r.follow.get(&i).cloned()
}
pub(crate) fn body_motion(w: &World, a: ActorRef) -> Option<body_motion::BodyMotion> {
    let (r, i) = rules(w, a)?;
    r.body_motion.get(&i).cloned()
}
pub(crate) fn tether(w: &World, a: ActorRef) -> Option<tether::Tether> {
    let (r, i) = rules(w, a)?;
    r.tether.get(&i).cloned()
}
pub(crate) fn hazard(w: &World, a: ActorRef) -> Option<&hazard::Hazard> {
    let (r, i) = rules(w, a)?;
    r.hazard.get(&i)
}

pub(crate) fn strike(w: &World, a: ActorRef) -> Option<&strike::Strike> {
    let (r, i) = rules(w, a)?;
    r.strike.get(&i)
}
pub(super) fn life(w: &World, a: ActorRef) -> Option<&life::Life> {
    let (r, i) = rules(w, a)?;
    r.life.get(&i)
}
pub(crate) fn supply(w: &World, a: ActorRef) -> Option<&supply::Supply> {
    let (r, i) = rules(w, a)?;
    r.supply.get(&i)
}
pub(super) fn volley(w: &World, a: ActorRef) -> Option<&volley::Volley> {
    let (r, i) = rules(w, a)?;
    r.volley.get(&i)
}
pub(crate) fn pilot(w: &World, a: ActorRef) -> Option<&pilot::Pilot> {
    let (r, i) = rules(w, a)?;
    r.pilot.get(&i)
}
pub(crate) fn relay(w: &World, a: ActorRef) -> Option<&relay::Relay> {
    let (r, i) = rules(w, a)?;
    r.relay.get(&i)
}
impl Target {
    fn valid(self, roles: &BTreeSet<u8>, actor: bool) -> bool {
        match self {
            Self::Saved(i) => actor && i < 4,
            Self::Latest(mask) => {
                mask != 0 && roles.iter().fold(mask, |remaining, &role| remaining & !(1u64 << role)) == 0
            }
            _ => true,
        }
    }
    fn resolve(self, w: &World, f: FighterId, ev: &Pending) -> Option<ActorRef> {
        match self {
            Self::Owner => Some(ActorRef::Fighter(f)),
            Self::Latest(mask) => w.fighter(f).items.spawned_actors.iter().rev().copied().find(|&a| {
                entities::state(w, a).is_some_and(|s| s.creator == f && !s.ended && mask & (1u64 << s.role) != 0)
                    && entities::live(w, a)
            }),
            Self::Event => ev.target,
            Self::Saved(i) => entities::state(w, ev.actor)?.refs[usize::from(i)].filter(|a| match a {
                ActorRef::Actor(id) => w.actors.actors.get(*id).is_some_and(|v| !v.dead),
                ActorRef::Projectile(id) => w.actors.projectiles.get(*id).is_some_and(|v| !v.dead),
                ActorRef::Fighter(id) => w.players.contains(id),
                _ => false,
            }),
        }
    }
}

fn run(w: &mut World, f: FighterId, ev: &Pending, op: &Op) {
    let a = ev.actor;
    match op {
        Op::Flight { flight } => flight.apply(w, f, a, ev.target),
        Op::Remember { slot } => {
            if let Some(s) = entities::state_mut(w, a) {
                s.refs[usize::from(*slot)] = ev.target;
            }
        }
        Op::Forget { slot } => {
            if let Some(s) = entities::state_mut(w, a) {
                s.refs[usize::from(*slot)] = None;
            }
        }
        Op::Word { index, value } => {
            if let Some(s) = entities::state_mut(w, a) {
                s.words[usize::from(*index)] = *value;
            }
        }
        Op::Steer { steering, target } => steering.apply(w, f, a, target.resolve(w, f, ev)),
        Op::Spawn { child, target } => child.spawn(w, f, a, target.resolve(w, f, ev)),
        Op::Launch { velocity: [vx, vy] } => {
            body_motion::launch(w, a, *vx, *vy);
        }
        Op::SpeedLimit { speed } => {
            body_motion::set_max_speed(w, a, *speed);
        }
        Op::SetEquipment { attached } => equipment::set_attached(w, f, *attached),
        Op::Cooldown => equipment::start_cooldown(w, f),
        Op::Attach => {
            if let Some(ActorRef::Fighter(v)) = ev.target {
                follow::attach(w, a, v);
            }
        }
        Op::Release => {
            follow::release(w, a);
        }
        Op::Pickup => {
            follow::pickup(w, a);
        }
        Op::Play { montage } => {
            if let Some(m) = w.names.get(montage) {
                actor_montage::montage_play(w, a, m, 1., 0., true);
            }
        }
        Op::Fan => {
            if let ActorRef::Projectile(id) = a {
                spread::emit(w, id);
            }
        }
        Op::Blast { index, ignore } => {
            if let ActorRef::Projectile(id) = a {
                spread::blast(w, id, *index, if *ignore { flight::blocker(w, a) } else { None });
            }
        }
        Op::Supply { action } => action.apply(w, a),
        Op::Spent { shot } => shot.apply(w, a),
        Op::Volley => volley::event(w, a, ev.kind, ev.target),
        Op::Pulse => relay::pulse(w, a),
        Op::Destroy => crate::world::spawning::k2_destroy_actor(w, a),
    }
}

fn describe(a: ActorRef) -> [i32; 3] {
    match a {
        ActorRef::Fighter(i) => [0, i.index.cast_signed(), i.generation.cast_signed()],
        ActorRef::Projectile(i) => [1, i.index.cast_signed(), i.generation.cast_signed()],
        ActorRef::Actor(i) => [2, i.index.cast_signed(), i.generation.cast_signed()],
        _ => [-1; 3],
    }
}

fn snapshot(w: &World, f: FighterId, e: &Pending, r: &Rules) -> [i32; 32] {
    let mut snap = [0; 32];
    snap[..3].copy_from_slice(&e.target.map_or([-1; 3], describe));
    snap[3] = e
        .cue
        .and_then(|m| r.cues.iter().position(|v| v == w.names.str(m)))
        .map_or(-1, |i| i32::try_from(i).expect("bounded cues"));
    snap[4] = f.index.cast_signed();
    snap[5] = i32::from(equipment::attached(w, f));
    snap[6] = i32::from(status::pull(w, f));
    snap[7] = i32::from(status::split(w, f));
    snap[8] = i32::from(equipment::facing_override(w, f));
    snap[11] = i32::from(crate::fighter::in_hitstun(w, f)) << 8;
    if let Some(s) = entities::state(w, e.actor) {
        snap[9] = s.age;
        snap[10] = s.damage.to_bits().cast_signed();
        for (i, &flag) in s.conditions.iter().enumerate() {
            snap[11] |= i32::from(flag) << i;
        }
        snap[12..18].copy_from_slice(&s.words[..6]);
        snap[18..26].copy_from_slice(&s.words[16..24]);
        if r.supply.contains_key(&s.role) {
            snap[18..=20].copy_from_slice(&s.words[9..=11]);
        }
        snap[26] = s.words[6];
        snap[27] = s.words[7];
        snap[28] = s.words[8];
    }
    match e.actor {
        ActorRef::Actor(id) => {
            if let Some(b) = entities::body(w, id) {
                snap[29] = b.bounces;
                snap[30] = i32::from(b.grounded);
                snap[31] = b.carrier.map_or(-1, |p| p.index.cast_signed());
            }
        }
        ActorRef::Projectile(id) => {
            if let Some(p) = w.actors.projectiles.get(id)
                && let ProjectileExt::ScriptedShot(s) = &p.ext
            {
                snap[7] = i32::from(p.owner.is_some_and(|owner| status::split(w, owner)));
                snap[29] = i32::from(s.child);
                snap[30] = i32::from(s.spread);
                snap[31] = p.owner.map_or(-1, |p| p.index.cast_signed());
            }
        }
        _ => {}
    }
    snap
}

fn deliver(w: &mut World, f: FighterId, ev: Pending) {
    let Some(cx) = context(w, f) else { return };
    if w.scratch.reset_pass
        || script::disabled(w, f)
        || (ev.kind != entities::END
            && (!entities::live(w, ev.actor) || entities::state(w, ev.actor).is_some_and(|s| s.ended)))
    {
        return;
    }
    let rules = cx.rules.clone();
    let role = entities::state(w, ev.actor).map(|s| s.role);
    let Some(listener) = rules.events.iter().find(|e| e.role == role && i32::from(e.kind) == ev.kind) else { return };
    // Keep the terminal callback on the stack only while its body
    // exists. Further synchronous end chains must not recurse.
    if cx.depth >= 3 && ev.kind == entities::END {
        return;
    }
    if cx.depth >= 2 && ev.kind != entities::END {
        // Never re-enter the guest through an operation chain. A new native
        // contact after this batch starts at depth zero in its own right.
        let cx = context_mut(w, f).expect("same actor owner");
        if cx.pending.len() < LIMIT {
            cx.pending.push(ev);
        }
        return;
    }
    let [_, slot, generation] = describe(ev.actor);
    let phase = Phase::Actor { kind: ev.kind, role: role.map_or(-1, i32::from), slot, generation };
    let view = snapshot(w, f, &ev, &rules);
    let Some(choice) =
        script::actor_decision(w, f, phase, view, u32::try_from(listener.choices.len()).expect("bounded choices"))
    else {
        return;
    };
    let Some(cx) = context_mut(w, f) else { return };
    cx.depth += 1;
    for op in &listener.choices[choice as usize] {
        if script::disabled(w, f) || (ev.kind != entities::END && !entities::live(w, ev.actor)) {
            break;
        }
        run(w, f, &ev, op);
    }
    if let Some(cx) = context_mut(w, f) {
        cx.depth = cx.depth.saturating_sub(1);
    }
}

pub(super) fn service(w: &mut World, f: FighterId) {
    let Some(cx) = context_mut(w, f) else { return };
    if cx.pending.is_empty() {
        return;
    }
    let events = std::mem::take(&mut cx.pending);
    for ev in events {
        if !entities::live(w, ev.actor) || ev.target.is_some_and(|a| !entities::live(w, a)) {
            continue;
        }
        if ev.actor != ActorRef::Fighter(f) && entities::state(w, ev.actor).is_none_or(|s| s.creator != f) {
            continue;
        }
        deliver(w, f, ev);
    }
}
pub(crate) fn emit(w: &mut World, a: ActorRef, kind: i32, target: Option<ActorRef>) {
    let Some(f) = entities::state(w, a).map(|s| s.creator) else { return };
    if matches!(a, ActorRef::Projectile(_)) && rules(w, a).is_some_and(|(r, i)| r.tether.contains_key(&i)) {
        match kind {
            entities::BEGIN => tether::begin(w, a),
            entities::STEP => tether::tick(w, a),
            entities::ACTIVATE => tether::activate(w, a),
            entities::BOUNCE => tether::bounce(w, a),
            entities::END => tether::end(w, a),
            entities::HIT if matches!(target,Some(ActorRef::Fighter(v)) if w.fighter(v).team.team!=w.fighter(f).team.team) => {
                tether::hit_enemy(w, a)
            }
            entities::DAMAGED => {
                tether::damage(w, a);
            }
            _ => {}
        }
    }
    deliver(w, f, Pending { actor: a, kind, target, cue: None });
}
pub(crate) fn marker(w: &mut World, a: ActorRef, kind: i32, cue: Name) {
    let cfg = rules(w, a).and_then(|(r, i)| r.volley.values().find(|c| c.bodies.contains(&i)).cloned());
    if let Some(cfg) = cfg {
        cfg.marker(w, a, kind, cue);
    }
    if let Some(f) = entities::state(w, a).map(|s| s.creator) {
        deliver(w, f, Pending { actor: a, kind, target: None, cue: Some(cue) });
    }
}
pub(crate) fn fighter_marker(w: &mut World, f: FighterId, kind: i32, cue: Name) {
    deliver(w, f, Pending { actor: ActorRef::Fighter(f), kind, target: None, cue: Some(cue) });
}

#[cfg(feature = "package-parity")]
mod reference;
#[cfg(feature = "package-parity")]
pub(super) use reference::reference;
#[cfg(feature = "package-parity")]
pub use reference::{companion_guest, companion_header};

#[cfg(test)]
mod tests;
