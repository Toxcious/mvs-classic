//! (the port's own) Christmas decorations on the beta's stages: piles of the beta's Gizmo presents on the back of the
//! main floor, some of them red, with soft shadows under them, and garland with bows and string lights along the
//! platforms' front edges (`look/decor.hlsl`); on the Court and Trophy's Edge (its standard layout) a Christmas tree
//! too: four of the Court's own pines in one, their green deepened, with baubles, bulbs, a star, a skirt and a few warm
//! lights on the branches. Approved in the Christmas map previews (2026-12-02); each layout's
//! places are `decor/layouts.json` (world cm, by stage key). Only this game draws them: the player's switch
//! (`Renderer::set_decorations`) turns them off, and a match plays the same with or without them.
//!
//! The presents and the tree's pines are stage statics, drawn after the fighters and only where no fighter is, so a
//! fighter is never behind them (`draw::Layer`). The presents take the stage meshes' lights (its lighting channel);
//! the pines the fighters' too, as they stand in the play area. The shapes are a look drawn twice a frame, over no
//! fighter either. Before the fog (so the stage's haze takes them) the shadows, the recolour, the garland and the
//! strings' sockets and the tree's tint, baubles and skirt, lit by the scene round them, so a time of day darkens or
//! warms them as it does the stage and snow settles on the presents; over the weather the bulbs' glass, their glow and
//! their light on the stone, and the tree's bulbs and star, which shine at night. The tree's lights join the stage's
//! radial lights, dark while the switch is off.
//!
//! A shape may ride a part of the stage that moves or breaks (`ride`: a scenery instance or skeletal mesh by name;
//! Trophy's Edge's two platforms, the Cromulons' speakers): it moves as the part moves from where the level places
//! it, and is not drawn while the part is hidden. A speaker's damage meshes (a block's own, drawn in its place) bend
//! its top, so its garland goes with its first damage. The presents stand on parts that stay.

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

/// The look's entries in its file's order: each one's blend and whether it is drawn over the weather.
const ENTRIES: [(&str, Blend, bool); 12] = [
    ("Blob", Blend::Alpha, false),
    ("BoxShadow", Blend::Alpha, false),
    ("RecolorBox", Blend::Alpha, false),
    ("Garland", Blend::Alpha, false),
    ("Lights", Blend::Alpha, false),
    ("LightsSpill", Blend::Add, true),
    ("LightsGlow", Blend::Alpha, true),
    ("TreeTint", Blend::Alpha, false),
    ("TreeBase", Blend::Alpha, false),
    ("TreeBauble", Blend::Alpha, false),
    ("TreeBulb", Blend::Add, true),
    ("Star", Blend::Alpha, true),
];

/// A layout's decorations.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutData {
    presents: Vec<PresentData>,
    shapes: Vec<ShapeData>,
    /// The tree's meshes.
    #[serde(default)]
    meshes: Vec<LookMesh>,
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
    #[serde(default)]
    ride: Option<String>,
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
        .map(|&(entry, blend, _)| Shape {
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

/// The presents and the tree's meshes of the stage `key` as stage statics (none for a stage without decorations).
pub(crate) fn statics(key: &str) -> Vec<StaticMesh> {
    let Some(l) = layouts().get(key) else { return Vec::new() };
    let present = |p: &PresentData| LookMesh {
        mesh: PRESENT.into(),
        materials: vec![PRESENT_MATERIAL.into()],
        at: p.at,
        rotation: [0.0, p.yaw, 0.0],
        scale: p.scale,
    };
    let presents = l.presents.iter().map(|p| static_of(&present(p), STAGE_CHANNEL));
    presents.chain(l.meshes.iter().map(|m| static_of(m, STAGE_CHANNEL | FIGHTER_CHANNEL))).collect()
}

/// The stage meshes' lighting channel (channel 1: the stage's key light and its lights), the presents' too.
const STAGE_CHANNEL: u8 = 0b010;
/// The fighters' lighting channel (channel 0): the tree, which stands in the play area like a fighter, takes the
/// lights that light the fighters as well as the stage's.
const FIGHTER_CHANNEL: u8 = 0b001;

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

/// A part of the stage's scenery a shape rides.
#[derive(Clone, Copy, Debug)]
enum Part {
    Instance(usize),
    Skeletal(usize),
}

impl Part {
    /// The part named `name` in the scenery.
    fn find(s: &SceneryState, name: &str) -> Option<Part> {
        s.instances
            .iter()
            .position(|i| i.name == name)
            .map(Part::Instance)
            .or_else(|| s.skeletal.iter().position(|k| k.name == name).map(Part::Skeletal))
    }

    /// How the part has moved from where the level places it (UE, row-vector), None while it is hidden.
    fn moved(self, s: &SceneryState) -> Option<[[f64; 4]; 4]> {
        let (shown, now, rest) = match self {
            Part::Instance(i) => (s.shown[i], s.instance_world(i), s.instance_rest_world(i)),
            Part::Skeletal(k) => (s.skeletal_shown[k], s.skeletal_world(k), s.skeletal_rest_world(k)),
        };
        shown.then(|| mul(&inverse(&rest), &now))
    }
}

/// A shape, whether it is drawn over the weather, and the part it rides (its name, then the part once the scenery
/// is read).
#[derive(Clone, Debug)]
struct Piece {
    placed: Placed,
    over: bool,
    ride: Option<String>,
    part: Option<Part>,
}

/// The point (`w` 1) or direction (`w` 0) `p` under the row-vector transform `m`.
fn apply(m: &[[f64; 4]; 4], p: [f64; 3], w: f64) -> [f64; 3] {
    [0, 1, 2].map(|j| p[0] * m[0][j] + p[1] * m[1][j] + p[2] * m[2][j] + w * m[3][j])
}

/// The decorations of the stage drawn: the look (compiled once a decorated stage is set), the stage's shapes, the
/// range of its statics that are its presents, and the player's switch.
#[derive(Debug, Default)]
pub struct Decor {
    look: Option<Look>,
    pieces: Vec<Piece>,
    /// The rides' parts are found (in the first frame drawn with the stage's scenery).
    found: bool,
    /// The presents' and the tree's places in the renderer's statics.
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
    /// The decorations of the stage `key` (None: a stage that has none, as a custom stage), its presents and tree at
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
                        over: ENTRIES[k].2,
                        ride: s.ride.clone(),
                        part: None,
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
            self.look = Some(look);
        }
        Ok(())
    }

    /// The pieces of one pass (`over`: over the weather, else under it) into SceneColor, the clock at `time` (s),
    /// the rides where the stage's `scenery` has their parts.
    pub(crate) fn draw(&mut self, fr: &Frame, time: f32, over: bool, scenery: Option<&SceneryState>) -> Result<()> {
        let Some(look) = &mut self.look else { return Ok(()) };
        if self.off || self.pieces.is_empty() {
            return Ok(());
        }
        if let (false, Some(s)) = (self.found, scenery) {
            self.found = true;
            for p in &mut self.pieces {
                p.part = p.ride.as_deref().and_then(|n| Part::find(s, n));
                // (a ride the scenery lacks leaves its shape where it is placed)
                debug_assert!(p.ride.is_none() || p.part.is_some(), "decor: no part {:?}", p.ride);
            }
        }
        self.scratch.clear();
        for p in self.pieces.iter().filter(|p| p.over == over) {
            let mut placed = p.placed.clone();
            if let (Some(part), Some(s)) = (p.part, scenery) {
                let Some(m) = part.moved(s) else { continue };
                placed.center = apply(&m, placed.center, 1.0);
                placed.u = apply(&m, placed.u, 0.0);
                placed.v = apply(&m, placed.v, 0.0);
            }
            self.scratch.push(placed);
        }
        look.time = time;
        look.draw_placed(fr, &self.scratch, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every layout reads, names entries of the look and gives each shape at most the look's rows.
    #[test]
    fn layouts_read() {
        let l = layouts();
        assert_eq!(l.len(), 18);
        for (key, d) in l {
            for s in &d.shapes {
                assert!(ENTRIES.iter().any(|e| e.0 == s.entry), "{key}: {}", s.entry);
                assert!(s.params.len() <= 8, "{key}: {} rows", s.params.len());
            }
            assert!(d.presents.iter().all(|p| p.scale.iter().all(|&x| x > 0.0)), "{key}");
        }
    }
}
