//! Christmas decorations (the port's own). The layout for each stage in decor/layouts.json places the presents,
//! garlands, ribbons, wreaths and lights in world cm. The presents are stage statics, wrapped by the
//! look (look/decor.hlsl). Decorations draw under the fighters. The solid pieces take the scene's
//! lighting before fog, the bulbs shine over the weather. The player's switch affects only the picture.
//!
//! A shape may ride a part of the stage that moves or breaks (`ride`: a scenery instance or skeletal mesh by name;
//! Trophy's Edge's two platforms, the Cromulons' speakers): it moves as the part moves from where the level places
//! it, and is not drawn while the part is hidden. A speaker's damage meshes (a block's own, drawn in its place) bend
//! its top, so its wreath goes with its first damage. The presents stand on parts that stay.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::Result;
use crate::gpu::Gpu;
use crate::look::{Blend, Look, LookFile, LookLight, LookMesh, Placed, Shape};
use crate::renderer::{Frame, StaticMesh};
use crate::scenery::host::SceneryState;
use crate::view::{inverse, mul};

const SHADER: &str = include_str!("look/decor.hlsl");
const LAYOUTS: &str = include_str!("decor/layouts.json");

/// The beta's present (Gizmo's holiday emotes) and its material.
const PRESENT: &str = "/Game/Panda_Main/Characters/C023A/Skins/Skin02/Mesh/C023A_Props_Present1.C023A_Props_Present1";
const PRESENT_MATERIAL: &str = "/Game/Panda_Main/Characters/C023A/SubMeshes/M_Gizmo_Presents.M_Gizmo_Presents";

/// The look's entries in its file's order: each one's blend, whether it is drawn over the weather and whether it reads
/// SceneColor (SceneColorTex: SceneLight and the like), which costs a draw a copy of the picture.
const ENTRIES: [(&str, Blend, bool, bool); 14] = [
    ("Blob", Blend::Alpha, false, false),
    ("BoxShadow", Blend::Alpha, false, false),
    ("RecolorBox", Blend::Alpha, false, true),
    ("Garland", Blend::Alpha, false, true),
    ("Lights", Blend::Alpha, false, true),
    ("LightsSpill", Blend::Add, true, false),
    ("LightsGlow", Blend::Alpha, true, false),
    ("Fir", Blend::Alpha, true, true),
    ("TreeBase", Blend::Alpha, false, true),
    ("TreeBauble", Blend::Alpha, true, true),
    ("TreeBulb", Blend::Add, true, true),
    ("Star", Blend::Alpha, true, false),
    ("HolidayTrim", Blend::Alpha, false, true),
    ("TreeTint", Blend::Alpha, false, true),
];

/// A layout's decorations.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutData {
    presents: Vec<PresentData>,
    shapes: Vec<ShapeData>,
    #[serde(default)]
    pines: Vec<LookMesh>,
    /// The tree's lights.
    #[serde(default)]
    lights: Vec<LookLight>,
}

/// A present: its foot (cm), its yaw (degrees) and its scale.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PresentData {
    at: [f64; 3],
    yaw: f64,
    scale: [f64; 3],
}

/// A shape: its entry, centre and half axes (cm), its rows and the part it rides.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShapeData {
    entry: String,
    center: [f64; 3],
    u: [f64; 3],
    v: [f64; 3],
    params: Vec<[f32; 4]>,
    /// Draw in the late pass when translucent scenery behind this shape would cover it.
    #[serde(default)]
    over: bool,
    #[serde(default)]
    ride: Option<String>,
    /// Index of the pine whose canopy carries this ornament.
    #[serde(default)]
    pine: Option<usize>,
}

/// Every layout's decorations by stage key.
fn layouts() -> &'static BTreeMap<String, LayoutData> {
    static L: OnceLock<BTreeMap<String, LayoutData>> = OnceLock::new();
    L.get_or_init(|| serde_json::from_str(LAYOUTS).expect("decor/layouts.json: a layout file"))
}

/// The look's file as it is compiled: a shape per entry (its place set per draw).
pub(crate) fn look_file() -> LookFile {
    let shapes = ENTRIES
        .iter()
        .map(|&(entry, blend, _, _)| Shape {
            entry: entry.to_owned(),
            center: [0.0; 3],
            u: [0.0, 1.0, 0.0],
            v: [0.0, 0.0, 1.0],
            blend,
            velocity: [0.0; 3],
            params: Vec::new(),
        })
        .collect();
    LookFile { shapes, ..LookFile::default() }
}

/// The HLSL the look compiles (`shaders.rs` lists it for Linux).
pub(crate) fn look_source() -> String {
    crate::look::source(&look_file(), Some(("decor.hlsl", SHADER)))
}

/// Whether the stage `key` has decorations.
pub fn decorated(key: &str) -> bool {
    layouts().contains_key(key)
}

/// The presents and pines of the stage `key` as stage statics (none for a stage without decorations).
pub(crate) fn statics(key: &str) -> Vec<StaticMesh> {
    let Some(l) = layouts().get(key) else { return Vec::new() };
    let present = |p: &PresentData| LookMesh {
        mesh: PRESENT.into(),
        materials: vec![PRESENT_MATERIAL.into()],
        at: p.at,
        rotation: [0.0, p.yaw, 0.0],
        scale: p.scale,
    };
    l.presents.iter().map(|p| static_of(&present(p), 0b010)).chain(l.pines.iter().map(|p| static_of(p, 1))).collect()
}

/// A mesh placed by a layout as a stage static, lit by the lights of `channels`.
fn static_of(m: &LookMesh, channels: u8) -> StaticMesh {
    StaticMesh {
        pose: mvs_view::MeshPose {
            mesh: m.mesh.as_str().into(),
            to_world: crate::stage::to_world(&crate::stage::transform(m.at, m.rotation, m.scale)),
            shown: vec![true; 64],
            materials: m
                .materials
                .iter()
                .map(|p| mvs_view::MaterialRef { path: p.as_str().into(), ..Default::default() })
                .collect(),
            ..Default::default()
        },
        lightmap: None,
        channels,
        instances: None,
        receives_decals: false,
        sort: 0.0,
    }
}

/// The tree's lights of the stage `key` as the lighting pass takes them (none for a stage without a tree).
pub(crate) fn lights(key: &str) -> Vec<crate::scene::Light> {
    layouts().get(key).map_or_else(Vec::new, |l| l.lights.iter().enumerate().map(|(k, l)| l.light(k, 0.0)).collect())
}

/// Follow Pine B's material wind about its pivot. The layout gives the placements at rest.
/// Unverified: this follows the main bend, not the small flutter of individual needles.
#[derive(Clone, Copy, Debug)]
struct PineSway {
    pivot: [f64; 3],
    height: f64,
}

impl PineSway {
    fn new(pine: &LookMesh) -> Self {
        Self { pivot: pine.at, height: 1074.87 * pine.scale[2] }
    }

    fn bend(self, p: [f64; 3], game: f32) -> [f64; 3] {
        let [x, y, z] = [0, 1, 2].map(|i| p[i] - self.pivot[i]);
        let phase = (self.pivot[1] * 0.25 + f64::from(game)) * std::f64::consts::FRAC_PI_2;
        let angle = (phase.sin() + 4.0) * 0.8 * 1.5_f64.to_radians() * (z / self.height).clamp(0.0, 1.0);
        // Rotate around (-1, 1, 0). Hanging ornaments stay upright.
        let (sin, cos) = angle.sin_cos();
        let k = sin * std::f64::consts::FRAC_1_SQRT_2;
        let shift = z * k + (x + y) * (cos - 1.0) * 0.5;
        [p[0] + shift, p[1] + shift, self.pivot[2] + z * cos - (x + y) * k]
    }
}

/// A shape can follow a whole component, a single bone or the two planks holding a swag.
#[derive(Clone, Copy, Debug)]
enum Part {
    Instance(usize),
    Skeletal(usize),
    Bone(usize, usize),
    Span(usize, usize, usize),
}

impl Part {
    /// Resolve the layout's component[:bone[:other_bone]] once when the scenery is ready.
    fn find(s: &SceneryState, name: &str) -> Option<Part> {
        let mut path = name.split(':');
        let component = path.next()?;
        if let Some(i) = s.instances.iter().position(|i| i.name == component) {
            return Some(Part::Instance(i));
        }
        let k = s.skeletal.iter().position(|k| k.name == component)?;
        let bone = |name: &str| s.skins[k].info.bones().iter().position(|b| b == name);
        match (path.next(), path.next()) {
            (None, _) => Some(Part::Skeletal(k)),
            (Some(b), None) => Some(Part::Bone(k, bone(b)?)),
            (Some(a), Some(b)) => Some(Part::Span(k, bone(a)?, bone(b)?)),
        }
    }

    /// Keep a span's two ends on their planks even when only one is pushed down. The greenery's
    /// drawing margin extends past the anchors. The sockets, bulbs and spill have no such margin.
    fn place(self, s: &SceneryState, p: &mut Placed) -> bool {
        let m = match self {
            Part::Instance(i) => {
                if !s.shown[i] {
                    return false;
                }
                mul(&inverse(&s.instance_rest_world(i)), &s.instance_world(i))
            }
            Part::Skeletal(k) | Part::Bone(k, _) | Part::Span(k, _, _) => {
                if !s.skeletal_shown[k] {
                    return false;
                }
                let local = inverse(&s.skeletal_rest_world(k));
                let bone = |b: usize| {
                    let inv = &s.skins[k].info.inv_ref[b];
                    let bind = [0, 1, 2, 3].map(|i| [0, 1, 2, 3].map(|j| inv[4 * i + j]));
                    mul(&mul(&local, &bind), &s.bone_world_at(k, b))
                };
                match self {
                    Part::Span(_, a, b) => {
                        let margin = f64::from(p.params[2][3]);
                        fit_span(p, &bone(a), &bone(b), margin);
                        return true;
                    }
                    Part::Bone(_, b) => bone(b),
                    _ => mul(&local, &s.skeletal_world(k)),
                }
            }
        };
        p.center = apply(&m, p.center, 1.0);
        p.u = apply(&m, p.u, 0.0);
        p.v = apply(&m, p.v, 0.0);
        true
    }
}

fn fit_span(p: &mut Placed, left: &[[f64; 4]; 4], right: &[[f64; 4]; 4], margin: f64) {
    let len = p.u.iter().map(|x| x * x).sum::<f64>().sqrt();
    let half = p.u.map(|x| x * (1.0 - margin / len));
    let a = apply(left, [0, 1, 2].map(|i| p.center[i] - half[i]), 1.0);
    let b = apply(right, [0, 1, 2].map(|i| p.center[i] + half[i]), 1.0);
    p.center = [0, 1, 2].map(|i| (a[i] + b[i]) * 0.5);
    let u = [0, 1, 2].map(|i| (b[i] - a[i]) * 0.5);
    let length = u.iter().map(|x| x * x).sum::<f64>().sqrt();
    p.u = u.map(|x| x * (1.0 + margin / length.max(0.001)));
}

/// A shape, whether it is drawn over the weather, and the part it rides (its name, then the part once the scenery
/// is read).
#[derive(Clone, Debug)]
struct Piece {
    placed: Placed,
    over: bool,
    ride: Option<String>,
    part: Option<Part>,
    sway: Option<PineSway>,
}

/// The point (`w` 1) or direction (`w` 0) `p` under the row-vector transform `m`.
fn apply(m: &[[f64; 4]; 4], p: [f64; 3], w: f64) -> [f64; 3] {
    [0, 1, 2].map(|j| p[0] * m[0][j] + p[1] * m[1][j] + p[2] * m[2][j] + w * m[3][j])
}

/// The decorations of the stage drawn: the look (compiled once a decorated stage is set), the stage's shapes, the
/// range of its statics that are its presents and pines, and the player's switch.
#[derive(Debug, Default)]
pub struct Decor {
    look: Option<Look>,
    pieces: Vec<Piece>,
    /// The rides' parts are found (in the first frame drawn with the stage's scenery).
    found: bool,
    /// The presents' and pines' places in the renderer's statics.
    pub(crate) statics: Range<usize>,
    /// The tree's lights' places in the renderer's radial lights and their colours.
    pub(crate) lights: Range<usize>,
    pub(crate) light_colors: Vec<[f32; 3]>,
    /// The player turned them off.
    pub(crate) off: bool,
    /// The shapes of one pass, kept between frames.
    scratch: Vec<Placed>,
}

impl Decor {
    /// The decorations of the stage `key` (None: a stage that has none, as a custom stage), its presents at
    /// `statics` of the renderer's statics, its tree's lights (`colors`) at `lights` of its radial lights; the look
    /// compiled when they draw and it is not yet.
    pub(crate) fn set(
        &mut self,
        gpu: &Gpu,
        assets: &crate::assets::Assets,
        key: Option<&str>,
        statics: Range<usize>,
        (lights, colors): (Range<usize>, Vec<[f32; 3]>),
    ) -> Result<()> {
        let layout = key.and_then(|k| layouts().get(k));
        self.pieces = layout.map_or_else(Vec::new, |l| {
            l.shapes
                .iter()
                .map(|s| {
                    let k = ENTRIES.iter().position(|e| e.0 == s.entry).expect("an entry of the look");
                    Piece {
                        placed: Placed { shape: k, center: s.center, u: s.u, v: s.v, params: s.params.clone() },
                        over: s.over || ENTRIES[k].2,
                        ride: s.ride.clone(),
                        part: None,
                        sway: s.pine.map(|i| PineSway::new(&l.pines[i])),
                    }
                })
                .collect()
        });
        self.statics = statics;
        self.lights = lights;
        self.light_colors = colors;
        self.found = false;
        if !self.pieces.is_empty() && self.look.is_none() {
            let mut look = Look::build(gpu, assets, look_file(), Some(("decor.hlsl", SHADER)), Path::new("decor"))?;
            look.under_fighters = true;
            look.reads_copy = ENTRIES.iter().map(|e| e.3).collect();
            self.look = Some(look);
        }
        Ok(())
    }

    /// The pieces of one pass (`over`: over the weather, else under it) into SceneColor, the look's clock at
    /// the given time (s), the rides where the stage scenery has their parts.
    pub(crate) fn draw(
        &mut self,
        fr: &Frame,
        (time, game): (f32, f32),
        over: bool,
        scenery: Option<&SceneryState>,
    ) -> Result<()> {
        let Some(look) = &mut self.look else { return Ok(()) };
        if self.off || self.pieces.is_empty() {
            return Ok(());
        }
        if let (false, Some(s)) = (self.found, scenery) {
            self.found = true;
            for p in &mut self.pieces {
                p.part = p.ride.as_deref().and_then(|n| Part::find(s, n));
                debug_assert!(p.ride.is_none() || p.part.is_some(), "decor: no part {:?}", p.ride);
            }
        }
        self.scratch.clear();
        for p in self.pieces.iter().filter(|p| p.over == over) {
            let mut placed = p.placed.clone();
            if p.ride.is_some() && !p.part.zip(scenery).is_some_and(|(part, s)| part.place(s, &mut placed)) {
                continue;
            }
            if let Some(pine) = p.sway {
                placed.center = pine.bend(placed.center, game);
            }
            self.scratch.push(placed);
        }
        look.time = time;
        look.draw_placed(fr, &self.scratch, false)
    }
}

/// Check the actual decoration passes at a replay's current pose. Return the largest vertical
/// displacement of a garland on this component, in cm.
#[cfg(test)]
pub(crate) fn check_trim(s: &SceneryState, key: &str, component: &str, visible: bool) -> f64 {
    let mut spans = BTreeMap::<&str, BTreeMap<&str, f64>>::new();
    for shape in &layouts()[key].shapes {
        let Some(name) = &shape.ride else { continue };
        if name.split(':').next() != Some(component) {
            continue;
        }
        let mut p = Placed { shape: 0, center: shape.center, u: shape.u, v: shape.v, params: shape.params.clone() };
        let part = Part::find(s, name).unwrap();
        assert_eq!(part.place(s, &mut p), visible, "{component}: {}", shape.entry);
        spans.entry(name).or_default().insert(&shape.entry, p.center[2] - shape.center[2]);
    }
    assert!(!spans.is_empty(), "no trim on {component}");
    let mut motion = 0.0_f64;
    for (name, shifts) in spans {
        let dz = shifts["Garland"];
        motion = motion.max(dz.abs());
        for entry in ["Lights", "LightsGlow", "LightsSpill"] {
            assert!((shifts[entry] - dz).abs() < 0.1, "{name}: {entry} separated from its garland");
        }
        if key == "m009" {
            assert!(shifts.contains_key("HolidayTrim"), "{name}: missing wreath");
        }
    }
    motion
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercise both passes against the imported component names, including the motion of the
    /// trapdoors and platforms that a recorded match may never trigger.
    #[test]
    fn decorations_follow_and_hide_with_their_supports() {
        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: nothing to check", dir.display());
            return;
        };
        for (key, layout) in layouts() {
            if !layout.shapes.iter().any(|x| x.ride.is_some()) {
                continue;
            }
            let mut s = crate::scenery::test_stage_state(&store, key);
            for shape in &layout.shapes {
                let Some(name) = &shape.ride else { continue };
                let part = Part::find(&s, name).unwrap_or_else(|| panic!("{key}: {name}"));
                let mut p =
                    Placed { shape: 0, center: shape.center, u: shape.u, v: shape.v, params: shape.params.clone() };
                let (instance, placed, mut world) = match part {
                    Part::Instance(i) => (true, i, s.instance_rest_world(i)),
                    Part::Skeletal(k) | Part::Bone(k, _) | Part::Span(k, _, _) => (false, k, s.skeletal_rest_world(k)),
                };
                world[3][2] -= 170.;
                if instance {
                    s.placed[placed] = Some(world);
                    s.shown[placed] = true;
                } else {
                    s.skeletal_placed[placed] = Some(world);
                    s.skeletal_shown[placed] = true;
                }
                assert!(part.place(&s, &mut p));
                assert!((p.center[2] - shape.center[2] + 170.).abs() < 0.1, "{key}: {name} {:?}", p.center);
                if instance {
                    s.shown[placed] = false;
                } else {
                    s.skeletal_shown[placed] = false;
                }
                assert!(!part.place(&s, &mut p), "{key}: {name}");
            }
        }
    }

    #[test]
    fn plank_motion_keeps_lights_and_greenery_together() {
        let left = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., -8., 1.]];
        let mut right = left;
        right[3][2] = 4.;
        for margin in [0., 58.] {
            let mut p =
                Placed { shape: 0, center: [0.; 3], u: [0., -200. - margin, 0.], v: [0., 0., 60.], params: Vec::new() };
            fit_span(&mut p, &left, &right, margin);
            assert_eq!(p.center[2], -2.);
            let length = p.u[1].hypot(p.u[2]);
            let dz = p.u[2] * (1. - margin / length);
            assert!((p.center[2] - dz + 8.).abs() < 1e-8);
            assert!((p.center[2] + dz - 4.).abs() < 1e-8);
        }
    }

    #[test]
    fn christmas_layouts_have_no_trees_or_tree_lights() {
        for (key, stage) in layouts() {
            assert!(stage.pines.is_empty() && stage.lights.is_empty(), "{key}");
            for shape in &stage.shapes {
                assert!(!matches!(shape.entry.as_str(), "Fir" | "Star") && !shape.entry.starts_with("Tree"), "{key}");
            }
        }
    }

    /// Every layout reads, names entries of the look and gives each shape at most the look's rows.
    #[test]
    fn layouts_read() {
        let l = layouts();
        assert_eq!(l.len(), 18);
        for (key, d) in l {
            for s in &d.shapes {
                assert!(ENTRIES.iter().any(|e| e.0 == s.entry), "{key}: {}", s.entry);
                assert!(s.pine.is_none_or(|i| i < d.pines.len()), "{key}: missing pine");
                assert!(s.params.len() <= 8, "{key}: {} rows", s.params.len());
            }
            assert!(d.presents.iter().all(|p| p.scale.iter().all(|&x| x > 0.0)), "{key}");
        }
    }
}
