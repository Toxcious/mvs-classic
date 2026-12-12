//! FParticleEmitterInstance: spawning, the modules' spawn and update, ribbons and
//! the bounds. The particles live in a slot arena per emitter (a killed particle's slot takes the next one spawned,
//! as the build reuses its particle memory); `particles` holds the active slots in the build's index order.

use std::sync::Arc;

use mvs_math::hypot::{hypot2, hypot3};
use mvs_math::js::{fround, max, min};
use mvs_math::libm::{asin, atan2, cos, pow, sin};

use crate::distribution::{Params, sample, sample1};
use crate::math::{UNIT_X, UNIT_Z, V3, ZERO3, rows_to_euler, safe_normal};
use crate::random::RandomSource;
use crate::system::{Box3, SysState};
use crate::template::{
    BeamEnd, BeamMod, Completion, DynMethod, EmitterTemplate, EventType, Flip, Kind, Module, PF_COLLISION_HAS_OCCURRED,
    PF_COLLISION_IGNORE_CHECK, PF_DELAY_COLLISIONS, PF_FREEZE, PF_FREEZE_ROTATION, PF_FREEZE_TRANSLATION,
    PF_IGNORE_COLLISIONS, SubUvMethod, TrailSource,
};

mod beams;
mod ribbons;
mod spawning;

/// DELTA_SECONDS (the engine's measured frame time, a float) x 60: the step of the RelativeTime sum per 1 / 60 s.
fn rel_time_step() -> f64 {
    fround(0.0166668) * 60.0
}

/// FRibbonTypeDataPayload's chain types.
pub const R_FORCE: u8 = 0;
pub const R_DEAD: u8 = 1;
pub const R_MIDDLE: u8 = 2;
pub const R_START: u8 = 4;
pub const R_END: u8 = 8;

/// FRibbonTypeDataPayload: the chain type with the prev (newer) and next (older) links as slots, TrailIndex,
/// SpawnTime (RunningTime units), SpawnDelta, TiledU, SpawnedTessellationPoints, TriangleCount and
/// RenderingInterpCount (set by the draw), bInterpolatedSpawn and bMovementSpawned, Tangent and Up. A trail's START
/// is its newest particle; next walks to older ones down to the END.
#[derive(Clone, Debug)]
pub struct RibbonPayload {
    pub ty: u8,
    pub prev: Option<usize>,
    pub next: Option<usize>,
    pub trail: usize,
    pub spawn_time: f64,
    pub spawn_delta: f64,
    pub tiled_u: f64,
    pub points: f64,
    pub triangles: f64,
    pub interp_count: f64,
    pub interp: bool,
    pub moved: bool,
    pub tangent: V3,
    pub up: V3,
}

/// FBeam2TypeDataPayload as the beam Tick leaves it: SourcePoint / SourceTangent / SourceStrength, TargetPoint /
/// TargetTangent / TargetStrength, the noise frequency (Lock_Max_NumNoisePoints bits 12..23), Direction, StepSize,
/// Steps and TriangleCount; the noise points TargetNoisePoints (frequency + 1 vectors, floats), InterpolatedPoints
/// (InterpolationPoints > 0 without noise: Steps points along the Hermite from the source to the target, the last on
/// the target; TypeData Update 142bfdfd0) and TaperValues (TaperMethod not None: written once by TypeData Spawn
/// 142bfb770), floats.
#[derive(Clone, Debug)]
pub struct BeamPayload {
    pub src: V3,
    pub src_tan: V3,
    pub src_str: f64,
    pub tgt: V3,
    pub tgt_tan: V3,
    pub tgt_str: f64,
    pub freq: f64,
    pub noise: Vec<V3>,
    /// The noise distance scale (1 unless FrequencyDistance with bApplyNoiseScale sets it).
    pub noise_scale: f64,
    pub dir: V3,
    pub step: f64,
    pub steps: f64,
    pub tris: f64,
    pub pts: Vec<V3>,
    pub taper: Vec<f64>,
}

/// One particle (FBaseParticle with the payloads the ported modules keep).
#[derive(Clone, Debug)]
pub struct Particle {
    pub loc: V3,
    pub old: V3,
    pub vel: V3,
    pub base_vel: V3,
    pub size: V3,
    pub base_size: V3,
    pub color: [f64; 4],
    pub base_color: [f64; 4],
    pub rot: f64,
    pub rot_rate: f64,
    pub base_rot_rate: f64,
    pub rel_time: f64,
    pub one_over_life: f64,
    pub sub_image: f64,
    /// FFullSubUVPayload RandomImageTime.
    pub sub_time: f64,
    pub dyn_param: [f64; 4],
    /// CameraOffset payload Offset (reset to BaseOffset each tick) and BaseOffset.
    pub cam_offset: f64,
    pub cam_base: f64,
    /// The Flags counter PostSpawn stamps (ParticleCounter & 0x1ffffff).
    pub order: u32,
    /// FOrbitChainModuleInstancePayload: BaseOffset, Offset, Rotation (turns), BaseRotationRate, RotationRate,
    /// PreviousOffset.
    pub orb_base: V3,
    pub orbit: V3,
    pub orb_rot: V3,
    pub orb_base_rate: V3,
    pub orb_rate: V3,
    pub orb_prev: V3,
    /// FMeshRotationPayloadData (degrees; X roll, Y pitch, Z yaw): InitialOrientation, Rotation, RotationRate,
    /// RotationRateBase; and the alignment Euler the mesh PostSpawn / Tick add (EmitterInstance.alignMesh).
    pub mesh_init: V3,
    pub mesh_rot: V3,
    pub mesh_rate: V3,
    pub mesh_rate_base: V3,
    pub mesh_align: V3,
    /// Acceleration payload (UsedAcceleration).
    pub accel: V3,
    /// LocationDirect payload: LocationOffset at the spawn.
    pub direct: V3,
    pub rb: Option<RibbonPayload>,
    pub bm: Option<Box<BeamPayload>>,
    /// STATE_Particle_JustSpawned.
    pub just_spawned: bool,
    /// The Flags bits the port keeps (template.rs PF_*).
    pub flags: u32,
    /// The Collision payload: UsedCollisions, UsedDampingFactor, UsedDampingFactorRotation, Delay.
    pub coll: f64,
    pub coll_damp: V3,
    pub coll_damp_rot: V3,
    pub coll_delay: f64,
    /// Which particle this is in its emitter (a count of spawns): a ribbon's particle source knows a reused slot by it.
    pub(crate) uid: u64,
}

impl Particle {
    /// A new record as PreSpawn leaves it before the location and velocity.
    fn fresh() -> Particle {
        Particle {
            loc: ZERO3,
            old: ZERO3,
            vel: ZERO3,
            base_vel: ZERO3,
            size: ZERO3,
            base_size: ZERO3,
            color: [1.0; 4],
            base_color: [1.0; 4],
            rot: 0.0,
            rot_rate: 0.0,
            base_rot_rate: 0.0,
            rel_time: 0.0,
            one_over_life: 0.0,
            sub_image: 0.0,
            sub_time: 0.0,
            dyn_param: [1.0; 4],
            cam_offset: 0.0,
            cam_base: 0.0,
            order: 0,
            orb_base: ZERO3,
            orbit: ZERO3,
            orb_rot: ZERO3,
            orb_base_rate: ZERO3,
            orb_rate: ZERO3,
            orb_prev: ZERO3,
            mesh_init: ZERO3,
            mesh_rot: ZERO3,
            mesh_rate: ZERO3,
            mesh_rate_base: ZERO3,
            mesh_align: ZERO3,
            accel: ZERO3,
            direct: ZERO3,
            rb: None,
            bm: None,
            just_spawned: true,
            flags: 0,
            coll: 0.0,
            coll_damp: ZERO3,
            coll_damp_rot: ZERO3,
            coll_delay: 0.0,
            uid: 0,
        }
    }

    fn rb(&self) -> &RibbonPayload {
        self.rb.as_ref().expect("a ribbon particle")
    }

    fn rb_mut(&mut self) -> &mut RibbonPayload {
        self.rb.as_mut().expect("a ribbon particle")
    }
}

/// A ribbon trail's source state (the instance's per-trail arrays, zeroed by InitParameters): SourceTime, the
/// SpawnPerUnit remainder, SourceDistanceTraveled, the Current and Last source position, tangent and up, the
/// trail's OneOverMaxLifetime and Size, and SourceTimes / LastSourceTimes (0 without a particle source).
#[derive(Clone, Debug, Default)]
struct Trail {
    time: f64,
    rem: f64,
    dist: f64,
    cur: V3,
    cur_tan: V3,
    cur_up: V3,
    last: V3,
    last_tan: V3,
    last_up: V3,
    ooml: f64,
    size: f64,
    src_time: f64,
    last_src_time: f64,
    /// A particle source's held particle (SourceIndices[t], None for -1).
    held: Option<Held>,
}

/// A particle source's held particle: its slot and uid in the source emitter, and its Location and RelativeTime as
/// last read. GetParticleDirect reads the slot whether or not the particle lives, so a killed one stays where it died
/// (a new particle in its slot is not followed: the copy keeps the dead one's).
#[derive(Clone, Copy, Debug)]
struct Held {
    slot: usize,
    uid: u64,
    loc: V3,
    rel_time: f64,
}

/// The other emitter instances of the system, around the one ticking (a module reads them by EmitterName).
#[derive(Clone, Copy)]
pub struct Others<'a> {
    pub before: &'a [EmitterInstance],
    pub after: &'a [EmitterInstance],
}

impl Others<'_> {
    pub const NONE: Others<'static> = Others { before: &[], after: &[] };
}

/// The first emitter of the system named `name`: None, the emitter itself, or another.
enum Source<'a> {
    None,
    This,
    Other(&'a EmitterInstance),
}

/// What one source particle hands a LocationEmitter spawn (read before the new particle is written).
struct SourceParticle {
    loc: V3,
    vel: V3,
    rot: f64,
    mesh_rot: V3,
    rel_time: f64,
}

fn add3(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// One running emitter of a system instance.
#[derive(Debug)]
pub struct EmitterInstance {
    pub t: Arc<EmitterTemplate>,
    /// SecondsSinceCreation.
    pub secs: f64,
    /// EmitterTime; within the tick it has this tick's emitter delay taken off (what the modules sample).
    pub time: f64,
    loop_count: f64,
    duration: f64,
    cur_delay: f64,
    /// bEmitterIsDone (CheckEmitterFinished).
    pub done: bool,
    /// Deleted by the component (bKillOnCompleted / bKillOnDeactivate).
    pub dead: bool,
    pub fired: Vec<bool>,
    pub(crate) slots: Vec<Particle>,
    free: Vec<usize>,
    /// The active particles' slots, in index order.
    pub(crate) particles: Vec<usize>,
    leftover: f64,
    spawn_time: f64,
    last_selected: f64,
    travelled: f64,
    running: f64,
    last_tick: f64,
    trails: Vec<Trail>,
    counter: u32,
    spawn_tracking: f64,
    death_tracking: f64,
    /// The EventGenerator payload's collision count (pre-incremented once per HandleParticleCollision call).
    collision_tracking: f64,
    /// The ribbon's LastSelectedParticleIndex (+0x318: -1 in the ctor 142c66530, kept by InitParameters).
    trail_selected: f64,
    /// The next particle's uid.
    next_uid: u64,
    /// ParticleBoundingBox, None while not IsValid.
    pub bbox: Option<Box3>,
}

impl EmitterInstance {
    pub fn new(t: Arc<EmitterTemplate>, rng: &mut dyn RandomSource) -> EmitterInstance {
        let trails = t.ribbon.as_ref().map_or(0, |r| r.trails);
        let mut e = EmitterInstance {
            fired: vec![false; t.bursts.len()],
            t,
            secs: 0.0,
            time: 0.0,
            loop_count: 0.0,
            duration: 0.0,
            cur_delay: 0.0,
            done: false,
            dead: false,
            slots: Vec::new(),
            free: Vec::new(),
            particles: Vec::new(),
            leftover: 0.0,
            spawn_time: 0.0,
            last_selected: 0.0,
            travelled: 0.0,
            running: 0.0,
            last_tick: 0.0,
            trails: vec![Trail::default(); trails],
            counter: 0,
            spawn_tracking: 0.0,
            death_tracking: 0.0,
            collision_tracking: 0.0,
            trail_selected: -1.0,
            next_uid: 0,
            bbox: None,
        };
        e.setup_duration(rng);
        e
    }

    /// The live particles in index order.
    pub fn particles(&self) -> impl ExactSizeIterator<Item = &Particle> + '_ {
        self.particles.iter().map(|&s| &self.slots[s])
    }

    pub fn particle_count(&self) -> usize {
        self.particles.len()
    }

    /// The live particle at index `i`.
    pub fn particle(&self, i: usize) -> &Particle {
        &self.slots[self.particles[i]]
    }

    /// The particle in `slot` (a ribbon link).
    pub fn at_slot(&self, slot: usize) -> &Particle {
        &self.slots[slot]
    }

    /// The live particles' slots in index order.
    pub fn slots(&self) -> &[usize] {
        &self.particles
    }

    fn alloc(&mut self, p: Particle) -> usize {
        if let Some(s) = self.free.pop() {
            self.slots[s] = p;
            s
        } else {
            self.slots.push(p);
            self.slots.len() - 1
        }
    }

    /// Swap-removes the particle at index `i` (the last active one takes its place).
    fn remove_at(&mut self, i: usize) {
        let s = self.particles.swap_remove(i);
        self.free.push(s);
    }

    /// The component deletes the instance: its particles vanish.
    pub fn kill(&mut self) {
        self.dead = true;
        self.clear_particles();
    }

    /// Reactivation: InitParticles (142bf0750) gives a deleted instance a new one (LoopCount and the module payloads
    /// zero); then InitParameters (142c15640: SetupEmitterDuration again) and Init (142c14ad0: SpawnFraction,
    /// SecondsSinceCreation, EmitterTime and ParticleCounter zero, ResetBurstList, bEmitterIsDone cleared). A live
    /// instance keeps LoopCount, its payloads and its particles. The ribbon's InitParameters (142c75660) zeroes the
    /// per-trail arrays.
    pub fn reinit(&mut self, rng: &mut dyn RandomSource) {
        if self.dead {
            self.dead = false;
            self.loop_count = 0.0;
            self.running = 0.0;
            self.last_tick = 0.0;
            self.travelled = 0.0;
            self.last_selected = 0.0;
            self.trail_selected = -1.0;
            self.spawn_tracking = 0.0;
            self.death_tracking = 0.0;
            self.bbox = None;
        }
        self.setup_duration(rng);
        self.secs = 0.0;
        self.time = 0.0;
        self.leftover = 0.0;
        self.counter = 0;
        self.fired.fill(false);
        self.done = false;
        if let Some(r) = self.t.ribbon.as_ref() {
            self.trails = vec![Trail::default(); r.trails];
        }
    }

    /// Every particle gone at once.
    pub fn clear_particles(&mut self) {
        for &s in &self.particles {
            self.free.push(s);
            if let Some(r) = self.slots[s].rb.as_mut() {
                r.prev = None;
                r.next = None;
            }
        }
        self.particles.clear();
    }

    /// SetupEmitterDuration (142c1ebe0): CurrentDelay = EmitterDelay (with the range, a random point from
    /// EmitterDelayLow); EmitterDuration = the duration (with the range, a random point from EmitterDurationLow) plus
    /// CurrentDelay, less CurrentDelay again from the first loop on with bDelayFirstLoopOnly and EmitterLoops not 1.
    fn setup_duration(&mut self, rng: &mut dyn RandomSource) {
        let t = &self.t;
        self.cur_delay = if t.delay_range { (t.delay - t.delay_low) * rng.next_f64() + t.delay_low } else { t.delay };
        let base =
            if t.duration_range { (t.duration - t.duration_low) * rng.next_f64() + t.duration_low } else { t.duration };
        let mut d = base + self.cur_delay;
        if self.loop_count == 1.0 && t.delay_first_loop_only && t.loops != 1.0 {
            d -= self.cur_delay;
        }
        self.duration = d;
    }

    /// FParticleEmitterInstance::HasCompleted (142c14620): every loop played (EmitterLoops 0 never ends) and no
    /// particles.
    pub fn has_completed(&self) -> bool {
        let t = &self.t;
        t.loops != 0.0 && !(self.secs < t.loops * self.duration) && self.particles.is_empty()
    }

    /// Tick_EmitterTimeSetup (142c26e00), with or without bUseLegacyEmitterTime; returns the delay taken off
    /// EmitterTime until the tick ends.
    fn time_setup(&mut self, dt: f64, rng: &mut dyn RandomSource) -> f64 {
        self.secs += dt;
        let mut looped = false;
        if !self.t.legacy_time {
            self.time += dt;
            looped = self.duration > 0.0 && self.time >= self.duration;
        } else {
            self.time = self.secs;
            if self.duration > 1e-4 {
                self.time = self.secs % self.duration;
                looped = self.duration <= self.secs - self.loop_count * self.duration;
            }
        }
        let mut delay = self.cur_delay;
        if looped {
            self.loop_count += 1.0;
            self.fired.fill(false);
            if !self.t.legacy_time {
                self.time -= self.duration;
            }
            if self.t.recalc_each_loop || (self.t.delay_first_loop_only && self.loop_count == 1.0) {
                self.setup_duration(rng);
            }
        }
        if self.t.delay_first_loop_only && self.loop_count > 0.0 {
            delay = 0.0;
        }
        self.time -= delay;
        delay
    }

    /// Tick (mesh 142c266a0): time setup, KillParticles, ResetParticleParameters, module updates,
    /// Tick_SpawnParticles, UpdateOrbitData, UpdateBoundingBox, FinalUpdate, CheckEmitterFinished.
    pub fn tick(&mut self, dt: f64, sys: &mut SysState, others: Others, rng: &mut dyn RandomSource) {
        if self.dead {
            return;
        }
        let t = self.t.clone();
        if t.ribbon.is_some() {
            return self.tick_ribbon(dt, sys, others, rng);
        }
        if t.beam.is_some() {
            return self.tick_beam(dt, sys, others, rng);
        }
        if t.mesh_align != 0 {
            for &s in &self.particles {
                align_mesh(t.mesh_align, &mut self.slots[s]);
            }
        }
        let first = self.secs <= 0.0;
        let delay = self.time_setup(dt, rng);
        // KillParticles (142c181b0): from the last active index down, a particle past RelativeTime 1 swaps with the
        // last active one; each counted and reported to an EPET_Death entry.
        let mut i = self.particles.len();
        while i > 0 {
            i -= 1;
            let p = &self.slots[self.particles[i]];
            if p.rel_time <= 1.0 {
                continue;
            }
            if !t.death_events.is_empty() {
                self.death_tracking += 1.0;
                let n = self.death_tracking;
                for ev in &t.death_events {
                    if ev.freq == 0.0 || n % ev.freq == 0.0 {
                        sys.push_event(&ev.name, EventType::Death, p.loc, p.vel, self.time);
                    }
                }
            }
            self.remove_at(i);
        }
        self.reset_params(dt);
        self.update_all(dt, sys, rng);
        let active = sys.active
            && self.time >= 0.0
            && (t.loops == 0.0 || self.loop_count < t.loops || self.secs < t.loops * self.duration || first);
        if active {
            self.spawn_rate_and_bursts(dt, sys, others, rng);
        }
        if t.orbit_scale.is_some() && !self.particles.is_empty() {
            self.update_orbit_data(dt);
        }
        // UpdateBoundingBox (sprite 142c2ad30, mesh 142c2b4c0): OldLocation = Location, then the integration, except
        // for a particle spawned this tick without legacy spawning; the mesh rotation payload turns every particle.
        // Freeze stops both, FreezeTranslation the move, FreezeRotation the turns (the Collision completion flags).
        for &s in &self.particles {
            let p = &mut self.slots[s];
            p.old = p.loc;
            let f = p.flags;
            if !p.just_spawned || t.legacy_spawn {
                if f & (PF_FREEZE | PF_FREEZE_TRANSLATION) == 0 {
                    p.loc[0] += dt * p.vel[0];
                    p.loc[1] += dt * p.vel[1];
                    p.loc[2] += dt * p.vel[2];
                }
                if f & (PF_FREEZE | PF_FREEZE_ROTATION) == 0 {
                    p.rot += dt * p.rot_rate;
                }
            }
            p.just_spawned = false;
            if f & (PF_FREEZE | PF_FREEZE_ROTATION) == 0 {
                for c in 0..3 {
                    p.mesh_rot[c] += dt * p.mesh_rate[c];
                }
            }
        }
        if !sys.fixed_box && !self.particles.is_empty() {
            self.update_box(sys);
        }
        if !t.final_mods.is_empty() {
            self.final_update(dt, sys, rng);
        }
        // CheckEmitterFinished (142c0ac00).
        if self.particles.is_empty() {
            let past = t.bursts.last().is_none_or(|b| b.time < self.time);
            if past && (self.has_completed() || (t.max_rate == 0.0 && t.duration == 0.0 && t.loops == 0.0)) {
                self.done = true;
            }
        }
        self.time += delay;
    }

    /// Tick_ModuleFinalUpdate: SourceMovement (142c0f270): Location += SourceMovementScale(RelativeTime) x
    /// (ComponentToWorld.Translation - OldPosition), for a particle older than about two frames.
    fn final_update(&mut self, dt: f64, sys: &SysState, rng: &mut dyn RandomSource) {
        let d = [sys.loc[0] - sys.old_pos[0], sys.loc[1] - sys.old_pos[1], sys.loc[2] - sys.old_pos[2]];
        let dt32 = fround(dt * rel_time_step());
        let t = self.t.clone();
        for &mi in &t.final_mods {
            let Module::SourceMovement { scale } = &t.mods[mi] else { continue };
            for &s in &self.particles {
                let p = &mut self.slots[s];
                if !source_movement_aged(p.rel_time, p.one_over_life, dt32) {
                    continue;
                }
                let k = sample(scale, p.rel_time, &sys.params, rng);
                for c in 0..3 {
                    p.loc[c] += k[c] * d[c];
                }
            }
        }
    }

    /// ResetParticleParameters (142c1adf0): Size = |BaseSize|, velocity, rotation rate, colour, the mesh rotation
    /// rate and the CameraOffset payload back to their bases; RelativeTime += DeltaTime x OneOverMaxLifetime, a
    /// float32 sum of float32 products whose step is DELTA_SECONDS per 1 / 60 s of dt. Orbit payload:
    /// PreviousOffset = Offset, Offset = BaseOffset, RotationRate = BaseRotationRate.
    fn reset_params(&mut self, dt: f64) {
        let orbit = self.t.orbit_scale.is_some();
        let dt32 = fround(dt * rel_time_step());
        for &s in &self.particles {
            let p = &mut self.slots[s];
            p.vel = p.base_vel;
            p.size = p.base_size.map(f64::abs);
            p.color = p.base_color;
            p.rot_rate = p.base_rot_rate;
            p.mesh_rate = p.mesh_rate_base;
            p.cam_offset = p.cam_base;
            p.rel_time = fround(p.rel_time + fround(dt32 * p.one_over_life));
            if orbit {
                p.orb_prev = p.orbit;
                p.orbit = p.orb_base;
                p.orb_rate = p.orb_base_rate;
            }
        }
    }
}

/// A beam end's tangent: the X axis `x` (Direct, Emitter), else the Tangent at RelativeTime, through TransformVector
/// unless Distribution or absolute.
fn beam_tangent(e: &BeamEnd, rel: f64, x: V3, sys: &SysState, rng: &mut dyn RandomSource) -> V3 {
    if e.tan_method == 0 || e.tan_method == 3 {
        return x;
    }
    let v = sample(&e.tangent, rel, &sys.params, rng);
    if e.tan_method == 2 || e.absolute { v } else { sys.transform_vector(v) }
}

/// A BeamModifier slot on an end's point (in place) and strength (the answer).
fn beam_modify(
    m: Option<&BeamMod>,
    pt: &mut V3,
    strength: f64,
    et: f64,
    pp: &Params,
    rng: &mut dyn RandomSource,
) -> f64 {
    let Some(m) = m else { return strength };
    if m.flags & 1 != 0 {
        let v = sample(&m.pos, et, pp, rng);
        for c in 0..3 {
            pt[c] = if m.flags & 2 != 0 { pt[c] * v[c] } else { pt[c] + v[c] };
        }
    }
    if m.flags & 0x10 != 0 {
        let s = sample1(&m.str, et, pp, rng);
        return if m.flags & 0x20 != 0 { strength * s } else { strength + s };
    }
    strength
}

/// A beam end's point: the user array's entry `i` ([0] past its end), the component, the actor, else the point
/// distribution at EmitterTime (through ComponentToWorld unless absolute).
fn beam_resolve(
    e: &BeamEnd,
    user: Option<&Vec<V3>>,
    i: usize,
    et: f64,
    sys: &SysState,
    rng: &mut dyn RandomSource,
) -> V3 {
    let at = match e.method {
        1 => user.filter(|u| !u.is_empty()).map(|u| *u.get(i).unwrap_or(&u[0])),
        2 => Some(sys.loc),
        4 if e.name != "None" => sys.beam_actors.iter().find(|(n, _)| *n == e.name).and_then(|(_, at)| *at),
        _ => None,
    };
    if let Some(at) = at {
        return at;
    }
    let v = sample(&e.point, et, &sys.params, rng);
    if e.absolute { v } else { sys.to_world(true, v) }
}

/// The TypeData Update's InterpolatedPoints k = 1 .. `n` at t = k / n on FMath::CubicInterp(source, source tangent x
/// source strength, target, target tangent x target strength), a small tangent taken as `x`.
fn interp_points(bm: &mut BeamPayload, n: usize, x: V3) {
    let st = if small_tangent(bm.src_tan) { x } else { bm.src_tan };
    let tt = if small_tangent(bm.tgt_tan) { x } else { bm.tgt_tan };
    let inv = 1.0 / n as f64;
    for k in 1..=n {
        let a = k as f64 * inv;
        let a2 = a * a;
        let a3 = a2 * a;
        let (h00, h10, h11, h01) = (2.0 * a3 - 3.0 * a2 + 1.0, a3 - 2.0 * a2 + a, a3 - a2, 3.0 * a2 - 2.0 * a3);
        for c in 0..3 {
            bm.pts[k - 1][c] =
                fround(h00 * bm.src[c] + h10 * st[c] * bm.src_str + h11 * tt[c] * bm.tgt_str + h01 * bm.tgt[c]);
        }
    }
}

/// Every component of the tangent within 1e-4.
fn small_tangent(v: V3) -> bool {
    v[0].abs() <= 1e-4 && v[1].abs() <= 1e-4 && v[2].abs() <= 1e-4
}

/// A new ribbon payload (START, unlinked).
#[allow(clippy::too_many_arguments)]
fn new_payload(
    trail: usize,
    spawn_time: f64,
    spawn_delta: f64,
    points: f64,
    tangent: V3,
    up: V3,
    interp: bool,
    moved: bool,
) -> RibbonPayload {
    RibbonPayload {
        ty: R_START,
        prev: None,
        next: None,
        trail,
        spawn_time,
        spawn_delta,
        tiled_u: 0.0,
        points,
        triangles: 0.0,
        interp_count: 0.0,
        interp,
        moved,
        tangent,
        up,
    }
}

fn clamp_abs(v: f64, mx: f64) -> f64 {
    min(max(v, -mx), mx)
}

/// The cylinder's unit direction draw: one random per axis, X Y Z.
fn cylinder_dir(pos: &[bool; 3], neg: &[bool; 3], rng: &mut dyn RandomSource) -> V3 {
    let mut out = [0.0; 3];
    for c in 0..3 {
        let r = rng.next_f64();
        out[c] = if pos[c] && neg[c] {
            r * 2.0 - 1.0
        } else if pos[c] {
            r
        } else if neg[c] {
            -r
        } else {
            0.0
        };
    }
    out
}

/// A mesh emitter with PSA_Velocity (1) or PSA_AwayFromCenter (2) (mesh PostSpawn 142c19990, mesh Tick 142c266a0):
/// the alignment Euler of FQuat::FindBetweenNormals((1, 0, 0), Dir) (14135d040, Rotator 14136e550), Dir the
/// Velocity or the Location, normalised above a squared length of 1e-8.
fn align_mesh(mode: u8, p: &mut Particle) {
    let d = if mode == 2 { p.loc } else { p.vel };
    let (mut x, mut y, mut z) = (d[0], d[1], d[2]);
    let l2 = x * x + y * y + z * z;
    if l2 > 1e-8 {
        let k = 1.0 / l2.sqrt();
        x *= k;
        y *= k;
        z *= k;
    }
    let (mut qy, mut qz, mut qw) = (-z, y, 1.0 + x);
    if qw < 1e-6 {
        (qy, qz, qw) = (0.0, 1.0, 0.0);
    }
    let n = 1.0 / (qy * qy + qz * qz + qw * qw).sqrt();
    qy *= n;
    qz *= n;
    qw *= n;
    let r = 180.0 / std::f64::consts::PI;
    let st = -qw * qy;
    let yaw = atan2(2.0 * qw * qz, 1.0 - 2.0 * (qy * qy + qz * qz)) * r;
    let e = &mut p.mesh_align;
    if !(-0.4999995..=0.4999995).contains(&st) {
        e[0] = if st < 0.0 { -yaw } else { yaw };
        e[1] = if st < 0.0 { -90.0 } else { 90.0 };
    } else {
        e[0] = atan2(-2.0 * qy * qz, 1.0 - 2.0 * qy * qy) * r;
        e[1] = asin(2.0 * st) * r;
    }
    e[2] = yaw;
}

/// UParticleModuleSubUV::DetermineImageIndex (142c0d4f0), the random modes: the particle keeps its image unless
/// RandomImageTime is 0, its RelativeTime has moved past it since the last pick, or there was no pick; a pick is
/// trunc(rand x SubImages).
fn random_image(t: &EmitterTemplate, p: &mut Particle, rng: &mut dyn RandomSource) -> f64 {
    let rt = t.random_time.unwrap_or(0.0);
    if rt != 0.0 && !(p.rel_time - p.sub_time > rt) && p.sub_time != 0.0 {
        return p.sub_image;
    }
    p.sub_time = p.rel_time;
    let n = t.sub_h * t.sub_v;
    if n > 0.0 { (rng.next_f64() * n).trunc() } else { 0.0 }
}

/// A module's Update on one particle (and the spawn half of the ones whose Spawn runs it).
#[allow(clippy::too_many_arguments)]
fn update(
    t: &EmitterTemplate,
    m: &Module,
    time: f64,
    p: &mut Particle,
    dt: f64,
    sys: &SysState,
    rng: &mut dyn RandomSource,
    spawning: bool,
) {
    let pr = &sys.params;
    match m {
        Module::Orbit { offset, rotation, rate } => {
            // Update 142c61120, per option with bProcessDuringUpdate.
            if offset.update {
                let v = sample(&offset.amount, if offset.emitter_time { time } else { p.rel_time }, pr, rng);
                for c in 0..3 {
                    p.orb_prev[c] = p.orbit[c];
                    p.orbit[c] += v[c];
                }
            }
            if rotation.update {
                let v = sample(&rotation.amount, if rotation.emitter_time { time } else { p.rel_time }, pr, rng);
                for c in 0..3 {
                    p.orb_rot[c] += v[c];
                }
            }
            if rate.update {
                let v = sample(&rate.amount, if rate.emitter_time { time } else { p.rel_time }, pr, rng);
                for c in 0..3 {
                    p.orb_rate[c] += v[c];
                }
            }
        }
        Module::ColorOverLife { color, alpha } => {
            // Update 142c5fb10: Color (not BaseColor) = the curves at RelativeTime.
            let c = sample(color, p.rel_time, pr, rng);
            p.color[3] = sample1(alpha, p.rel_time, pr, rng);
            p.color[0] = c[0];
            p.color[1] = c[1];
            p.color[2] = c[2];
        }
        Module::ColorScaleOverLife { emitter_time, color, alpha } => {
            let tt = if *emitter_time { time } else { p.rel_time };
            let c = sample(color, tt, pr, rng);
            let a = sample1(alpha, tt, pr, rng);
            p.color[0] *= c[0];
            p.color[1] *= c[1];
            p.color[2] *= c[2];
            p.color[3] *= a;
        }
        Module::SizeMultiplyLife { mult, axes } => {
            let s = sample(mult, p.rel_time, pr, rng);
            for c in 0..3 {
                if axes[c] {
                    p.size[c] *= s[c];
                }
            }
        }
        Module::SubUV { index } => {
            // Update 142c2aac0: skips None, the random modes while RandomImageChanges is 0 and a particle past
            // RelativeTime 1. Linear: trunc(SubImageIndex(RelativeTime)); the others unrounded.
            if t.interp == SubUvMethod::None || p.rel_time > 1.0 {
                return;
            }
            if matches!(t.interp, SubUvMethod::Random | SubUvMethod::RandomBlend) {
                if t.random_changes != 0.0 && t.random_time.is_some() {
                    p.sub_image = random_image(t, p, rng);
                }
                return;
            }
            let i = sample1(index, p.rel_time, pr, rng);
            p.sub_image = if t.interp == SubUvMethod::Linear { i.trunc() } else { i };
        }
        Module::SubUvMovie { .. } => {
            // SubUV's Update (142c2aac0, inherited): the same skips, then the module's own DetermineImageIndex.
            if t.interp == SubUvMethod::None || p.rel_time > 1.0 {
                return;
            }
            if matches!(t.interp, SubUvMethod::Random | SubUvMethod::RandomBlend) && t.random_changes == 0.0 {
                return;
            }
            p.sub_image = movie_image(t, m, time, p, dt, sys, rng);
        }
        Module::LocationDirect { location, scale, .. } => {
            // Update 142c60580: the target = Location(RelativeTime) (through ComponentToWorld unless local) + the
            // payload; Diff = target - Location; with S = ScaleFactor(RelativeTime).X: Velocity = Diff x S / DeltaTime
            // (0 when DeltaTime is not above 0) and Location += Diff x (1 - S). The tick's integration then moves the
            // particle by Velocity x DeltaTime, onto the target.
            let v = sample(location, p.rel_time, pr, rng);
            let n = if t.local { v } else { sys.to_world(true, v) };
            let sc = sample1(scale, p.rel_time, pr, rng);
            let inv = if dt > 0.0 { 1.0 / dt } else { 0.0 };
            for c in 0..3 {
                let d = n[c] + p.direct[c] - p.loc[c];
                p.vel[c] = d * sc * inv;
                p.loc[c] += d * (1.0 - sc);
            }
        }
        // Unverified: UParticleModuleMeshRotationRateOverLife::Update (4.26 from memory, not read in the exe): v =
        // RotRate at RelativeTime; bScaleRotRate multiplies the mesh rotation payload's RotationRate by v, else adds
        // v x 360 (turns to degrees, as MeshRotationRate's Spawn). The rate is taken as reset to RotationRateBase each
        // tick, as the sprite RotationRate is.
        Module::MeshRotationRateOverLife { rate, scale } => {
            let v = sample(rate, p.rel_time, pr, rng);
            for c in 0..3 {
                if *scale {
                    p.mesh_rate[c] *= v[c];
                } else {
                    p.mesh_rate[c] += v[c] * 360.0;
                }
            }
        }
        Module::ParameterDynamic { params } => {
            // Spawn / update (142c5cb30, 142c61360).
            for (i, d) in params.iter().enumerate() {
                if !spawning && d.spawn_only {
                    continue;
                }
                if d.method == DynMethod::AutoSet {
                    continue;
                }
                let mut v = if d.sampled {
                    sample1(&d.value, if d.emitter_time { time } else { p.rel_time }, pr, rng)
                } else {
                    1.0
                };
                match d.method {
                    DynMethod::VelocityX => v *= p.vel[0],
                    DynMethod::VelocityY => v *= p.vel[1],
                    DynMethod::VelocityZ => v *= p.vel[2],
                    DynMethod::VelocityMag => v *= hypot3(p.vel[0], p.vel[1], p.vel[2]),
                    _ => {}
                }
                p.dyn_param[i] = v;
            }
        }
        Module::CameraOffset { offset, spawn_only } => {
            // Update 142c5e300 (DirectSet): Offset = CameraOffset(RelativeTime), unscaled, unless bSpawnTimeOnly.
            if !*spawn_only {
                p.cam_offset = sample1(offset, p.rel_time, pr, rng);
            }
        }
        Module::Acceleration { world, .. } => {
            // Update 142c27850: Velocity and BaseVelocity += the payload x DeltaTime.
            let a = if t.local && *world { sys.inverse_transform_vector(p.accel) } else { p.accel };
            for c in 0..3 {
                p.vel[c] += a[c] * dt;
                p.base_vel[c] += a[c] * dt;
            }
        }
        Module::AccelerationOverLifetime { accel, world } => {
            // UParticleModuleAccelerationOverLifetime::Update: a = AccelOverLife(RelativeTime), through this tick's
            // ComponentToWorld.InverseTransformVector for bAlwaysInWorldSpace in a local emitter; Velocity and
            // BaseVelocity += a x DeltaTime.
            // Unverified: 4.26's Update, not read in the exe.
            let s = sample(accel, p.rel_time, pr, rng);
            let a = if t.local && *world { sys.inverse_transform_vector(s) } else { s };
            for c in 0..3 {
                p.vel[c] += a[c] * dt;
                p.base_vel[c] += a[c] * dt;
            }
        }
        Module::AccelerationDrag { drag } => {
            let k = sample1(drag, p.rel_time, pr, rng);
            for c in 0..3 {
                let d = -p.vel[c] * k * dt;
                p.vel[c] += d;
                p.base_vel[c] += d;
            }
        }
        Module::RotationRateMultiplyLife { mult } => {
            p.rot_rate *= sample1(mult, p.rel_time, pr, rng);
        }
        Module::SizeScale { scale } => {
            // Unverified: UParticleModuleSizeScale::Update from the stock 4.26 source, not read in the exe: Size =
            // BaseSize x SizeScale(RelativeTime), replacing what the modules before it set.
            let s = sample(scale, p.rel_time, pr, rng);
            for c in 0..3 {
                p.size[c] = p.base_size[c] * s[c];
            }
        }
        Module::SizeScaleBySpeed { speed, max: mx } => {
            // Update 142c62b20 (ctor 142c34a30, vtable 1442cacd8): speed = |Velocity| (not BaseVelocity), s =
            // min(max(SpeedScale x speed, 1.0), MaxScale) per axis (the 1.0 lower bound at 143a4f22c, the max first),
            // Size = (|BaseSize.X| x sx, |BaseSize.Y| x sy, |BaseSize.Z|): it overwrites what an earlier module did to
            // Size. The ctor writes MaxScale (1, 1) and leaves SpeedScale at the zeroed CDO's (0, 0).
            let v = p.vel;
            let sp = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let sx = min(max(speed[0] * sp, 1.0), mx[0]);
            let sy = min(max(speed[1] * sp, 1.0), mx[1]);
            let b = p.base_size;
            p.size = [b[0].abs() * sx, b[1].abs() * sy, b[2].abs()];
        }
        Module::RotationOverLifetime { over, scale } => {
            // UParticleModuleRotationOverLifetime::Update (142c2a8f0; Spawn is the empty stub): every tick v =
            // RotationOverLife at RelativeTime; with Scale (+0x60 bit 0, true from the ctor 142c061b0) the particle's
            // current Rotation x (v x 6.2831855, the float at 143ba2b30), else Rotation + v x 6.2831855. Per tick,
            // not per second: the result follows the frame rate, and a scaled Rotation of 0 stays 0. Kept in float32
            // as the build's field is.
            let v = fround(fround(sample1(over, p.rel_time, pr, rng)) * TWO_PI_F);
            p.rot = if *scale { fround(fround(p.rot) * v) } else { fround(fround(p.rot) + v) };
        }
        Module::MeshRotationRateMultiplyLife { mult } => {
            // (the Spawn's rule, on the rate ResetParticleParameters put back to RotationRateBase)
            let v = sample(mult, p.rel_time, pr, rng);
            for c in 0..3 {
                p.mesh_rate[c] *= v[c];
            }
        }
        Module::AccelerationConstant { accel, world } => {
            // Unverified: UParticleModuleAccelerationConstant::Update (the 4.26 source from memory): Velocity and
            // BaseVelocity += the Spawn's vector x DeltaTime, through this tick's transform.
            let a = if t.local && *world { sys.inverse_transform_vector(*accel) } else { *accel };
            for c in 0..3 {
                p.vel[c] += a[c] * dt;
                p.base_vel[c] += a[c] * dt;
            }
        }
        Module::AttractorPoint { position, world_position, range, by_distance, strength, neg, pos, base } => {
            // UParticleModuleAttractorPoint::Update (142c29560).
            let a = sample(position, time, pr, rng);
            let xf = !t.local && !*world_position;
            let mut at = a;
            if xf {
                at = add3(sys.transform_vector(a), sys.loc);
            }
            let sc = if xf { hypot3(sys.scale[0], sys.scale[1], sys.scale[2]) } else { 3f64.sqrt() };
            let rg = sample1(range, time, pr, rng) * sc;
            let mut d = [at[0] - p.loc[0], at[1] - p.loc[1], at[2] - p.loc[2]];
            let sq = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            let dist = sq.sqrt();
            if dist > rg {
                return;
            }
            let mut str = if *by_distance {
                if rg != 0.0 { sample1(strength, (rg - dist) / rg, pr, rng) } else { 0.0 }
            } else {
                sample1(strength, time, pr, rng)
            };
            if xf {
                str *= hypot3(sys.scale[0], sys.scale[1], sys.scale[2]);
            }
            if sq > 1e-8 {
                for x in &mut d {
                    *x /= dist;
                }
            }
            if str < 0.0 {
                str = -str;
                for x in &mut d {
                    *x = -*x;
                }
            }
            for c in 0..3 {
                let lo = if neg[c] { -1.0 } else { 0.0 };
                let hi = if pos[c] { 1.0 } else { 0.0 };
                let v = min(max(d[c], lo), hi) * str * dt;
                p.vel[c] += v;
                if *base {
                    p.base_vel[c] += v;
                }
            }
        }
        Module::VelocityOverLifetime { absolute, vel } => {
            if *absolute {
                let s = sample(vel, p.rel_time, pr, rng);
                p.vel = if t.local { s } else { sys.sim_vector(s) };
            } else {
                let v = sample(vel, p.rel_time, pr, rng);
                for c in 0..3 {
                    p.vel[c] *= v[c];
                }
            }
        }
        _ => {}
    }
}

/// RotationOverLifetime's turns to radians (the float at 143ba2b30).
const TWO_PI_F: f64 = std::f32::consts::TAU as f64;

fn cross3(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Normalised in place when its length is above 1e-8.
fn unit3(a: &mut V3) {
    let l = hypot3(a[0], a[1], a[2]);
    if l > 1e-8 {
        for x in a.iter_mut() {
            *x /= l;
        }
    }
}

/// particle_source's work on the source emitter `src` (the ribbon itself or another), the trails taken out of the
/// ribbon. A held particle is a copy refreshed from its slot while the slot holds it: GetParticleDirect reads the slot
/// whether or not the particle lives, so a killed one stays where it died; a new particle in its slot is not followed.
#[allow(clippy::too_many_arguments)]
fn held_source(
    src: &EmitterInstance,
    ts: &TrailSource,
    trails: &mut [Trail],
    sel: &mut f64,
    ti: usize,
    sys: &SysState,
    rng: &mut dyn RandomSource,
) -> V3 {
    let n = src.particles.len();
    if n == 0 {
        return sys.loc;
    }
    if let Some(h) = trails[ti].held.as_mut()
        && let Some(p) = src.slots.get(h.slot)
        && p.uid == h.uid
    {
        h.loc = p.loc;
        h.rel_time = p.rel_time;
    }
    if trails[ti].held.is_some_and(|h| h.rel_time > 1.0) {
        trails[ti].held = None;
    }
    if trails[ti].held.is_none() {
        let i = if ts.random {
            (rng.next_f64() * n as f64).trunc()
        } else {
            *sel += 1.0;
            if *sel >= n as f64 {
                *sel = 0.0;
            }
            loop {
                let uid = src.slots[src.particles[*sel as usize]].uid;
                let taken = trails.iter().enumerate().any(|(k, s)| k != ti && s.held.is_some_and(|h| h.uid == uid));
                if !taken {
                    break;
                }
                *sel += 1.0;
                if *sel >= n as f64 {
                    *sel = -1.0;
                    break;
                }
            }
            *sel
        };
        trails[ti].held = (i >= 0.0).then(|| {
            let slot = src.particles[i as usize];
            let p = &src.slots[slot];
            Held { slot, uid: p.uid, loc: p.loc, rel_time: p.rel_time }
        });
    }
    let s = &mut trails[ti];
    match s.held {
        None => {
            s.src_time = 0.0;
            sys.loc
        }
        Some(h) => {
            s.src_time = h.rel_time;
            if src.t.local { add3(h.loc, sys.loc) } else { h.loc }
        }
    }
}

/// A world point into a local emitter's simulation space (InverseTransformPosition); a world emitter's unchanged.
fn from_world(local: bool, sys: &SysState, w: V3) -> V3 {
    if !local {
        return w;
    }
    sys.inverse_transform_vector([w[0] - sys.loc[0], w[1] - sys.loc[1], w[2] - sys.loc[2]])
}

/// UParticleModuleCollision::Update (142c5e3e0) in the module's place in the update list, per particle:
/// - skipped with Freeze, IgnoreCollisions, FreezeTranslation or FreezeRotation; with DelayCollisions while
///   RelativeTime < Delay, then the flag goes. Neither RelativeTime past 1 nor UsedCollisions is tested;
/// - Location = Location + Velocity x DeltaTime (UpdateBoundingBox moves it after the modules) and OldLocation, both
///   through ComponentToWorld (with scale) in a local emitter; Direction = their difference normalised; Size =
///   Particle.Size x the component's Scale3D; End = Location + Direction x Size / DirScalar (3.5, the class default);
/// - Extent: a mesh emitter's mesh bounds BoxExtent x Size (bCollisionsConsiderPartilceSize: Unverified, taken as the
///   type data's 4.26 class default true, no emitter here sets it), else 0: a box sweep in place of the line trace;
/// - the distance gate (MaxCollisionDistance below 2097152, class default 1000): a particle whose End is not within
///   MaxCollisionDistance / LODFactor of the view (LODFactor: the view's FOV / 90, PC +0x2e8 at 142b59fe5; the view of
///   the last drawn frame, SysState.collision_view) gets IgnoreCollisions for life. Batcave's camera (arm 6000 at
///   least, FOV 26) puts every PS_Droplets drop out of reach, so no drop collides, as in the build;
/// - the trace from OldLocation to End. What it meets is the stage's horizontal surfaces from above (SysState.surfaces:
///   the floor and the solids stood on), not the drawn geometry, the fighters or the actors (the build traces the
///   world's collision channels): Normal (0, 0, 1), the hit where the line (a sweep: the box's bottom, its footprint
///   against the surface's rect) meets the plane, Hit.Location the line's point (the box centre), Hit.Time its fraction;
/// - a hit: every normal here is vertical (bOnlyVerticalNormalsDecrementCount counts it) and no surface is a Pawn or a
///   trigger, so UsedCollisions--. Below 1: Location = Hit.Location (back through the inverse transform in a local
///   emitter), then EPCC_Kill (RelativeTime past 1: KillParticles takes it next tick) or the option's flags. Else the
///   bounce: BaseVelocity mirrored by the normal x UsedDampingFactor, BaseRotationRate x UsedDampingFactorRotation.X,
///   the mesh rotation payload's RotationRateBase x UsedDampingFactorRotation, Velocity = 0 and Location += Direction
///   mirrored x |Location - OldLocation| x UsedDampingFactor x (1 - Hit.Time) (a local emitter's in world space
///   through ComponentToWorld and back). Then the EventGenerator's EPET_Collision entries report the hit's location
///   (Frequency as the spawn entries; the particle's velocity, the EmitterTime), a killed particle's too, and the
///   particle gets CollisionHasOccurred.
///
/// Unverified: the local-space bounce's transforms follow the 4.26 source (the exe's branch "does the same through
/// ComponentToWorld", not read step by step); bApplyPhysics' impulse has nothing to push here.
/// Deviation: the 0.1 s LastRenderTime gate (bCollideOnlyIfVisible) and the box test once in 31 updates (more than 7
/// live, bounds grown by the reach x 1.075: it fails only when every particle would) are not ported; nor the kill
/// removing the particle at once inside the Update (here at the next KillParticles: drawn one more frame at the hit),
/// nor a zero-length move's trace (the exe traces to Location with a zero Direction; here no trace).
#[allow(clippy::too_many_arguments)]
fn collide(
    t: &EmitterTemplate,
    done: Completion,
    reach: f64,
    p: &mut Particle,
    dt: f64,
    sys: &mut SysState,
    tracking: &mut f64,
    time: f64,
) {
    if p.flags & PF_COLLISION_IGNORE_CHECK != 0 {
        return;
    }
    if p.flags & PF_DELAY_COLLISIONS != 0 {
        if p.rel_time < p.coll_delay {
            return;
        }
        p.flags &= !PF_DELAY_COLLISIONS;
    }
    let Some(surfaces) = sys.surfaces.clone() else { return };
    let local = t.local;
    let l = sys.to_world(local, [p.loc[0] + p.vel[0] * dt, p.loc[1] + p.vel[1] * dt, p.loc[2] + p.vel[2] * dt]);
    let o = sys.to_world(local, p.old);
    let mut d = [l[0] - o[0], l[1] - o[1], l[2] - o[2]];
    let len = hypot3(d[0], d[1], d[2]);
    if len < 1e-8 {
        return;
    }
    for x in &mut d {
        *x /= len;
    }
    let (sx, sy, sz) = (p.size[0] * sys.scale[0], p.size[1] * sys.scale[1], p.size[2] * sys.scale[2]);
    let (ex, ey, ez) = (l[0] + (d[0] * sx) / 3.5, l[1] + (d[1] * sy) / 3.5, l[2] + (d[2] * sz) / 3.5);
    if reach < 2097152.0 {
        let near = sys.collision_view.is_some_and(|v| {
            (pow(ex - v.loc[0], 2.0) + pow(ey - v.loc[1], 2.0) + pow(ez - v.loc[2], 2.0)) * v.lod * v.lod
                < reach * reach
        });
        if !near {
            p.flags |= PF_IGNORE_COLLISIONS;
            return;
        }
    }
    if !(ez < o[2]) {
        return;
    }
    let (bx, by, bz) = if t.kind == Kind::Mesh {
        let me = t.mesh_extent;
        ((me[0] * sx).abs(), (me[1] * sy).abs(), (me[2] * sz).abs())
    } else {
        (0.0, 0.0, 0.0)
    };
    let (mut best, mut hx, mut hy, mut hz) = (2.0, 0.0, 0.0, 0.0);
    for s in surfaces.iter() {
        let z = s.z + bz;
        if !(o[2] >= z && ez < z) {
            continue;
        }
        let tt = (o[2] - z) / (o[2] - ez);
        if tt >= best {
            continue;
        }
        let x = o[0] + (ex - o[0]) * tt;
        let y = o[1] + (ey - o[1]) * tt;
        if let Some(r) = s.rect
            && (x + bx < r[0] || x - bx > r[1] || y + by < r[2] || y - by > r[3])
        {
            continue;
        }
        best = tt;
        hx = x;
        hy = y;
        hz = z;
    }
    if best > 1.0 {
        return;
    }
    p.coll -= 1.0;
    if p.coll < 1.0 {
        p.loc = from_world(local, sys, [hx, hy, hz]);
        match done {
            Completion::Kill => p.rel_time = 1.1,
            Completion::Flags(f) => p.flags |= f,
        }
    } else {
        let (df, dr) = (p.coll_damp, p.coll_damp_rot);
        let mut bv = if local { sys.transform_vector(p.base_vel) } else { p.base_vel };
        bv[2] = -bv[2];
        for c in 0..3 {
            bv[c] *= df[c];
        }
        p.base_vel = if local { sys.inverse_transform_vector(bv) } else { bv };
        p.base_rot_rate *= dr[0];
        for c in 0..3 {
            p.mesh_rate_base[c] *= dr[c];
        }
        p.vel = ZERO3;
        let k = len * (1.0 - best);
        let mut w = sys.to_world(local, p.loc);
        w[0] += d[0] * k * df[0];
        w[1] += d[1] * k * df[1];
        w[2] -= d[2] * k * df[2];
        p.loc = from_world(local, sys, w);
    }
    if !t.collision_events.is_empty() {
        *tracking += 1.0;
        let n = *tracking;
        for ev in &t.collision_events {
            if ev.freq == 0.0 || n % ev.freq == 0.0 {
                sys.push_event(&ev.name, EventType::Collision, [hx, hy, hz], p.vel, time);
            }
        }
    }
    p.flags |= PF_COLLISION_HAS_OCCURRED;
}

/// UParticleModuleSubUVMovie::DetermineImageIndex (142c0d6c0): FrameRate at EmitterTime with bUseEmitterTime
/// (+0x70 bit 0), else at RelativeTime; the payload Time += DeltaTime; the image is Time x FrameRate, truncated
/// unless the method is Linear_Blend. No wrap (the fills wrap past the last cell).
fn movie_image(
    t: &EmitterTemplate,
    m: &Module,
    time: f64,
    p: &mut Particle,
    dt: f64,
    sys: &SysState,
    rng: &mut dyn RandomSource,
) -> f64 {
    let Module::SubUvMovie { frame_rate, emitter_time, .. } = m else { return p.sub_image };
    let rate = sample1(frame_rate, if *emitter_time { time } else { p.rel_time }, &sys.params, rng);
    p.sub_time += dt;
    let i = p.sub_time * rate;
    if t.interp == SubUvMethod::LinearBlend { i } else { i.trunc() }
}

/// SourceMovement's FinalUpdate test (142c0f270 step 2): only a particle with RelativeTime > 2 x DeltaTime x
/// OneOverMaxLifetime moves with the component.
pub fn source_movement_aged(rel_time: f64, one_over_life: f64, dt32: f64) -> bool {
    rel_time > fround(fround(2.0 * dt32) * one_over_life)
}
