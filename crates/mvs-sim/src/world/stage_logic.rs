//! Player stages run on the world clock. Consequences from a step are read once at the next
//! boundary, before any fighter or projectile can see the new collision. No script runs inside a hit.

mod anchors;
mod contacts;
mod control;
mod emitters;

use super::{World, stage};
use crate::State;
use crate::consts::DELTA_SECONDS;
use crate::fighter::FighterId;
use crate::state::{StateHash, StateHasher};
use mvs_script::WorldProgram;
use mvs_stage::logic::{Logic, Object, Trigger};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug)]
struct Binding {
    logic: Logic,
    rules: Vec<control::Rule>,
    program: Option<Arc<dyn WorldProgram>>,
    seed: i32,
}

/// The immutable binding is shared by snapshots. With no stage program or logic, even an
/// Option's discriminant would change every historical desync hash.
#[derive(Debug, Default)]
pub struct ActiveStage {
    binding: Option<Arc<Binding>>,
    run: Option<Box<StageLogic>>,
    respawns: Arc<[super::SpawnPoint]>,
}

impl Clone for ActiveStage {
    fn clone(&self) -> Self {
        Self { binding: self.binding.clone(), run: self.run.clone(), respawns: self.respawns.clone() }
    }

    fn clone_from(&mut self, source: &Self) {
        self.binding.clone_from(&source.binding);
        self.run.clone_from(&source.run);
        self.respawns.clone_from(&source.respawns);
    }
}

impl ActiveStage {
    pub(crate) fn bound(&self) -> bool {
        self.binding.is_some()
    }
}

impl StateHash for ActiveStage {
    fn hash_state(&self, h: &mut StateHasher) {
        if let Some(run) = &self.run {
            run.hash_state(h);
        }
    }
}

#[derive(State, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageLogic {
    pub tick: u32,
    pub phase: i32,
    pub objects: Vec<ObjectState>,
    pub signals: Vec<i32>,
    pub fault: Option<String>,
    /// Events for the next update. [kind, object, actor, x, y, value, generation, reserved].
    pub events: Vec<[i32; 8]>,
    words: Vec<i32>,
    random: i32,
}

#[derive(State, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectState {
    /// Offset from layout, never an accumulation of per-frame floats.
    pub x: i32,
    pub y: i32,
    pub centidegrees: i32,
    pub active: bool,
    pub health: u16,
    pub timer: u32,
    pub occupants: u32,
    pub generation: u32,
    waiting: bool,
    melee: u32,
    projectiles: Vec<i32>,
    items: Vec<i32>,
    flight: Option<emitters::Flight>,
    next_item: u32,
}

impl ObjectState {
    fn zone(&self, spec: &Object) -> Option<[i32; 4]> {
        let [l, b, r, t] = spec.zone?;
        Some([l + self.x, b + self.y, r + self.x, t + self.y])
    }

    fn set_active(&mut self, active: bool) {
        self.waiting = active && !self.active;
        if !active {
            if let Some(flight) = self.flight.take() {
                [self.x, self.y] = flight.origin;
            }
            self.active = false;
        }
    }
}

impl World {
    pub fn stage_logic(&self) -> Option<&StageLogic> {
        self.stage_logic.run.as_deref()
    }

    /// First active authored point of interest, in the same x/y plane as a fighter.
    pub fn stage_camera(&self) -> Option<[i32; 2]> {
        let binding = self.stage_logic.binding.as_ref()?;
        let run = self.stage_logic()?;
        binding.logic.objects.iter().zip(&run.objects).find_map(|(spec, state)| {
            let [x, y] = spec.camera?;
            state.active.then_some([x + state.x, y + state.y])
        })
    }

    /// The region of a named sensor for custom game objectives.
    pub fn stage_zone(&self, name: &str) -> Option<[i32; 4]> {
        let logic = &self.stage_logic.binding.as_ref()?.logic;
        let i = logic.index(name)?;
        let state = self.stage_logic()?.objects.get(i)?;
        if state.active { state.zone(&logic.objects[i]) } else { None }
    }

    /// The trace reader restores into an already bound match. Never accept extra slots, invalid
    /// transforms or an out-of-range event index from the recording.
    pub fn restore_stage_logic(&mut self, state: StageLogic) -> bool {
        let Some(old) = self.stage_logic() else { return false };
        if state.objects.len() != old.objects.len()
            || state.words.len() != old.words.len()
            || state.events.len() > MAX_EVENTS
            || state.signals.len() > 288
            || state.events.iter().any(|e| e[1] < -1 || e[1] >= slot(state.objects.len()))
            || state.objects.iter().any(|o| {
                o.x.unsigned_abs() > 65535
                    || o.y.unsigned_abs() > 65535
                    || o.centidegrees.unsigned_abs() > 36000
                    || o.projectiles.len() > MAX_PROJECTILES
                    || o.items.len() > MAX_PROJECTILES
                    || o.flight.as_ref().is_some_and(|flight| !flight.valid())
            })
        {
            return false;
        }
        self.stage_logic.run = Some(Box::new(state));
        self.scratch.solids = None;
        true
    }
}

const MAX_EVENTS: usize = 256;
const MAX_PROJECTILES: usize = 128;

fn slot(i: usize) -> i32 {
    i32::try_from(i).expect("a bounded stage list")
}

impl StageLogic {
    fn new(binding: &Binding, hazards: bool) -> Self {
        let objects = binding
            .logic
            .objects
            .iter()
            .map(|o| ObjectState {
                active: !o.disabled && (!o.hazard || hazards),
                generation: 1,
                health: o.health,
                ..ObjectState::default()
            })
            .collect();
        Self {
            objects,
            random: binding.seed,
            words: vec![0; if binding.program.is_some() { 1024 } else { 0 }],
            events: vec![[Trigger::Start as i32, -1, -1, 0, 0, 0, 0, 0]],
            ..Self::default()
        }
    }

    fn event(&mut self, kind: Trigger, object: usize, actor: i32, x: i32, y: i32, value: i32) {
        if self.events.len() < MAX_EVENTS {
            let generation = self.objects[object].generation.cast_signed();
            self.events.push([kind as i32, slot(object), actor, x, y, value, generation, 0]);
        }
    }
}

pub(super) fn bind(stage: &mvs_data::stage::StageData, seed: i32) -> Result<ActiveStage, crate::BindError> {
    let name = &stage.name;
    if !name.starts_with(mvs_stage::CUSTOM_PREFIX) {
        return Ok(ActiveStage::default());
    }
    let Some(package) = mvs_stage::package::for_stage(stage) else { return Ok(ActiveStage::default()) };
    let Some(logic) = package.logic.clone() else { return Ok(ActiveStage::default()) };
    for spec in &logic.objects {
        let matches = if let Some(i) = spec.platform {
            stage
                .platforms
                .as_ref()
                .and_then(|list| list.get(i as usize))
                .is_some_and(|p| p.name == package.layout.platforms[i as usize].name)
        } else if let Some(i) = spec.solid {
            stage.solids.as_ref().and_then(|list| list.get(i as usize)).is_some_and(|s| {
                let expected = &package.layout.solids[i as usize];
                s.name == expected.name
                    && s.kind == expected.kind
                    && s.center == expected.center
                    && s.half_extent == expected.half_extent
            })
        } else {
            true
        };
        if !matches {
            return Err(crate::BindError { family: "stage collision", name: spec.name.clone(), asset: name.clone() });
        }
    }
    let binding = Binding { rules: control::compile(&logic), logic, program: package.program.clone(), seed };
    Ok(ActiveStage { binding: Some(Arc::new(binding)), ..ActiveStage::default() })
}

pub(crate) fn has_hazards(w: &World) -> bool {
    w.stage_logic.binding.as_ref().is_some_and(|b| {
        b.program.is_some() || b.logic.objects.iter().any(|o| o.hazard || o.item.is_some() || o.projectile.is_some())
    })
}

/// Restart authored hazard objects through the usual clearance test. Other
/// objects and the stage program retain their live state.
pub(crate) fn sandbox_hazards(w: &mut World, enabled: bool) {
    let Some(binding) = &w.stage_logic.binding else { return };
    let Some(run) = &mut w.stage_logic.run else { return };
    for (spec, state) in binding.logic.objects.iter().zip(&mut run.objects) {
        if spec.hazard {
            state.set_active(enabled && !spec.disabled);
        }
    }
}

pub(super) fn drives_platform(w: &World, i: usize) -> bool {
    w.stage_logic
        .binding
        .as_ref()
        .is_some_and(|b| b.logic.objects.iter().any(|o| o.platform.is_some_and(|k| k as usize == i)))
}

#[cfg(test)]
pub(super) fn with_sensor(w: &mut World, name: &str, zone: [i32; 4]) {
    let logic =
        Logic { objects: vec![Object { name: name.into(), zone: Some(zone), ..Object::default() }], rules: vec![] };
    w.stage_logic.binding = Some(Arc::new(Binding { logic, rules: vec![], program: None, seed: 1 }));
    reset(w);
}

/// Set initial collision before placing fighters. Lab reset and each new round restart the same stream.
pub(super) fn reset(w: &mut World) {
    let Some(binding) = w.stage_logic.binding.clone() else { return };
    if w.stage_logic.respawns.is_empty()
        && binding.logic.objects.iter().any(|o| o.respawn.is_some() || o.bounds.is_some())
    {
        w.stage_logic.respawns = Arc::from(w.stage.respawns.as_slice());
    }
    let mut run = StageLogic::new(&binding, w.setup.allow_hazards);
    if let Some(terrain) = &mut w.stage_run {
        for i in binding.logic.objects.iter().filter_map(|o| o.solid) {
            let solid = &mut terrain.solids[i as usize];
            solid.rotation = Default::default();
            solid.enabled = true;
            solid.fresh = false;
            if let Some(b) = terrain.boxes.iter_mut().find(|b| b.solid == i) {
                b.dead = false;
            }
        }
        w.scratch.solids = None;
    }
    place(w, &binding.logic, &mut run, true);
    w.stage_logic.run = Some(Box::new(run));
}

/// New pawns now have their capsule sizes, and the previous round's shrink has been undone.
pub(super) fn reset_anchors(w: &mut World) {
    if w.stage_logic.respawns.is_empty() {
        return;
    }
    let binding = w.stage_logic.binding.clone().expect("a bound stage");
    let mut run = w.stage_logic.run.take().expect("a stage reset");
    anchors::place(w, &binding.logic, &mut run);
    w.stage_logic.run = Some(run);
}

pub(super) fn solid_contact(w: &mut World, solid: u32, by: crate::actors::ActorRef) {
    let Some(binding) = &w.stage_logic.binding else { return };
    let Some(index) = binding.logic.objects.iter().position(|o| o.solid == Some(solid)) else { return };
    let (kind, actor, x, y, seq) = match by {
        crate::actors::ActorRef::Fighter(id) => {
            let b = &w.fighter(id).body;
            (Trigger::Contact, w.players.iter().position(|&f| f == id).map_or(-1, slot), b.x, b.y, -1)
        }
        crate::actors::ActorRef::Projectile(id) => {
            let Some(p) = w.actors.projectiles.get(id) else { return };
            (Trigger::Contact, w.players.iter().position(|&f| Some(f) == p.owner).map_or(-1, slot), p.x, p.y, p.seq)
        }
        crate::actors::ActorRef::Item(id) => {
            let Some(it) = w.actors.items.get(id) else { return };
            (Trigger::Item, -1, it.x, it.y, it.seq)
        }
        _ => return,
    };
    if let Some(run) = &mut w.stage_logic.run
        && run.objects[index].active
        && !run.events.iter().any(|e| e[0] == kind as i32 && e[1] == slot(index) && e[2] == actor && e[5] == seq)
    {
        run.event(kind, index, actor, crate::math::to_int32(x), crate::math::to_int32(y), seq);
    }
}

pub(super) fn ring_out(w: &mut World, f: FighterId) {
    if let Some(run) = &mut w.stage_logic.run
        && run.events.len() < MAX_EVENTS
        && let Some(i) = w.players.iter().position(|&id| id == f)
    {
        run.events.push([Trigger::RingOut as i32, -1, slot(i), 0, 0, 0, 0, 0]);
    }
}

fn running(w: &World) -> bool {
    !w.flow.match_over && (!w.setup.flow || w.flow.match_started)
}

pub(super) fn tick(w: &mut World) {
    let Some(mut run) = w.stage_logic.run.take() else { return };
    let binding = w.stage_logic.binding.clone().expect("a bound stage");
    run.signals.clear();
    if running(w) {
        run.tick = run.tick.wrapping_add(1);
        control::advance(w, &binding, &mut run);
        place(w, &binding.logic, &mut run, false);
        anchors::place(w, &binding.logic, &mut run);
        if run.fault.is_none() {
            emitters::advance(w, &binding.logic, &mut run);
        }
    }
    w.stage_logic.run = Some(run);
}

pub(super) fn collect(w: &mut World) {
    if !running(w) {
        return;
    }
    let Some(mut run) = w.stage_logic.run.take() else { return };
    let binding = w.stage_logic.binding.clone().expect("a bound stage");
    contacts::collect(w, &binding.logic, &mut run);
    w.stage_logic.run = Some(run);
}

fn translate(m: &mut stage::StageMoved, state: &ObjectState, reset: bool) {
    let (x, y) = (crate::real(state.x), crate::real(state.y));
    m.mx = if reset { 0.0 } else { x - m.dx };
    m.my = if reset { 0.0 } else { y - m.dy };
    m.dx = x;
    m.dy = y;
    m.vx = m.mx / DELTA_SECONDS;
    m.vy = m.my / DELTA_SECONDS;
}

fn place(w: &mut World, logic: &Logic, run: &mut StageLogic, reset: bool) {
    for (index, spec) in logic.objects.iter().enumerate() {
        let state = &mut run.objects[index];
        if spec.hazard && !w.setup.allow_hazards {
            state.set_active(false);
        }
        if state.waiting && !contacts::blocked(w, spec, state) {
            state.waiting = false;
            state.active = true;
            state.generation = state.generation.wrapping_add(1);
            state.health = spec.health;
            state.melee = 0;
            state.projectiles.clear();
            state.items.clear();
            state.occupants = 0;
        }
        if let Some(i) = spec.solid {
            stage::stage_solid_enable(w, i, state.active);
            let s = &mut w.stage_run.as_mut().expect("bound stage").solids[i as usize];
            let old = [crate::math::to_int32(s.m.dx), crate::math::to_int32(s.m.dy)];
            translate(&mut s.m, state, reset || s.fresh || !s.enabled);
            if let Some(angle) = super::rotation::turn(w, i, state.centidegrees) {
                state.centidegrees = angle;
            } else {
                // A failed sweep commits neither component of a combined move and turn.
                // Clear the kinematic step too, so no rider inherits a move that never happened.
                let s = &mut w.stage_run.as_mut().expect("bound stage").solids[i as usize];
                [state.x, state.y] = old;
                state.centidegrees = s.rotation.angle.unwrap_or_default();
                translate(&mut s.m, state, true);
                run.event(Trigger::Blocked, index, -1, old[0], old[1], 0);
            }
        }
        if let Some(i) = spec.platform
            && let Some(p) = w.stage_run.as_mut().and_then(|r| r.platforms.iter_mut().find(|p| p.index == i))
        {
            let state = &run.objects[index];
            translate(&mut p.m, state, reset);
            p.last_move_z = p.m.my;
            stage::place_platform(w, i);
        }
    }
}
