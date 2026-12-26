//! A looping additive while charged and a crossfade between ground and air tracks.
//! Advance both on the mesh's clock so a view can sample a restored tick directly.
use crate::{
    Real, World,
    chars::CharState,
    fighter::{FighterId, anim::update, tick},
    math,
    names::Name,
    package::script::Values,
};
use mvs_data::{CharData, Value};
use serde::{Deserialize, Serialize};

const CLIP: &str = "@charge_clip";
const RATE: &str = "@charge_rate";
const BLEND: &str = "@ground_air_blend";

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layers {
    charge_clip: Option<String>,
    charge_rate: Option<f64>,
    ground_air_blend: Option<f64>,
}

impl Layers {
    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        if let Some(clip) = self.charge_clip {
            if !d.boxes.anims.contains_key(&clip) || d.def.anim.composites.contains_key(&clip) {
                return Err(format!("layers.charge_clip needs a sampled sequence: {clip}"));
            }
            if !d.fighter.components.pawn.contains_key(crate::combat::defense::RAGE_COMP) {
                return Err("layers.charge_clip requires parts.rage".into());
            }
            let rate = self.charge_rate.unwrap_or(0.75);
            if !(0.01..=16.).contains(&rate) {
                return Err("layers.charge_rate outside 0.01..16".into());
            }
            d.fighter.anim_set.insert(CLIP.into(), Value::Str(clip));
            d.fighter.anim_set.insert(RATE.into(), Value::Num(rate));
        } else if self.charge_rate.is_some() {
            return Err("layers.charge_rate requires charge_clip".into());
        }
        if let Some(t) = self.ground_air_blend {
            if d.fighter.pawn.contains_key("@slot_inputs") {
                return Err("layers.ground_air_blend and graph.slots both select montage tracks".into());
            }
            if !(0.001..=60.).contains(&t) {
                return Err("layers.ground_air_blend outside 0.001..60 seconds".into());
            }
            let player = mvs_anim::montage::MontageState::new((), true);
            let mut found = false;
            for m in d.fighter.montages.values().filter(|m| player.kick_split(m)) {
                // The player looks for substrings. One name containing both can win both lookups.
                let slot = |ground| player.pose(m, Some(ground)).map(|(i, _, _)| i);
                if slot(true) == slot(false) {
                    return Err(format!("layers.ground_air_blend: {} selects the same ground and air track", m.name));
                }
                found = true;
            }
            if !found {
                return Err("layers.ground_air_blend needs a montage with separate ground and air tracks".into());
            }
            d.fighter.anim_set.insert(BLEND.into(), Value::Num(t));
        }
        Ok(())
    }

    #[cfg(feature = "package-parity")]
    pub(super) fn project() -> Self {
        Self {
            charge_clip: Some("Shaggy_RageShirt_Idle".into()),
            charge_rate: Some(0.75),
            ground_air_blend: Some(0.05),
        }
    }
}

/// The additive sequence to bind on this fighter's rig.
pub fn charge_clip(d: &CharData) -> Option<&str> {
    d.fighter.anim_set.get(CLIP)?.as_str()
}

// Full simulations exclude short-form slots and scripts. Slots 0..3 belong to hooks.
// The remaining words are traced, hashed and restored verbatim. Hidden additives
// keep their player clock. An absent alternate clip clears the entire sample.
const CLOCK: usize = 3;
const VISIBLE: usize = 4;
const GROUND: usize = 5;
const OTHER: usize = 6;
const TIME: usize = 7;
const WEIGHT: usize = 8;

fn read(word: i32) -> Real {
    Real::from_bits(word.cast_unsigned())
}

fn bits(value: Real) -> i32 {
    value.to_bits().cast_signed()
}

pub(super) fn initial(w: &World, f: FighterId) -> CharState {
    let mut v = Values::default();
    v.mix = super::slot_inputs::initial(w.char_data(f));
    v.overlay = super::overlay::initial(w.char_data(f));
    v.decisions = super::decisions::initial(w.char_data(f));
    v.travel = super::travel::initial(w, f);
    if w.char_data(f).fighter.anim_set.contains_key(BLEND) {
        v[GROUND] = bits(1.);
    }
    CharState::Package(v)
}

/// The blend advances on dilated time even on frames without a new pose.
pub(crate) fn step_weight(w: &mut World, f: FighterId, dt: Real) {
    let Some(t) = w.char_data(f).fighter.anim_set.get(BLEND).and_then(Value::as_f64) else { return };
    let fi = w.fighter_mut(f);
    if let CharState::Package(v) = &mut fi.cs {
        v[GROUND] = bits(tick::ground_weight(read(v[GROUND]), fi.body.on_floor, dt, math::narrow(t)));
    }
}

pub(crate) fn update(w: &mut World, f: FighterId, shown: Option<u32>, covered: bool) {
    let d = w.char_data(f);
    let fi = w.fighter(f);
    let CharState::Package(v) = &fi.cs else { return };
    let blend = d.fighter.anim_set.contains_key(BLEND);
    let charge = charge_clip(d).map(|clip| {
        let rate = math::narrow(d.fighter.anim_set[RATE].as_f64().expect("checked layer rate"));
        let len = update::anim_len(&update::parts_of(&w.data, w, f), clip);
        let mut clock = read(v[CLOCK]);
        let time = update::charged_pose(fi.rage.rage_enabled, covered, rate, len, &mut clock);
        (clock, time.is_some())
    });
    if charge.is_none() && !blend {
        return;
    }
    let mix = if blend { update::split_pose(w, f, shown, read(v[GROUND])) } else { None };
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { return };
    if let Some((clock, visible)) = charge {
        v[CLOCK] = bits(clock);
        v[VISIBLE] = i32::from(visible);
    }
    let (clip, time, weight) = mix.unwrap_or_default();
    v[OTHER] = clip.0.cast_signed();
    v[TIME] = bits(time);
    v[WEIGHT] = bits(weight);
}

/// Extra inputs to the pose graph. Times are sequence positions in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoseLayers {
    pub hold: bool,
    pub clock: Real,
    pub additive: Option<Real>,
    pub ground_weight: Real,
    /// Alternate track's sequence, time and share of the result.
    pub mix: Option<(Name, Real, Real)>,
}

/// The last simulated pose of a full package, including a held item with no other layers.
pub fn pose_layers(w: &World, f: FighterId) -> Option<PoseLayers> {
    let CharState::Package(v) = &w.fighter(f).cs else { return None };
    if !super::active(w.char_data(f)) {
        return None;
    }
    let clock = read(v[CLOCK]);
    let other = Name(v[OTHER].cast_unsigned());
    Some(PoseLayers {
        hold: v[super::hooks::HOLD] != 0,
        clock,
        additive: (v[VISIBLE] != 0).then_some(clock),
        ground_weight: read(v[GROUND]),
        mix: (!other.is_none()).then_some((other, read(v[TIME]), read(v[WEIGHT]))),
    })
}

#[test]
fn check_layer_sources_and_rates() {
    let mut d = crate::package::body("mod.test.layers", Default::default());
    let rejected = [
        (r#"{"charge_clip":"unknown"}"#, "charge_clip"),
        (r#"{"charge_clip":"PackageBody"}"#, "parts.rage"),
        (r#"{"charge_rate":1}"#, "charge_clip"),
        (r#"{"ground_air_blend":0}"#, "ground_air_blend"),
        (r#"{"ground_air_blend":0.1}"#, "tracks"),
    ];
    for (json, field) in rejected {
        let layers: Layers = serde_json::from_str(json).unwrap();
        let why = layers.install(&mut d).unwrap_err();
        assert!(why.contains(field), "{why}");
    }
    Layers::default().install(&mut d).unwrap();
    assert!(charge_clip(&d).is_none());
}
