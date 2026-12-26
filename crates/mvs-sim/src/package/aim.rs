//! Resolve authored local aim using only simulation input.
use crate::{
    World,
    fighter::FighterId,
    math::{narrow, ue},
};
use mvs_data::{Props, Value};

#[derive(serde::Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct Aim {
    degrees: [i16; 2],
    #[serde(default)]
    neutral: i16,
    #[serde(default)]
    live: bool,
}
impl Aim {
    pub(crate) fn install(&self, p: &mut Props) -> Result<(), String> {
        let [lo, hi] = self.degrees;
        if lo < -180 || hi > 180 || !(lo..=hi).contains(&self.neutral) {
            return Err(format!("aim.degrees {:?} must span neutral {} inside -180..180", self.degrees, self.neutral));
        }
        for (k, v) in [("@aim.low", lo), ("@aim.high", hi), ("@aim.neutral", self.neutral)] {
            p.insert(k.into(), Value::Num(f64::from(v)));
        }
        p.insert("@aim.live".into(), Value::Bool(self.live));
        Ok(())
    }
}
pub(crate) fn live(p: &Props) -> bool {
    matches!(p.get("@aim.live"), Some(Value::Bool(true)))
}
pub(crate) fn angle(w: &World, f: FighterId, p: &Props) -> Option<f32> {
    let lo = narrow(p.get("@aim.low")?.as_f64()?);
    let hi = narrow(p["@aim.high"].as_f64()?);
    if !live(p)
        && let Some(degrees) = super::sections::charge::saved_angle(w, f)
    {
        return Some(crate::math::min(crate::math::max(degrees, lo), hi));
    }
    let fi = w.fighter(f);
    let x = fi.controls.inp.x * fi.body.facing_dir;
    let y = fi.controls.inp.y;
    let degrees = if x.abs() < 0.3 && y.abs() < 0.3 {
        narrow(p["@aim.neutral"].as_f64()?)
    } else if x < 0. && y == 0. {
        180.
    } else {
        ue::deg_atan2(y, x)
    };
    Some(crate::math::min(crate::math::max(degrees, lo), hi))
}
pub(crate) fn sample(w: &World, f: FighterId, p: &Props, v: [f32; 2]) -> [f32; 2] {
    let Some(degrees) = angle(w, f, p) else { return v };
    crate::package::debug::note(w, f, || crate::package::debug::Event::Aim { degrees });
    let out = ue::rotate_angle_axis([0., ue::size2d(v), 0.], degrees, [1., 0., 0.]);
    [out[1], out[2]]
}
