//! Declarative sprite effects. Seek in the displayed frame so hit pause,
//! testing rewinds and playback show the same frame without particle state.
use super::{BTreeMap, Clip, Model, Pose, Rig, Value, material, valid_key};
use mvs_sim::{
    World,
    fighter::FighterId,
    package::{Reading, inspect},
};
use mvs_ui::{
    canvas::Canvas,
    element::{DrawEffects, Element, LabAtlas, MeshEl, MeshVertex},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Arc};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cue {
    image: String,
    clip: Option<String>,
    bone: Option<String>,
    object: Option<String>,
    world: Option<[f64; 2]>,
    #[serde(default)]
    at: usize,
    ticks: Option<usize>,
    #[serde(default)]
    offset: [f64; 2],
    #[serde(default)]
    velocity: [f64; 2],
    size: Option<[f64; 2]>,
    color: Option<[u8; 3]>,
    #[serde(default)]
    fade: bool,
    frames: Option<usize>,
    mirror: Option<bool>,
    state: Option<String>,
    min: Option<i32>,
    max: Option<i32>,
    fill: Option<i32>,
    /// Use screen units relative to the feet and replace this state's default gauge.
    #[serde(default)]
    hud: bool,
    #[serde(default)]
    seconds: bool,
}
#[derive(Debug, Clone)]
pub(in crate::packages::rig) struct Effect {
    cue: Cue,
    atlas: Arc<LabAtlas>,
    bone: Option<usize>,
}

pub(super) fn load(
    value: &Value,
    path: &Path,
    hash: &mut Sha256,
    budget: &mut usize,
    model: &Model,
    clips: &BTreeMap<String, Clip>,
) -> Result<Vec<Effect>, String> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    let list = value.as_array().filter(|v| v.len() <= 1024).ok_or("expected up to 1024 effects")?;
    let files = mvs_fighter_format::author::Files::read(path)?;
    let mut images = BTreeMap::new();
    let mut remaining = super::super::SPRITE_BYTES;
    let mut effects = Vec::new();
    for row in list {
        let cue: Cue = serde_json::from_value(row.clone()).map_err(|e| e.to_string())?;
        if !valid_key(&cue.image)
            || cue.clip.as_ref().is_some_and(|s| !clips.contains_key(s))
            || cue.frames.is_some_and(|v| !(1..=2048).contains(&v))
            || cue.ticks == Some(0)
            || (cue.hud && (cue.bone.is_some() || cue.world.is_some() || cue.object.is_some()))
            || (cue.seconds && (!cue.hud || cue.state.is_none()))
            || cue.fill.is_some_and(|v| v <= 0)
            || cue.size.is_some_and(|v| v.iter().any(|&x| !(0.001..=10000.).contains(&x)))
            || cue.offset.iter().chain(cue.velocity.iter()).chain(cue.world.iter().flatten()).any(|x| x.abs() > 1e6)
        {
            return Err(format!("invalid sprite {}", cue.image));
        }
        let bone = cue
            .bone
            .as_ref()
            .map(|name| {
                model.rig.names.iter().position(|s| s == name).ok_or_else(|| format!("unknown effect bone {name}"))
            })
            .transpose()?;
        if !images.contains_key(&cue.image) {
            let data = super::super::read_mapped(&files, path, &format!("{}.png", cue.image), hash, budget)?;
            let (size, rgba) = material::decode(&data, 2048, &mut remaining)?;
            let atlas = LabAtlas::new(Sha256::digest(data).into(), size, rgba).ok_or("invalid sprite dimensions")?;
            images.insert(cue.image.clone(), Arc::new(atlas));
        }
        let atlas = images[&cue.image].clone();
        effects.push(Effect { cue, atlas, bone });
    }
    Ok(effects)
}

impl Effect {
    fn draw(&self, c: &mut Canvas<'_>, anchor: [f64; 2], face: f64, time: usize, state: Option<i32>) {
        let e = &self.cue;
        let Some(age) = time.checked_sub(e.at) else { return };
        if e.ticks.is_some_and(|v| age >= v) {
            return;
        }
        let mut fill = 1.;
        if e.state.is_some() {
            let Some(v) = state else { return };
            if e.min.is_some_and(|m| v < m) || e.max.is_some_and(|m| v > m) {
                return;
            }
            if let Some(full) = e.fill {
                fill = (f64::from(v) / f64::from(full)).clamp(0., 1.);
                if fill == 0. {
                    return;
                }
            }
        }
        let frames = e.frames.unwrap_or(1);
        let frame = e.ticks.map_or(age % frames, |n| age.saturating_mul(frames) / n);
        let fade = if e.fade { e.ticks.map_or(1., |n| 1. - age as f64 / n as f64) } else { 1. };
        let [w, h] = e.size.unwrap_or([50., 50.]);
        let [x, y] = e.world.unwrap_or(anchor);
        let [dx, dy] = std::array::from_fn(|i| e.offset[i] + age as f64 * e.velocity[i]);
        // HUD offsets and dimensions are pixels at 1080p, positive down. Only
        // world effects follow the pawn's facing and perspective.
        let hud = if e.hud {
            let Some([sx, sy]) = c.to(x, y, 0.) else { return };
            let k = mvs_ui::hud::dpi_scale(f64::from(c.size[0]), f64::from(c.size[1])) / 0.75;
            Some((sx + k * dx, sy + k * dy, k))
        } else {
            None
        };
        let corner = |u: f64, v: f64| {
            let du = (u - 0.5) * w;
            let dv = (v - 0.5) * h;
            let pos = if let Some((sx, sy, k)) = hud {
                [sx + du * k, sy + dv * k]
            } else {
                let mirror = if e.mirror == Some(false) { 1. } else { face };
                c.to(x + face * dx + mirror * du, y + dy - dv, 0.)?
            };
            Some(MeshVertex {
                pos,
                uv: [(frame as f64 + u) / frames as f64, v],
                color: Canvas::color(e.color.unwrap_or([255; 3]), fade),
            })
        };
        if let [Some(a), Some(b), Some(d), Some(f)] =
            [corner(0., 0.), corner(fill, 0.), corner(0., 1.), corner(fill, 1.)]
        {
            let mesh = MeshEl {
                texture: None,
                lab_atlas: Some(self.atlas.clone()),
                tint: [1.; 4],
                quads: Arc::new(vec![[a, b, d, f]]),
            };
            c.list.push(c.layer, None, DrawEffects::NONE, Element::Mesh(mesh));
            if let Some((sx, sy, k)) = hud
                && e.seconds
                && let Some(ticks) = state
            {
                let text = (i64::from(ticks).max(0) + 59).div_euclid(60).to_string();
                let left = sx - 5. * k * text.len() as f64;
                c.text_scaled([left, sy - 11. * k], &text, [1., 1., 1., fade], k * 1.25);
            }
        }
    }
}

impl Rig {
    pub(in crate::packages) fn replaces_gauge(&self, name: &str) -> bool {
        self.effects.iter().any(|e| e.cue.hud && e.cue.state.as_deref() == Some(name))
    }

    pub(in crate::packages::rig) fn draw_object(
        &self,
        c: &mut Canvas<'_>,
        name: &str,
        pos: [f64; 2],
        v: [f32; 2],
        time: f64,
    ) -> bool {
        let mut found = false;
        for effect in &self.effects {
            if effect.cue.object.as_deref() == Some(name) {
                effect.draw(c, pos, if v[0] < 0. { -1. } else { 1. }, time as usize, None);
                found = true;
            }
        }
        found
    }
}

impl Model {
    pub(in crate::packages::rig) fn effects(
        &self,
        rig: &Rig,
        p: &Pose<'_>,
        w: &World,
        id: FighterId,
        c: &mut Canvas<'_>,
        pos: [f64; 2],
    ) {
        let face = f64::from(w.fighter(id).body.facing_dir);
        if rig.effects.is_empty() {
            return;
        }
        let mut bones = None;
        let mut state = None;
        for effect in &rig.effects {
            let e = &effect.cue;
            if (e.hud && w.fighter(id).life.is_minion)
                || e.object.is_some()
                || e.clip.as_ref().is_some_and(|s| !std::ptr::eq(p.clip, &rig.clips[s]))
            {
                continue;
            }
            let time = if e.clip.is_some() { p.frame } else { w.fighter(id).clock.tick.unsigned_abs() as usize };
            let value = e.state.as_ref().and_then(|key| {
                state.get_or_insert_with(|| inspect(w, id)).iter().find_map(|r| match r {
                    Reading::Slot { name, value, .. } if *name == key => Some(*value),
                    _ => None,
                })
            });
            let mut at = pos;
            if let Some(index) = effect.bone {
                let m = &bones.get_or_insert_with(|| self.sample(p))[index];
                let (s, k) = self.yaw.sin_cos();
                let scale = f64::from(w.fighter(id).body.size_scale);
                at[0] += face * scale * (s * m[12] - k * m[13]);
                at[1] += scale * m[14];
            }
            effect.draw(c, at, face, time, value)
        }
    }
}
