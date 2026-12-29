//! Harley Quinn's other actors: the gloves
//! (HarleyDownAirProjectile_C and HarleySideAirProjectile2_C, plain projectiles with their kind),
//! HarleyJackInTheBox_C ([`JackBox`], a world actor and a DealerActor: its detection, its explosion and its ally
//! launch). The shared confetti statuses are in `combat::confetti`.
//!
//! The jack-in-the-box's place ([`jack_place`]) and dealer fields
//! ([`dealer_parts`]) feed the shared hit code.
//!
//! HarleyDownAirProjectile (the glove of the air down attack; the side special's glove is a data-only child of it),
//! HarleyJackInTheBox and the class defaults from the data. The bat bomb is in
//! bomb.rs. Not entered (named in no string of this folder): the smoke grenade child and the first version of the
//! side glove.
//!
//! HarleyDownAirProjectile and HarleySideAirProjectile2 are ParentProjectilePhysics children: the world's Projectile
//! is the parent (movement, MaxLifetime 0.275 s, the hitbox, clank, DestroyOnHitFighter). The child graph adds the
//! bounce handler and the end effects. ProjectileGravityScale: neither class, ParentProjectilePhysics nor
//! SpawnedActorParent authors it, so the component keeps UProjectileMovementComponent's constructor value, 1.0
//! (0x142983a00: +0x10c = 0x3f800000, between PreviousHitNormal +0x100 and Bounciness +0x114 = 0.6, Friction +0x118 =
//! 0.2, the stop threshold +0x11c = 5): the gloves fall with the world's gravity from the spawn on (Projectile takes
//! the constructor's value for a template that authors none). HarleyDownAirProjectile's Capsule template sets the
//! profile ProjectileNavPlatform over ParentProjectilePhysics' ProjectileNavNoPlatform (no Platform entry in its
//! responses: Block), so a pass-through platform blocks the gloves from every side; Projectile reads that from the
//! class data.
//!
//! HarleyJackInTheBox (down special "Jerk-in-the-Box": Special_JackInTheBox, Special_Air_JackInTheBox): a
//! SpawnedActorParent child placed at the R_Hand socket, 55 lower, where it stays (no movement component is enabled).
//! The ability trigger of the spawn (slot 0) is the world's (Fighter.actorSpawnAbility). ReceiveBeginPlay @3507: the
//! mesh's material and, for an instigator facing left, its Y scale negated @4123; a 0.25 s timer -> BalloonSpawn
//! @5784 (PS_HarleyBalloons on the mesh socket Box, sfx_cha_harley_jester_inflate); the ground probe @4169 (a line
//! from the HurtBox 70 down against WorldStatic and Platform: the idle animation JackInTheBox_Special_Idle on a hit
//! that is no moving platform, else _Air_Idle, and the HurtBox's Z extent 45 on a hit, 70 without); a 0.75 s timer ->
//! ActivateHitbox @5443: HurtBox query on, IsActive, HitBoxOn?, UpdateHitbox. The parent's MaxLifetime timer (14 s)
//! ends it without an explosion.
//! FighterDetectionHitbox2D (or FighterDetectionHitbox) is the contact shape, radius 125, forward of the trap
//! and 40.6 above it. HandleFighterOverlap @2732 runs on its begin overlap. Another team's fighter: not
//! invulnerable -> nothing here, the parent's hit of the same overlap lands (HitBoxDamage, all zero) and
//! HitEnemyPlayer @9631 runs Explode; invulnerable -> the looping 0.1 s timer ScanForEnemyFighters @9326 (any overlap
//! keeps it; another team's fighter that is not invulnerable -> Explode; no overlap clears it). The same team,
//! Harley too, the first time @3177: OverlappedFighters, his JumpPressedDispatch bound to AfterJumpTriggered @3419,
//! the jump input label @3483. AllyEndOverlap @9797: out of the list, unbound, the label gone.
//! On an actor that is no fighter (a projectile's HurtBox, an item, a destructible actor: the types the template
//! overlaps, Pawn, DamageDestructible, ProjectileDestructible, ItemDestructible and HurtBox) the same begin overlap
//! runs the parent's pfgDoDamage (HitBoxDamage) alone, HandleFighterOverlap's cast failing: `hit_box_actor_hits`,
//! behind the fighters of the step.
//! AfterJumpTriggered @8827 (inside the ally's jump press, ahead of his jump logic): IsActive, DeactivateTrap, the
//! coop count, the "Jumps Reset!" text, pfgDoDamage(AllyHitBox) on him @9032 (no damage, BaseKnockBack 1000 straight
//! up), ResetJump(0) @9155, Explode.
//! Explode @1578 (a do-once): DeactivateTrap, HurtBox and the detection shapes off @1668-1744, every BaseFighter
//! overlapping the explosion shape (radius 275, object types Pawn, PhysicsBody, ProjectileDestructible, HurtBox) of
//! another team and not invulnerable gets pfgDoDamage(ExplosionHitboxDamage, ExplosionOnHitBuffs) @409;
//! ExplodeMulticast @5486 (the Explode animation, PS_HarleySPD_ConfettiMine at the actor + BoxVisualsOffset at scale
//! 0.7, sfx_cha_harley_jester_activate); Delay(1.0) @721 -> DestroySpawnedActor @15.
//! A packet with IgnoreFacing keeps its X as UE +Y whatever the facing (pfgDoDamage @11068, as `apply_projectile_hit`):
//! the explosion's (0.1, 1) leans to -x.
//! Unverified: the arming fires the begin overlap of the fighters already inside (the collision change's overlap
//! update); the two timers of BeginPlay and the lifetime count from the spawn frame's timer tick; the Delay(1.0)
//! counts from the tick after the explosion; a fighter is one overlap (the engine's are per shape pair);
//! ScanForEnemyFighters sees fighters only.
//! ReceiveAnyDamage @8011: Explode (`any_damage`), inside a clank too (the class does not read IsProjectileClanking).
//! A fighter's hit box over the HurtBox: the kind's `hurt_box`; a projectile's or a thrown item's hit body: its bodies
//! (`spawned_meet_bodies`). BPI_CanProjectileClank @0 = IsActive (set @5406, cleared by DeactivateTrap @9599): an
//! enemy's clankable projectile clanks with an armed box, which deals its own ProjectileClankHitBox with no buffs back,
//! over the HurtBox and as the detection shape's HitActor alike; before the arming it needs DestroyProjectiles.
//! Not ported: the label and the pop text are the view's (labelFor,
//! resetFor); BPI_IncrementCoopActions.

#![allow(clippy::neg_cmp_op_on_partial_ord, reason = "NaN-keeping negated tests")]

use indexmap::IndexSet;
use mvs_data::fighter::ActorDef;
use mvs_data::value::Props;

use crate::Real;
use crate::State;
use crate::actors::projectile::set_hitbox;
use crate::actors::world_actor::{WorldActor, WorldActorState, actor_p, destroy_fx_blocked};
use crate::actors::{ActorClass, ActorId, ActorRef, ProjectileClass, ProjectileId, WorldActorClass};
use crate::combat::HitPacket;
use crate::combat::boxes::WorldSphere;
use crate::combat::elem::charge_pct;
use crate::combat::hit::hurt_hit;
use crate::combat::hits::{
    HitShape, actor_hit_enemy, ally_hit, apply_projectile_hit, dealer, hit_box_actor_hits, projectile_blocks,
};
use crate::combat::packet::OnHitBuffRow;
use crate::combat::phases::{give_vbuf, no_hit, victim_pose};
use crate::combat::spawned_hits::hit_box_types;
use crate::events::Event;
use crate::fighter::common::{actor_data, actor_def, data_of, latent_frames, owner_team};
use crate::fighter::control::{attack_dodged, dodge_over};
use crate::fighter::match_side::SpawnRequest;
use crate::fighter::moves::V2;
use crate::fighter::moves::reset_jump_counts;
use crate::fighter::traces::solids::QUERY_WORLDSTATIC;
use crate::fighter::traces::{TraceBody, body_info};
use crate::fighter::{FighterId, actor_y, bind_jump, invulnerable, unbind_jump};
use crate::math::to_int32;
use crate::math::ue::{SMALL_NUMBER, deg_atan2, normal, safe_normal};
use crate::name;
use crate::names::Name;
use crate::registry::entries::{ActorEntry, ActorHooks, CarryHooks, ProjectileHooks, SizeHooks, WorldActorHooks};
use crate::registry::props::{flag, flag_or, num, num_in, obj, text};
use crate::registry::{Registry, RegistryError};
use crate::world::World;
use crate::world::blast::{BlastBounds, blast_box_loop, blast_timer_exit, new_blast_bounds, spawn_box};
use crate::world::flow::reset_pass;
use crate::world::spawn_spot::spawn_place;
use crate::world::spawning::{request_props, spawn_overlap};

use crate::combat::hit::knockback::timer_ticks;

// Preserve the trace reader's paths.
pub use crate::combat::confetti::{ConfettiCount, ConfettiExplosion};
const JACK: &str = "HarleyJackInTheBox_C";

// ---- what Harley Quinn's actor files share

/// `sound`: a one-shot at a place, for the fighter of id `fighter`.
pub(super) fn sound(w: &mut World, fighter: i32, ev: Name, x: Real, y: Real) {
    w.events.push(Event::Sound { fighter, ev, x: Some(x), y: Some(y), hit: None, pooled: false, key: None });
}

/// `emitter`: a particle system spawned at a place (SpawnEmitterAtLocation); `ox` is the depth offset (UE X), `rot`
/// the rotator (pitch, yaw, roll) in degrees.
#[allow(clippy::too_many_arguments, reason = "the helper's parameters")]
pub(super) fn emitter(
    w: &mut World,
    cls: Name,
    fighter: i32,
    vfx: Name,
    x: Real,
    y: Real,
    scale: Real,
    ox: Real,
    rot: [Real; 3],
) {
    w.events.push(Event::ProjectileDeath { cls, fighter, vfx: Some(vfx), x, y, ox, rot, scale, tint: None, to: None });
}

/// The trap's FighterDetectionHitbox and the bomb's PlayerAttachCollision overlap Pawn and HurtBox.
/// BaseFighter's construction script @498–669, @1639 makes the root ignore their HitBox channel when
/// there are tagged hurt boxes, even while those boxes are off.
// Unverified: Pawn_StevenUniverse overrides the script without calling its parent (@0–338).
// Its root is taken to keep the Pawn profile's Overlap response.
pub(super) fn hit_box_touches(w: &mut World, by: FighterId, o: FighterId, x: Real, y: Real, r: Real) -> bool {
    let root = crate::chars::steven::steven_of(w, o).is_some()
        || !w.fixed.samplers[&w.fighter(o).ch].by_tag.contains_key("hurtbox")
        || !flag_or(&data_of(w, o).fighter.pawn, "ExperimentalHurtBoxes", true);
    touches(w, by, o, x, y, r, root)
}

/// `touches`: a sphere of an actor against a fighter in the play plane: his hurt shapes at the current pose and, for a
/// shape that overlaps the Pawn channel too (capsule), his root capsule. False for an opponent the port's own spare
/// switch spares what `by` deals.
// Deviation: the build's shapes are a sphere and, for an actor with Supports2DHitboxes, a capsule along the depth
// axis; a hurt shape off the play plane and the capsule's exact section are taken as the circle test.
pub(crate) fn touches(w: &mut World, by: FighterId, o: FighterId, x: Real, y: Real, r: Real, capsule: bool) -> bool {
    if w.fighter(o).life.dead > 0.0 || crate::fighter::spared_by(w, by, o) {
        return false;
    }
    if (w.fighter(o).body.x - x).abs() > r + 600.0 || (actor_y(w, o) - y).abs() > r + 600.0 {
        return false;
    }
    if capsule && !crate::world::capsules_in_sphere(w, &[o], x, y, r).is_empty() {
        return true;
    }
    if no_hit(w, o) {
        return false;
    }
    let Some(pose) = victim_pose(w, o) else { return false };
    let s = WorldSphere { x, y, z: Some(0.0), r, ..WorldSphere::default() };
    let met = hurt_hit(w, o, std::slice::from_ref(&s), &pose).is_some();
    give_vbuf(w, pose);
    met
}

// ---- HarleyDownAirProjectile and HarleySideAirProjectile2

/// ProjectileBounce @223 (bound to ProjectileMovement.OnProjectileBounce in ReceiveBeginPlay @1680):
/// sfx_cha_harley_gloveshot_bounce at the actor @253 and PS_HarleyNADAIR_Ricochet at scale 1.5 @779, its roll
/// (MakeRotator(DegAtan2, 0, 0) @732: the first pin is Roll) DegAtan2(R.Y, R.Z) @686 of R = GetReflectionVector
/// @594 of Normal(GetVelocity(), 0.0001) @520-552 about the ImpactNormal. GetVelocity is the root's ComponentVelocity,
/// which the movement writes at the end of its tick: inside the move it is the velocity before this tick's step, the
/// way the glove came in. A glove falling straight onto a floor gives R straight up, roll 0. Then on the authority
/// @80: HitBoxOn? = false and UpdateHitbox @91-102,
/// HitBoxOn? = true @10, HitBoxDamage.VelocityInsteadOfFacing and IgnoreFacing = true @21-57 and UpdateHitbox: the
/// hit set is cleared, and from then on the hit's direction is the velocity's (`projectile_hit_dir`).
/// The handler runs inside the move, for every impact (`ProjectileHooks::bounce_impact`): the actor is at the hit. The
/// off ends every overlap of the hit box and the on (ActivateHitbox's SetCollisionEnabled) begins again what it
/// overlaps at the impact place, at once (`spawn_overlap`): a fighter there is hit (DestroyOnHitFighter ends the
/// glove there), another projectile's HurtBox or an item begun again.
/// Not ported: an item's own list of the boxes over it (Item.overlappedBy) keeps the glove through the off.
// Deviation: the velocity the glove meets the surface with (this tick's gravity step in it) stands in for the
// ComponentVelocity of the tick before; the two differ by one frame's gravity.
fn glove_bounce(w: &mut World, id: ProjectileId, nx: Real, ny: Real, ivx: Real, ivy: Real) -> bool {
    let p = w.actors.projectiles.get(id).expect("a live projectile");
    let (cls, fighter, x, y) = (p.cls, p.owner_id, p.x, p.y);
    sound(w, fighter, name!("sfx_cha_harley_gloveshot_bounce"), x, y);
    // In UE axes (Y = -x, Z = y). GetReflectionVector: D - 2 (D . N) N with N the surface normal's safe normal.
    let d = normal([0.0, -ivx, ivy], 0.0001);
    let n = safe_normal([0.0, -nx, ny], SMALL_NUMBER);
    let dn = d[1] * n[1] + d[2] * n[2];
    let roll = deg_atan2(d[1] - 2.0 * dn * n[1], d[2] - 2.0 * dn * n[2]);
    emitter(w, cls, fighter, name!("PS_HarleyNADAIR_Ricochet"), x, y, 1.5, 0.0, [0.0, 0.0, roll]);
    let p = w.actors.projectiles.get_mut(id).expect("a live projectile");
    set_hitbox(p, false);
    p.overlapping.clear();
    set_hitbox(p, true);
    p.hit.velocity_instead_of_facing = Some(true);
    p.hit.ignore_facing = Some(true);
    spawn_overlap(w, id);
    false
}

/// ReceiveEndPlay @1813 (OnReleasedToPool @1837 is the pooled form of the same end) -> @1711 PS_Harley_ToyPunch_Hit at
/// the actor, scale 1, with the Team parameter, and @1313 sfx_cha_harley_gloveshot_destroy.
fn glove_end(w: &mut World, id: ProjectileId) {
    let p = w.actors.projectiles.get(id).expect("a live projectile");
    let (cls, fighter, x, y) = (p.cls, p.owner_id, p.x, p.y);
    emitter(w, cls, fighter, name!("PS_Harley_ToyPunch_Hit"), x, y, 1.0, 0.0, [0.0; 3]);
    sound(w, fighter, name!("sfx_cha_harley_gloveshot_destroy"), x, y);
}

fn glove_kind() -> ProjectileHooks {
    ProjectileHooks { bounce_impact: Some(glove_bounce), end: Some(glove_end), ..ProjectileHooks::default() }
}

// ---- HarleyJackInTheBox

/// `JackBox` (HarleyJackInTheBox_C), a `DealerActor`. The kind's values and the actor's fields besides (`lifetimePause`,
/// `elem`, `charge`, `dodge`, `sizeScale`, the id, `dead`) are the [`WorldActor`]'s.
#[derive(State, Debug)]
pub struct JackBox {
    /// HitBoxDamage: the contact packet.
    pub hit: HitPacket,
    /// The instigator's AttackID of the spawn.
    pub attack_id: i32,
    pub x: Real,
    pub y: Real,
    /// The instigator's facing at the spawn (the mesh's Y scale).
    pub facing: Real,
    /// The ground probe's result.
    pub grounded: bool,
    /// Ticks lived, the spawn frame's included.
    pub age: i32,
    /// SpawnedActorParent's CheckBlastBoxTimer: its next expiry.
    pub blast_at: crate::Clock,
    pub blast_bounds: BlastBounds,
    /// BalloonSpawn ran.
    pub balloons: bool,
    /// IsActive.
    pub active: bool,
    /// Explode's do-once.
    pub exploded: bool,
    pub explode_age: i32,
    /// The age EnemyCheckTimer fires at next.
    pub scan_at: Real,
    /// The ids of the fighters overlapping the detection shape.
    pub inside: Vec<i32>,
    /// OverlappedFighters.
    pub allies: Vec<FighterId>,
    pub hit_set: IndexSet<i32>,
    /// The actors that are no fighter the detection shape overlaps (`hit_box_actor_hits`).
    pub over: IndexSet<ActorRef>,
    /// Their HitEachActorOnlyOnce track.
    pub once: IndexSet<ActorRef>,
    /// The fighter id of the last AfterJumpTriggered ("Jumps Reset!"), at `reset_age`.
    pub reset_for: i32,
    pub reset_age: i32,
    pub ended: bool,
    /// Height of the detection shape above the actor, unscaled.
    pub detect_y: Real,
    pub detect_r: Real,
    pub blast_r: Real,
    /// UpdateMaxLifetimeWithAuthority(0.0) was called (the Batman tutorial's targets): no MaxLifetime end. Not in the
    /// record: the trace's record has no field for it.
    /// Unverified: a MaxLifetime of 0 is taken as no lifetime timer (SpawnedActorParent's update is not read).
    pub endless: bool,
    /// SetActorEnableCollision(false) (the carry hook: Taz's eat): every primitive off, so no body, hurt box,
    /// detection shape or scan.
    pub no_collision: bool,
}

impl Default for JackBox {
    /// The field initial values.
    fn default() -> Self {
        JackBox {
            hit: HitPacket::default(),
            attack_id: 0,
            x: 0.0,
            y: 0.0,
            facing: 0.0,
            grounded: false,
            age: 0,
            blast_at: f64::from(0.1_f32),
            blast_bounds: new_blast_bounds(),
            balloons: false,
            active: false,
            exploded: false,
            explode_age: 0,
            scan_at: Real::INFINITY,
            inside: Vec::new(),
            allies: Vec::new(),
            hit_set: IndexSet::new(),
            over: IndexSet::new(),
            once: IndexSet::new(),
            reset_for: -1,
            reset_age: -1,
            ended: false,
            detect_y: 0.0,
            detect_r: 0.0,
            blast_r: 0.0,
            endless: false,
            no_collision: false,
        }
    }
}

fn jack_of(w: &World, id: ActorId) -> Option<&JackBox> {
    match &w.actors.actors.get(id)?.state {
        WorldActorState::JackBox(j) => Some(j),
        _ => None,
    }
}

fn jack_mut(w: &mut World, id: ActorId) -> Option<&mut JackBox> {
    match &mut w.actors.actors.get_mut(id)?.state {
        WorldActorState::JackBox(j) => Some(j),
        _ => None,
    }
}

/// The root's scale (`JackBox.k`).
pub(super) fn scale_of(w: &World, id: ActorId) -> Real {
    w.actors.actors.get(id).and_then(|a| a.size_scale).unwrap_or(1.0)
}

/// The jack-in-the-box's place (its `x`, `y`).
pub fn jack_place(w: &World, a: &WorldActor, j: &JackBox) -> Option<(Real, Real)> {
    let _ = (w, a);
    Some((j.x, j.y))
}

/// The jack-in-the-box as a dealer (`DealerActor`): its place, facing and AttackID.
pub fn dealer_parts(w: &World, a: &WorldActor, j: &JackBox) -> (Real, Real, Real, i32) {
    let _ = (w, a);
    (j.x, j.y, j.facing, j.attack_id)
}

pub(super) fn owner_of(w: &World, id: ActorId) -> FighterId {
    w.actors.actors.get(id).expect("a live actor").owner
}

pub(super) fn dead_of(w: &World, id: ActorId) -> bool {
    w.actors.actors.get(id).is_none_or(|a| a.dead)
}

/// `a.p.X ?? {}` of a class packet: the packet of the class data.
fn packet(w: &World, id: ActorId, key: &str) -> HitPacket {
    HitPacket::from_props(&w.names, obj(actor_p(w, ActorRef::Actor(id)), key).unwrap_or(&Props::new()), None)
}

/// The KnockBackDirectionVector of a packet of the class data, as an IgnoreFacing hit takes it: (-X, Y) (UE +Y is the
/// sim's -x).
fn leaning(w: &World, id: ActorId, key: &str) -> V2 {
    let k = obj(actor_p(w, ActorRef::Actor(id)), key).and_then(|h| obj(h, "KnockBackDirectionVector"));
    V2 { x: -k.and_then(|k| num(k, "X")).unwrap_or(0.0), y: k.and_then(|k| num(k, "Y")).unwrap_or(0.0) }
}

pub(super) fn rows_of(w: &World, id: ActorId, key: &str) -> Vec<OnHitBuffRow> {
    OnHitBuffRow::rows(&w.names, actor_p(w, ActorRef::Actor(id)).get(key))
}

pub(super) fn mid_frame_hit(w: &mut World, o: FighterId) {
    if w.overlap_mid_frame {
        w.fighter_mut(o).frame.hit_this_frame = true;
    }
}

pub(super) fn at_of(w: &World, o: FighterId) -> V2 {
    V2 { x: w.fighter(o).body.x, y: actor_y(w, o) }
}

fn jack_deactivate(j: &mut JackBox) {
    j.active = false;
    j.scan_at = Real::INFINITY;
}

/// Explode @1578 (a do-once).
fn jack_explode(w: &mut World, id: ActorId) {
    let me = ActorRef::Actor(id);
    if dead_of(w, id) {
        return;
    }
    let (f, k) = (owner_of(w, id), scale_of(w, id));
    let Some(j) = jack_mut(w, id) else { return };
    if j.exploded {
        return;
    }
    j.exploded = true;
    j.explode_age = j.age;
    jack_deactivate(j);
    // The detection shapes' collision off: the end overlaps (AllyEndOverlap).
    let allies = std::mem::take(&mut j.allies);
    j.inside.clear();
    j.over.clear();
    let (jx, jy, facing, blast_r) = (j.x, j.y, j.facing, j.blast_r);
    // Explode @1843 uses the explosion component's world transform. Sound and particles still use the actor.
    let cls = w.actors.actors.get(id).expect("a live actor").cls;
    let blast = actor_def(w, ActorRef::Fighter(f), cls).and_then(|d| jack_component(w, f, d, true));
    let cx = jx + offset(blast, "X") * facing * k;
    let cy = jy + offset(blast, "Z") * k;
    for o in allies {
        unbind_jump(w, o, me);
    }
    let rows = rows_of(w, id, "ExplosionOnHitBuffs");
    let pkt = packet(w, id, "ExplosionHitboxDamage");
    let dir = leaning(w, id, "ExplosionHitboxDamage");
    let team = w.fighter(f).team.team;
    // ComponentOverlapActors @1968 selects BaseFighter, including summoned pawns.
    for o in w.all_ids() {
        if w.fighter(o).team.team == team || !touches(w, f, o, cx, cy, blast_r * k, true) {
            continue;
        }
        if projectile_blocks(w, &dealer(w, me), o) || invulnerable(w, o) {
            continue;
        }
        mid_frame_hit(w, o);
        let d = dealer(w, me);
        let at = at_of(w, o);
        if apply_projectile_hit(w, &d, o, &pkt, &rows, at, Some(dir), &[], charge_pct(w, me)) {
            let d = dealer(w, me);
            actor_hit_enemy(w, &d, o);
        }
    }
    let off = obj(actor_p(w, me), "BoxVisualsOffset");
    let (oz, ox) = (off.and_then(|o| num(o, "Z")).unwrap_or(0.0), off.and_then(|o| num(o, "X")).unwrap_or(0.0));
    let fid = w.fighter(f).id;
    emitter(w, cls, fid, name!("PS_HarleySPD_ConfettiMine"), jx, jy + oz, 0.7, ox, [0.0; 3]);
    sound(w, fid, name!("sfx_cha_harley_jester_activate"), jx, jy);
}

/// HandleFighterOverlap for a begin overlap of the detection shape, with the parent's hit of the same overlap.
fn jack_overlap(w: &mut World, id: ActorId, o: FighterId) {
    let me = ActorRef::Actor(id);
    let Some(j) = jack_of(w, id) else { return };
    if !j.active {
        return;
    }
    let (f, attack_id, hit) = (owner_of(w, id), j.attack_id, j.hit.clone());
    if w.fighter(o).team.team != w.fighter(f).team.team {
        // Smoke stops pfgDoDamage @4598 before HitEnemyPlayer can explode the box @9631.
        // HandleFighterOverlap @3063 only schedules a scan for an invulnerable enemy.
        let blocked = projectile_blocks(w, &dealer(w, me), o);
        if invulnerable(w, o) {
            // The parent's pfgDoDamage on the same overlap takes the dodge branch: HitBoxDamage's BaseKnockBack is 0 and
            // the class is no BPI_Marker, so @7858 pops (no dodge, no burst, no text).
            if !blocked {
                let tick = w.flow.tick;
                attack_dodged(w, me, o, attack_id, hit.base_knock_back.unwrap_or(0.0), tick, None, false);
            }
            // K2_SetTimerDelegate(ScanForEnemyFighters, 0.1, looping) @3096
            if let Some(j) = jack_mut(w, id) {
                j.scan_at = crate::real(j.age) + timer_ticks(Some(0.1));
            }
            return;
        }
        let oid = w.fighter(o).id;
        if blocked || jack_of(w, id).is_some_and(|j| j.hit_set.contains(&oid)) {
            return;
        }
        dodge_over(w, me, o);
        if let Some(j) = jack_mut(w, id) {
            j.hit_set.insert(oid);
        }
        mid_frame_hit(w, o);
        let rows = rows_of(w, id, "On Hit Buffs");
        let d = dealer(w, me);
        let at = at_of(w, o);
        if apply_projectile_hit(w, &d, o, &hit, &rows, at, None, &[], charge_pct(w, me)) {
            let d = dealer(w, me);
            actor_hit_enemy(w, &d, o);
        }
        jack_explode(w, id);
        return;
    }
    // The parent's hit of the same begin overlap (HitBoxDamage, no ForceKnockback) on a team mate: CanBeHitBy refuses,
    // then NotifyAllyOfHit (@21344), none for the Instigator nor an invulnerable mate (@4608 -> @7452 pops).
    if o != f && !invulnerable(w, o) && !projectile_blocks(w, &dealer(w, me), o) {
        let d = dealer(w, me);
        ally_hit(w, &d, o, &hit);
    }
    let Some(j) = jack_mut(w, id) else { return };
    if j.allies.contains(&o) {
        return;
    }
    j.allies.push(o);
    bind_jump(w, o, me);
}

/// HurtBox as a body of the traces (`WorldActorHooks::bodies`): a BoxComponent (profile ProjectileDestructible,
/// QueryAndPhysics in the template) under the Capsule root at (30.45, 0, 60.6), extent (65, 200, 70), its Z extent set
/// to 45 by BeginPlay's ground probe on a hit, 70 without (@4925-5095: SetBoxExtent), place and extent at the root's
/// scale; ActivateHitbox's SetCollisionEnabled(QueryOnly) @5443 keeps the query on, Explode's (NoCollision) @1668 ends
/// it. The actor stands at the spawn yaw +-90 along the instigator's facing (Comp_Spawner; the mesh's Y scale is
/// negated for a left facing to face the camera): local X is the play plane's x times the facing, local Y the depth.
/// What meets it: the object queries for ProjectileDestructible (PolymorphGrenade's blast, the Earth Smash pillar's
/// box, C021_ForceField's overlap); the other bodies of the class are NoCollision or HitBox, which no query gathers.
fn jack_bodies(w: &World, id: ActorId, out: &mut Vec<TraceBody>) {
    let (Some(a), Some(j)) = (w.actors.actors.get(id), jack_of(w, id)) else { return };
    if j.exploded || a.dead || j.no_collision {
        return;
    }
    let hb = actor_def(w, ActorRef::Fighter(a.owner), a.cls).and_then(|d| obj(&d.components, "HurtBox"));
    let Some(hb) = hb else { return };
    let Some(info) = body_info(Some(hb), None) else { return };
    if !info.on {
        return;
    }
    let l = obj(hb, "RelativeLocation");
    let e = obj(hb, "BoxExtent");
    let k = scale_of(w, id);
    let lx = l.and_then(|l| num(l, "X")).unwrap_or(0.0);
    let lz = l.and_then(|l| num(l, "Z")).unwrap_or(0.0);
    let ex = e.and_then(|e| num(e, "X")).unwrap_or(32.0);
    let px = j.x + lx * j.facing * k;
    let py = j.y + lz * k;
    out.push(TraceBody {
        ax: px,
        ay: py,
        bx: px,
        by: py,
        hx: ex * k,
        hy: (if j.grounded { 45.0 } else { 70.0 }) * k,
        r: 0.0,
        z: Real::NAN,
        object_type: info.kind,
        profile: info.profile,
        component: name!("HurtBox"),
        actor: Some(ActorRef::Actor(id)),
        platform: -1,
        blocks: info.blocks,
        poly: None,
        floor: None,
    });
}

/// The same HurtBox for a fighter's hit box (profile ProjectileDestructible: the HitBox channel overlaps it), the box in
/// the play plane's axes: local X along x, local Z up, local Y the depth.
fn jack_hurt(w: &World, id: ActorId) -> Option<WorldSphere> {
    let (a, j) = (w.actors.actors.get(id)?, jack_of(w, id)?);
    if j.exploded || a.dead || j.no_collision {
        return None;
    }
    let hb = actor_def(w, ActorRef::Fighter(a.owner), a.cls).and_then(|d| obj(&d.components, "HurtBox"))?;
    if !body_info(Some(hb), None)?.on {
        return None;
    }
    let l = obj(hb, "RelativeLocation");
    let e = obj(hb, "BoxExtent");
    let k = scale_of(w, id);
    let lx = l.and_then(|l| num(l, "X")).unwrap_or(0.0);
    let lz = l.and_then(|l| num(l, "Z")).unwrap_or(0.0);
    let mut b = [0.0; 9];
    b[0] = e.and_then(|e| num(e, "X")).unwrap_or(32.0) * k;
    b[5] = e.and_then(|e| num(e, "Y")).unwrap_or(32.0) * k;
    b[7] = (if j.grounded { 45.0 } else { 70.0 }) * k;
    Some(WorldSphere {
        x: j.x + lx * j.facing * k,
        y: j.y + lz * k,
        z: Some(0.0),
        r: 0.0,
        bx: Some(b),
        ..WorldSphere::default()
    })
}

/// UpdateMaxLifetimeWithAuthority(0.0) on a jack-in-the-box (`JackBox::endless`).
pub fn set_endless(w: &mut World, id: ActorId) {
    if let Some(j) = jack_mut(w, id) {
        j.endless = true;
    }
}

/// Whether the sphere `s` meets the jack-in-the-box's HurtBox (`jack_hurt`): none once it has exploded.
pub fn hurt_box_meets(w: &World, id: ActorId, s: &WorldSphere) -> bool {
    jack_hurt(w, id).is_some_and(|hb| crate::combat::boxes::shape_over_box(s, &hb))
}

/// ReceiveAnyDamage @8011: Explode.
pub fn receive_any_damage(w: &mut World, id: ActorId) {
    jack_explode(w, id);
}

/// SpawnedActorParent.BPI_Use2DHitboxes chooses the depth capsule or the sphere for both queries.
fn jack_component<'a>(w: &World, f: FighterId, d: &'a ActorDef, explosion: bool) -> Option<&'a Props> {
    let planar = flag(&d.p, "Supports2DHitboxes") && data_of(w, f).def.use_2d;
    let name = match (explosion, planar) {
        (true, true) => "ExplosionHitbox2D",
        (true, false) => "ExplosionHitbox",
        (false, true) => "FighterDetectionHitbox2D",
        (false, false) => "FighterDetectionHitbox",
    };
    obj(&d.components, name)
}

fn offset(component: Option<&Props>, axis: &str) -> Real {
    component.and_then(|c| num_in(c, "RelativeLocation", axis)).unwrap_or(0.0)
}

fn radius(component: Option<&Props>) -> Real {
    component.and_then(|c| num(c, "CapsuleRadius").or_else(|| num(c, "SphereRadius"))).unwrap_or(0.0)
}

/// The same detection shape for fighters, other actors and clanks. The yaw set by Comp_Spawner
/// puts local X along the owner's facing at spawn, even if the owner turns later.
fn jack_detect(w: &World, id: ActorId) -> Option<(WorldSphere, &Props)> {
    let (a, j) = (w.actors.actors.get(id)?, jack_of(w, id)?);
    if !j.active || j.exploded || a.dead || j.no_collision {
        return None;
    }
    let def = actor_def(w, ActorRef::Fighter(a.owner), a.cls)?;
    let det = jack_component(w, a.owner, def, false)?;
    let k = scale_of(w, id);
    let x = j.x + offset(Some(det), "X") * j.facing * k;
    Some((WorldSphere { x, y: j.y + j.detect_y * k, r: j.detect_r * k, ..WorldSphere::default() }, det))
}

fn jack_hit_shapes(w: &World, id: ActorId, out: &mut Vec<WorldSphere>) -> bool {
    match jack_detect(w, id) {
        Some((s, _)) => {
            out.push(s);
            true
        }
        None => false,
    }
}

/// The kind's `spawn`: the state around the class data, the ground probe, then the parent's BeginPlay blast-box loop.
fn jack_spawn(w: &mut World, f: FighterId, r: &SpawnRequest) -> (WorldActorState, bool) {
    let data = w.data.clone();
    let cls = w.names.str(r.cls);
    let a = actor_data(w, &data, ActorRef::Fighter(f), r.cls)
        .unwrap_or_else(|| panic!("{cls}: no actor data for its spawn (the importer gives every spawned class)"));
    let np = request_props(w, f, r);
    let at = spawn_place(w, f, &np);
    // The probe: from the HurtBox's centre 70 down, against the stage's floor and its platforms.
    let facing = crate::fighter::facing(w, f);
    let hurt = obj(&a.components, "HurtBox");
    let hx = at.x + offset(hurt, "X") * facing;
    let hy = at.y + offset(hurt, "Z");
    let on = |left: Real, right: Real, top: Real| hx >= left && hx <= right && top <= hy && top >= hy - 70.0;
    // (the stage's WorldStatic solids with the block: `static_shapes`; a polygon solid by its upper outline at x)
    let grounds =
        crate::world::stage_query::static_shapes(w, QUERY_WORLDSTATIC, name!("HarleyJackInTheBox ground probe"));
    let grounded = grounds
        .boxes
        .iter()
        .any(|g| on(crate::math::narrow(g.left), crate::math::narrow(g.right), crate::math::narrow(g.top)))
        || grounds.polys.iter().any(|q| {
            let g = q.bounds();
            on(crate::math::narrow(g.left), crate::math::narrow(g.right), q.top_at(hx))
        })
        || w.stage.stage_platforms.iter().any(|p| on(p.left, p.right, p.top));
    let det = jack_component(w, f, a, false);
    let mut j = JackBox {
        hit: HitPacket::from_props(&w.names, obj(&a.p, "HitBoxDamage").unwrap_or(&Props::new()), None),
        attack_id: r.attack_id,
        x: at.x,
        y: at.y,
        facing,
        grounded,
        detect_y: offset(det, "Z"),
        detect_r: radius(det),
        blast_r: radius(jack_component(w, f, a, true)),
        ..JackBox::default()
    };
    let sb = spawn_box(w);
    // the parent's BeginPlay loop
    let dead = blast_box_loop(
        &sb,
        &mut j.x,
        &mut j.y,
        None,
        flag(&a.p, "ForceSpawnPositionInsideBlastBox"),
        &mut j.blast_bounds,
        flag(&a.p, "DestroyOnExitedArena?"),
    );
    (WorldActorState::JackBox(j), dead)
}

/// The jack-in-the-box's tick.
fn jack_step(w: &mut World, id: ActorId) {
    let me = ActorRef::Actor(id);
    let (f, k) = (owner_of(w, id), scale_of(w, id));
    let p = actor_p(w, me);
    let doe = flag(p, "DestroyOnExitedArena?");
    let balloons = timer_ticks(num(p, "DelayUntilBalloons"));
    let active_at = timer_ticks(num(p, "DelayUntilHitboxActive"));
    let life = timer_ticks(num(p, "MaxLifetime"));
    let Some(j) = jack_mut(w, id) else { return };
    j.age += 1;
    let n = crate::real(j.age - 1); // the timer ticks counted since the spawn frame's
    let die = |w: &mut World| {
        if let Some(a) = w.actors.actors.get_mut(id) {
            a.dead = true;
        }
    };
    if blast_timer_exit(doe, &mut j.blast_at, &j.blast_bounds, n, j.x, j.y) {
        die(w);
        return;
    }
    if j.exploded {
        if crate::real(j.age) >= crate::real(j.explode_age) + latent_frames(1.0) {
            die(w);
        }
        return;
    }
    #[allow(clippy::float_cmp, reason = "an exact tick match")]
    if n == balloons {
        j.balloons = true;
        let (x, y, fid) = (j.x, j.y, w.fighter(f).id);
        sound(w, fid, name!("sfx_cha_harley_jester_inflate"), x, y);
    }
    let Some(j) = jack_mut(w, id) else { return };
    #[allow(clippy::float_cmp, reason = "an exact tick match")]
    if n == active_at {
        j.active = true;
    }
    if n >= life && !j.endless {
        die(w);
        return;
    }
    if !j.active {
        return;
    }
    let detector = jack_detect(w, id);
    let types = hit_box_types(detector.as_ref().map(|(_, c)| *c));
    let shape = detector.map(|(s, _)| s);
    // HandleFighterOverlap @2772 tests BPI_BaseFighter, which a summoned fighter also implements.
    let fighters = w.all_ids();
    // A destroyed summon has left the pawn list, so it cannot produce an end overlap in the walk below.
    if w.pawns.is_some()
        && let Some(j) = jack_mut(w, id)
    {
        let mut inside = std::mem::take(&mut j.inside);
        let mut allies = std::mem::take(&mut j.allies);
        inside.retain(|&oid| w.by_id(oid).is_some());
        allies.retain(|&o| {
            if fighters.contains(&o) {
                return true;
            }
            unbind_jump(w, o, me);
            false
        });
        let Some(j) = jack_mut(w, id) else { return };
        (j.inside, j.allies) = (inside, allies);
    }
    for o in fighters {
        let oid = w.fighter(o).id;
        let Some(j) = jack_mut(w, id) else { return };
        let at = j.inside.iter().position(|&i| i == oid);
        // The timer and explosion query Pawn explicitly. Only entry uses the HitBox channel.
        if shape.as_ref().is_none_or(|s| !hit_box_touches(w, f, o, s.x, s.y, s.r)) {
            let Some(at) = at else { continue };
            let Some(j) = jack_mut(w, id) else { return };
            j.inside.remove(at);
            if let Some(a) = j.allies.iter().position(|&x| x == o) {
                j.allies.remove(a);
                unbind_jump(w, o, me);
            }
            continue;
        }
        if at.is_some() {
            continue;
        }
        let Some(j) = jack_mut(w, id) else { return };
        j.inside.push(oid);
        jack_overlap(w, id, o);
        if jack_of(w, id).is_none_or(|j| j.exploded) {
            return;
        }
    }
    let shape = shape.map(|s| HitShape::Sphere { x: s.x, y: s.y, r: s.r });
    let Some(j) = jack_mut(w, id) else { return };
    let (mut over, mut once, hit) = (std::mem::take(&mut j.over), std::mem::take(&mut j.once), j.hit.clone());
    // Unverified: a clank that explodes the box here does not end the frame's other begin overlaps; whether the build
    // still sends those once Explode has the shape's collision off is not known.
    hit_box_actor_hits(w, me, &hit, &types, shape, &mut over, &mut once);
    if let Some(j) = jack_mut(w, id) {
        // (a clank's hit back explodes the box: its detection shape is off)
        if j.exploded {
            over.clear();
        }
        j.over = over;
        j.once = once;
    }
    let Some(j) = jack_of(w, id) else { return };
    if j.exploded || dead_of(w, id) || crate::real(j.age) < j.scan_at {
        return;
    }
    // ScanForEnemyFighters @9359 passes GetTransform() of the actor to ComponentOverlapActors.
    // It can still find a fighter who has left the offset detector, and vice versa.
    // Unverified: the 2D query keeps the detector's depth axis here. The actor rotation passed to the
    // query may instead turn the capsule upright.
    let (x, y, r, off) = (j.x, j.y, j.detect_r * k, j.no_collision);
    let team = w.fighter(f).team.team;
    let mut any = false;
    if !off {
        // The timer's ComponentOverlapActors @9436 has the same BaseFighter filter as Explode.
        for o in w.all_ids() {
            if !touches(w, f, o, x, y, r, true) {
                continue;
            }
            any = true;
            if w.fighter(o).team.team != team && !invulnerable(w, o) {
                jack_explode(w, id);
                return;
            }
        }
    }
    if let Some(j) = jack_mut(w, id) {
        if any {
            j.scan_at += timer_ticks(Some(0.1));
        } else {
            j.scan_at = Real::INFINITY; // K2_ClearAndInvalidateTimerHandle @9573
        }
    }
}

/// AfterJumpTriggered @8827 (inside the ally's jump press, ahead of his jump logic).
fn jack_jump_pressed(w: &mut World, id: ActorId, o: FighterId) {
    let me = ActorRef::Actor(id);
    if dead_of(w, id) {
        return;
    }
    let oid = w.fighter(o).id;
    let Some(j) = jack_mut(w, id) else { return };
    if !j.active {
        return;
    }
    jack_deactivate(j);
    j.reset_for = oid;
    j.reset_age = j.age;
    let f = owner_of(w, id);
    if !projectile_blocks(w, &dealer(w, me), o) && !invulnerable(w, o) {
        mid_frame_hit(w, o);
        let pkt = packet(w, id, "AllyHitBox");
        let dir = leaning(w, id, "AllyHitBox");
        let d = dealer(w, me);
        let at = at_of(w, o);
        apply_projectile_hit(w, &d, o, &pkt, &[], at, Some(dir), &[], charge_pct(w, me));
        // NotifyAllyOfHit at the call's end (@21344): a team mate, not Harley herself.
        if o != f {
            let d = dealer(w, me);
            ally_hit(w, &d, o, &pkt);
        }
    }
    reset_jump_counts(w, o);
    jack_explode(w, id);
}

/// ReceiveEndPlay @8157 (the labels) and the parent's (DestroySpawnedActor @15507 / EndPlay @17018): DeathVFX
/// PS_HarleySPD_ConfettiMine at DeathVFXScale and the 'Ak Death Location' sound, after an explosion too, unless
/// DestroyVFXBlocked (Taz's eat, Buff_C015HitProjectile @1214: `WorldActor::destroy_fx_blocked`).
fn jack_end(w: &mut World, id: ActorId) {
    let me = ActorRef::Actor(id);
    let Some(j) = jack_mut(w, id) else { return };
    if j.ended {
        return;
    }
    j.ended = true;
    let allies = std::mem::take(&mut j.allies);
    let (x, y) = (j.x, j.y);
    // (not in the Lab reset's pass: an old pawn there)
    if !reset_pass(w) {
        for o in allies {
            unbind_jump(w, o, me);
        }
    }
    if destroy_fx_blocked(w, id) {
        return;
    }
    let f = owner_of(w, id);
    let (fid, cls) = (w.fighter(f).id, w.actors.actors.get(id).expect("a live actor").cls);
    let p = actor_p(w, me);
    let off = obj(p, "Death VFX Offset");
    let (oz, ox) = (off.and_then(|o| num(o, "Z")).unwrap_or(0.0), off.and_then(|o| num(o, "X")).unwrap_or(0.0));
    let vfx = text(p, "DeathVFX").filter(|s| !s.is_empty()).map(|s| s.to_owned());
    let scale = obj(p, "DeathVFXScale").and_then(|s| num(s, "X")).unwrap_or(1.0);
    let ak = text(p, "Ak Death Location").filter(|s| !s.is_empty()).map(|s| s.to_owned());
    if let Some(v) = vfx {
        let v = w.lit(&v);
        emitter(w, cls, fid, v, x, y + oz, scale, ox, [0.0; 3]);
    }
    if let Some(a) = ak {
        let a = w.lit(&a);
        sound(w, fid, a, x, y);
    }
}

// ---- the calls a buff's graph makes on the box (CarryHooks: Buff_C015HitProjectile's)

fn carry_id(a: ActorRef) -> ActorId {
    match a {
        ActorRef::Actor(id) => id,
        _ => unreachable!("a HarleyJackInTheBox carry hook is called with its own actor"),
    }
}

/// No movement component is enabled: it never moves of its own (the tunnel refuses it).
fn carry_moving(_w: &World, _a: ActorRef) -> bool {
    false
}

fn carry_at(w: &World, a: ActorRef) -> V2 {
    jack_of(w, carry_id(a)).map_or(V2 { x: 0.0, y: 0.0 }, |j| V2 { x: j.x, y: j.y })
}

/// K2_SetActorLocation(teleport) of the eat.
fn carry_place(w: &mut World, a: ActorRef, x: Real, y: Real) {
    if let Some(j) = jack_mut(w, carry_id(a)) {
        j.x = x;
        j.y = y;
    }
}

/// GetVelocity(): still.
fn carry_velocity(_w: &World, _a: ActorRef) -> V2 {
    V2 { x: 0.0, y: 0.0 }
}

/// StopMovementImmediately: no movement to stop.
fn carry_set_velocity(_w: &mut World, _a: ActorRef, _vx: Real, _vy: Real) {}

/// SetActorEnableCollision: every primitive (HurtBox, FighterDetectionHitbox, the explosion shape). A disable ends the
/// actor's overlaps inside the call (SetActorEnableCollision 142809d50): AllyEndOverlap @9797 for each
/// ally (out of OverlappedFighters, the jump unbound, the label gone), and the scan's next tick finds no one (its
/// timer cleared, @9573).
fn carry_collision(w: &mut World, a: ActorRef, _buff: u32, on: bool) {
    let id = carry_id(a);
    let Some(j) = jack_mut(w, id) else { return };
    j.no_collision = !on;
    if on {
        return;
    }
    let allies = std::mem::take(&mut j.allies);
    j.inside.clear();
    j.over.clear();
    for o in allies {
        unbind_jump(w, o, a);
    }
}

/// BPI_SetLifetimePaused: not called on the box by any path the port reaches (the tunnel refuses an actor that does
/// not move; Marvin's bubble tests no World.actors actor), so its MaxLifetime count (`jack_step`) has no pause.
fn carry_pause_life(_w: &mut World, _a: ActorRef, _buff: u32, _on: bool) {}

const CARRY: CarryHooks = CarryHooks {
    moving: carry_moving,
    team: owner_team,
    at: carry_at,
    place: carry_place,
    velocity: carry_velocity,
    set_velocity: carry_set_velocity,
    collision: carry_collision,
    pause_life: carry_pause_life,
    tick: None,
};

/// This file's registry entries (the gloves' kinds, the jack-in-the-box's, the three confetti buffs).
pub fn register(r: &mut Registry) -> Result<(), RegistryError> {
    let glove = ActorEntry::new(
        ActorClass::Projectile(ProjectileClass::HarleyDownAirProjectile),
        ActorHooks::Projectile(glove_kind()),
    );
    r.actors.enter("HarleyDownAirProjectile_C", glove)?;
    let side = ActorEntry {
        parents: &["HarleyDownAirProjectile_C"],
        ..ActorEntry::new(
            ActorClass::Projectile(ProjectileClass::HarleySideAirProjectile2),
            ActorHooks::Projectile(glove_kind()),
        )
    };
    r.actors.enter("HarleySideAirProjectile2_C", side)?;
    let jack = WorldActorHooks {
        attack_type: Some(|w, id| num(actor_p(w, ActorRef::Actor(id)), "ProjectileAttackType").map_or(0, to_int32)),
        can_clank: Some(|w, id| jack_of(w, id).is_some_and(|j| j.active)),
        clank_packet: Some("ProjectileClankHitBox"),
        spawn: Some(jack_spawn),
        // its shapes read the actor's scale (the ground probe of BeginPlay is ahead of SetSizeScale: at 1); the view too
        size: Some(SizeHooks::default()),
        bodies: Some(jack_bodies),
        hurt_box: Some(jack_hurt),
        hit_shapes: Some(jack_hit_shapes),
        any_damage: Some(|w, id, _dmg, _causer| jack_explode(w, id)), // ReceiveAnyDamage @8011
        step: Some(jack_step),
        jump_pressed: Some(jack_jump_pressed),
        end: Some(jack_end),
        ..WorldActorHooks::default()
    };
    r.actors.enter(
        JACK,
        ActorEntry {
            spawned_meet_bodies: true,
            carry: Some(CARRY),
            ..ActorEntry::new(ActorClass::World(WorldActorClass::HarleyJackInTheBox), ActorHooks::World(jack))
        },
    )?;
    crate::combat::confetti::register(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_jack_in_the_box_starts_where_the_ts_class_does() {
        let j = JackBox::default();
        assert_eq!(j.blast_at, f64::from(0.1_f32));
        assert_eq!(j.scan_at, Real::INFINITY);
        assert_eq!((j.reset_for, j.reset_age), (-1, -1));
        assert!(!j.active && !j.exploded && !j.ended);
    }

    #[test]
    fn deactivating_stops_the_enemy_scan() {
        let mut j = JackBox { active: true, scan_at: 3.0, ..JackBox::default() };
        jack_deactivate(&mut j);
        assert!(!j.active);
        assert_eq!(j.scan_at, Real::INFINITY);
    }
}
