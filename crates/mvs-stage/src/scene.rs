//! A stage's optional scenery. Local references resolve only against the package snapshot.
//! Coordinates are centimetres, Z up. Screen effects are data interpreted by the host.
mod geometry;
pub mod glb;
pub mod material;
pub mod particles;
pub use geometry::{Batch, Draw};

use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

type Files = BTreeMap<String, Arc<[u8]>>;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub version: u8,
    pub camera: Option<crate::camera::Preview>,
    pub weather: Option<Weather>,
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub materials: BTreeMap<String, Material>,
    #[serde(default)]
    pub pbr: BTreeMap<String, material::Pbr>,
    #[serde(default)]
    pub particles: Vec<particles::Emitter>,
    /// Referenced slots, after placement overrides. Menu checks can inspect the local
    /// import without repeatedly decompressing and rebuilding the scene's geometry.
    #[serde(skip)]
    pub used_materials: BTreeSet<String>,
    /// Unassigned slots on a blank layout never pull in the legacy tile.
    #[serde(skip)]
    pub(crate) blank: bool,
    #[serde(default)]
    pub lights: Vec<Light>,
    #[serde(default)]
    pub shapes: Vec<Shape>,
    #[serde(default)]
    pub effects: Effects,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub parent: Option<String>,
    pub object: Option<String>,
    pub phase: Option<i32>,
    pub mesh: Option<String>,
    pub animation: Option<String>,
    pub half: Option<[f32; 3]>,
    pub material: Option<String>,
    #[serde(default)]
    pub at: [f32; 3],
    #[serde(default)]
    pub pivot: [f32; 3],
    #[serde(default)]
    pub degrees: [f32; 3],
    #[serde(default = "unit")]
    pub scale: [f32; 3],
    #[serde(default)]
    pub track: Vec<Key>,
}
fn unit() -> [f32; 3] {
    [1.; 3]
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub time: f32,
    #[serde(default)]
    pub offset: [f32; 3],
    #[serde(default)]
    pub degrees: [f32; 3],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub base: String,
    #[serde(default)]
    pub scalars: BTreeMap<String, f32>,
    #[serde(default)]
    pub vectors: BTreeMap<String, [f32; 4]>,
    #[serde(default)]
    pub textures: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    pub at: [f32; 3],
    pub color: [f32; 3],
    pub radius: f32,
    pub object: Option<String>,
    pub phase: Option<i32>,
    /// Seconds between peaks and the fraction of light to fade between them.
    pub pulse: Option<[f32; 2]>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub kind: ShapeKind,
    pub center: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
    pub color: [f32; 4],
    pub phase: Option<i32>,
    pub object: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShapeKind {
    Glow,
    Glass,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Weather {
    pub sky: [f32; 3],
    pub night: f32,
    pub painted_past: f32,
    pub lightning: f32,
    pub hide_disc: bool,
    #[serde(default = "one")]
    pub precipitation: f32,
}
fn one() -> f32 {
    1.
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default, rename_all = "camelCase")]
pub struct Effects {
    pub sky: Option<Sky>,
    pub stone: bool,
    pub valley: bool,
    pub lanterns: Option<[f32; 4]>,
    pub deck: Option<[[f32; 3]; 2]>,
    pub occlusion_bounds: Option<[[f32; 3]; 2]>,
    pub occlusion_grid: Option<[f32; 3]>,
    pub facade: Option<[[f32; 3]; 2]>,
    pub door: Option<[f32; 4]>,
    pub mist: bool,
    pub fireflies: bool,
    pub strength: f32,
    pub windows: Vec<Window>,
    pub occlusion: Vec<[u32; 4]>,
    pub falls: Vec<Fall>,
    pub graph: Vec<Op>,
    pub image: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sky {
    pub depth: f32,
    pub tint: [f32; 3],
    pub moon: [f32; 3],
    pub horizon: [f32; 3],
    pub zenith: [f32; 3],
    pub twilight: [f32; 3],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub center: [f32; 4],
    pub grid: [f32; 4],
    pub power: f32,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fall {
    pub at: [f32; 3],
    pub width: f32,
    pub height: f32,
    pub seed: f32,
}

/// Registers 0..7 are the scene colour, world position, time, camera, normal,
/// screen UV and depth, ray and phase. The first instruction writes register 8.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Op {
    pub op: Operation,
    pub object: Option<String>,
    pub signal: Option<i32>,
    #[serde(default)]
    pub inputs: Vec<u8>,
    #[serde(default)]
    pub value: [f32; 4],
}
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[repr(u32)]
pub enum Operation {
    Constant,
    Add,
    Multiply,
    Lerp,
    Dot,
    Noise,
    Sine,
    Ramp,
    Image,
    Saturate,
    Absolute,
    Subtract,
    Object,
    Signal,
}

fn valid<const N: usize>(v: [f32; N]) -> bool {
    v.into_iter().all(|x| x.abs() <= 1_000_000.)
}
fn positive(x: f32) -> bool {
    (0.001..=1_000_000.).contains(&x)
}
fn local(path: &str) -> bool {
    path.starts_with("/Game/") && path.len() <= 512 && !path.contains(['?', '\\', '\0']) && !path.contains("..")
}

impl Effects {
    pub fn enabled(&self) -> bool {
        self.sky.is_some()
            || self.stone
            || self.valley
            || self.lanterns.is_some()
            || self.door.is_some()
            || self.mist
            || self.fireflies
            || !self.windows.is_empty()
            || !self.falls.is_empty()
            || !self.graph.is_empty()
    }

    fn check(&self) -> Result<(), String> {
        if self.graph.len() > 24
            || self.windows.len() > 32
            || self.falls.len() > 8
            || !matches!(self.occlusion.len(), 0 | 192)
            || !(0.0..=4.0).contains(&self.strength)
        {
            return Err("invalid stage effect strength, occlusion grid or operation count".into());
        }
        for [lo, hi] in [self.deck, self.occlusion_bounds, self.facade].into_iter().flatten() {
            if !valid(lo) || !valid(hi) || (0..3).any(|k| lo[k] >= hi[k]) {
                return Err("effect bounds need increasing minimum and maximum corners".into());
            }
        }
        if self.lanterns.is_some_and(|v| !valid(v))
            || self.door.is_some_and(|v| !valid(v) || !positive(v[3]))
            || self.occlusion_grid.is_some_and(|v| !valid(v) || !positive(v[2]))
            || self.occlusion.is_empty() == self.occlusion_grid.is_some()
            || self.occlusion.is_empty() == self.occlusion_bounds.is_some()
        {
            return Err("invalid door, lantern planes or occlusion field bounds and grid".into());
        }
        if let Some(s) = &self.sky
            && (!valid(s.tint)
                || !valid(s.horizon)
                || !valid(s.zenith)
                || !valid(s.twilight)
                || !valid(s.moon)
                || !positive(s.moon[2])
                || !valid([s.depth]))
        {
            return Err("invalid sky depth, colour or moon".into());
        }
        if self.windows.iter().any(|w| {
            !valid(w.center)
                || !positive(w.center[3])
                || !w.grid.into_iter().all(positive)
                || !(0.0..=32.0).contains(&w.power)
        }) {
            return Err("invalid window bounds or power".into());
        }
        if self.falls.iter().any(|f| !valid(f.at) || !positive(f.width) || !positive(f.height) || !valid([f.seed])) {
            return Err("invalid waterfall".into());
        }
        let mut samples = 0;
        for (i, node) in self.graph.iter().enumerate() {
            use Operation::*;
            let count = match node.op {
                Constant | Object | Signal => 0,
                Sine | Noise | Saturate | Absolute | Ramp => 1,
                Add | Multiply | Subtract | Dot => 2,
                Lerp => 3,
                Image => {
                    samples += 1;
                    1
                }
            };
            if !valid(node.value)
                || matches!(node.op, Object) != node.object.is_some()
                || matches!(node.op, Signal) != node.signal.is_some()
                || node.inputs.len() != count
                || node.inputs.iter().any(|&r| usize::from(r) >= 8 + i)
                || (matches!(node.op, Ramp) && (node.value[1] - node.value[0]).abs() < 0.0001)
            {
                return Err(format!("effect {i}: check input count, earlier register references and values"));
            }
        }
        if samples > 4 || (samples > 0) != self.image.is_some() {
            return Err("use one PNG for 1..4 image samples".into());
        }
        Ok(())
    }
}

impl Scene {
    pub fn assets(&self) -> impl Iterator<Item = &str> {
        self.nodes
            .iter()
            .filter_map(|n| n.mesh.as_deref())
            .chain(self.materials.values().flat_map(|m| m.textures.values().map(String::as_str)))
            .chain(self.pbr.values().flat_map(|m| m.files()))
            .chain(self.effects.image.as_deref())
    }

    pub fn check_bindings(&self, logic: Option<&crate::logic::Logic>) -> Result<(), String> {
        let objects = self
            .nodes
            .iter()
            .map(|n| &n.object)
            .chain(self.lights.iter().map(|n| &n.object))
            .chain(self.particles.iter().map(|n| &n.object))
            .chain(self.shapes.iter().map(|n| &n.object))
            .chain(self.effects.graph.iter().map(|n| &n.object));
        for name in objects.flatten() {
            if !logic.is_some_and(|l| l.objects.iter().any(|o| o.name == *name)) {
                return Err(format!("unknown scene object {name}"));
            }
        }
        Ok(())
    }

    pub fn check_and_index(&mut self, files: &Files) -> Result<(), String> {
        if self.version != 1 {
            return Err(format!("unsupported scene version {}", self.version));
        }
        if let Some(c) = self.camera {
            c.check()?;
        }
        if self.nodes.len() > 256
            || self.lights.len() > 32
            || self.materials.len() + self.pbr.len() > 128
            || self.shapes.len() > 128
        {
            return Err("scene exceeds 256 nodes, 32 lights, 128 materials or 128 shapes".into());
        }
        if let Some(w) = &self.weather
            && (!valid(w.sky)
                || !positive(w.sky[0])
                || !positive(w.sky[1])
                || !valid([w.painted_past])
                || !positive(w.lightning)
                || !(0.0..=1.0).contains(&w.night)
                || !(0.0..=1.0).contains(&w.precipitation))
        {
            return Err("invalid weather profile".into());
        }
        let mut ids = BTreeSet::new();
        for n in &self.nodes {
            if n.id.is_empty()
                || n.id.len() > 96
                || n.material.as_ref().is_some_and(|name| name.len() > 512)
                || n.parent.as_ref().is_some_and(|p| !ids.contains(p))
                || !ids.insert(n.id.clone())
            {
                return Err(format!("node {} needs a unique ID and an earlier parent", n.id));
            }
            if !valid(n.at)
                || !valid(n.degrees)
                || !valid(n.pivot)
                || !n.scale.iter().all(|s| (0.001..=100.0).contains(s))
                || n.half.is_some_and(|h| !h.into_iter().all(positive))
                || n.mesh.is_some() == n.half.is_some()
            {
                return Err(format!("node {} needs a finite transform and either mesh or half extents", n.id));
            }
            if let Some(clip) = &n.animation
                && (clip.trim().is_empty()
                    || clip.len() > 256
                    || !n.mesh.as_deref().is_some_and(|p| p.ends_with(".glb")))
            {
                return Err(format!("node {} needs a GLB mesh and a clip name up to 256 bytes", n.id));
            }
            if !n.track.is_empty()
                && (!(2..=128).contains(&n.track.len())
                    || n.track[0].time != 0.
                    || n.track
                        .iter()
                        .any(|k| !valid(k.offset) || !valid(k.degrees) || !(0.0..=3600.).contains(&k.time))
                    || n.track.windows(2).any(|p| p[1].time - p[0].time < 0.001))
            {
                return Err(format!("node {} needs ordered track keys from 0 to at most 3600 seconds", n.id));
            }
        }
        particles::validate(&self.particles)?;
        for (id, m) in &self.pbr {
            if id.is_empty() || id.len() > 128 || id.starts_with('/') || self.materials.contains_key(id) {
                return Err(format!("invalid or duplicate scene material {id}"));
            }
            m.check().map_err(|e| format!("material {id}: {e}"))?;
        }
        for (id, m) in &self.materials {
            if id.is_empty()
                || id.len() > 128
                || m.scalars
                    .keys()
                    .chain(m.vectors.keys())
                    .chain(m.textures.keys())
                    .any(|name| name.is_empty() || name.len() > 256)
                || id.starts_with('/')
                || !local(&m.base)
                || m.scalars.len() + m.vectors.len() + m.textures.len() > 32
                || m.scalars.values().any(|&x| !valid([x]))
                || m.vectors.values().any(|&x| !valid(x))
            {
                return Err(format!("invalid scene material {id}"));
            }
        }
        if self.lights.iter().any(|l| {
            !valid(l.at)
                || !valid(l.color)
                || !positive(l.radius)
                || l.pulse.is_some_and(|[t, a]| !(0.05..=3600.).contains(&t) || !(0.0..=1.0).contains(&a))
        }) {
            return Err("invalid point light or pulse".into());
        }
        if self
            .shapes
            .iter()
            .any(|s| !valid(s.color) || ![s.center, s.u, s.v].into_iter().flatten().all(|v| v.abs() <= 1_000_000.))
        {
            return Err("invalid glow or glass shape".into());
        }
        self.effects.check()?;
        let mut pixels = 0;
        for path in self
            .materials
            .values()
            .flat_map(|m| m.textures.values().map(String::as_str))
            .chain(self.pbr.values().flat_map(|m| m.files()))
            .chain(self.effects.image.as_deref())
            .collect::<BTreeSet<_>>()
        {
            if !path.ends_with(".png") {
                return Err(format!("{path}: scene textures must use .png files"));
            }
            let b = files.get(path).ok_or_else(|| format!("missing scene image {path}"))?;
            material::check_png(path, b, &mut pixels)?;
        }
        let draws = self.draws(files)?;
        material::check_images(&draws, &mut pixels)?;
        self.used_materials = draws.into_iter().filter(|d| d.pbr.is_none()).map(|d| d.material).collect();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_graph_and_a_material_can_share_one_complete_static_image() {
        let mut scene: Scene = serde_json::from_value(json!({
            "version":1,
            "nodes":[{"id":"sign","half":[1,20,10],"material":"ink"}],
            "materials":{"ink":{"base":"/Game/Example.Ink","textures":{"Color":"art.png"}}},
            "effects":{"image":"art.png","graph":[{"op":"image","inputs":[5]}]}
        }))
        .unwrap();
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, 1, 1);
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[15, 25, 30, 255]).unwrap();
        }
        let files = Files::from([("art.png".into(), Arc::from(png.as_slice()))]);
        scene.check_and_index(&files).unwrap();
        assert!(scene.used_materials.contains("ink"));
        let truncated = Files::from([("art.png".into(), Arc::from(&png[..png.len() / 2]))]);
        assert!(scene.check_and_index(&truncated).is_err());
    }

    #[test]
    fn rejects_forward_graph_reads_parent_cycles_and_shader_source() {
        let mut v = json!({"version":1,"effects":{"graph":[{"op":"sine","inputs":[8]}]}});
        assert!(serde_json::from_value::<Scene>(v.clone()).unwrap().check_and_index(&Files::new()).is_err());
        v["effects"]["graph"][0]["inputs"] = json!([2]);
        serde_json::from_value::<Scene>(v.clone()).unwrap().check_and_index(&Files::new()).unwrap();
        v["nodes"] = json!([{"id":"loop","parent":"loop","half":[1,1,1]}]);
        assert!(serde_json::from_value::<Scene>(v.clone()).unwrap().check_and_index(&Files::new()).is_err());
        v["effects"]["shader"] = json!("shader.hlsl");
        assert!(serde_json::from_value::<Scene>(v).is_err());
    }
}
