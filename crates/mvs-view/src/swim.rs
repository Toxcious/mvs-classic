//! (the port's own) Flood's swim pose: a fighter in the water and off the floor bobs on it, leans into the way it
//! swims and, floating in the air state's Fall, treads water in its idle loop in place of the fall pose (a stroke is
//! the air jump's, a hit's and an attack's poses their own). The view's alone: the sim's body and machines are not
//! changed.

use mvs_sim::World;
use mvs_sim::fighter::FighterId;
use mvs_sim::world::own_rules::{submerged, water};

/// How deep (`submerged`, 0..1) a fighter is before it floats.
const FLOATS: f32 = 0.35;
/// The lean at full swim (radians) and the sideways speed it takes (cm/s).
const LEAN: f64 = 0.26;
const LEAN_SPEED: f64 = 600.0;
/// The bob's height (cm).
const BOB: f64 = 4.5;
/// The crossfade into and out of the idle loop (s).
pub const IDLE_BLEND: f64 = 0.25;
/// How fast the pose eases in and out, and the lean follows, a tick.
const EASE: f64 = 0.08;
const FOLLOW: f64 = 0.1;

/// A view's swim pose.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Swim {
    /// How far in the pose (0..1).
    weight: f64,
    /// The lean (radians about the view's depth; above 0 tips the top toward sim -x), before the weight.
    lean: f64,
    /// Floating in the Fall state: the idle loop is drawn (`idle`), at its own time (s).
    floating: bool,
    idle_time: f64,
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
        let floating = swims
            && fi.sm.gs == mvs_sim::fighter::anim::GroundState::Fall
            && !mvs_sim::fighter::in_hitstun(w, f)
            && !mvs_sim::fighter::is_attacking(w, f);
        self.idle_time = if floating { self.idle_time + f64::from(mvs_sim::consts::DT) } else { 0.0 };
        self.floating = floating;
        let target = if swims { 1.0 } else { 0.0 };
        self.weight += (target - self.weight) * EASE;
        if self.weight < 1e-3 {
            *self = Swim::default();
            return 0.0;
        }
        let lean = if swims { -(f64::from(fi.body.vx) / LEAN_SPEED).clamp(-1.0, 1.0) * LEAN } else { 0.0 };
        self.lean += (lean - self.lean) * FOLLOW;
        // Two swells of unrelated periods, each fighter on its own phase, so no two bob together.
        #[allow(clippy::cast_precision_loss)]
        let (t, ph) = (f64::from(w.flow.tick) * f64::from(mvs_sim::consts::DT), k as f64 * 1.9);
        self.weight * BOB * (0.65 * (t * 2.1 + ph).sin() + 0.35 * (t * 3.37 + ph * 2.0).sin())
    }

    /// The idle loop a floating fighter treads water in, in place of the fall pose: its clip in `clips`, its time and
    /// its name; None while not floating or for a set without an idle clip loaded.
    pub fn idle(
        &self,
        w: &World,
        f: FighterId,
        clips: &crate::anim::Clips,
    ) -> Option<(usize, f64, mvs_sim::names::Name)> {
        if !self.floating {
            return None;
        }
        let name = mvs_sim::fighter::anim_set_def(w, f).idle.as_deref()?;
        let c = clips.get(name)?;
        let len = clips.clips[c].anim.length;
        let t = if len > 0.0 { self.idle_time.rem_euclid(len) } else { 0.0 };
        Some((c, t, w.names.get(name).unwrap_or(mvs_sim::names::Name::NONE)))
    }

    /// The lean drawn (radians about the view's depth axis).
    pub fn lean(&self) -> f64 {
        self.lean * self.weight
    }
}
