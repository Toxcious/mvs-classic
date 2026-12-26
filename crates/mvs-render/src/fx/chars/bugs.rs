//! Bugs Bunny's effects: the safe's direction and ribbon, his
//! rockets' particle components, the tunnel's hole and dirt, Buff_Charm's head emitter. Offsets are each class's
//! ubergraph's. His pawn's props and his classes' meshes are mvs-view's (chars/bugs.rs).
//!
//! The first draw of his systems under the loading screen (warmSlots) is the match's warm-up (crate::warm): every
//! system of his owner's emitters made before the first frame.

use std::collections::HashMap;

use mvs_data::value::{Props, Value};
use mvs_sim::World;
use mvs_sim::actors::projectile::{AttachParentOut, Projectile, ProjectileExt, attach_parent};
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorId, ActorRef};
use mvs_sim::chars::bugs::charm::charmed;
use mvs_sim::chars::bugs::perks::SHOCKWAVE;
use mvs_sim::chars::bugs::rockets::{ROCKET_F, ROCKET_UP, at_smoke};
use mvs_sim::chars::bugs::safe::safe_velocity;
use mvs_sim::chars::bugs::tunnel::{TUNNEL, Tunnel};
use mvs_sim::events::Event;
use mvs_sim::fighter::common::{actor_def, latent_frames};
use mvs_sim::names::Name;
use mvs_vfx::math::{IDENTITY, Rows, V3, compose_rows, rotation_rows};
use mvs_vfx::{Attachment, SystemId};
use mvs_view::actors::actor_rot;

use super::{CharFx, CharFxHooks, ProjFxState, ProjRule};
use crate::fx::Fx;
use crate::fx::attach::{mul_row, rot_rows, xyz};

/// What Bugs Bunny's effects keep between steps.
#[derive(Debug, Default)]
pub(crate) struct Bugs {
    flights: HashMap<i32, SafeFlight>,
    /// RocketUp's smoke by the rocket's sequence number (None: not drawn).
    smoke: HashMap<i32, Option<Smoke>>,
    /// The tunnels' holes by the actor's sequence number.
    holes: HashMap<i32, Hole>,
    /// The dirt bursts the tunnels' Delay has yet to draw.
    pending: Vec<Pending>,
    /// Buff_Charm's head emitter by the charmed fighter's id (None: not loaded).
    charm: HashMap<i32, Option<SystemId>>,
    warned: std::collections::BTreeSet<String>,
}

fn me(c: &mut CharFx) -> &mut Bugs {
    match c {
        CharFx::Bugs(s) => s,
        _ => unreachable!("a Bugs Bunny rule entered by another module"),
    }
}

impl Bugs {
    /// The system when it is loaded, else a warning once.
    fn has(&mut self, fx: &mut Fx, ps: &str) -> bool {
        if fx.player.emitter_count(ps).is_some() {
            return true;
        }
        if self.warned.insert(ps.to_owned()) {
            eprintln!("warning: Bugs: {ps} is not loaded");
        }
        false
    }

    fn clear(&mut self, fx: &mut Fx) {
        for h in self.holes.drain().filter_map(|(_, r)| r.h) {
            fx.player.kill(h);
        }
        for h in self.charm.drain().filter_map(|(_, h)| h) {
            fx.player.kill(h);
        }
        // (a RocketUp the reset leaves in the World draws its smoke again from its next step)
        for s in self.smoke.drain().filter_map(|(_, s)| s) {
            fx.player.kill(s.h);
        }
        for (_, flight) in self.flights.drain() {
            flight.stop(fx);
        }
        self.pending.clear();
    }
}

impl CharFxHooks for Bugs {
    fn actors(&mut self, fx: &mut Fx, w: &World) {
        self.safe_actors(fx, w);
        self.tunnel_actors(fx, w);
    }

    fn place(&mut self, fx: &mut Fx, w: &World) {
        self.place_charm(fx, w);
        self.place_pending(fx, w);
    }

    fn reset(&mut self, fx: &mut Fx) {
        self.clear(fx);
    }

    fn end(&mut self, fx: &mut Fx) {
        self.clear(fx);
    }
}

/// The classes' own effects, by class name.
pub(crate) const RULES: &[(&str, ProjRule)] = &[
    (ROCKET_F, ProjRule { more: &["ParticleSystem1"], parent: Some(squash_parent), ..ProjRule::NONE }),
    (
        ROCKET_UP,
        ProjRule { more: &["ParticleSystem1"], tick: Some(smoke_tick), end: Some(smoke_end), ..ProjRule::NONE },
    ),
    // A World actor: entered for own_emitter only (MulticastDustVFX, the event of mvs-sim chars/bugs/tunnel.rs).
    (TUNNEL, ProjRule { own_emitter: Some(tunnel_dirt), ..ProjRule::NONE }),
    // Entered for own_emitter only: its BeginPlay burst's Team (mvs-sim chars/bugs/perks.rs shockwave_begin).
    (SHOCKWAVE, ProjRule { own_emitter: Some(shockwave_burst), ..ProjRule::NONE }),
];

/// TunnelShockwave_C ReceiveBeginPlay (off a dedicated server): SpawnEmitterAtLocation(PS_SupermanSPU_Impact, the
/// actor's location, rot 0, scale 1, auto destroy) @198, then Team = SelectFloat(0.6, Conv_IntToFloat(the
/// Instigator's Comp_Pawn_SkinManager GetColorIndex), IsLocalOnlinePlayer) @448-590. The Instigator is the
/// traveller, the event's `fighter`.
fn shockwave_burst(_c: &mut CharFx, fx: &mut Fx, w: &World, e: &Event) -> bool {
    let Event::ProjectileDeath { fighter, vfx: Some(v), x, y, .. } = *e else { return false };
    if fighter < 0 {
        return false;
    }
    let team = if fx.team(fighter) == 0.6 { 0.6 } else { f64::from(fx.color_index(fighter)) };
    fx.player.spawn(w.names.str(v), [0.0, f64::from(-x), f64::from(y)], [0.0; 3], [1.0; 3], &[("Team", team)]);
    true
}

// ---- the safe ----
// BugsBunnySafe SetHitVisualsActive @7838 destroys both components, then attaches the ribbon at the root
// @5256 and DirectionVFX 150 cm towards the camera @4695. A new knock calls SetHitbox(true) even in flight.
// Track the neutral safe too: it has no owner for place_projectiles until the first knock.
const RIBBON: &str = "PS_BugsBunnySafeRibbon";
const CAP: &str = "PS_Safe_HeavyProjectile";

#[derive(Debug)]
struct SafeFlight {
    last_hit: mvs_sim::Real,
    ribbon: Option<SystemId>,
    cap: Option<SystemId>,
    pitch: f64,
    yaw: f64,
    seen: bool,
}

impl SafeFlight {
    fn stop(&self, fx: &mut Fx) {
        for h in self.ribbon.into_iter().chain(self.cap) {
            fx.player.kill(h);
        }
    }

    // ReceiveTick @5948-6303: FindLookAtRotation(0, GetVelocity), RLerp with shortest path off.
    fn turn(&mut self, vx: f64, vy: f64) -> [[f64; 3]; 3] {
        let alpha = crate::fx::STEP * 7.5;
        let yaw = if vx == 0.0 { 0.0 } else { (-vx).atan2(0.0) };
        self.yaw += (yaw - self.yaw) * alpha;
        self.pitch += (vy.atan2(vx.abs()) - self.pitch) * alpha;
        let r = rotation_rows(self.pitch, self.yaw, 0.0);
        std::array::from_fn(|i| std::array::from_fn(|j| r[3 * i + j]))
    }
}

impl Bugs {
    fn safe_actors(&mut self, fx: &mut Fx, w: &World) {
        for (id, p) in w.actors.projectiles.iter() {
            let ProjectileExt::BugsBunnySafe(s) = &p.ext else { continue };
            if p.dead || !s.box_on {
                continue;
            }
            let scale = f64::from(p.scale);
            let root = Attachment {
                loc: [0.0, -f64::from(p.x), f64::from(p.y)],
                rot: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                scale: Some([scale; 3]),
            };
            let mut at = root;
            at.loc[0] = 150.0 * scale;
            if self.flights.get(&p.seq).is_none_or(|f| f.last_hit != s.last_hit) {
                if let Some(old) = self.flights.remove(&p.seq) {
                    old.stop(fx);
                }
                // GetInstigator @4810 stays the spawner's even after a team-mate knocks the safe.
                let team = (s.orig_inst >= 0).then(|| ("Team", fx.team(s.orig_inst)));
                let ribbon = fx.player.spawn_attached(RIBBON, &root, scale, team.as_slice());
                let cap = fx.player.spawn_attached(CAP, &at, scale, team.as_slice());
                self.flights
                    .insert(p.seq, SafeFlight { last_hit: s.last_hit, ribbon, cap, pitch: 0.0, yaw: 0.0, seen: false });
            }
            let flight = self.flights.get_mut(&p.seq).expect("the active safe");
            flight.seen = true;
            let shown = !mvs_sim::actors::tunnel_carry::carry_hidden(w, ActorRef::Projectile(id));
            if let Some(h) = flight.ribbon {
                fx.player.attach(h, &root);
                fx.player.set_visible(h, shown);
            }
            if let Some(h) = flight.cap {
                let (vx, vy) = safe_velocity(p);
                at.rot = flight.turn(f64::from(vx), f64::from(vy));
                fx.player.attach(h, &at);
                fx.player.set_visible(h, shown);
            }
        }
        self.flights.retain(|_, flight| {
            if std::mem::take(&mut flight.seen) {
                return true;
            }
            flight.stop(fx);
            false
        });
    }
}

// ---- the rockets ----
// The shared path draws the class's ParticleSystem (PS_HeavyProjectile_ArmorBreak, Team from ParentProjectilePhysics
// SetTeamColor @1873); these rules add the rest.
// - The flame: ParticleSystem1 (PS_BugsBunnyRocket) under StaticMesh on both, at (0, -350, 0) (Up: -349.69), yaw 90,
//   scale 1, bStartWithTickEnabled false (drawn while the actor lives, as the other actors' particle components with
//   bStartWithTickEnabled false). StaticMesh.SetVisibility(true, false) @125 / @130 does not propagate: its children
//   are not hidden with it before AT_ON, so the flame is drawn from the spawn. Nothing writes its Team (SetTeamColor
//   writes ParticleSystem's alone; the system has no Team parameter, so the shared path's Team changes nothing).
// - RocketF's RocketSquash (@554, the timeline of mvs-view chars/bugs.rs's rocket mesh) sets StaticMesh's relative
//   scale: both particle components are its children and follow it (the parent rule).
// - RocketUp's smoke: Delay(7.0) @1764 -> @1819 SpawnEmitterAttached(PS_BugsBunnyRocket_DarkSmoke, ParticleSystem1,
//   no socket, location 0, rotation 0, scale 1, SnapToTarget, auto destroy): at ParticleSystem1's origin, turned with
//   it, at world scale 1 (SnapToTarget's relative scale is 1 over the parent's world scale); no Team parameter. Not
//   stored and never deactivated: it dies with the rocket (its attach parent's owner). Drawn from the first step whose
//   rocket age is at or past AT_SMOKE (a rollback that takes the age back below it leaves it in place).

const SMOKE: &str = "PS_BugsBunnyRocket_DarkSmoke";
const DEG: f64 = std::f64::consts::PI / 180.0;

/// `squashParent`: RocketF's StaticMesh as the attach parent of its particle components: the construction script's
/// transform with the squash timeline's scale from AT_ON (StaticMesh hangs from the root Capsule directly, so
/// attach_parent is its own transform).
fn squash_parent(_w: &World, pr: &Projectile, cs: &Props, name: &str) -> AttachParentOut {
    let mut p = attach_parent(cs, name);
    if pr.age >= mvs_view::rocket_at_on() {
        p.scale = mvs_view::rocket_squash_scale(pr.age, p.scale.map(f64::from)).map(mvs_sim::math::narrow);
    }
    p
}

/// RocketUp's smoke: its handle and ParticleSystem1's place under the actor's root (`smokeFollow`'s rel / relRot).
#[derive(Debug)]
struct Smoke {
    h: SystemId,
    rel: V3,
    rel_rot: Rows,
}

/// ParticleSystem1's place under the actor's root (its attach parent's transform and its own).
fn smoke_rel(cs: &Props) -> (V3, Rows) {
    let c = cs.get("ParticleSystem1").and_then(Value::as_obj);
    let par = attach_parent(cs, "ParticleSystem1");
    let pr: Rows = std::array::from_fn(|k| par.rot[k]).map(f64::from);
    let l = xyz(c.and_then(|c| c.get("RelativeLocation")), 0.0);
    let own = [f64::from(par.scale[0]) * l[0], f64::from(par.scale[1]) * l[1], f64::from(par.scale[2]) * l[2]];
    let d = mul_row(own.map(f64::from), &pr);
    let rel = std::array::from_fn(|k| f64::from(par.loc[k]) + d[k]);
    (rel.map(f64::from), compose_rows(&rot_rows(c.and_then(|c| c.get("RelativeRotation"))), &pr))
}

/// The smoke's world transform at world scale 1 (the SnapToTarget attachment), from the actor's place of the step.
fn smoke_at(w: &World, pr: &Projectile, st: &ProjFxState, s: (&V3, &Rows)) -> Attachment {
    let rot = actor_rot(w, pr);
    let d = mul_row(*s.0, &rot);
    let loc = [f64::from(pr.scale) * d[0], -st.x + f64::from(pr.scale) * d[1], st.y + f64::from(pr.scale) * d[2]];
    let r = compose_rows(s.1, &rot);
    Attachment { loc, rot: std::array::from_fn(|i| std::array::from_fn(|j| r[i * 3 + j])), scale: Some([1.0; 3]) }
}

fn smoke_tick(c: &mut CharFx, fx: &mut Fx, w: &World, st: &mut ProjFxState) {
    let b = me(c);
    let Some(pr) = w.actors.projectiles.get(st.id) else { return };
    match b.smoke.get(&st.seq) {
        Some(Some(s)) => {
            let at = smoke_at(w, pr, st, (&s.rel, &s.rel_rot));
            if fx.player.alive(s.h) {
                fx.player.attach(s.h, &at);
            }
            return;
        }
        Some(None) => return,
        None => {}
    }
    if f64::from(pr.age) < f64::from(at_smoke()) {
        return;
    }
    let Some(cs) = actor_def(w, ActorRef::Projectile(st.id), pr.cls).map(|d| &d.components) else {
        b.smoke.insert(st.seq, None);
        return;
    };
    let (rel, rel_rot) = smoke_rel(cs);
    let made = if b.has(fx, SMOKE) {
        let at = smoke_at(w, pr, st, (&rel, &rel_rot));
        fx.player.spawn_attached(SMOKE, &at, 1.0, &[]).map(|h| Smoke { h, rel, rel_rot }) // @1819
    } else {
        None
    };
    b.smoke.insert(st.seq, made);
}

fn smoke_end(c: &mut CharFx, fx: &mut Fx, _w: &World, st: &mut ProjFxState) {
    if let Some(Some(s)) = me(c).smoke.remove(&st.seq) {
        fx.player.kill(s.h);
    }
}

// ---- the tunnel ----
// BugsBunnyTunnelParent_C. Its pick-up widget is the HUD's.
// - The hole: Comp_Pawn_Tunnel calls Init Facing right after FinishSpawningActor (@2355) -> @9405 -> @4043:
//   not on a dedicated server and PortalVFX not valid -> PortalVFX = SpawnEmitterAttached(PS_BugsBunnyTunnel, Scene,
//   no socket, (0, 0, -20), PortalVFXRotation, PortalVFXScale, SnapToTarget, auto destroy) @4123, SetRelativeScale3D(
//   PortalVFXScale) @4211 (the relative scale is PortalVFXScale whatever SnapToTarget made of it), SetTemplate (the
//   same system) @4271, Team = SelectFloat(0.6, the Instigator's colour index, IsLocalOnlinePlayer) @4474-4525.
//   Scene is under the root Capsule with no relative transform (the class data); the actor: the sim's x / y, yaw
//   -90 facing left / +90 right, scale 1.25 (Comp_Pawn_Tunnel @1794; the yaws of @1713 / @1744). PortalVFXRotation
//   (0, 0, 0), PortalVFXScale (0.75, 0.75, 1) (the class defaults): world location the actor + (0, 0, -25), world
//   scale (0.9375, 0.9375, 1.25). ReceiveEndPlay destroys it @9184-9227 (K2_DestroyComponent: gone at once);
//   TransitionOut (@4584) destroys the actor at once, so the hole lives as long as the tunnel. PortalOutro (@4610,
//   OutroPortalVFX and the second hole of @365) is called by C020's PortalParent alone: nothing for Bugs.
// - The dirt: MulticastDustVFX @14688: SpawnEmitterAtLocation(PS_BugsBunnyDirtBurst, the actor's location,
//   rotation 0 (the bytecode's EX_RotationConst), scale 1, auto destroy) @14716, Team = SelectFloat(0.6, the
//   Instigator's BPI_GetColorValue, IsLocalOnline) @14939-14990. Called in ProjectileOverlap's begin overlap @12025
//   (the entered tunnel, when a projectile goes through) and, after Delay(ProjectieThroughTunnelTime) @13443, on the
//   closest tunnel (the cast of @11840) @586. The sim raises one projectileDeath event of the class at the overlap
//   (to: the closest's place); the rule below draws the first and counts the Delay for the second.
//   Deviation: the Delay is counted here, not in the sim: due at the event's tick + latentFrames(time) - 1 (the
//   Delay counted in its call frame: the tunnel ticks after the projectiles' moves, as its Stop Delay; drawn at the
//   first placed step at or past it), dropped when the entered tunnel is gone by then (its latent action goes with
//   it) or the closest is (the cast's object is no longer valid). A second overlap of the same tunnel while it runs
//   does not start another (the same latent UUID) but moves its target to the new closest (the cast variable is
//   written again). A rollback that takes the event back leaves a scheduled one in place.
//   Buff_TunnelTeleport's PS_BugsBunnyDirtBurst (@5177) is not drawn: Comp_Pawn_Tunnel's UseTeleportBuff is false.

const HOLE: &str = "PS_BugsBunnyTunnel";
const DIRT: &str = "PS_BugsBunnyDirtBurst";
/// Comp_Pawn_Tunnel @1794.
const ACTOR_SCALE: f64 = 1.25;
/// @4123.
const HOLE_Z: f64 = -20.0;

/// A dirt burst the Delay has yet to draw.
#[derive(Debug)]
struct Pending {
    /// The world tick the Delay ends at.
    due: i32,
    owner: i32,
    /// The entered tunnel's sequence number (the latent action's).
    from: i32,
    /// The closest's (the cast variable).
    to: i32,
}

/// A tunnel's hole: whose tunnel it is and when that was made (a rollback's other tunnel under the same sequence
/// number is another; its place is no mark, a tunnel goes with its floor), and its handle.
#[derive(Debug)]
struct Hole {
    owner: i32,
    start: mvs_sim::Real,
    h: Option<SystemId>,
}

/// The live tunnels of `owner` (a pawn's id): the actor's id and sequence number, and its state.
fn tunnels_of(w: &World, owner: i32) -> impl Iterator<Item = (ActorId, i32, &Tunnel)> {
    w.actors.actors.iter().filter_map(move |(aid, a)| match &a.state {
        WorldActorState::Tunnel(t) if !a.dead && a.owner_id == owner => Some((aid, a.seq, t)),
        _ => None,
    })
}

/// The live tunnel of `owner` nearest (x, y), an event's place of it: its floor may have moved it since in the same
/// step.
fn tunnel_near(w: &World, owner: i32, [x, y]: [f32; 2]) -> Option<(ActorId, i32)> {
    let d2 = |t: &Tunnel| (t.x - x).powi(2) + (t.y - y).powi(2);
    tunnels_of(w, owner).min_by(|a, b| d2(a.2).total_cmp(&d2(b.2))).map(|(aid, seq, _)| (aid, seq))
}

/// Where the hole of a tunnel is (Init Facing @4043).
fn hole_at(w: &World, (a, cls): (ActorRef, Name), t: &Tunnel) -> Attachment {
    let ps = xyz(actor_def(w, a, cls).and_then(|d| d.p.get("PortalVFXScale")), 1.0);
    let yaw = if t.facing_left { -90.0 } else { 90.0 };
    let r = rotation_rows(0.0, yaw * DEG, 0.0);
    Attachment {
        loc: [0.0, f64::from(-t.x), f64::from(t.y) + ACTOR_SCALE * HOLE_Z],
        rot: std::array::from_fn(|i| std::array::from_fn(|j| r[i * 3 + j])),
        scale: Some(ps.map(|k| ACTOR_SCALE * k)),
    }
}

impl Bugs {
    fn dirt(&mut self, fx: &mut Fx, owner: i32, x: f64, y: f64) {
        if self.has(fx, DIRT) {
            let team = fx.team(owner);
            fx.player.spawn(DIRT, [0.0, -x, y], [0.0; 3], [1.0; 3], &[("Team", team)]);
        }
    }

    /// `tunnelViews().actors`: a hole per live tunnel, where the tunnel is now (it goes with its floor).
    fn tunnel_actors(&mut self, fx: &mut Fx, w: &World) {
        let live: Vec<(i32, i32, &Tunnel, (ActorRef, Name))> = w
            .actors
            .actors
            .iter()
            .filter_map(|(aid, a)| match &a.state {
                WorldActorState::Tunnel(t) if !a.dead => Some((a.seq, a.owner_id, t, (ActorRef::Actor(aid), a.cls))),
                _ => None,
            })
            .collect();
        // (the gone ones first: a third tunnel's spawn destroys the oldest in the same step)
        let gone: Vec<i32> = self.holes.keys().copied().filter(|s| !live.iter().any(|l| l.0 == *s)).collect();
        for s in gone {
            if let Some(Hole { h: Some(h), .. }) = self.holes.remove(&s) {
                fx.player.kill(h);
            }
        }
        for (seq, owner, t, a) in live {
            // (another tunnel under the same sequence number after a rollback)
            if let Some(r) = self.holes.get(&seq)
                && (r.owner != owner || r.start != t.start)
            {
                if let Some(h) = r.h {
                    fx.player.kill(h);
                }
                self.holes.remove(&seq);
            }
            if let Some(r) = self.holes.get(&seq) {
                if let Some(h) = r.h {
                    fx.player.attach(h, &hole_at(w, a, t));
                }
                continue;
            }
            let h = self.hole_of(fx, w, a, owner, t);
            self.holes.insert(seq, Hole { owner, start: t.start, h });
        }
    }

    fn hole_of(&mut self, fx: &mut Fx, w: &World, a: (ActorRef, Name), owner: i32, t: &Tunnel) -> Option<SystemId> {
        if !self.has(fx, HOLE) {
            return None;
        }
        let team = fx.team(owner);
        fx.player.spawn_attached(HOLE, &hole_at(w, a, t), 1.0, &[("Team", team)])
    }

    /// `tunnelViews().place`: the Delay's dirt bursts that are due.
    fn place_pending(&mut self, fx: &mut Fx, w: &World) {
        if self.pending.is_empty() {
            return;
        }
        let now = w.flow.tick;
        let due: Vec<Pending> = {
            let (due, keep) = std::mem::take(&mut self.pending).into_iter().partition(|p| now >= p.due);
            self.pending = keep;
            due
        };
        for p in due {
            let at =
                |seq| tunnels_of(w, p.owner).find(|l| l.1 == seq).map(|(_, _, t)| (f64::from(t.x), f64::from(t.y)));
            if let (Some(_), Some((x, y))) = (at(p.from), at(p.to)) {
                self.dirt(fx, p.owner, x, y); // @586
            }
        }
    }
}

/// The tunnel's ownEmitter: the dirt of the overlap @12025 and the Delay's second.
fn tunnel_dirt(c: &mut CharFx, fx: &mut Fx, w: &World, e: &Event) -> bool {
    let Event::ProjectileDeath { cls, fighter, vfx, x, y, to, .. } = *e else { return false };
    let (Some(v), Some(to)) = (vfx, to) else { return false };
    if w.names.str(v) != DIRT {
        return false;
    }
    let b = me(c);
    b.dirt(fx, fighter, f64::from(x), f64::from(y)); // @12025
    let (Some((aid, from)), Some((_, to))) = (tunnel_near(w, fighter, [x, y]), tunnel_near(w, fighter, to)) else {
        return true;
    };
    if from == to {
        return true; // one of the two is gone already
    }
    match b.pending.iter_mut().find(|q| q.owner == fighter && q.from == from) {
        Some(p) => p.to = to,
        None => {
            let d = actor_def(w, ActorRef::Actor(aid), cls);
            let time = d.and_then(|d| d.p.get("ProjectieThroughTunnelTime")).and_then(Value::as_f64).unwrap_or(0.0);
            let due = w.flow.tick + latent_frames(mvs_sim::math::narrow(time)) as i32 - 1;
            b.pending.push(Pending { due, owner: fighter, from, to });
        }
    }
    true
}

// ---- Buff_Charm's look on the charmed fighter ----
// ReceiveBeginPlay, the owner a BP_Fighter_Character (@1685): SpawnEmitterAttached(PS_BugsBunny_CharmedBuff, the
// owner's Mesh, fml_un_C_head, location (0, 0, 0), rotation (0, 0, 0), scale (1, 1, 1), KeepRelativeOffset, auto
// destroy, auto activate) @1709, kept as CharmBuffVFX @1827; SetFloatParameter(Team, SelectFloat(0.6, the owner's
// BPI_GetColorValue, IsLocalOnline)) @1945-2051: the charmed fighter's own colour.
// ReceiveDestroyed: CharmBuffVFX.K2_DestroyComponent @5286 (IsValid @5243): the component goes at once with the buff.
// The component is not given to Comp_FighterVisibilityManager.AddVFX (no call in the class), so the pawn's hiding
// does not hide it. Drawn while charmed() holds and the fighter is alive (the buffs end with the defeat).

const CHARM: &str = "PS_BugsBunny_CharmedBuff";
const CHARM_SOCKET: &str = "fml_un_C_head";

impl Bugs {
    fn place_charm(&mut self, fx: &mut Fx, w: &World) {
        for f in w.all_ids() {
            let fi = w.fighter(f);
            let id = fi.id;
            if fi.life.dead > 0.0 || !charmed(w, f) {
                if let Some(Some(h)) = self.charm.remove(&id) {
                    fx.player.kill(h);
                }
                continue;
            }
            if self.charm.contains_key(&id) {
                continue;
            }
            let h = if self.has(fx, CHARM) {
                let follow = fx.socket_follow(w, id, Some(CHARM_SOCKET), [0.0; 3], &IDENTITY, [1.0; 3]);
                let team = fx.team(id);
                fx.attach_to_mesh(w, id, CHARM, CHARM_SOCKET, follow, &[("Team", team)])
            } else {
                None
            };
            self.charm.insert(id, h);
        }
    }
}

/// A tunnel's floor moves it: its hole goes with it as the one system, and another tunnel under the same sequence
/// number (after a rollback) gets a hole of its own.
#[test]
fn a_moving_tunnel_keeps_its_hole() {
    use mvs_sim::combat::buffs::spawn_buff;
    use mvs_sim::input::NO_INPUT;
    use mvs_sim::setup::{MatchPlayer, MatchSetup};

    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no dev store: skipped");
        return;
    };
    let data = mvs_data::GameData::load(&store, &["bugs"], "trainingroomsmall").expect("Lab data");
    let player = MatchPlayer { character: Some("bugs".into()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player.clone(), player], rules: None, ..MatchSetup::default() };
    let mut w = World::new(data.into(), 1, &setup).expect("Lab");
    let mut fx = Fx::new(&store, 1).expect("particles");
    let mut bugs = Bugs::default();
    let b = w.by_id(0).expect("Bugs");
    let cls = w.lit("Buff_Tunneling_C");
    spawn_buff(&mut w, b, cls, 2.0, Some(0), Some(b), true, Some(b));
    for _ in 0..3 {
        w.step(&[NO_INPUT, NO_INPUT]);
    }
    let (id, seq, _) = tunnels_of(&w, 0).next().expect("the dig's tunnel");
    bugs.tunnel_actors(&mut fx, &w);
    let first = bugs.holes[&seq].h.expect("the hole's system");
    let mut draws = Vec::new();
    let mut drawn = |fx: &mut Fx| {
        fx.player.tick(crate::fx::STEP);
        fx.player.draws([4000.0, 0.0, 500.0], 1.0, &mut draws);
        draws.iter().map(|d| d.count).sum::<u32>()
    };
    for _ in 0..30 {
        let WorldActorState::Tunnel(t) = &mut w.actors.actors.get_mut(id).unwrap().state else { unreachable!() };
        (t.x, t.y) = (t.x + 5.0, t.y + 8.0);
        bugs.tunnel_actors(&mut fx, &w);
        assert_eq!(bugs.holes[&seq].h, Some(first), "the same hole");
        assert!(fx.player.alive(first));
        drawn(&mut fx);
    }
    assert!(drawn(&mut fx) > 0, "the hole draws");
    let WorldActorState::Tunnel(t) = &mut w.actors.actors.get_mut(id).unwrap().state else { unreachable!() };
    t.start += 1.0;
    bugs.tunnel_actors(&mut fx, &w);
    assert_ne!(bugs.holes[&seq].h, Some(first), "another tunnel's hole");
}

#[test]
fn safe_flights_draw_and_restart() {
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    use mvs_sim::world::spawning::comp_spawn_projectile;

    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no dev store: skipped");
        return;
    };
    let data = mvs_data::GameData::load(&store, &["bugs"], "trainingroomsmall").expect("Lab data");
    let player = MatchPlayer { character: Some("bugs".into()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player.clone(), player], rules: None, ..MatchSetup::default() };
    let mut w = World::new(data.into(), 1, &setup).expect("Lab");
    let mut fx = Fx::new(&store, 1).expect("particles");
    let mut bugs = Bugs::default();
    let owner = w.by_id(0).expect("Bugs");
    let cls = w.lit("BugsBunnySafe_C");
    let id = comp_spawn_projectile(
        &mut w,
        owner,
        cls,
        0.0,
        1500.0,
        [Some(0.0), Some(0.0), Some(-1.0)],
        5000.0,
        5000.0,
        None,
    )
    .expect("safe");
    let mut draws = Vec::new();
    for (i, (vx, vy)) in [(0.0, -4000.0), (3000.0, 0.0), (-3000.0, 0.0)].into_iter().enumerate() {
        let (mut arc, mut trail) = (false, false);
        for tick in 0..15 {
            let p = w.actors.projectiles.get_mut(id).unwrap();
            let ProjectileExt::BugsBunnySafe(s) = &mut p.ext else { panic!("safe") };
            s.box_on = true;
            s.last_hit = i as mvs_sim::Real;
            s.sim = i != 0;
            (s.bvx, s.bvy) = (vx, vy);
            p.x += vx / 60.0;
            p.y += vy / 60.0;
            let seq = p.seq;
            bugs.safe_actors(&mut fx, &w);
            fx.player.tick(crate::fx::STEP);
            let f = &bugs.flights[&seq];
            if tick == 0 {
                assert!(f.pitch.abs() + f.yaw.abs() < 0.2, "fresh rotation");
            }
            fx.player.draws([4000.0, 0.0, 500.0], 1.0, &mut draws);
            for (d, params) in draws.iter().zip(fx.player.draw_params()) {
                arc |= params.source == Some(f.cap.expect("direction")) && d.count > 0;
                trail |= params.source == Some(f.ribbon.expect("trail"))
                    && d.kind == mvs_vfx::EmitterKind::Ribbon
                    && d.count > 0;
            }
        }
        let f = bugs.flights.values().next().unwrap();
        assert!(arc && trail, "flight {i}: direction {arc}, ribbon {trail}");
        assert!(if i == 0 { f.pitch < -1.0 } else { f.yaw * f64::from(vx.signum()) < -1.0 });
        if i != 1 {
            let p = w.actors.projectiles.get_mut(id).unwrap();
            let ProjectileExt::BugsBunnySafe(s) = &mut p.ext else { unreachable!() };
            s.box_on = false;
            bugs.safe_actors(&mut fx, &w);
            fx.player.tick(crate::fx::STEP);
            fx.player.draws([4000.0, 0.0, 500.0], 1.0, &mut draws);
            assert!(bugs.flights.is_empty() && draws.is_empty());
        }
    }
}
