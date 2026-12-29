//! A custom stage's layout (`mvs-stage`) applied to its base stage's scenery entry, before the statics are made:
//! the hidden instances, skeletal meshes and emitters gone, the blocks not kept stripped, the pieces moved or
//! added (a borrowed piece with its source stage's mesh and materials, a mesh piece with the store's mesh and the
//! materials it names), and the mesh bounds the layout's boxes tied to a piece are made from.

use mvs_material::jsonbin::JsonBin;
use mvs_stage::{Layout, LayoutError, Light, MeshBounds, Piece, PieceMesh};
use serde::Deserialize;
use serde_json::Value;

use super::blocks::GENERIC_KEYS;
use super::{Instance, Scenery, SceneryHeader};
use crate::Result;
use crate::stage::bad;
use crate::stagedraw::StageDraw;

/// The scenery entry of the stage `key`, parsed.
fn read_scenery(store: &mvs_store::Store, key: &str) -> Result<Scenery> {
    let entry = StageDraw::load(store, key)?.scenery.entry;
    let bytes = store.kind("scenery")?.bytes(&entry)?;
    Ok(JsonBin::split(b"MVSC", &bytes, &entry)?.parse::<SceneryHeader>(&entry)?.scenery)
}

/// [`apply`] with the borrowed pieces' stages and the movable pieces' materials read from `store`.
pub(super) fn apply_from_store(s: &mut Scenery, layout: &Layout, store: &mvs_store::Store) -> Result<()> {
    let mut read = |key: &str| read_scenery(store, key).map_err(|e| LayoutError::Invalid(e.to_string()));
    let mut pack = None;
    let mut movable = |path: &str| {
        let invalid = |why: String| LayoutError::Invalid(format!("material {path}: {why}"));
        if pack.is_none() {
            pack = Some(store.kind("material").map_err(|e| invalid(e.to_string()))?);
        }
        match mvs_material::read_entry(pack.as_ref().expect("opened above"), path) {
            Ok(mvs_material::Entry::Material(m)) => Ok(movable_draws(&m)),
            Ok(_) => Err(invalid("not a material".to_owned())),
            Err(e) => Err(invalid(e.to_string())),
        }
    };
    apply(s, layout, &mut read, &mut movable).map_err(|e| bad(&format!("layout {}", layout.key), e.to_string()))
}

/// Whether a piece made movable draws with the material `m`: a translucent one draws in the translucent pass, an
/// opaque or masked one needs the movable base pass ([`has_movable_base_pass`]).
fn movable_draws(m: &mvs_material::Material) -> bool {
    !matches!(m.state.blend.as_str(), "BLEND_Opaque" | "BLEND_Masked") || has_movable_base_pass(m)
}

/// The layout over the base's scenery `s`: hides, blocks and pieces. A piece comes from the instance of its stage's
/// entry as the file has it (a hidden base instance may be copied); `source` reads another stage's entry;
/// `movable` says whether a material (its object path) draws on a movable piece: a movable piece with one that
/// does not is refused.
pub(super) fn apply(
    s: &mut Scenery,
    layout: &Layout,
    source: &mut dyn FnMut(&str) -> std::result::Result<Scenery, LayoutError>,
    movable: &mut dyn FnMut(&str) -> std::result::Result<bool, LayoutError>,
) -> std::result::Result<(), LayoutError> {
    let mut check_movable = |i: &Instance, p: &Piece| -> std::result::Result<(), LayoutError> {
        if p.light != Light::Movable {
            return Ok(());
        }
        for m in i.materials.iter().flatten() {
            let path = m.split_once('?').map_or(m.as_str(), |x| x.0);
            if !movable(path)? {
                return Err(LayoutError::NoMovablePass { piece: layout.piece_name(p), material: path.to_owned() });
            }
        }
        Ok(())
    };
    let invalid = |why: String| Err(LayoutError::Invalid(why));
    mvs_stage::check(layout)?;
    if layout.blank {
        *s = Scenery::default();
    }
    for h in &layout.hide {
        let known = s.instances.iter().any(|i| &i.name == h)
            || s.skeletal.iter().any(|k| &k.name == h)
            || s.emitters.iter().any(|e| &e.name == h);
        if !known {
            return invalid(format!("hide {h}: no instance, skeletal mesh or emitter of that name"));
        }
    }
    for b in &layout.blocks {
        if GENERIC_KEYS.contains(&b.as_str()) || !s.rest.contains_key(b) {
            return invalid(format!("block {b}: the base's scenery has no such block"));
        }
    }
    s.rest.retain(|k, _| GENERIC_KEYS.contains(&k.as_str()) || layout.blocks.contains(k));
    // A kept block finds its instances by name (or by the actor's name): none of them hidden.
    for (key, data) in s.rest.iter().filter(|(k, _)| !GENERIC_KEYS.contains(&k.as_str())) {
        let mut named = None;
        strings(data, &mut |t| {
            if named.is_none() {
                named = layout.hide.iter().find(|h| *h == t || h.split('.').next() == Some(t)).cloned();
            }
        });
        if let Some(instance) = named {
            return Err(LayoutError::HiddenInBlock { instance, block: key.clone() });
        }
    }
    let hidden = |n: &str| layout.hide.iter().any(|h| h == n);
    for i in s.instances.iter().filter(|i| !hidden(&i.name)) {
        if let Some(parent) = i.attach.as_ref().and_then(|a| a.get(0)).and_then(Value::as_str)
            && hidden(parent)
        {
            return invalid(format!("hide {parent}: the instance {} is attached to it", i.name));
        }
    }
    // (the base's instances as the file has them: the pieces' sources)
    let original = s.instances.clone();
    let receivers: Vec<u32> = std::mem::take(&mut s.decal_receivers);
    let mut kept = Vec::with_capacity(s.instances.len());
    for (k, i) in std::mem::take(&mut s.instances).into_iter().enumerate() {
        if hidden(&i.name) {
            continue;
        }
        if receivers.contains(&(k as u32)) {
            s.decal_receivers.push(kept.len() as u32);
        }
        kept.push(i);
    }
    s.instances = kept;
    s.skeletal.retain(|k| !hidden(&k.name));
    s.emitters.retain(|e| !hidden(&e.name));

    let mut borrowed: Vec<(String, Scenery)> = Vec::new();
    for p in &layout.pieces {
        let stage = layout.piece_stage(p);
        let name = layout.piece_name(p);
        if let Some(m) = &p.mesh {
            let mut i = mesh_instance(s, layout, p, m, name);
            place(&mut i, p);
            check_movable(&i, p)?;
            s.instances.push(i);
            continue;
        }
        if layout.moved_in_place(p) {
            let Some(i) = s.instances.iter_mut().find(|i| i.name == p.instance) else {
                if move_effect(s, p) {
                    continue;
                }
                return invalid(format!("the piece {name} moves {}, which the scenery has not (or hides)", p.instance));
            };
            place(i, p);
            check_movable(i, p)?;
            continue;
        }
        let src = if !layout.blank && stage == layout.base {
            original.iter().find(|i| i.name == p.instance).cloned()
        } else {
            if !borrowed.iter().any(|(k, _)| k == stage) {
                let sc = source(stage)?;
                borrowed.push((stage.to_owned(), sc));
            }
            let sc = &borrowed.iter().find(|(k, _)| k == stage).expect("read above").1;
            let found = sc.instances.iter().find(|i| i.name == p.instance).cloned();
            if let Some(i) = &found {
                // (the source's mesh key, renamed where the base has the key for another mesh)
                let path = &sc.meshes.get(&i.mesh).ok_or_else(|| missing_mesh(stage, &i.mesh))?.path;
                let key = match s.meshes.get(&i.mesh) {
                    Some(m) if &m.path != path => format!("{stage}:{}", i.mesh),
                    _ => i.mesh.clone(),
                };
                s.meshes.entry(key.clone()).or_insert_with(|| super::SceneryMesh { path: path.clone() });
                let mut i = i.clone();
                i.mesh = key;
                Some(i)
            } else {
                None
            }
        };
        let Some(mut i) = src else {
            return invalid(format!("the piece {name}: no instance {} in the stage {stage}", p.instance));
        };
        if i.attach.is_some() {
            return invalid(format!("the piece {name}: {} is attached to a skeletal mesh", p.instance));
        }
        let receiver = stage == layout.base
            && original.iter().position(|o| o.name == p.instance).is_some_and(|k| receivers.contains(&(k as u32)));
        i.name = name;
        i.hidden = false;
        i.platform = p.platform.as_deref().and_then(|n| layout.platform_index(n));
        // (a copy is no stage part's: only the component's shadow flag of its own fields)
        i.fields.retain(|k, _| k == "castShadow");
        place(&mut i, p);
        check_movable(&i, p)?;
        if receiver {
            s.decal_receivers.push(s.instances.len() as u32);
        }
        s.instances.push(i);
    }
    if !receivers.is_empty() && s.decal_receivers.is_empty() {
        // (an empty list with decals would make every instance a receiver: scenery's rule)
        return invalid("every decal receiver hidden: hide the decals' instances' stage parts too".to_owned());
    }
    Ok(())
}

/// A mesh piece's instance, its mesh keyed by its path in the scenery's meshes: a movable component (each slot's
/// material drawn `locallm`, no lightmap) on the main lighting channel, placed by [`place`].
fn mesh_instance(s: &mut Scenery, layout: &Layout, p: &Piece, m: &PieceMesh, name: String) -> Instance {
    let key = format!("mesh:{}", m.path);
    s.meshes.entry(key.clone()).or_insert_with(|| super::SceneryMesh { path: m.path.clone() });
    Instance {
        name,
        mesh: key,
        loc: p.loc,
        rot: p.rot,
        scale: p.scale,
        materials: m.materials.iter().map(|x| Some(format!("{x}?ctx=locallm"))).collect(),
        lm: None,
        channels: [true, false, false],
        hidden: false,
        attach: None,
        platform: p.platform.as_deref().and_then(|n| layout.platform_index(n)),
        sort: None,
        wpo: None,
        fields: serde_json::Map::new(),
    }
}

fn missing_mesh(stage: &str, mesh: &str) -> LayoutError {
    LayoutError::Invalid(format!("the stage {stage}'s scenery has no mesh {mesh}"))
}

/// The base's own skeletal mesh or emitter the piece `p` names put in the piece's place; false when it has none.
fn move_effect(s: &mut Scenery, p: &Piece) -> bool {
    let place = if let Some(k) = s.skeletal.iter_mut().find(|k| k.name == p.instance) {
        (&mut k.loc, &mut k.rot, &mut k.scale)
    } else if let Some(e) = s.emitters.iter_mut().find(|e| e.name == p.instance) {
        (&mut e.loc, &mut e.rot, &mut e.scale)
    } else {
        return false;
    };
    (*place.0, *place.1, *place.2) = (p.loc, p.rot, p.scale);
    true
}

/// A piece's place, light and floating flag on its instance.
fn place(i: &mut Instance, p: &Piece) {
    i.loc = p.loc;
    i.rot = p.rot;
    i.scale = p.scale;
    if p.light == Light::Movable {
        // (lit by the base's lights and volumetric lightmap: no lightmap of its own)
        for m in i.materials.iter_mut().flatten() {
            if let Some((path, ctx)) = m.split_once("?ctx=")
                && (ctx == "static" || ctx == "shadowmap")
            {
                *m = format!("{path}?ctx=locallm");
            }
        }
        i.lm = None;
    }
    if p.floating {
        i.fields.insert("floating".to_owned(), Value::Bool(true));
    } else {
        i.fields.remove("floating");
    }
}

fn strings(v: &Value, f: &mut impl FnMut(&str)) {
    match v {
        Value::String(s) => f(s),
        Value::Array(a) => a.iter().for_each(|x| strings(x, f)),
        Value::Object(o) => o.values().for_each(|x| strings(x, f)),
        _ => {}
    }
}

#[derive(Deserialize)]
struct BoundsHeader {
    bounds: BoundsRow,
}

#[derive(Deserialize)]
struct BoundsRow {
    origin: [f64; 3],
    extent: [f64; 3],
}

/// The pieces' mesh bounds (the mesh kind's `bounds`), by the piece's composed name: what the layout's boxes tied to
/// a piece are made from, read with no renderer (the match's data composes with them too).
#[derive(Clone, Debug, Default)]
pub struct PieceBounds {
    by_piece: Vec<(String, MeshBounds)>,
}

impl PieceBounds {
    /// Every piece's mesh bounds, from its stage's scenery entry and the mesh kind of `store`.
    pub fn read(store: &mvs_store::Store, layout: &Layout) -> Result<PieceBounds> {
        let mut entries: Vec<(String, Scenery)> = Vec::new();
        let mut by_piece = Vec::new();
        for p in &layout.pieces {
            let path = match &p.mesh {
                Some(m) => m.path.clone(),
                None => {
                    let stage = layout.piece_stage(p);
                    if !entries.iter().any(|(k, _)| k == stage) {
                        entries.push((stage.to_owned(), read_scenery(store, stage)?));
                    }
                    let sc = &entries.iter().find(|(k, _)| k == stage).expect("read above").1;
                    let what = format!("layout {}: piece {}", layout.key, p.instance);
                    let Some(i) = sc.instances.iter().find(|i| i.name == p.instance) else {
                        // (a skeletal mesh or an emitter moved in place: no mesh of its own to bound it)
                        if layout.moved_in_place(p) && effects_of(sc).any(|e| e.name == p.instance) {
                            continue;
                        }
                        return Err(bad(&what, "no such instance"));
                    };
                    sc.meshes.get(&i.mesh).ok_or_else(|| bad(&what, format!("no mesh {}", i.mesh)))?.path.clone()
                }
            };
            by_piece.push((layout.piece_name(p), mesh_bounds(store, &path)?));
        }
        Ok(PieceBounds { by_piece })
    }

    /// A piece's bounds, for `mvs_stage::compose_stage`.
    pub fn get(&self, layout: &Layout, p: &Piece) -> Option<MeshBounds> {
        let name = layout.piece_name(p);
        self.by_piece.iter().find(|(n, _)| *n == name).map(|x| x.1)
    }
}

/// Untransformed local bounds for a placement in a creator's palette.
pub fn mesh_bounds(store: &mvs_store::Store, path: &str) -> Result<MeshBounds> {
    let bytes = store.kind("mesh")?.bytes(path)?;
    let h: BoundsHeader = JsonBin::split(b"MVM1", &bytes, path)?.parse(path)?;
    Ok(MeshBounds { origin: h.bounds.origin, extent: h.bounds.extent })
}

/// Check the same local scenery and material references a stage load uses, without a device.
pub fn check_layout(store: &mvs_store::Store, layout: &Layout) -> Result<()> {
    // A named mesh can be decorative, so no collision box ever asks for its bounds.
    // Use the pack index here without loading the mesh's geometry.
    let mut meshes = layout.pieces.iter().filter_map(|p| p.mesh.as_ref()).peekable();
    if meshes.peek().is_some() {
        let pack = store.kind("mesh")?;
        for m in meshes {
            if !pack.has(&m.path) {
                return Err(bad(&m.path, "no such mesh in the local import"));
            }
        }
    }
    let mut scene = if layout.blank { Scenery::default() } else { read_scenery(store, &layout.base)? };
    apply_from_store(&mut scene, layout, store)
}

/// Validate imported references using the same snapshot used for the scene uploads.
pub fn check_scene(store: &mvs_store::Store, p: &mvs_stage::package::Package) -> Result<()> {
    if let Some(scene) = &p.scene
        && !scene.used_materials.is_empty()
    {
        check_materials(store, &p.layout.base, scene)?;
    }
    Ok(())
}

/// Named parameters of a usable stage surface. Keep cooked values and texture contents local.
pub fn surface_info(store: &mvs_store::Store, path: &str) -> Result<Option<Value>> {
    let pack = store.kind("material")?;
    let Ok(mvs_material::Entry::Material(entry)) = mvs_material::read_entry(&pack, path) else { return Ok(None) };
    let lit = surface_draws(&entry, true);
    let unbaked = surface_draws(&entry, false);
    if !lit && !unbaked {
        return Ok(None);
    }
    let u = &entry.uniforms;
    Ok(Some(serde_json::json!({
        "blend":entry.state.blend,"shading":entry.state.shading_model,
        "volumetric":lit,"noLightmap":unbaked,
        "scalars":u.scalars.iter().map(|s|&s.name).collect::<Vec<_>>(),
        "vectors":u.vectors.iter().map(|s|&s.name).collect::<Vec<_>>(),
        "textures":u.textures.iter().filter(|s|s.texture_type==mvs_material::material::TextureType::Texture2d).map(|s|&s.name).collect::<Vec<_>>(),
    })))
}

fn check_materials(store: &mvs_store::Store, base: &str, scene: &mvs_stage::scene::Scene) -> Result<()> {
    let pack = store.kind("material")?;
    let volumetric = crate::stage::stage_lightmap_scene(store, base)?.volumetric_lightmap;
    for key in &scene.used_materials {
        let m = scene.materials.get(key);
        let path = m.map_or(key, |m| &m.base);
        let Ok(mvs_material::Entry::Material(entry)) = mvs_material::read_entry(&pack, path) else {
            return Err(bad(path, "no such material in the local import"));
        };
        if !surface_draws(&entry, volumetric) {
            return Err(bad(path, "missing movable base pass"));
        }
        if let Some(m) = m {
            let params = &entry.uniforms;
            if let Some(name) =
                m.scalars
                    .keys()
                    .find(|k| !params.scalars.iter().any(|s| s.name == **k))
                    .or_else(|| m.vectors.keys().find(|k| !params.vectors.iter().any(|s| s.name == **k)))
                    .or_else(|| {
                        m.textures.keys().find(|k| {
                            !params.textures.iter().any(|s| {
                                s.name == **k && s.texture_type == mvs_material::material::TextureType::Texture2d
                            })
                        })
                    })
            {
                return Err(bad(path, format!("unknown material parameter {name}")));
            }
        }
    }
    Ok(())
}

/// Whether a material draws as a movable static mesh in a lit level: its shader map holds the local vertex factory's
/// base pass of the volumetric lightmap policy with the sky light for a lit material, of no light map for an unlit
/// one (`material::light_map_policy`), the pass a `locallm` slot takes. A piece made movable whose material lacks it
/// does not draw.
pub fn has_movable_base_pass(m: &mvs_material::Material) -> bool {
    surface_draws(m, true)
}

// Use the same lighting policy and translucent shader selection as MaterialInstance::make_pass.
fn surface_draws(m: &mvs_material::Material, volumetric: bool) -> bool {
    use crate::material::LightMapPolicy;
    if m.state.shading_model == "MSM_ThinTranslucent" {
        return false;
    }
    let translucent = !matches!(m.state.blend.as_str(), "BLEND_Opaque" | "BLEND_Masked");
    let unlit = m.state.shading_model == "MSM_Unlit";
    let policy = if unlit || !volumetric {
        LightMapPolicy::NoLightMap
    } else {
        LightMapPolicy::PrecomputedIrradianceVolumeIndirectLighting
    };
    let p = policy.type_suffix();
    let vf = crate::material::VertexFactory::Local.type_name();
    let sky = if unlit
        || (translucent
            && (!volumetric || m.shaders.pass(Some(vf), None, &[(&format!("TBasePassPS{p}Skylight"), 0)]).is_none()))
    {
        ""
    } else {
        "Skylight"
    };
    let (vs, ps) = (format!("TBasePassVS{p}"), format!("TBasePassPS{p}{sky}"));
    let pipeline = format!("BasePassPipeline{p}{sky}");
    m.shaders.pass(Some(vf), Some(&pipeline), &[(&vs, 0), (&ps, 0)]).is_some()
}

/// An instance of a stage's scenery a piece can come from, as the stage editor's palette lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct PaletteItem {
    /// Ordered material slots, including empty slots.
    pub materials: Vec<Option<String>>,
    /// Its name in its stage's scenery (a piece's `instance`).
    pub name: String,
    /// Its mesh's object path.
    pub mesh: String,
    /// Its place in its own stage.
    pub loc: [f64; 3],
    pub rot: [f64; 3],
    pub scale: [f64; 3],
    /// Every material of it draws on a movable piece (a piece of another stage is movable only).
    pub movable: bool,
    /// Its stage's `floating` block moves it (a piece's `floating`).
    pub floating: bool,
}

/// A skeletal mesh or an emitter of a stage's scenery: a layout can move the base's own in place.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub name: String,
    pub loc: [f64; 3],
    pub rot: [f64; 3],
    pub scale: [f64; 3],
}

fn effects_of(s: &Scenery) -> impl Iterator<Item = Effect> + '_ {
    let own = |name: &String, loc, rot, scale| Effect { name: name.clone(), loc, rot, scale };
    s.skeletal
        .iter()
        .filter(|k| k.attach.is_none())
        .map(move |k| own(&k.name, k.loc, k.rot, k.scale))
        .chain(s.emitters.iter().map(move |e| own(&e.name, e.loc, e.rot, e.scale)))
}

/// The blocks of the stage `key` (its own animated parts), which a layout keeps by name.
pub fn blocks(store: &mvs_store::Store, key: &str) -> Result<Vec<String>> {
    let s = read_scenery(store, key)?;
    Ok(s.rest.keys().filter(|k| !GENERIC_KEYS.contains(&k.as_str())).cloned().collect())
}

/// The skeletal meshes (not attached to another) and the emitters of the stage `key`.
pub fn effects(store: &mvs_store::Store, key: &str) -> Result<Vec<Effect>> {
    Ok(effects_of(&read_scenery(store, key)?).collect())
}

/// The keys of every stage the store draws, sorted.
pub fn stage_keys(store: &mvs_store::Store) -> Result<Vec<String>> {
    let pack = store.kind(crate::stagedraw::KIND)?;
    let mut keys: Vec<String> = pack
        .paths()
        .filter_map(|p| {
            let (dir, name) = p.rsplit_once('/')?;
            let (a, b) = name.split_once('.')?;
            (dir == "/StageDraw" && a == b).then(|| a.to_owned())
        })
        .collect();
    keys.sort();
    keys.dedup();
    Ok(keys)
}

/// The instances of the stage `key` a piece can come from (not attached to a skeletal mesh), in the entry's order,
/// each with whether it draws as a movable piece.
pub fn palette(store: &mvs_store::Store, key: &str) -> Result<Vec<PaletteItem>> {
    let sc = read_scenery(store, key)?;
    let pack = store.kind("material")?;
    let mut seen: std::collections::BTreeMap<String, bool> = std::collections::BTreeMap::new();
    let mut draws = |path: &str| -> bool {
        if let Some(&d) = seen.get(path) {
            return d;
        }
        let d =
            matches!(mvs_material::read_entry(&pack, path), Ok(mvs_material::Entry::Material(m)) if movable_draws(&m));
        seen.insert(path.to_owned(), d);
        d
    };
    let mut out = Vec::new();
    for i in sc.instances.iter().filter(|i| i.attach.is_none()) {
        let Some(mesh) = sc.meshes.get(&i.mesh) else { continue };
        let movable = i.materials.iter().flatten().all(|m| draws(m.split_once('?').map_or(m.as_str(), |x| x.0)));
        out.push(PaletteItem {
            materials: i.materials.clone(),
            name: i.name.clone(),
            mesh: mesh.path.clone(),
            loc: i.loc,
            rot: i.rot,
            scale: i.scale,
            movable,
            floating: i.fields.get("floating").and_then(Value::as_bool) == Some(true),
        });
    }
    Ok(out)
}

/// The base's stage data with the layout composed over it (`mvs_stage::compose_stage`), its spawn areas dropped:
/// what the renderer and the particle surfaces read.
pub fn composed_stage_data(
    store: &mvs_store::Store,
    base: &mvs_data::StageData,
    layout: &Layout,
) -> Result<mvs_data::StageData> {
    let b = PieceBounds::read(store, layout)?;
    let c = mvs_stage::compose_stage(base, &[], layout, &|p| b.get(layout, p))
        .map_err(|e| bad(&format!("layout {}", layout.key), e.to_string()))?;
    Ok(c.data)
}

#[cfg(test)]
mod tests;
