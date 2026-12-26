//! Hold the exact GLBs of the body and its independent static props while the
//! digest is computed, then qualify every link before encoding the library.
mod sources;
use super::{Input, MeshInfo, clips::Skeleton, geometry, material, valid_key};
use mvs_store::{Cosmetics, Store};
use serde::Deserialize;
use serde_json::Value;
use sha2::Sha256;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::packages) struct Library {
    #[serde(default)]
    sources: BTreeMap<String, String>,
    glb: Option<String>,
    mesh: Option<String>,
    skeleton: Option<String>,
    #[serde(default)]
    props: BTreeMap<String, String>,
    #[serde(default)]
    clips: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "super::library::bounded::<_, _, 512>")]
    additive: Vec<String>,
    #[serde(default)]
    textures: BTreeMap<String, Texture>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Texture {
    index: usize,
    srgb: bool,
}

#[derive(Clone)]
pub(in crate::packages) struct LibrarySource {
    spec: Library,
    sources: BTreeMap<String, Arc<Vec<u8>>>,
    bytes: Option<Arc<Vec<u8>>>,
    props: BTreeMap<String, Arc<Vec<u8>>>,
}

impl std::fmt::Debug for LibrarySource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibrarySource").field("glb", &self.spec.glb).field("props", &self.props.len()).finish()
    }
}

#[derive(Clone)]
struct RigAssets {
    mesh: (String, Arc<Vec<u8>>),
    skeleton: (String, Arc<Value>),
}

#[derive(Clone, Default)]
pub(in crate::packages) struct LibraryAssets {
    rig: Option<RigAssets>,
    skeletons: BTreeMap<String, Arc<Value>>,
    props: BTreeMap<String, Arc<Vec<u8>>>,
    clips: BTreeMap<String, Arc<Vec<u8>>>,
    textures: BTreeMap<String, Arc<Vec<u8>>>,
}

impl std::fmt::Debug for LibraryAssets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibraryAssets")
            .field("mesh", &self.rig.as_ref().map(|r| &r.mesh.0))
            .field("props", &self.props.len())
            .field("clips", &self.clips.len())
            .field("textures", &self.textures.len())
            .finish()
    }
}

fn local_file(file: &str, suffix: &str) -> Result<(), String> {
    let stem = file
        .strip_suffix(suffix)
        .filter(|s| valid_key(s))
        .ok_or_else(|| format!("library{suffix} needs a local name{suffix}"))?;
    let name = stem.to_ascii_uppercase();
    if matches!(name.as_str(), "AUX" | "NUL" | "CON" | "PRN")
        || (name.len() == 4
            && (name.starts_with("COM") || name.starts_with("LPT"))
            && name.as_bytes()[3].is_ascii_digit())
    {
        return Err(format!("reserved library{suffix} name"));
    }
    Ok(())
}

fn read_glb(
    paths: &mvs_fighter_format::author::Files,
    root: &Path,
    file: &str,
    hash: &mut Sha256,
    budget: &mut usize,
) -> Result<Arc<Vec<u8>>, String> {
    local_file(file, ".glb")?;
    let bytes = super::super::read_mapped(paths, &root.join(file), "glb", hash, budget)?;
    if !bytes.starts_with(b"glTF") {
        return Err("library.glb requires binary glTF".into());
    }
    Ok(Arc::new(bytes))
}

impl Library {
    pub(in crate::packages) fn locals(&self) -> impl Iterator<Item = &str> {
        self.mesh
            .iter()
            .chain(&self.skeleton)
            .chain(self.props.keys())
            .chain(self.sources.keys())
            .chain(self.clips.keys())
            .chain(self.textures.keys())
            .map(String::as_str)
    }

    pub(in crate::packages) fn read(
        &self,
        root: &Path,
        hash: &mut Sha256,
        budget: &mut usize,
    ) -> Result<LibrarySource, String> {
        match (&self.glb, &self.mesh, &self.skeleton) {
            (Some(_), Some(_), Some(_)) => {}
            (None, None, None)
                if (!self.props.is_empty() || !self.sources.is_empty())
                    && self.clips.is_empty()
                    && self.textures.is_empty() => {}
            _ => return Err("library needs glb, mesh and skeleton together or standalone props".into()),
        }
        if self.props.len() > 32 {
            return Err("library exceeds 32 props".into());
        }
        if self.clips.len() > 512 || self.textures.len() > 1024 {
            return Err("library exceeds 512 clips or 1024 textures".into());
        }
        let mut additive = BTreeSet::new();
        for alias in &self.additive {
            if !self.clips.contains_key(alias) || !additive.insert(alias) {
                return Err(format!("library.additive unknown or repeated clip alias {alias}"));
            }
        }
        let clips: BTreeSet<_> = self.clips.iter().map(|(k, name)| (name, additive.contains(k))).collect();
        let textures: BTreeSet<_> = self.textures.values().map(|t| (t.index, t.srgb)).collect();
        if clips.len() != self.clips.len() || textures.len() != self.textures.len() {
            return Err("reuse the same library name for repeated clips or textures".into());
        }
        let mut names = BTreeSet::new();
        if let Some(name) = self.locals().find(|k| !names.insert(*k)) {
            return Err(format!("repeated library name {name}"));
        }
        let mut files = BTreeSet::new();
        for file in self.glb.iter().chain(self.props.values()) {
            if !files.insert(file.to_ascii_lowercase()) {
                return Err(format!("repeated library GLB {file}"));
            }
        }
        let paths = mvs_fighter_format::author::Files::read(&root.join("fighter.toml"))?;
        let bytes = self.glb.as_ref().map(|file| read_glb(&paths, root, file, hash, budget)).transpose()?;
        let mut props = BTreeMap::new();
        let mut available = (*budget).min(64 << 20);
        for (local, file) in &self.props {
            let raw = read_glb(&paths, root, file, hash, &mut available)
                .map_err(|why| format!("library.props.{local}: {why}"))?;
            *budget -= raw.len();
            props.insert(local.clone(), raw);
        }
        if self.sources.len() > 2048 {
            return Err("library exceeds 2048 source files".into());
        }
        let mut sources = BTreeMap::new();
        for (local, file) in &self.sources {
            local_file(file, ".fasset")?;
            if !files.insert(file.to_ascii_lowercase()) {
                return Err(format!("repeated library file {file}"));
            }
            let raw = super::super::read_mapped(&paths, &root.join(file), "fasset", hash, budget)
                .map_err(|why| format!("library.sources.{local}: {why}"))?;
            sources.insert(local.clone(), Arc::new(raw));
        }
        Ok(LibrarySource { spec: self.clone(), bytes, props, sources })
    }
}

impl LibrarySource {
    pub(in crate::packages) fn compile(self, assets: &Cosmetics) -> Result<LibraryAssets, String> {
        let mut out = self.compile_glb(assets)?;
        sources::compile(self.sources, assets, &mut out)?;
        Ok(out)
    }

    fn compile_glb(&self, assets: &Cosmetics) -> Result<LibraryAssets, String> {
        let spec = &self.spec;
        let path = |local: &str| assets.generated_path(local).map_err(|why| why.to_string());
        for local in spec.locals() {
            path(local)?;
        }
        let mut props = BTreeMap::new();
        let mut remaining = 64usize << 20;
        for (local, raw) in &self.props {
            let mesh_path = path(local)?;
            let mesh = geometry::prop(raw, &mesh_path).map_err(|why| format!("library.props.{local}: {why}"))?;
            remaining = remaining.checked_sub(mesh.bytes.len()).ok_or("converted props exceed 64 MiB")?;
            MeshInfo::read(&mesh.bytes, &mesh_path).map_err(|e| e.to_string())?;
            props.insert(local.clone(), Arc::new(mesh.bytes));
        }
        let Some(bytes) = &self.bytes else {
            return Ok(LibraryAssets { props, ..Default::default() });
        };
        let mesh_name = spec.mesh.as_ref().ok_or("missing library.mesh")?;
        let skeleton_name = spec.skeleton.as_ref().ok_or("missing library.skeleton")?;
        let src = Input::model(bytes, 128)?;
        let skin = Skeleton::from(&src, &path(skeleton_name)?)?;
        let mesh_path = path(mesh_name)?;
        let mesh = geometry::convert(&src, &mesh_path, &skin.value)?.bytes;
        if mesh.len() > 32 << 20 {
            return Err("library mesh exceeds 32 MiB".into());
        }
        let info = MeshInfo::read(&mesh, &mesh_path).map_err(|why| why.to_string())?;
        if info.inv_ref.iter().flatten().any(|x| !x.is_finite()) {
            return Err("non-invertible rest pose".into());
        }
        let mut animations = BTreeMap::new();
        for anim in &src.doc.animations {
            if animations.insert(anim.name.as_str(), anim).is_some() {
                return Err(format!("duplicate GLB animation {}", anim.name));
            }
        }
        let mut clips = BTreeMap::new();
        let mut budget = 384usize << 20;
        for (local, name) in &spec.clips {
            let anim = animations.get(name.as_str()).ok_or_else(|| format!("unknown GLB animation {name}"))?;
            let mut available = budget;
            let (_, bytes) = skin
                .clip_as(&src, anim, &path(local)?, spec.additive.contains(local), &mut available)
                .map_err(|e| format!("{name}: {e}"))?;
            budget = budget.checked_sub(bytes.len()).ok_or("converted clips exceed 384 MiB")?;
            clips.insert(local.clone(), Arc::new(bytes));
        }
        let mut textures = BTreeMap::new();
        let mut budget = 512usize << 20;
        for (local, tex) in &spec.textures {
            let texture = src.doc.textures.get(tex.index).ok_or_else(|| format!("unknown GLB texture for {local}"))?;
            let image = src.doc.images.get(texture.source).ok_or_else(|| format!("unknown GLB image for {local}"))?;
            let (size, pixels) = material::decode(src.view(image.buffer_view)?, 4096, &mut budget)?;
            textures.insert(local.clone(), Arc::new(material::mvtx(size, tex.srgb, &pixels)));
        }
        Ok(LibraryAssets {
            skeletons: BTreeMap::new(),
            rig: Some(RigAssets {
                mesh: (mesh_name.clone(), Arc::new(mesh)),
                skeleton: (skeleton_name.clone(), Arc::new(skin.value)),
            }),
            props,
            clips,
            textures,
        })
    }
}

impl LibraryAssets {
    pub(in crate::packages) fn byte_size(&self) -> Result<usize, String> {
        let mut n = self
            .clips
            .values()
            .chain(self.textures.values())
            .chain(self.props.values())
            .map(|v| v.len())
            .sum::<usize>();
        if let Some(rig) = &self.rig {
            let skeleton = serde_json::to_vec(rig.skeleton.1.as_ref()).map_err(|e| e.to_string())?;
            n += rig.mesh.1.len() + skeleton.len();
        }
        for s in self.skeletons.values() {
            n += serde_json::to_vec(s.as_ref()).map_err(|e| e.to_string())?.len();
        }
        Ok(n)
    }

    pub(in crate::packages) fn publish(&self, store: &Store, assets: &mut Cosmetics) -> Result<(), String> {
        let why = |e: mvs_store::StoreError| e.to_string();
        if let Some(rig) = &self.rig {
            assets.glb_skeleton(store, &rig.skeleton.0, rig.skeleton.1.as_ref()).map_err(why)?;
            assets.glb_mesh(store, &rig.mesh.0, rig.mesh.1.clone()).map_err(why)?;
        }
        for (local, s) in &self.skeletons {
            assets.glb_skeleton(store, local, s.as_ref()).map_err(why)?;
        }
        for (local, bytes) in &self.props {
            assets.glb_mesh(store, local, bytes.clone()).map_err(why)?;
        }
        for (local, bytes) in &self.clips {
            assets.glb_clip(store, local, bytes.clone()).map_err(why)?;
        }
        for (local, bytes) in &self.textures {
            assets.glb_texture(store, local, bytes.clone()).map_err(why)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod additive;
#[cfg(test)]
mod tests;
