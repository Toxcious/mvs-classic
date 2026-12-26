//! GLB is author input only. Convert while preparing a selection. The
//! renderer sees ordinary immutable MVM1 and MVTX assets. The poser sees
//! MVA3 clips, including when seeking after a rollback or a Lab restart.
pub(super) mod cache;
mod clips;
mod effects;
pub(super) use effects::Effect;
pub(super) mod exports;
mod geometry;
mod input;
mod material;
pub(super) mod paths;
mod present;
use super::{Clip, Plan, Pose, Rig, cues, library, props, read};
use input::Input;
use mvs_view::{anim, mesh::MeshInfo};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Debug)]
pub(super) struct Model {
    pub(super) vertices: usize,
    pub(super) faces: usize,
    mesh: MeshInfo,
    bytes: Arc<Vec<u8>>,
    materials: material::Materials,
    textures: material::Textures,
    clips: Mutex<anim::Clips>,
    rig: anim::Rig,
    yaw: f64,
}

type Samples = BTreeMap<u16, String>;

#[derive(Debug)]
struct Converted {
    model: Arc<Model>,
    sections: Vec<library::Mesh>,
    clips: BTreeMap<String, Clip>,
    samples: Samples,
    props: BTreeMap<String, props::Prop>,
    effects: Value,
    parts: Vec<super::Part>,
}

// Share one conversion across players, preflight and F9. The cache owns only
// the last two visual revisions. A live match pins its own model separately.
static CACHE: Mutex<VecDeque<([u8; 32], Arc<Converted>)>> = Mutex::new(VecDeque::new());

fn json_bin(magic: &[u8; 4], header: Value, body: Vec<u8>) -> Vec<u8> {
    let json = serde_json::to_vec(&header).expect("generated header");
    let mut entry = Vec::with_capacity(json.len() + body.len() + 24);
    entry.extend(magic);
    entry.extend((json.len() as u32).to_le_bytes());
    entry.extend(json);
    entry.resize(entry.len().next_multiple_of(16), 0);
    entry.extend(body);
    entry
}

fn valid_key(name: &str) -> bool {
    (1..=96).contains(&name.len()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn metadata(source: &Input<'_>) -> Result<(Vec<Value>, Samples), String> {
    let mut clips: Vec<_> =
        source.doc.animations.iter().map(|a| if a.extras.is_null() { json!({}) } else { a.extras.clone() }).collect();
    let samples = cues::resolve_samples(&mut clips)?;
    Ok((clips, samples))
}

fn convert(
    src: &Input<'_>,
    base: Option<&Input<'_>>,
    key: [u8; 32],
    cache: &mut cache::Cache,
) -> Result<Converted, String> {
    let prefix = format!("/UserModel/{}", key.map(|x| format!("{x:02x}")).join(""));
    let skin = clips::Skeleton::from(src, &format!("{prefix}/Skeleton.Skeleton"))?;
    let animation_skin = base.map(|b| clips::Skeleton::from(b, &format!("{prefix}/Skeleton.Skeleton"))).transpose()?;
    if animation_skin.as_ref().is_some_and(|s| s.bones != skin.bones || s.value["parents"] != skin.value["parents"]) {
        return Err("costume does not match the base skeleton".into());
    }
    let path = format!("{prefix}/Body.Body");
    let geo = geometry::cached(src, &path, &skin.value, cache)?;
    let mesh = MeshInfo::read(&geo.bytes, &path).map_err(|e| e.to_string())?;
    if mesh.inv_ref.iter().flatten().any(|x| !x.is_finite()) {
        return Err("non-invertible rest pose".into());
    }
    let animation_src = base.unwrap_or(src);
    let (meta, samples) = metadata(animation_src)?;
    let mut clips = BTreeMap::new();
    let mut library = Vec::new();
    let mut budget = super::CLIP_BYTES;
    for (index, (anim, info)) in animation_src.doc.animations.iter().zip(meta).enumerate() {
        let mut ticks = 0;
        let mut available = budget;
        let bytes = cache.block(budget, || {
            let (n, data) = animation_skin
                .as_ref()
                .unwrap_or(&skin)
                .clip(animation_src, anim, &mut available)
                .map_err(|e| format!("{}: {e}", anim.name))?;
            ticks = n;
            Ok(data)
        })?;
        budget = budget.checked_sub(bytes.len()).ok_or(clips::TOO_LARGE)?;
        let count = cache.block(4, || Ok((ticks as u32).to_le_bytes().to_vec()))?;
        let frames = u32::from_le_bytes(count.try_into().map_err(|_| "invalid clip duration")?) as usize;
        if !(1..=3601).contains(&frames) {
            return Err("invalid clip duration".into());
        }
        // A clip has only one source of transforms. The GLB owns all TRS keys.
        let mut clip: Clip = serde_json::from_value(info).map_err(|e| format!("{}: {e}", anim.name))?;
        clip.frames = frames;
        clip.index = index;
        let shown = |key: &str| geo.sections.iter().any(|s| s.name == key);
        if base.is_some() {
            clip.hide_meshes.retain(|name| shown(name));
            clip.hide_windows.retain(|window| shown(&window.mesh));
        }
        if !cues::valid(&clip, frames, skin.bones.len(), anim.name == "idle") {
            return Err(format!("invalid cues for {}", anim.name));
        }
        clip.validate_offsets(&skin.bones)?;
        library.push((anim.name.clone(), bytes));
        clips.insert(anim.name.clone(), clip);
    }
    if !clips.contains_key("idle") {
        return Err("a model needs an idle animation".into());
    }
    let anims =
        anim::Clips::embedded(mesh.skeleton.clone().ok_or("missing skeleton")?, library).map_err(|e| e.to_string())?;
    let rig = anim::Rig::bind(&anims, skin.bones);
    let (textures, materials) = material::make(src, &prefix, &geo.materials, &clips, cache)?;
    let extras = &animation_src.doc.extras;
    let yaw = extras["yaw_deg"].as_f64().unwrap_or(0.).to_radians();
    if !yaw.is_finite() {
        return Err("invalid model yaw".into());
    }
    let props: BTreeMap<String, props::Prop> = extras
        .get("props")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    if props.len() > 128 || props.values().any(|v| !v.valid()) {
        return Err("invalid prop geometry".into());
    }
    let mut parts = Vec::new();
    for (section, primitive) in geo.sections.iter().zip(&src.doc.meshes[0].primitives) {
        let extras = &primitive.extras;
        let form = extras["form"].as_u64().map(u32::try_from).transpose().map_err(|_| "invalid section form")?;
        let clip = extras["clip"].as_str().map(str::to_owned);
        if clip.as_ref().is_some_and(|s| !clips.contains_key(s)) {
            return Err("unknown section clip".into());
        }
        if form.is_some() || clip.is_some() {
            parts.push(super::Part { first: section.first, count: section.count, form, clip });
        }
    }
    Ok(Converted {
        model: Arc::new(Model {
            vertices: geo.vertices,
            faces: geo.faces,
            mesh,
            bytes: Arc::new(geo.bytes),
            materials,
            textures,
            clips: Mutex::new(anims),
            rig,
            yaw,
        }),
        sections: geo.sections,
        clips,
        samples,
        props,
        effects: extras["effects"].clone(),
        parts,
    })
}

pub(super) fn load(path: &Path, hash: &mut Sha256) -> Result<Rig, String> {
    let shared = path.with_file_name("fighter.toml");
    let mut budget = super::FILE_BYTES;
    let bytes = read(path, "glb", hash, &mut budget)?;
    let mut id = Sha256::new();
    // Material records include linear maps and per-material emissive colour.
    id.update(b"glb-materials-2");
    id.update((bytes.len() as u64).to_le_bytes());
    id.update(&bytes);
    let alternate = path.file_stem() != shared.file_stem();
    let base = if alternate {
        let data = read(&shared, "glb", hash, &mut budget)?;
        id.update(&data);
        Some(data)
    } else {
        None
    };
    let key: [u8; 32] = id.finalize().into();
    let previous =
        CACHE.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|row| row.0 == key).map(|row| row.1.clone());
    let converted = if let Some(v) = previous {
        v
    } else {
        let src = Input::parse(&bytes)?;
        let base = if src.doc.animations.is_empty() {
            Some(Input::parse(base.as_deref().ok_or("missing animation library")?)?)
        } else {
            None
        };
        let candidate =
            cache::Cache::warm(key).and_then(|mut cache| convert(&src, base.as_ref(), key, &mut cache).ok());
        let result = Arc::new(if let Some(hit) = candidate {
            hit
        } else {
            let mut writer = cache::Cache::cold(key);
            let fresh = convert(&src, base.as_ref(), key, &mut writer)?;
            writer.publish();
            fresh
        });
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        cache.push_front((key, result.clone()));
        cache.truncate(2);
        result
    };
    let bank = cues::named(&shared, &converted.clips, hash, &mut budget, &converted.samples, super::SOUND_BYTES)?;
    let effects = effects::load(&converted.effects, &shared, hash, &mut budget, &converted.model, &converted.clips)?;
    let mut rig = Rig {
        props: converted.props.clone(),
        clips: converted.clips.clone(),
        parts: converted.parts.clone(),
        meshes: converted.sections.clone(),
        bank,
        native: converted.model.clone(),
        effects,
    };
    rig.validate_library()?;
    Ok(rig)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUALL: &[u8] = include_bytes!("../../../../../examples/lab-fighters/squall/fighter.glb");

    /// A length the header claims is refused before anything is parsed; one within it is judged by the file.
    #[test]
    fn json_is_bounded() {
        let mut glb = SQUALL.to_vec();
        let claim = |glb: &mut Vec<u8>, n: u32| {
            glb[12..16].copy_from_slice(&n.to_le_bytes());
            Input::parse(glb).err().unwrap()
        };
        assert!(claim(&mut glb, (16 << 20) + 4).contains("16 MiB"));
        assert!(claim(&mut glb, 16 << 20).contains("chunks"));
    }

    /// Each total is taken down as it is spent, and what goes past it refused.
    #[test]
    fn totals_are_bounded() {
        let src = Input::parse(SQUALL).unwrap();
        let skin = clips::Skeleton::from(&src, "").unwrap();
        let anim = &src.doc.animations[0];
        let mut left = super::super::CLIP_BYTES;
        skin.clip(&src, anim, &mut left).unwrap();
        let used = super::super::CLIP_BYTES - left;
        assert_eq!(skin.clip(&src, anim, &mut (used - 1)).err().unwrap(), clips::TOO_LARGE);

        let image = src.view(src.doc.images[0].buffer_view).unwrap();
        let ([w, h], _) = material::decode(image, 4096, &mut super::super::TEXTURE_BYTES.clone()).unwrap();
        let size = (w * h * 4) as usize;
        assert!(material::decode(image, 4096, &mut (size - 1)).unwrap_err().contains("budget"));

        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters/squall/fighter.toml");
        assert!(read(&file, "glb", &mut Sha256::new(), &mut (SQUALL.len() - 1)).unwrap_err().contains("budget"));

        let fighter = load(&file, &mut Sha256::new()).unwrap();
        let sounds = |most: usize| {
            cues::named(&file, &fighter.clips, &mut Sha256::new(), &mut (8 << 20), &BTreeMap::new(), most).map(|_| ())
        };
        sounds(super::super::SOUND_BYTES).unwrap();
        assert!(sounds(1000).unwrap_err().contains("96 MiB"));
    }
}
