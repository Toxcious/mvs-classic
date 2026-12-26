//! Rollback storage for package bodies and projectiles. Only the package
//! registry creates them. The trace reader can describe both variants.

use super::{ActorRef, actor_montage::ActorAnim, projectile::Origin};
use crate::{
    Real, State,
    combat::HitPacket,
    fighter::{FighterId, PlatformRef},
    world::{BlastBounds, stage::ComponentMove},
};
use indexmap::IndexSet;

#[derive(State, Debug)]
pub struct Entity {
    /// Kept through reflection. The arena entry carries the current owner.
    pub creator: FighterId,
    pub role: u8,
    pub age: i32,
    pub conditions: [bool; 8],
    pub words: [i32; 32],
    pub refs: [Option<ActorRef>; 4],
    pub anim: ActorAnim,
    pub damage: Real,
    pub ended: bool,
}

impl Entity {
    fn new(creator: FighterId, role: u8) -> Self {
        Self {
            creator,
            role,
            age: 0,
            conditions: [false; 8],
            words: [0; 32],
            refs: [None; 4],
            anim: ActorAnim::default(),
            damage: 0.,
            ended: false,
        }
    }
}

#[derive(State, Debug)]
pub struct ScriptedShot {
    pub entity: Entity,
    pub origin: Option<Origin>,
    pub home_target: Option<ActorRef>,
    pub home_offset: [Real; 2],
    pub home_mag: Real,
    pub home_on: bool,
    pub contact_probe: bool,
    pub bounce_cue: i32,
    pub child: bool,
    pub spread: bool,
    pub blasted: bool,
    pub tether: Option<Box<TetherState>>,
    pub pilot: Option<Box<PilotState>>,
    pub relay: Option<Box<RelayState>>,
    pub volley: Option<Box<Rally>>,
}

#[derive(State, Debug, Default)]
pub struct PilotState {
    pub sphere_at: i32,
    pub expires_at: i32,
    pub owner_over: bool,
    pub reflected: bool,
    pub hit: Option<ActorRef>,
    pub blocker: Option<ActorRef>,
    pub packet: HitPacket,
}

#[derive(State, Debug, Default)]
pub struct RelayState {
    pub expiry: i32,
    pub pause: i32,
    pub reflect_sound: i32,
    pub aim_down: bool,
    pub handler: HitPacket,
    pub charged: Option<HitPacket>,
    /// Each contact stores the other actor's sequence and component index.
    pub over: Vec<[i32; 2]>,
    pub hit: Option<ActorRef>,
    pub missing: bool,
}

#[derive(State, Debug, Default)]
pub struct Rally {
    pub receiver: Option<ActorRef>,
    pub reflected: bool,
    pub returning: bool,
    pub bounces: u16,
    pub hit_scale: Real,
    pub overlaps: Vec<ActorRef>,
}

#[derive(State, Debug, Default)]
pub struct TetherState {
    pub pull: bool,
    pub bounced: bool,
    pub reel_closed: bool,
    pub activated: bool,
    pub refresh: bool,
    pub cargo: Option<ActorRef>,
    pub hp: Real,
    pub gravity_at: Real,
    pub arena_at: Real,
    pub return_at: Real,
    pub destroy_at: Real,
    pub mv: Option<ComponentMove>,
    pub kb_at: i32,
    pub stun_was: bool,
    pub stun_age: Real,
    pub montage_at: i32,
}

impl ScriptedShot {
    pub fn new(creator: FighterId, role: u8) -> Self {
        Self {
            entity: Entity::new(creator, role),
            origin: None,
            home_target: None,
            home_offset: [0.; 2],
            home_mag: 0.,
            home_on: false,
            contact_probe: false,
            bounce_cue: 0,
            child: false,
            spread: false,
            blasted: false,
            tether: None,
            pilot: None,
            relay: None,
            volley: None,
        }
    }
}

#[derive(State, Debug)]
pub struct ScriptedBody {
    pub entity: Entity,
    pub motion: MotionState,
    pub hazard: Option<Box<HazardState>>,
    pub life: Option<Box<LifeState>>,
    pub strike: Option<Box<StrikeState>>,
    pub racket: bool,
    pub serve: bool,
    pub hit: HitPacket,
    pub attack_id: i32,
    pub x: Real,
    pub y: Real,
    pub vx: Real,
    pub vy: Real,
    pub facing: Real,
    pub lifetime: i32,
    pub destroy_on_exit: bool,
    pub blast_at: crate::Clock,
    pub blast_bounds: BlastBounds,
    pub grounded: bool,
    pub tethered: bool,
    pub bounces: i32,
    pub carrier: Option<FighterId>,
    pub follow_z: Real,
    pub crouch_height: Real,
    pub follow_delay: i32,
    pub follow_inside: Vec<FighterId>,
    pub follow_bounced: bool,
    pub follow_return: bool,
    pub follow_rung: bool,
    pub follow_hidden: bool,
}

#[derive(State, Debug, Default)]
pub struct LifeState {
    pub hp: Real,
    pub invulnerable: i32,
    pub reaction: i32,
    pub elapsed: Real,
    pub flash: i32,
}

#[derive(State, Debug, Default)]
pub struct StrikeState {
    pub active: bool,
    pub aiming: bool,
    pub falling: bool,
    pub parent_velocity: [Real; 2],
    pub sustain_bounces: i32,
    pub stop_speed: Real,
    pub bounce_pending: bool,
    pub land_pending: bool,
    pub hit_set: IndexSet<i32>,
    pub over: IndexSet<ActorRef>,
    pub once: IndexSet<ActorRef>,
}

#[derive(State, Debug, Default)]
pub struct MotionState {
    pub speed: Option<Real>,
    pub sliding: bool,
    pub prev_nx: Real,
    pub prev_ny: Real,
    pub prev_hit: bool,
    pub platform: Option<PlatformRef>,
    pub anchor: [Real; 2],
}

#[derive(State, Debug, Default)]
pub struct HazardState {
    pub attached: bool,
    pub floor: Option<PlatformRef>,
    pub no_collision: bool,
    pub audio_once: bool,
    pub sprung: bool,
    pub aura: bool,
    pub bait_visible: bool,
    pub blast_at: crate::Clock,
    pub lifetime_paused: bool,
    pub hit_radius: Real,
    pub hit_types: Vec<Real>,
    pub arm_at: i32,
    pub timeout_at: i32,
    pub gated: bool,
    pub baited: bool,
    pub active: bool,
    pub detonate: Option<i32>,
    pub off: Option<i32>,
    pub destroy: Option<i32>,
    pub inside: Vec<i32>,
    pub invulnerable: Vec<ActorRef>,
    pub hit_set: IndexSet<i32>,
    pub over: IndexSet<ActorRef>,
    pub once: IndexSet<ActorRef>,
}

impl ScriptedBody {
    pub fn new(creator: FighterId, role: u8) -> Self {
        Self {
            entity: Entity::new(creator, role),
            motion: MotionState::default(),
            hazard: None,
            life: None,
            strike: None,
            racket: false,
            serve: false,
            hit: HitPacket::default(),
            attack_id: 0,
            x: 0.,
            y: 0.,
            vx: 0.,
            vy: 0.,
            facing: 1.,
            lifetime: 0,
            destroy_on_exit: false,
            blast_at: f64::from(0.1_f32),
            blast_bounds: BlastBounds::default(),
            grounded: false,
            tethered: false,
            bounces: 0,
            carrier: None,
            follow_z: 0.,
            crouch_height: 0.,
            follow_delay: 0,
            follow_inside: Vec::new(),
            follow_bounced: false,
            follow_return: false,
            follow_rung: false,
            follow_hidden: false,
        }
    }
}
