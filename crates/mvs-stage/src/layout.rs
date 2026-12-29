//! The layout file: a custom stage as a base stage of the build with pieces hidden, moved and added, and the
//! play shapes (floor, platforms, solids, blast box, starts, camera, waypoints, item area) of its own. Names and
//! numbers only: places in UE units (cm, X depth, Y across, Z up), rotations in degrees (pitch, yaw, roll).

use mvs_data::fighter::Map;
use mvs_data::stage::{
    BlastBox, BlastBoxCorners, NumOrBool, PlatformDrift, PlatformMoving, PlatformRise, StageCenter, StageSea,
    StageSolidData, StageStart, StageWinter, Waypoint,
};
use serde::{Deserialize, Serialize};

use crate::LayoutError;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Layout {
    /// A replay can use a previous approved copy while the menus retain the active selection.
    /// Files cannot supply this reference. A pinned package stores its original, unpinned layout.
    #[serde(skip)]
    pub replay: Option<std::sync::Arc<crate::package::Package>>,
    /// The map's own key: its sim name is `Custom_<key>`.
    pub key: String,
    /// The base stage's key. On a blank stage the package loader supplies [`crate::BLANK_BASE`].
    pub base: String,
    /// Start with an empty scene. Only explicitly placed pieces and the stage's own scene draw.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blank: bool,
    /// The map is a variant of its base: a layout on the base's own card of the stage select, named after it. None: a
    /// map of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
    /// The base scenery's blocks (its own animated parts) kept on, by their entry key; the others are stripped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<String>,
    /// The base scenery's instances not drawn, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hide: Vec<String>,
    /// The pieces added, or moved in place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pieces: Vec<Piece>,
    pub floor: FloorSpec,
    /// The Expert bot's reference box, read only when present.
    // Unverified: nothing reads it yet (the Expert bot's own box of the stage is a later step).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_ground: Option<BoxSpec>,
    /// The solids, in the stage data's own shape.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub solids: Vec<StageSolidData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<PlatformSpec>,
    /// The blast boxes by component name; `CollisionComp` is the one the match plays by.
    pub blast: Map<BlastBox>,
    pub blast_box_corners: BlastBoxCorners,
    /// The PlayerStarts and the respawn starts (`Player<n>` / `Respawn<n>` with the team styles' tags).
    pub spawns: Vec<StageStart>,
    pub respawns: Vec<StageStart>,
    /// The camera's numbers, its centre and the stage centre: the base's where absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Map<NumOrBool>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_center: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<StageCenter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waypoints: Vec<Waypoint>,
    /// The item spawn areas (MapRandomActorSpawnArea); the first is the one the match spawns in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ItemArea>,
    /// The map's sea, always there (the stage data's `sea`); none when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water: Option<StageSea>,
    /// The map's own time of day and sky where the player's pick of each is Default: a pick's id
    /// (`mvs_protocol::weather::TimePick::id`, `day`; `SkyPick::id`, `snow`); none, the stage as built (clear).
    /// The picture only, never the match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky: Option<String>,
    /// (the port's own) Shapes of the port's own drawn in the map's scene (`mvs-render` `stage_look.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub looks: Vec<LookShape>,
    /// (the port's own) Point lights added to the base's: the warm light round the map's shapes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lights: Vec<OwnLight>,
    /// (the port's own) Snow lies on the scene's tops.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub snowy: bool,
    /// (the port's own) The map's winter hazards (the stage data's `winter`); none when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub winter: Option<StageWinter>,
}

/// What a map that is a variant of its base is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    /// The base, wider.
    Large,
}

/// The entries a layout's shape may draw with: the pixel shaders of the render's stage look (`look/xmas.hlsl`).
/// String lights swagged under a ledge's front edge (the shape's top edge, its width the run), a pine's baubles and
/// tiny lights where the scene within the shape is its foliage, and a star.
pub const LOOK_ENTRIES: [&str; 3] = ["StringLights", "TreeDecor", "Star"];

/// A shape of the port's own in the map's scene: a rectangle in the world shaded by the entry `entry` of
/// [`LOOK_ENTRIES`], hidden where the scene stands in front of it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LookShape {
    pub entry: String,
    /// Its centre (cm).
    pub center: [f64; 3],
    /// Its half axes (cm): +u its right edge, +v its top edge.
    pub u: [f64; 3],
    pub v: [f64; 3],
    /// Its own rows of the look's parameters, from the first (at most 8): the string lights' span, sag, bulb radius
    /// and seed; a pine's base (x, y, z) and height, then its canopy's radius at its bottom and that bottom over the
    /// base. The look's own where none is given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<[f64; 4]>,
}

/// A point light of the map's own.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnLight {
    pub at: [f64; 3],
    /// Linear colour times intensity.
    pub color: [f64; 3],
    /// Its reach (cm): it fades to nothing there.
    pub radius: f64,
}

/// A piece: a copy of an instance of a stage's scenery (`stage`, the base when absent), the base's own instance
/// moved in place (the base's, with no `name` or its own name; a skeletal mesh or an emitter too), or a mesh of the
/// store with its materials (`mesh`, no `instance` or `stage`, a `name` of its own, movable).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Piece {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    /// The source instance's name in its stage's scenery; empty for a mesh piece.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instance: String,
    /// The mesh it draws, in place of an instance's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<PieceMesh>,
    /// The new instance's name (a platform's piece is named `<platform name>.StaticMesh` whatever this says).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub loc: [f64; 3],
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rot: [f64; 3],
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale: [f64; 3],
    pub light: Light,
    /// Moved by the base's `floating` block (Sky Arena's level Blueprint), when it is kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub floating: bool,
    /// The platform (its name) this piece draws: it moves with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
}

/// A mesh piece's mesh: the store's mesh by its object path, and its slots' materials by object path, in slot order.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PieceMesh {
    pub path: String,
    pub materials: Vec<String>,
}

fn one() -> [f64; 3] {
    [1.0; 3]
}

// (a field at its default is not written: a file saved by the editor holds what its author gave)
fn is_zero(v: &[f64; 3]) -> bool {
    *v == [0.0; 3]
}

fn is_one(v: &[f64; 3]) -> bool {
    *v == one()
}

/// How a piece is lit: with its own baked lightmap (a base piece only: the lightmap rect travels with it), or as a
/// movable piece lit by the base's lights and volumetric lightmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Light {
    Baked,
    Movable,
}

/// A box in UE units: given by hand (`center`, `halfExtent`), or tied to a piece (`piece`): the piece's mesh bounds
/// where it stands, cut to its top `thickness` when given.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoxSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub half_extent: Option<[f64; 3]>,
}

/// The floor: a box, or `parked` (no main floor: a tiny one out of reach, which the code that reads the ground
/// finds).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FloorSpec {
    #[serde(default)]
    pub parked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub half_extent: Option<[f64; 3]>,
}

impl FloorSpec {
    /// Its box, None when parked.
    pub fn box_spec(&self) -> Option<BoxSpec> {
        (!self.parked).then(|| BoxSpec {
            piece: self.piece.clone(),
            thickness: self.thickness,
            center: self.center,
            half_extent: self.half_extent,
        })
    }
}

/// A pass-through platform: its box and its moves (the build's BasePlatformBP list, looped).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlatformSpec {
    pub name: String,
    #[serde(rename = "box")]
    pub bx: BoxSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving: Option<PlatformMoving>,
    /// The port's own: the platform rises and, past its top, starts again at its bottom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rise: Option<PlatformRise>,
    /// The port's own: the platform floats on the stage's sea and drifts to and fro.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift: Option<PlatformDrift>,
}

/// An item spawn area: its box (origin and half extent) and the big objects' Y offsets from its origin.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemArea {
    pub origin: [f64; 3],
    pub extent: [f64; 3],
    #[serde(default = "zero_x")]
    pub big_object_x: Vec<f64>,
}

fn zero_x() -> Vec<f64> {
    vec![0.0]
}

impl Layout {
    /// A layout from its JSON text. Keep the written order of the shipped maps' camera
    /// and blast-box tables. Going through a JSON value first would sort their keys.
    pub fn read(json: &str) -> Result<Layout, LayoutError> {
        match serde_json::from_str(json) {
            Ok(layout) => Ok(layout),
            Err(error) => {
                if let Ok(value @ serde_json::Value::Object(_)) = serde_json::from_str(json)
                    && value.get("base").is_none()
                    && value.get("blank").and_then(serde_json::Value::as_bool) == Some(true)
                {
                    return Self::from_value(value).map_err(|e| LayoutError::Json(e.to_string()));
                }
                Err(LayoutError::Json(error.to_string()))
            }
        }
    }

    /// The package source, after expanding includes and assigning the package's key.
    pub(crate) fn from_value(mut value: serde_json::Value) -> Result<Self, serde_json::Error> {
        if let Some(fields) = value.as_object_mut()
            && fields.get("blank").and_then(serde_json::Value::as_bool) == Some(true)
        {
            fields.entry("base").or_insert_with(|| serde_json::Value::from(crate::BLANK_BASE));
        }
        serde_json::from_value(value)
    }

    /// The sim's name of the map: `Custom_<key>`.
    pub fn stage_name(&self) -> String {
        format!("{}{}", crate::CUSTOM_PREFIX, self.key)
    }

    /// A piece's name in the composed scenery: its platform's instance name, its own name, or (moved in place) its
    /// source's.
    pub fn piece_name(&self, p: &Piece) -> String {
        match (&p.platform, &p.name) {
            (Some(pl), _) => format!("{pl}.StaticMesh"),
            (None, Some(n)) => n.clone(),
            (None, None) => p.instance.clone(),
        }
    }

    /// Whether the piece is the base's own instance moved in place (no other name, not a platform's).
    pub fn moved_in_place(&self, p: &Piece) -> bool {
        !self.blank
            && p.mesh.is_none()
            && p.stage.as_deref().is_none_or(|s| s == self.base)
            && p.platform.is_none()
            && p.name.as_deref().is_none_or(|n| n == p.instance)
    }

    /// The piece's source stage key.
    pub fn piece_stage<'a>(&'a self, p: &'a Piece) -> &'a str {
        p.stage.as_deref().unwrap_or(&self.base)
    }

    /// A platform's index in the composed stage data, by its name.
    pub fn platform_index(&self, name: &str) -> Option<u32> {
        self.platforms.iter().position(|p| p.name == name).and_then(|i| u32::try_from(i).ok())
    }
}
