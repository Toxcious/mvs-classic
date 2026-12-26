//! (the port's own) Flood's swim pose: a fighter in the water and off the floor treads water. It bobs on the water,
//! leans a little the way it swims (upright at rest, forward moving sideways, head first diving), and while it is
//! calm its idle loop plays with a small sculling layer on top: the clip's arms and legs keep their pose (hands,
//! weapons and props as the clip has them) and each arm and leg sways around it by a few tens of degrees, each on a
//! rhythm of its own. The props a hand holds that are not bones under the hand (a rig's `prop` bones under its
//! root, which the clips move along with the hand) are carried by the same sway as their hand. The build has no swim
//! animation; the view's alone: the sim's body and machines are not changed.

use mvs_sim::World;
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::GroundState;
use mvs_sim::world::own_rules::{submerged, water};

use crate::anim::Pose;

/// How deep (`submerged`, 0..1) a fighter is before it floats.
const FLOATS: f32 = 0.35;
/// The bob's height (cm).
const BOB: f64 = 4.5;
/// The crossfade into and out of the idle loop (s).
pub const IDLE_BLEND: f64 = 0.25;
/// How fast the pose eases in and out a tick, the lean follows and the sculling layer comes and goes.
const EASE: f64 = 0.08;
const FOLLOW: f64 = 0.1;
const LAYER_IN: f64 = 0.12;
const LAYER_OUT: f64 = 0.3;
/// The speed (cm/s) at which the body leans fully the way it moves; the lean's limit moving sideways or up
/// (radians from upright), and diving (head first).
const TILT_SPEED: f64 = 420.0;
const LEAN: f64 = 0.42;
const DIVE: f64 = 0.85;
/// How far a leaning body is lifted, a share of its capsule's half height, so its head stays out of the water.
const LEAN_LIFT: f64 = 0.2;
/// A stroke's length (s): an air jump in the water kicks harder for that long.
const STROKE: f64 = 0.6;

/// The sway's sizes (radians): an arm's swing forward and back at the shoulder, its sweep out and in, the elbow's
/// bend; a leg's kick at the hip, its spread, the knee's bend.
const ARM_SWING: f64 = 0.2;
const ARM_SWEEP: f64 = 0.14;
const ELBOW: f64 = 0.22;
const LEG_KICK: f64 = 0.24;
const LEG_SPREAD: f64 = 0.07;
const KNEE: f64 = 0.38;
/// The rhythms (Hz) of the arms and the legs (the legs a quicker eggbeater).
const ARMS_HZ: f64 = 0.62;
/// A prop within this share of the arm's half reach of a wrist is held: carried whole; out to twice that, less and
/// less.
const HOLD: f64 = 0.6;
const LEGS_HZ: f64 = 0.95;

/// One arm's or leg's bones: the upper and lower bone and the joint at its end (wrist or foot), and which side.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Limb {
    upper: usize,
    lower: usize,
    end: usize,
    /// The side's sign along the model's z (the side of its upper bone from the pelvis).
    side: f64,
    /// The limb's own rate (a share of its rhythm) and phase (radians), so no two limbs move in step.
    rate: f64,
    phase: f64,
}

/// A body's limbs on its skeleton: the names `<prefix>_un_<L|R>_upleg / loleg / foot` and `uparm / loarm / wrist`
/// (every fighter's rig; Tom and Jerry have two prefixes, each its own body). A four-legged body
/// (`<prefix>_un_hind_<L|R>_upleg`) sculls with its front legs as arms. A skeleton with none of them keeps the lean
/// and the bob alone. `props`: the bones that may be held but hang outside the bodies (each prop, weapon and marker
/// bone of the rig, in the skeleton's order).
#[derive(Clone, Debug, Default, PartialEq)]
struct Limbs {
    bones: usize,
    legs: Vec<Limb>,
    arms: Vec<Limb>,
    /// Each body's neck and head, turned to look the way a leaning body swims.
    heads: Vec<(usize, usize)>,
    props: Vec<usize>,
    /// How near (model units) to a wrist a prop is held: half the shortest arm's reach.
    reach: f64,
}

impl Limbs {
    fn find(names: &[String], parents: &[i32], rest: &Pose) -> Limbs {
        let at = |n: &str| names.iter().position(|b| b == n);
        let mut out = Limbs { bones: names.len(), ..Limbs::default() };
        let prefixes: Vec<&str> = names.iter().filter_map(|n| n.strip_suffix("_un_C_pelvis")).collect();
        let mut k = 0.0;
        for pre in prefixes {
            let Some(pelvis) = at(&format!("{pre}_un_C_pelvis")) else { continue };
            let cs = |i: usize| cs_of(rest, parents, i).0;
            let mut limb = |part: [&str; 3], s: &str| -> Option<Limb> {
                let upper = at(&format!("{pre}_un_{s}_{}", part[0]))?;
                let lower = at(&format!("{pre}_un_{s}_{}", part[1]))?;
                let end = at(&format!("{pre}_un_{s}_{}", part[2]))?;
                let side = if cs(upper)[2] >= cs(pelvis)[2] { 1.0 } else { -1.0 };
                // each next limb a little quicker or slower and on its own phase (never a mirror in step)
                k += 1.0;
                let rate = 1.0 + 0.07 * (k * 2.39f64).sin();
                Some(Limb { upper, lower, end, side, rate, phase: k * 2.17 })
            };
            let four = at(&format!("{pre}_un_hind_L_upleg")).is_some();
            for s in ["L", "R"] {
                let hind = format!("hind_{s}");
                if four {
                    out.legs.extend(limb(["upleg", "loleg", "foot"], &hind));
                    out.arms.extend(limb(["upleg", "loleg", "foot"], s));
                } else {
                    out.legs.extend(limb(["upleg", "loleg", "foot"], s));
                    out.arms.extend(limb(["uparm", "loarm", "wrist"], s));
                }
            }
            if let (Some(n), Some(h)) = (at(&format!("{pre}_un_C_neck_a")), at(&format!("{pre}_un_C_head"))) {
                out.heads.push((n, h));
            }
        }
        // the bones outside the bodies: neither under a pelvis nor above one (a rig's props, weapons and markers)
        let pelvises: Vec<usize> = (0..names.len()).filter(|&i| names[i].ends_with("_un_C_pelvis")).collect();
        let above: Vec<usize> = pelvises.iter().flat_map(|&p| chain(parents, p).skip(1)).collect();
        out.props = (0..names.len())
            .filter(|&i| !above.contains(&i) && !chain(parents, i).any(|a| pelvises.contains(&a)))
            .collect();
        let dist = |a: usize, b: usize| {
            let (x, y) = (cs_of(rest, parents, a).0, cs_of(rest, parents, b).0);
            ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt()
        };
        out.reach = out
            .arms
            .iter()
            .map(|l| 0.5 * (dist(l.upper, l.lower) + dist(l.lower, l.end)))
            .fold(f64::INFINITY, f64::min);
        out
    }
}

/// A view's swim pose.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swim {
    /// How far in the pose (0..1).
    weight: f64,
    /// The body's lean (radians about the view's depth; above 0 tips the top toward sim -x), before the weight.
    tilt: f64,
    /// The lean toward the fighter's facing (radians), the head's turn.
    forward_tilt: f64,
    /// Calm in the water (floating, rising or stroking, no move or hit): the idle loop is drawn (`idle`), at its
    /// own time (s), and the limbs scull.
    calm: bool,
    idle_time: f64,
    /// The pose of this tick takes the sculling layer (set by `idle`), and its weight.
    layer_on: bool,
    layer: f64,
    /// The clock of the sway (s, at the fighter's own rate), and how far into a dive (0..1).
    clock: f64,
    dive: f64,
    /// The fighter's own rate and phase (from its character and slot), so no two swim alike.
    rate: f64,
    seed: f64,
    /// The time since the last stroke started (s), None after its end; the ground state of the last tick.
    stroke: Option<f64>,
    was: Option<GroundState>,
    limbs: Option<Limbs>,
}

impl Swim {
    /// One tick of fighter `f` (the `k`th view: its bob's phase): eases toward its pose, returns the bob (cm up).
    pub fn tick(&mut self, w: &World, f: FighterId, k: usize) -> f64 {
        let fi = w.fighter(f);
        let swims = water(w).is_some_and(|wa| submerged(w, f, &wa) > FLOATS)
            && !fi.body.on_floor
            && fi.life.dead == 0.0
            && fi.hit.hitpause <= 0.0
            && fi.hit.launch.is_none();
        let gs = fi.sm.gs;
        let still = !mvs_sim::fighter::in_hitstun(w, f) && !mvs_sim::fighter::is_attacking(w, f);
        let calm = swims
            && still
            && (matches!(gs, GroundState::Fall | GroundState::Jump1 | GroundState::Jump2 | GroundState::FastFall)
                || !mvs_sim::fighter::anim::anim_falling(w, f)); // held in the water: the ground states
        let dt = f64::from(mvs_sim::consts::DT);
        self.idle_time = if calm { self.idle_time + dt } else { 0.0 };
        self.calm = calm;
        self.layer_on = false;
        let target = if swims { 1.0 } else { 0.0 };
        self.weight += (target - self.weight) * EASE;
        if self.weight < 1e-3 {
            let limbs = self.limbs.take();
            *self = Swim { limbs, ..Swim::default() };
            return 0.0;
        }
        if self.rate == 0.0 {
            // A fighter's own rate (0.88..1.12) and phase from its character's name and its slot.
            let key = w.names.str(fi.ch);
            let h = key.bytes().fold(2_166_136_261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16_777_619));
            #[allow(clippy::cast_precision_loss)]
            let u = f64::from(h % 1000) / 1000.0 + k as f64 * 0.377;
            self.seed = u.fract() * std::f64::consts::TAU;
            self.rate = 0.88 + 0.24 * (u * 7.31).fract();
        }
        // The stroke: an air jump (or a jump off the floor) in the water.
        let jumped = matches!(gs, GroundState::Jump1 | GroundState::Jump2) && self.was != Some(gs);
        self.was = Some(gs);
        self.stroke = if jumped && swims { Some(0.0) } else { self.stroke.map(|s| s + dt).filter(|&s| s < STROKE) };
        let (vx, vy) = (f64::from(fi.body.vx), f64::from(fi.body.vy));
        let facing = f64::from(fi.body.facing_dir);
        let tilt = if swims {
            // The body along the way it moves (head leading), by how fast, within a modest lean; moving down fast, a
            // dive head first toward its facing.
            let k = smooth((vx.hypot(vy) / TILT_SPEED).min(1.0));
            let mut a = vx.atan2(vy);
            if a.abs() > LEAN {
                a = if vy < -200.0 { facing * a.abs().min(DIVE) } else { a.signum() * LEAN };
            }
            -a * k
        } else {
            0.0
        };
        self.tilt += (tilt - self.tilt) * FOLLOW;
        let t = self.tilt.abs();
        self.forward_tilt = -self.tilt * facing;
        self.dive = smooth(((t - LEAN) / (DIVE - LEAN)).clamp(0.0, 1.0));
        // The sway's clock: quicker with speed and in a stroke, with a slow drift of its own.
        let speed = (vx.hypot(vy) / 500.0).min(1.0);
        let push = if self.stroke.is_some() { 0.6 } else { 0.0 };
        let drift = 1.0 + 0.1 * (self.clock * 0.37 + self.seed).sin();
        self.clock += dt * self.rate * drift * (1.0 + 0.3 * speed + push);
        // Two swells of unrelated periods, each fighter on its own phase, so no two bob together; a leaning body rides
        // a little higher.
        #[allow(clippy::cast_precision_loss)]
        let (tw, ph) = (f64::from(w.flow.tick) * dt, k as f64 * 1.9 + self.seed);
        let bob = BOB * (0.65 * (tw * 2.1 + ph).sin() + 0.35 * (tw * 3.37 + ph * 2.0).sin());
        let lift = f64::from(mvs_sim::fighter::body::cap_half(w, f)) * LEAN_LIFT * (t.min(LEAN) / LEAN);
        self.weight * (bob + lift)
    }

    /// The idle loop a calm fighter swims over, in place of the fall or jump pose: its clip in `clips`, its time and
    /// its name; None while not calm or for a set without an idle clip loaded. Called with no montage playing: the
    /// sculling layer goes on with it.
    pub fn idle(
        &mut self,
        w: &World,
        f: FighterId,
        clips: &crate::anim::Clips,
    ) -> Option<(usize, f64, mvs_sim::names::Name)> {
        if !self.calm {
            return None;
        }
        let name = mvs_sim::fighter::anim_set_def(w, f).idle.as_deref()?;
        let c = clips.get(name)?;
        self.layer_on = true;
        let len = clips.clips[c].anim.length;
        let t = if len > 0.0 { self.idle_time.rem_euclid(len) } else { 0.0 };
        Some((c, t, w.names.get(name).unwrap_or(mvs_sim::names::Name::NONE)))
    }

    /// The lean drawn (radians about the view's depth axis).
    pub fn lean(&self) -> f64 {
        self.tilt * self.weight
    }

    /// The sculling layer over the tick's local pose `p` (the rig's `names`, each bone's parent in `parents`, the
    /// reference pose `rest`), by the layer's weight.
    pub fn layer(&mut self, p: &mut Pose, names: &[String], parents: &[i32], rest: &Pose) {
        let target = if self.layer_on { 1.0 } else { 0.0 };
        self.layer += (target - self.layer) * if self.layer_on { LAYER_IN } else { LAYER_OUT };
        if self.layer < 1e-3 {
            self.layer = 0.0;
            return;
        }
        if self.limbs.as_ref().is_none_or(|l| l.bones != names.len()) {
            self.limbs = Some(Limbs::find(names, parents, rest));
        }
        let Some(limbs) = &self.limbs else { return };
        let wt = self.layer * self.weight;
        let kick = 1.0 + 0.7 * self.stroke.map_or(0.0, |s| (std::f64::consts::PI * s / STROKE).sin());
        scull(p, parents, limbs, self.clock, self.seed, wt, kick);
        // A leaning body looks the way it swims: the neck and head turn back against the lean.
        let look = (self.forward_tilt.clamp(-LEAN, LEAN) * 0.4 * (1.0 - self.dive)) * wt;
        if look.abs() > 1e-4 {
            for &(n, h) in &limbs.heads {
                turn(p, parents, n, [0.0, 0.0, 1.0], look);
                turn(p, parents, h, [0.0, 0.0, 1.0], look);
            }
        }
    }
}

/// The sway on `p` at the sway's clock `c` (s), the fighter's phase `seed`, by the share `wt`, the legs' kick `kick`
/// times their size: each limb turned about the model's axes (x forward, y up, z to a side) on top of its pose, and
/// each held prop carried by its hand.
fn scull(p: &mut Pose, parents: &[i32], limbs: &Limbs, c: f64, seed: f64, wt: f64, kick: f64) {
    use std::f64::consts::TAU;
    // the props each wrist holds: the nearest wrist within reach, where the wrist is before the sway, and how much
    // of the sway the prop takes (all of it in the hand, fading out beyond, so a prop the clip lets go of, a dribbled
    // ball, never jumps)
    let mut held: Vec<(usize, usize, Place, f64)> = Vec::new();
    for &pr in &limbs.props {
        // (a bone under a held one goes with it)
        if chain(parents, pr).skip(1).any(|a| held.iter().any(|h| h.0 == a)) {
            continue;
        }
        let at = cs_of(p, parents, pr).0;
        let (d, a) = limbs
            .arms
            .iter()
            .map(|l| (dist(cs_of(p, parents, l.end).0, at), l.end))
            .fold((f64::INFINITY, 0), |m, x| if x.0 < m.0 { x } else { m });
        let share = 1.0 - smooth(((d / limbs.reach - HOLD) / HOLD).clamp(0.0, 1.0));
        if share > 0.0 {
            held.push((pr, a, cs_of(p, parents, a), share));
        }
    }
    for l in &limbs.arms {
        let ph = TAU * ARMS_HZ * l.rate * c + l.phase + seed;
        // forward and back at the shoulder, out and in a quarter cycle on, the elbow a little behind
        turn(p, parents, l.upper, [0.0, 0.0, 1.0], ARM_SWING * ph.sin() * wt);
        turn(p, parents, l.upper, [1.0, 0.0, 0.0], -l.side * ARM_SWEEP * (ph + 1.4).sin() * wt);
        turn(p, parents, l.lower, [0.0, 0.0, 1.0], ELBOW * (ph - 0.9).sin() * wt);
    }
    for l in &limbs.legs {
        let ph = TAU * LEGS_HZ * l.rate * c + l.phase + seed * 1.3;
        // the eggbeater: the thigh kicks forward and back and opens, the knee bends behind it (only back, never past
        // the clip's own bend the wrong way)
        turn(p, parents, l.upper, [0.0, 0.0, 1.0], LEG_KICK * kick * ph.sin() * wt);
        turn(p, parents, l.upper, [1.0, 0.0, 0.0], -l.side * LEG_SPREAD * (0.5 + 0.5 * ph.cos()) * wt);
        turn(p, parents, l.lower, [0.0, 0.0, 1.0], -KNEE * kick * (0.5 + 0.5 * (ph - 1.2).sin()) * wt);
    }
    for (pr, hand, before, share) in held {
        carry(p, parents, pr, before, cs_of(p, parents, hand), share);
    }
}

/// Bone `i` moved as its hand moved from `before` to `after` (places and rotations in the model's space), by the
/// share `k`.
fn carry(p: &mut Pose, parents: &[i32], i: usize, before: Place, after: Place, k: f64) {
    let (at, rot) = cs_of(p, parents, i);
    let mut d = crate::math::qmul(after.1, conj(before.1));
    if d[3] < 0.0 {
        d = d.map(|v| -v);
    }
    // (the hand's turn and move, the share k of them: the turn toward none, the move toward none)
    let d = norm4([d[0] * k, d[1] * k, d[2] * k, 1.0 - k + d[3] * k]);
    let hand = add(before.0, sub(after.0, before.0).map(|v| v * k));
    let (at, rot) = (add(hand, rotate(d, sub(at, before.0))), crate::math::qmul(d, rot));
    let (pa, pr, ps) = match usize::try_from(parents[i]) {
        Ok(pa) => cs_scaled(p, parents, pa),
        Err(_) => ([0.0; 3], [0.0, 0.0, 0.0, 1.0], 1.0),
    };
    let lt = rotate(conj(pr), sub(at, pa)).map(|v| v / ps);
    let lr = norm4(crate::math::qmul(conj(pr), rot));
    #[allow(clippy::cast_possible_truncation)]
    {
        for (o, v) in p.t[i * 3..i * 3 + 3].iter_mut().zip(lt) {
            *o = v as f32;
        }
        for (o, v) in p.r[i * 4..i * 4 + 4].iter_mut().zip(lr) {
            *o = v as f32;
        }
    }
}

/// A bone's place and rotation in the model's space.
type Place = ([f64; 3], [f64; 4]);

/// Bone `i` and the bones above it, up to the root.
fn chain(parents: &[i32], i: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(Some(i), |&b| usize::try_from(parents[b]).ok())
}

fn smooth(x: f64) -> f64 {
    x * x * (3.0 - 2.0 * x)
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn conj(q: [f64; 4]) -> [f64; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

fn rotate(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let u = [q[0], q[1], q[2]];
    let t = cross(u, v).map(|x| 2.0 * x);
    let c = cross(u, t);
    [v[0] + q[3] * t[0] + c[0], v[1] + q[3] * t[1] + c[1], v[2] + q[3] * t[2] + c[2]]
}

/// Bone `i`'s place, rotation and (uniform, the mean of its axes) scale in the model's space: the chain of local
/// transforms.
fn cs_scaled(p: &Pose, parents: &[i32], i: usize) -> ([f64; 3], [f64; 4], f64) {
    let mut chain = Vec::with_capacity(16);
    let mut a = i32::try_from(i).unwrap_or(-1);
    while a >= 0 {
        let b = usize::try_from(a).unwrap_or(0);
        chain.push(b);
        a = parents[b];
    }
    let (mut pos, mut rot, mut sc) = ([0.0; 3], [0.0, 0.0, 0.0, 1.0], 1.0);
    for &b in chain.iter().rev() {
        let t = [f64::from(p.t[b * 3]), f64::from(p.t[b * 3 + 1]), f64::from(p.t[b * 3 + 2])];
        pos = add(pos, rotate(rot, t.map(|v| v * sc)));
        rot = crate::math::qmul(rot, p.quat(b));
        sc *= (f64::from(p.s[b * 3]) + f64::from(p.s[b * 3 + 1]) + f64::from(p.s[b * 3 + 2])) / 3.0;
    }
    (pos, rot, sc)
}

/// Bone `i`'s place and rotation in the model's space.
fn cs_of(p: &Pose, parents: &[i32], i: usize) -> ([f64; 3], [f64; 4]) {
    let (pos, rot, _) = cs_scaled(p, parents, i);
    (pos, rot)
}

/// Bone `i` turned `angle` radians about `axis` (unit, the model's space) about its own place: its local rotation
/// with the turn put in front of its model-space rotation.
fn turn(p: &mut Pose, parents: &[i32], i: usize, axis: [f64; 3], angle: f64) {
    if angle.abs() < 1e-6 {
        return;
    }
    let (s, c) = (angle / 2.0).sin_cos();
    let q = [axis[0] * s, axis[1] * s, axis[2] * s, c];
    let above = match usize::try_from(parents[i]) {
        Ok(pa) => cs_of(p, parents, pa).1,
        Err(_) => [0.0, 0.0, 0.0, 1.0],
    };
    let local = norm4(crate::math::qmul(conj(above), crate::math::qmul(q, crate::math::qmul(above, p.quat(i)))));
    #[allow(clippy::cast_possible_truncation)]
    for (r, v) in p.r[i * 4..i * 4 + 4].iter_mut().zip(local) {
        *r = v as f32;
    }
}

fn norm4(q: [f64; 4]) -> [f64; 4] {
    let l = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if l > 1e-12 { q.map(|v| v / l) } else { [0.0, 0.0, 0.0, 1.0] }
}

/// How many legs, arms and heads the swim layer turns on a rig (its bone `names`, `parents` and reference pose), and
/// the names of the prop bones it carries with a hand that holds them.
pub fn swim_bones(names: &[String], parents: &[i32], rest: &Pose) -> (usize, usize, usize, Vec<String>) {
    let l = Limbs::find(names, parents, rest);
    (l.legs.len(), l.arms.len(), l.heads.len(), l.props.iter().map(|&i| names[i].clone()).collect())
}

/// The sculling layer on `p` at full weight at the sway's clock `c` (s), for tests and pictures of a rig.
pub fn sculled(p: &mut Pose, names: &[String], parents: &[i32], rest: &Pose, c: f64) {
    scull(p, parents, &Limbs::find(names, parents, rest), c, 0.0, 1.0, 1.0);
}

/// Bone `i`'s place and rotation in the model's space on pose `p`.
pub fn bone_cs(p: &Pose, parents: &[i32], i: usize) -> ([f64; 3], [f64; 4]) {
    cs_of(p, parents, i)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body: a root, the pelvis, an arm (upper arm, forearm, wrist) to its left and a prop under the root.
    fn body() -> (Vec<String>, Vec<i32>, Pose) {
        let names = ["Root", "fml_un_C_pelvis", "fml_un_L_uparm", "fml_un_L_loarm", "fml_un_L_wrist", "fml_un_C_prop1"];
        let mut p = Pose::new(names.len());
        for i in 0..names.len() {
            p.r[i * 4 + 3] = 1.0;
            p.s[i * 3..i * 3 + 3].copy_from_slice(&[1.0; 3]);
        }
        p.t[3..6].copy_from_slice(&[0.0, 1.0, 0.0]);
        p.t[6..9].copy_from_slice(&[0.0, 0.4, -0.2]);
        p.t[10] = -0.3;
        p.t[13] = -0.3;
        // the prop in the hand: at the wrist, a little ahead
        p.t[15..18].copy_from_slice(&[0.05, 0.8, -0.2]);
        let parents = vec![-1, 0, 1, 2, 3, 0];
        (names.map(str::to_owned).to_vec(), parents, p)
    }

    fn close(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5)
    }

    #[test]
    fn a_turn_keeps_the_place_and_turns_the_children() {
        let (_, parents, mut p) = body();
        let wrist = cs_of(&p, &parents, 4).0;
        turn(&mut p, &parents, 2, [0.0, 0.0, 1.0], std::f64::consts::FRAC_PI_2);
        assert!(close(cs_of(&p, &parents, 2).0, [0.0, 1.4, -0.2]));
        // the arm hung down; a quarter turn about z points it forward
        let now = cs_of(&p, &parents, 4).0;
        assert!(close(now, [0.6, 1.4, -0.2]), "{now:?} from {wrist:?}");
    }

    #[test]
    fn a_held_prop_keeps_its_place_in_the_hand() {
        let (names, parents, rest) = body();
        let l = Limbs::find(&names, &parents, &rest);
        assert_eq!((l.arms.len(), l.props.clone()), (1, vec![5]));
        let mut p = rest.clone();
        scull(&mut p, &parents, &l, 0.4, 0.0, 1.0, 1.0);
        let hand = |p: &Pose| cs_of(p, &parents, 4);
        let (h0, h1) = (hand(&rest), hand(&p));
        assert!(dist(h0.0, h1.0) > 0.01, "the hand sways");
        let rel = |p: &Pose, h: ([f64; 3], [f64; 4])| rotate(conj(h.1), sub(cs_of(p, &parents, 5).0, h.0));
        assert!(close(rel(&rest, h0), rel(&p, h1)));
        // a prop out of reach stays where the clip has it
        let mut far = rest.clone();
        far.t[15..18].copy_from_slice(&[2.0, 0.0, 0.0]);
        let mut q = far.clone();
        scull(&mut q, &parents, &l, 0.4, 0.0, 1.0, 1.0);
        assert!(close(cs_of(&q, &parents, 5).0, cs_of(&far, &parents, 5).0));
    }

    #[test]
    fn limbs_are_found_by_name_and_side() {
        let (names, parents, rest) = body();
        let l = Limbs::find(&names, &parents, &rest);
        assert_eq!((l.arms[0].upper, l.arms[0].lower, l.arms[0].end), (2, 3, 4));
        assert!(l.arms[0].side < 0.0);
        assert!(l.legs.is_empty() && l.heads.is_empty());
        assert_eq!(swim_bones(&names[..1], &parents[..1], &rest).1, 0);
    }
}
