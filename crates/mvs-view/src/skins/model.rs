//! A package model is a set of local asset names. Resolve those names once at preparation and
//! publish the ordinary fighter draw entry for the lifetime of this revision's bindings.

use super::{LookMeshes, Map, SubMesh};
use crate::mesh::MeshInfo;
use mvs_data::fighter::{
    BoneConstraint, BoneModify, Component, DefaultSkin, Paths, SkinLook, SkinLookAudio, SkinScale,
};
use mvs_data::{CharData, Value};
use mvs_store::{Cosmetics, Store};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod materials;
use materials::Parameters;
pub(super) use materials::parameters;
#[cfg(feature = "package-parity")]
mod project;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    default: String,
    meshes: Map<String>,
    clips: Map<String>,
    skins: Map<Costume>,
    #[serde(default)]
    actors: Map<Actor>,
    #[serde(default)]
    armor: Map<Armor>,
    #[serde(default)]
    virtual_bones: Map<Follow>,
    #[serde(default)]
    parameters: Map<Parameters>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Costume {
    body: Mesh,
    #[serde(default)]
    parts: Map<Mesh>,
    slug: Option<String>,
    preview_idle: Option<String>,
    homescreen_idle: Option<String>,
    intro: Option<String>,
    victory: Option<String>,
    defeat: Option<String>,
    scale: Option<Map<SkinScale>>,
    character_scale: Option<[f64; 3]>,
    lighting: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Mesh {
    mesh: String,
    materials: Materials,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Materials {
    red: Vec<String>,
    blue: Vec<String>,
    local: Vec<String>,
    menu: Vec<String>,
    skinned: Vec<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Actor {
    mesh: String,
    materials: Vec<String>,
    #[serde(default)]
    variants: Map<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Armor {
    Primary,
    Receive,
}

/// The sockets, physical bones and virtual endpoints are the simulation's checked declarations.
/// Only the view's changes to the transform at an existing endpoint belong here.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
enum Follow {
    #[serde(rename = "modify")]
    Modify(Box<BoneModify>),
    #[serde(rename = "constraint")]
    Constraint(BoneConstraint),
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct Draws {
    looks: Map<LookMeshes>,
    skin_slots: Map<Map<Materials>>,
    actors: Map<Actor>,
    parameters: Map<Parameters>,
}

fn name(s: &str) -> bool {
    (1..=256).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_graphic() || c == b' ')
}

fn asset(s: &str) -> bool {
    s.strip_prefix("$asset/").is_some_and(|s| {
        s.len() <= 128
            && s.split('/')
                .all(|t| !t.is_empty() && t.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
    })
}

fn names<T>(field: &str, m: &Map<T>, limit: usize) -> Result<(), String> {
    if m.len() > limit {
        return Err(format!("model.{field} exceeds {limit} entries"));
    }
    let mut keys = BTreeSet::new();
    for k in m.keys() {
        if !name(k) || !keys.insert(k.to_ascii_lowercase()) {
            return Err(format!("model.{field} invalid or ambiguous key {k}"));
        }
    }
    Ok(())
}

fn bounded(v: &[f64]) -> bool {
    v.iter().all(|x| x.abs() <= 65535.)
}

impl Follow {
    fn valid(&self) -> bool {
        let n = match self {
            Self::Modify(n) => n,
            Self::Constraint(c) => return name(&c.node) && name(&c.target),
        };
        let vector = |v: &[f64]| v.len() == 3 && bounded(v);
        name(&n.node)
            && n.alpha == 1.
            && vector(&n.translation)
            && vector(&n.rotation)
            && vector(&n.scale)
            && (n.translation_mode == "BMM_Ignore"
                || (n.translation_mode == "BMM_Additive" && n.translation_space == "BCS_BoneSpace"))
            && (n.rotation_mode == "BMM_Ignore"
                || (n.rotation_mode == "BMM_Replace" && n.rotation_space == "BCS_WorldSpace"))
            && (n.scale_mode == "BMM_Ignore"
                || (n.scale_mode == "BMM_Replace"
                    && matches!(n.scale_space.as_str(), "BCS_WorldSpace" | "BCS_ComponentSpace")))
    }
}

fn slots(paths: &[String], count: usize) -> bool {
    (1..=1024).contains(&count) && paths.len() == count && paths.iter().all(|s| asset(s))
}

/// Charge paths as the view will bind them. Two clip names using the same bytes
/// still build two sets of tracks.
fn budget<'a>(
    store: &Store,
    kind: &str,
    paths: impl IntoIterator<Item = &'a String>,
    mib: usize,
) -> Result<(), String> {
    let pack = store.kind(kind).map_err(|e| e.to_string())?;
    let mut left = mib << 20;
    for path in paths {
        let n = pack.byte_size(path).filter(|&n| n > 0).ok_or_else(|| format!("model missing {kind} {path}"))?;
        left = left.checked_sub(n).ok_or_else(|| format!("model {kind} references exceed {mib} MiB"))?;
    }
    Ok(())
}

impl Model {
    pub fn default_skin(&self) -> &str {
        &self.default
    }

    pub fn skins(&self) -> impl Iterator<Item = &str> {
        self.skins.keys().map(String::as_str)
    }

    pub fn lights(&self) -> impl Iterator<Item = &str> {
        self.skins.values().filter_map(|s| s.lighting.as_deref())
    }

    /// Validate structure at catalog time. The mesh headers and the simulation's names are checked
    /// when the package is prepared.
    pub fn validate(&self) -> Result<(), String> {
        names("meshes", &self.meshes, 512)?;
        names("clips", &self.clips, 4096)?;
        names("skins", &self.skins, 64)?;
        names("armor", &self.armor, 128)?;
        names("actors", &self.actors, 512)?;
        names("virtual_bones", &self.virtual_bones, 1024)?;
        names("parameters", &self.parameters, 512)?;
        for (path, params) in &self.parameters {
            params.validate(path)?;
        }
        if self.clips.is_empty() || !self.meshes.values().chain(self.clips.values()).all(|s| asset(s)) {
            return Err("model needs clips and local $asset/ references for meshes and clips".into());
        }
        let default = self.skins.get(&self.default).ok_or("model.default needs a declared skin")?;
        let mut slot_count = 0;
        let mut parts = Map::new();
        for (skin, s) in &self.skins {
            if skin.len() > 80
                || !skin.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                || (skin == "default" && skin != &self.default)
            {
                return Err(format!("model.skins invalid id {skin}"));
            }
            names(&format!("skins.{skin}.parts"), &s.parts, 64)?;
            for (tag, m) in std::iter::once(("", &s.body)).chain(s.parts.iter().map(|(k, m)| (k.as_str(), m))) {
                let a = &m.materials;
                let count = a.skinned.len();
                slot_count += 4 * count;
                if !self.meshes.contains_key(&m.mesh)
                    || ![&a.red, &a.blue, &a.local, &a.menu].into_iter().all(|p| slots(p, count))
                {
                    return Err(format!("model.skins.{skin} {tag} unknown mesh or inconsistent material sets"));
                }
                if !tag.is_empty()
                    && (super::MESH_ROLE_TAGS.contains(&tag)
                        || parts.insert(tag.to_ascii_lowercase(), tag).is_some_and(|prev| prev != tag)
                        || (!default.parts.contains_key(tag) && !matches!(self.armor.get(tag), Some(Armor::Primary))))
                {
                    return Err(format!("model.skins.{skin} {tag} expected a default part or a primary part"));
                }
            }
            if let Some(scales) = &s.scale {
                names("scale", scales, 64)?;
                if scales.values().any(|v| !bounded(&v.loc) || !bounded(&v.rot) || !bounded(&v.scale)) {
                    return Err(format!("model.skins.{skin} invalid scale transform"));
                }
            }
            if s.character_scale.is_some_and(|v| !bounded(&v))
                || s.lighting.as_deref().is_some_and(|v| !name(v))
                || s.slug.as_deref().is_some_and(|v| !name(v))
                || [&s.intro, &s.victory, &s.defeat, &s.preview_idle, &s.homescreen_idle]
                    .into_iter()
                    .flatten()
                    .any(|v| !name(v))
            {
                return Err(format!("model.skins.{skin} invalid scale, lighting, slug or montage"));
            }
        }
        for tag in self.armor.keys() {
            if !self.skins.values().any(|s| s.parts.contains_key(tag)) {
                return Err(format!("model.armor unknown part {tag}"));
            }
        }
        for (k, a) in &self.actors {
            let count = a.materials.len();
            if !self.meshes.contains_key(&a.mesh)
                || !slots(&a.materials, count)
                || a.variants
                    .iter()
                    .any(|(v, s)| !matches!(v.as_str(), "red" | "blue" | "local" | "menu") || !slots(s, count))
            {
                return Err(format!("model.actors.{k} invalid mesh or material variant"));
            }
            slot_count += (1 + a.variants.len()) * count;
        }
        if slot_count > 32768 {
            return Err("model exceeds 32768 material slot references".into());
        }
        for (k, b) in &self.virtual_bones {
            if !b.valid() {
                return Err(format!("model.virtual_bones.{k} invalid transform"));
            }
        }
        Ok(())
    }

    pub fn apply(&self, d: &mut CharData, assets: &mut Cosmetics, store: &Store) -> Result<(), String> {
        self.validate()?;
        // A montage names the draw directly, even if a held prop also uses it.
        let notes = d.fighter.montages.values().flat_map(|m| &m.notifies).chain(d.def.seq_notifies.values().flatten());
        for n in notes {
            if n.cls == "AnimNotify_SubMeshSpawn_C"
                && let Some(mesh) = n.p.get("Mesh").and_then(Value::as_str).filter(|s| !s.is_empty())
                && !self.actors.contains_key(mesh)
            {
                return Err(format!("model.actors missing montage mesh {mesh}"));
            }
        }
        let expand = |kind, v: &Map<String>| {
            v.iter()
                .map(|(k, p)| assets.expand(kind, p).map(|p| (k.clone(), p)).map_err(|e| e.to_string()))
                .collect::<Result<Map<String>, String>>()
        };
        let paths = Paths { meshes: expand("mesh", &self.meshes)?, clips: expand("animation", &self.clips)? };
        if !paths.meshes.values().all(|s| Cosmetics::draws_path(&d.key, s).is_some()) {
            return Err("model must use the fighter's own asset namespace".into());
        }
        if let Some(clip) = d.boxes.anims.keys().find(|k| !paths.clips.contains_key(*k)) {
            return Err(format!("model.clips missing simulation clip {clip}"));
        }
        budget(store, "mesh", paths.meshes.values(), 256)?;
        budget(store, "animation", paths.clips.values(), 384)?;
        let mut skel = d.fighter.skeleton.clone();
        for (k, edit) in &self.virtual_bones {
            let b = skel
                .virtual_bones
                .as_mut()
                .and_then(|m| m.get_mut(k))
                .ok_or_else(|| format!("model.virtual_bones unknown bone {k}"))?;
            match edit {
                Follow::Modify(m) => b.modify = Some(vec![(**m).clone()]),
                Follow::Constraint(c) => {
                    if !skel.mirror.contains_key(&c.target)
                        && !skel.flip.as_ref().is_some_and(|m| m.contains_key(&c.target))
                    {
                        return Err(format!("model.virtual_bones.{k} unknown constraint target {}", c.target));
                    }
                    b.constraint = Some(c.clone());
                }
            }
        }
        let mut skins = Map::new();
        let mut components = Map::new();
        let mut draws = Draws::default();
        let mut materials = BTreeSet::new();
        let mut resolve = |paths: &mut [String]| -> Result<(), String> {
            for s in paths {
                *s = assets.expand("material", s).map_err(|e| e.to_string())?;
                materials.insert(s.clone());
            }
            Ok(())
        };
        let mesh = |key: &str, slots: usize, skeletal: bool| -> Result<String, String> {
            let path = &paths.meshes[key];
            let info = MeshInfo::shared(store, path).map_err(|e| e.to_string())?;
            if info.slots.len() != slots || (skeletal && info.bones().is_empty()) {
                return Err(format!("model.meshes.{key} incompatible mesh or slot count"));
            }
            Ok(path.clone())
        };
        for (id, s) in &self.skins {
            let body = &s.body;
            let mesh_path = mesh(&body.mesh, body.materials.local.len(), true)?;
            let mut sub_meshes = Vec::new();
            let mut sets = Map::new();
            sets.insert(String::new(), body.materials.clone());
            for (key, m) in &s.parts {
                let path = mesh(&m.mesh, m.materials.local.len(), true)?;
                let mut tags = vec![key.clone()];
                match self.armor.get(key) {
                    Some(Armor::Primary) => tags.push("PrimaryMesh".into()),
                    Some(Armor::Receive) => tags.push("RecieveArmor".into()),
                    None => {}
                }
                let tag_values = Value::Arr(tags.iter().cloned().map(Value::Str).collect());
                components.insert(
                    format!("@draw.{key}"),
                    Component {
                        ty: "SkeletalMeshComponent".into(),
                        socket: None,
                        p: Value::Obj([("ComponentTags".into(), tag_values)].into()),
                    },
                );
                sub_meshes.push(SubMesh { key: key.clone(), mesh: m.mesh.clone(), path: Some(path), tags });
                sets.insert(key.clone(), m.materials.clone());
            }
            for m in sets.values_mut() {
                for list in [&mut m.red, &mut m.blue, &mut m.local, &mut m.menu] {
                    resolve(list)?;
                }
            }
            draws.skin_slots.insert(id.clone(), sets);
            draws
                .looks
                .insert(id.clone(), LookMeshes { mesh: body.mesh.clone(), mesh_path, sub_meshes, prop_meshes: None });
            for name in [&s.intro, &s.victory, &s.defeat, &s.preview_idle, &s.homescreen_idle].into_iter().flatten() {
                if !d.fighter.montages.contains_key(name) {
                    return Err(format!("model.skins.{id} unknown montage {name}"));
                }
            }
            skins.insert(id.clone(), s.look(id));
        }
        for (id, a) in &self.actors {
            let mut a = a.clone();
            a.mesh = mesh(&a.mesh, a.materials.len(), false)?;
            resolve(&mut a.materials)?;
            for list in a.variants.values_mut() {
                resolve(list)?;
            }
            draws.actors.insert(id.clone(), a);
        }
        draws.parameters = materials::bind(&self.parameters, &materials, store, assets)?;
        assets.set_draws(store, &draws).map_err(|e| e.to_string())?;
        let base = &draws.looks[&self.default];
        let f = &mut d.fighter;
        f.skin = DefaultSkin {
            name: self.default.clone(),
            mesh: base.mesh.clone(),
            sub_meshes: base.sub_meshes.clone(),
            prop_meshes: None,
            intro_montage: f.skin.intro_montage.clone(),
        };
        f.components.pawn.extend(components);
        f.skeleton = skel;
        f.skins = Some(skins);
        f.paths = paths;
        Ok(())
    }
}

impl Costume {
    fn look(&self, id: &str) -> SkinLook {
        SkinLook {
            name: id.into(),
            slug: self.slug.clone().unwrap_or_else(|| id.into()),
            intro_montage: self.intro.clone(),
            victory_montage: self.victory.clone(),
            defeat_montage: self.defeat.clone(),
            montages: None,
            preview_idle: self.preview_idle.clone(),
            homescreen_idle: self.homescreen_idle.clone(),
            scale: self.scale.clone(),
            character_scale: self.character_scale,
            lighting: self.lighting.clone(),
            audio: SkinLookAudio { audio_name: String::new(), vo_table: String::new(), override_events: vec![] },
        }
    }
}
