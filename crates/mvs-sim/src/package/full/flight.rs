//! Timed projectile changes selected by the guest. The deadlines use the
//! movement age, so pauses and rollback affect them like the parent's fuse.
mod fuse;
pub(crate) use fuse::{Fuse, begin, end, stop};

use super::entities;
use crate::{
    Real, World,
    actors::{
        ActorRef,
        projectile::{self, ProjectileExt},
    },
    fighter::FighterId,
    world::spawning,
};
use mvs_data::{CharData, Value};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Flight {
    Arm { ticks: u16, gravity: Real, bounces: u16, open: bool },
    Tick {},
    CountBounce {},
    Reflect { gravity: Real, delayed: Real, ticks: u16 },
    LifetimeOnce { seconds: Real },
    Aimable { enabled: bool },
    Block {},
    DisableCollision {},
    EndBounce {},
    StopAndDestroy {},
}

// Exposed to the guest as actor fields 26..28. These slots also hold the
// three phase flags of a body, which can never be a projectile.
const OPEN: usize = 6;
const LEFT: usize = 7;
const REFLECTED: usize = 8;
// Private rollback state. Gravity values are stored as f32 bits.
const LIMIT: usize = 24;
const ARM_AT: usize = 25;
const ARM_SCALE: usize = 26;
const REFLECT_AT: usize = 27;
const REFLECT_SCALE: usize = 28;
const LIFE_SET: usize = 29;
const BLOCKER: usize = 3;

pub(crate) fn blocker(w: &World, a: ActorRef) -> Option<ActorRef> {
    entities::state(w, a)?.refs[BLOCKER]
}

impl Flight {
    pub(crate) fn validate(&self, _d: &CharData) -> Result<(), String> {
        let scale = |g| (0. ..=100.).contains(&g);
        let valid = match *self {
            Self::Arm { ticks, gravity, bounces, .. } => {
                (1..=3600).contains(&ticks) && (1..=1024).contains(&bounces) && scale(gravity)
            }
            Self::Reflect { ticks, gravity, delayed } => {
                (1..=3600).contains(&ticks) && scale(gravity) && scale(delayed)
            }
            Self::LifetimeOnce { seconds } => (0.001..=60.).contains(&seconds),
            _ => true,
        };
        valid.then_some(()).ok_or_else(|| "flight: invalid delay, gravity, bounce count or lifetime".into())
    }

    pub(crate) fn apply(&self, w: &mut World, f: FighterId, a: ActorRef, target: Option<ActorRef>) {
        let ActorRef::Projectile(id) = a else { return };
        let Some(p) = w.actors.projectiles.get_mut(id) else { return };
        let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
        if p.dead || s.entity.ended || s.entity.creator != f {
            return;
        }
        match *self {
            Self::Aimable { enabled } => {
                projectile::set_instance_vars(w, id, vec![("CanAimReflect".into(), Value::Bool(enabled))]);
            }
            Self::StopAndDestroy {} => {
                // EndPlay still sees the incoming velocity.
                spawning::destroy_projectile(w, id, false);
                if let Some(p) = w.actors.projectiles.get_mut(id) {
                    p.vx = 0.;
                    p.vy = 0.;
                }
            }
            Self::Block {} => s.entity.refs[BLOCKER] = target,
            Self::DisableCollision {} => p.no_collision = true,
            Self::EndBounce {} => p.ended |= p.bounced,
            Self::LifetimeOnce { seconds } => {
                if s.entity.words[LIFE_SET] == 0 {
                    s.entity.words[LIFE_SET] = 1;
                    let ahead = i32::from(w.overlap_mid_frame || p.age == 0);
                    projectile::update_max_lifetime(p, seconds, ahead);
                }
            }
            _ => {
                let bounce =
                    matches!(self, Self::CountBounce {}) && s.entity.words[OPEN] != 0 && s.entity.words[LEFT] > 1;
                if let Some(scale) = self.advance(&mut s.entity.words, p.age) {
                    projectile::set_gravity_scale(p, scale);
                }
                if bounce {
                    fuse::bounce(w, id);
                }
            }
        }
    }

    fn advance(&self, words: &mut [i32; 32], age: i32) -> Option<Real> {
        match *self {
            Self::Arm { ticks, gravity, bounces, open } if words[LIMIT] == 0 => {
                words[OPEN] = i32::from(open);
                words[LEFT] = i32::from(bounces);
                words[LIMIT] = i32::from(bounces);
                words[ARM_AT] = age.saturating_add(i32::from(ticks));
                words[ARM_SCALE] = gravity.to_bits().cast_signed();
            }
            Self::Reflect { gravity, delayed, ticks } => {
                words[LEFT] = words[LIMIT];
                words[REFLECTED] = 1;
                // A second reflection resets bounces immediately. A pending
                // delay keeps both its original deadline and its value.
                if words[REFLECT_AT] == 0 {
                    words[REFLECT_AT] = age.saturating_add(i32::from(ticks));
                    words[REFLECT_SCALE] = delayed.to_bits().cast_signed();
                }
                return Some(gravity);
            }
            Self::Tick {} => {
                let mut scale = None;
                if words[ARM_AT] != 0 && age >= words[ARM_AT] {
                    words[OPEN] = 1;
                    words[ARM_AT] = 0;
                    scale = Some(words[ARM_SCALE]);
                }
                if words[REFLECT_AT] != 0 && age >= words[REFLECT_AT] {
                    words[REFLECT_AT] = 0;
                    scale = Some(words[REFLECT_SCALE]);
                }
                return scale.map(|bits| Real::from_bits(bits.cast_unsigned()));
            }
            Self::CountBounce {} if words[OPEN] != 0 && words[LEFT] > 0 => words[LEFT] -= 1,
            _ => {}
        }
        None
    }
}

#[cfg(feature = "package-parity")]
pub(crate) fn reference(d: &CharData) -> Vec<(&'static str, Flight)> {
    use crate::{
        fighter::common::latent_frames,
        math::to_int32,
        registry::props::{flag, num_or},
    };
    let rows = d.fighter.actors.as_ref().unwrap();
    let parent = &rows["Dynamite_SpawnedActor_C"].p;
    let child = &rows["CantSplitDynamite_SpawnedActor_C"].p;
    let ticks = u16::try_from(to_int32(latent_frames(0.5))).unwrap();
    let arm = |p| Flight::Arm {
        ticks,
        gravity: 6.,
        // The native test increments first. A maximum of zero still ends
        // the shot on the first bounce through the gate.
        bounces: u16::try_from(to_int32(num_or(p, "MaxBounceCount", 0.))).unwrap().max(1),
        open: flag(p, "BounceGate"),
    };
    vec![
        ("Arm", arm(parent)),
        ("ArmChild", arm(child)),
        ("LockAim", Flight::Aimable { enabled: false }),
        ("TickFlight", Flight::Tick {}),
        ("Reflected", Flight::Reflect { gravity: 2., delayed: 4., ticks }),
        ("LifeOnce", Flight::LifetimeOnce { seconds: num_or(child, "PostSplitLifetime", 0.) }),
        ("MuteCollision", Flight::DisableCollision {}),
        ("CountBounce", Flight::CountBounce {}),
        ("Block", Flight::Block {}),
        ("EndBounce", Flight::EndBounce {}),
        ("StopAndDestroy", Flight::StopAndDestroy {}),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_and_unknown_settings_are_checked() {
        let d = crate::package::body("mod.test.flight", Default::default());
        let arm = |ticks, gravity, bounces| Flight::Arm { ticks, gravity, bounces, open: false };
        assert!(arm(1, 0., 1).validate(&d).is_ok());
        for invalid in [
            arm(0, 0., 1),
            arm(1, Real::INFINITY, 1),
            arm(1, 0., 0),
            Flight::Reflect { ticks: 3601, gravity: 3., delayed: 4. },
            Flight::Reflect { ticks: 1, gravity: 3., delayed: Real::NAN },
            Flight::LifetimeOnce { seconds: -0.5 },
        ] {
            assert!(invalid.validate(&d).is_err());
        }
        assert!(serde_json::from_str::<Flight>(r#"{"kind":"tick","gravity":4}"#).is_err());
    }

    #[test]
    fn pending_delays_fire_once_and_in_order() {
        let mut words = [0; 32];
        let arm = Flight::Arm { ticks: 6, gravity: 6., bounces: 2, open: false };
        let reflect = Flight::Reflect { ticks: 4, gravity: 2., delayed: 4. };
        let tick = Flight::Tick {};
        let bounce = Flight::CountBounce {};
        assert_eq!(arm.advance(&mut words, 1), None);
        assert_eq!(bounce.advance(&mut words, 2), None);
        assert_eq!(&words[OPEN..=REFLECTED], &[0, 2, 0]);
        assert_eq!(reflect.advance(&mut words, 3), Some(2.));
        let mut replay = words;
        for state in [&mut words, &mut replay] {
            assert_eq!(reflect.advance(state, 6), Some(2.));
            assert_eq!(tick.advance(state, 6), None);
            assert_eq!(tick.advance(state, 7), Some(4.));
            assert_eq!(tick.advance(state, 10), None);
            assert_eq!(bounce.advance(state, 10), None);
            assert_eq!(&state[OPEN..=REFLECTED], &[1, 1, 1]);
            assert_eq!(reflect.advance(state, 11), Some(2.));
            assert_eq!(state[LEFT], 2);
            assert_eq!(tick.advance(state, 15), Some(4.));
        }
        assert_eq!(words, replay);
    }
}
