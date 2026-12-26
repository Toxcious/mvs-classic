//! Scalar tracks use the clip's sampled frame. Seeking, changing costumes and
//! replaying a saved frame all start from the original material values.
use super::{BTreeMap, Clip, MaterialRef};
use crate::packages::rig::library::bounded;
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(in crate::packages::rig::glb) struct Controls {
    pub mask: Option<usize>,
    pub orm: Option<usize>,
    colour: Option<[f32; 3]>,
    glow_colour: Option<[f32; 3]>,
    emissive: Option<f32>,
    glow: Option<f32>,
    brightness: Option<f32>,
    desaturation: Option<f32>,
    hue: Option<f32>,
    normal_strength: Option<f32>,
    #[serde(default, deserialize_with = "bounded::<_, _, 128>")]
    tracks: Vec<Track>,
}

#[derive(Clone, Copy, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Parameter {
    Emissive,
    Glow,
    Brightness,
    Desaturation,
    Hue,
    NormalStrength,
}

impl Parameter {
    fn checked(self, value: f32) -> Result<f32, String> {
        let max = match self {
            Self::Emissive | Self::Glow => 256.,
            Self::Brightness => 16.,
            Self::NormalStrength => 4.,
            Self::Desaturation | Self::Hue => 1.,
        };
        if (0.0..=max).contains(&value) { Ok(value) } else { Err(format!("{self:?} must be in 0..={max}")) }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Track {
    clip: String,
    parameter: Parameter,
    #[serde(deserialize_with = "bounded::<_, _, 256>")]
    keys: Vec<(usize, f32)>,
}

#[derive(Debug)]
struct Curve {
    scalar: usize,
    keys: Vec<(usize, f32)>,
}

impl Curve {
    fn at(&self, frame: usize) -> f32 {
        let i = self.keys.partition_point(|&(f, _)| f <= frame);
        if i == 0 {
            return self.keys[0].1;
        }
        let (start, a) = self.keys[i - 1];
        let Some(&(end, b)) = self.keys.get(i) else { return a };
        a + (b - a) * ((frame - start) as f32 / (end - start) as f32)
    }
}

#[derive(Debug)]
pub(super) struct Slot {
    base: MaterialRef,
    curves: BTreeMap<usize, Vec<Curve>>,
}

impl Slot {
    pub(super) fn pose(&self, clip: usize, frame: usize) -> MaterialRef {
        let mut mat = self.base.clone();
        if let Some(tracks) = self.curves.get(&clip) {
            for track in tracks {
                mat.scalars[track.scalar].1 = track.at(frame);
            }
        }
        mat
    }
}

impl Controls {
    pub(super) fn finish(
        &self,
        mut base: MaterialRef,
        clips: &BTreeMap<String, Clip>,
        tint: [f32; 3],
        normal: Option<f32>,
        emits: bool,
    ) -> Result<Slot, String> {
        let [r, g, b] = self.colour.unwrap_or([1.; 3]);
        if ![r, g, b].iter().all(|v| (0.0..=16.).contains(v)) {
            return Err("colour components must be in 0..=16".into());
        }
        if self.colour.is_some() || tint != [1.; 3] {
            base.vectors.push(("BaseColor".into(), [tint[0] * r, tint[1] * g, tint[2] * b, 0.]));
        }
        if let Some([r, g, b]) = self.glow_colour {
            if ![r, g, b].iter().all(|v| (0.0..=16.).contains(v)) {
                return Err("glowColour components must be in 0..=16".into());
            }
            base.vectors.push(("GlowColor".into(), [r, g, b, 1.]));
        }
        use Parameter::*;
        let defaults = [
            (Emissive, "Emissive_Mult", self.emissive, if emits { 1. } else { 0. }),
            (Glow, "Glow", self.glow, 0.),
            (Brightness, "BaseColor_Mult", self.brightness, 1.3),
            (Desaturation, "Desaturation", self.desaturation, 0.),
            (Hue, "HueShift", self.hue, 0.),
            (NormalStrength, "Normal_Strength", self.normal_strength.or(normal), 0.5),
        ];
        let mut curves: BTreeMap<usize, Vec<Curve>> = BTreeMap::new();
        // Keep Team and ColorMap in their reserved first two slots.
        let first = base.scalars.len();
        for (parameter, name, value, default) in defaults {
            base.scalars.push((name.into(), parameter.checked(value.unwrap_or(default))?));
        }
        for (index, t) in self.tracks.iter().enumerate() {
            let at = format!("tracks[{index}]");
            let clip = clips.get(&t.clip).ok_or_else(|| format!("{at}.clip unknown clip {}", t.clip))?;
            if t.keys.is_empty() || t.keys.windows(2).any(|p| p[0].0 >= p[1].0) {
                return Err(format!("{at}.keys needs strictly increasing frames"));
            }
            for &(frame, value) in &t.keys {
                if frame >= clip.frames {
                    return Err(format!("{at}.keys frame {frame} outside {}", t.clip));
                }
                t.parameter.checked(value).map_err(|why| format!("{at}.keys {why}"))?;
            }
            let scalar = first + defaults.iter().position(|v| v.0 == t.parameter).expect("known parameter");
            let list = curves.entry(clip.index).or_default();
            if list.iter().any(|c| c.scalar == scalar) {
                return Err(format!("{at}: duplicate parameter for {}", t.clip));
            }
            list.push(Curve { scalar, keys: t.keys.clone() });
        }
        Ok(Slot { base, curves })
    }
}
