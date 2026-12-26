//! Bounded GLB models and package-local cues. No file I/O while posing.
use super::{Arc, Deserialize, Path, Plan};
use mvs_sim::{
    World,
    fighter::{self, FighterId},
    package::debug::Moves,
};
use mvs_ui::{
    canvas::Canvas,
    element::{DrawEffects, Element, MeshEl},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
};

// One short-form look, including any base GLB it borrows animations from.
// Full presentations account for all costumes together at the library boundary.
pub(super) const GLB_BYTES: usize = 128 << 20;
const FILE_BYTES: usize = 256 << 20;
const CLIP_BYTES: usize = 128 << 20;
const TEXTURE_BYTES: usize = 192 << 20;
const SPRITE_BYTES: usize = 64 << 20;
const SOUND_BYTES: usize = 96 << 20;

type Point = [f64; 3];
type Mat = [f64; 12];
type Color = [u8; 3];
mod cues;
mod glb;
pub(super) use glb::{
    cache::cache_at,
    exports::{Library, LibraryAssets, LibrarySource},
    paths::bake_paths,
};
mod library;
mod offsets;
mod props;
mod trial;
use cues::Burst;
pub(crate) use cues::{Bank, Samples, load_audio};

/// Contiguous ranges keep visibility checks linear in the mesh size.
/// Unlisted triangles are visible in every form and clip.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    first: usize,
    count: usize,
    form: Option<u32>,
    clip: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct Rig {
    native: Arc<glb::Model>,
    effects: Vec<glb::Effect>,
    props: BTreeMap<String, props::Prop>,
    clips: BTreeMap<String, Clip>,
    parts: Vec<Part>,
    meshes: Vec<library::Mesh>,
    bank: cues::Bank,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Clip {
    #[serde(skip)]
    frames: usize,
    #[serde(skip)]
    index: usize,
    #[serde(default)]
    hide_meshes: BTreeSet<String>,
    #[serde(default, deserialize_with = "library::bounded::<_, _, 128>")]
    hide_windows: Vec<library::HideWindow>,
    #[serde(default, deserialize_with = "library::bounded::<_, _, 128>")]
    bone_offsets: Vec<offsets::BoneOffset>,
    burst: Option<Burst>,
    sound: Option<u16>,
    #[serde(default)]
    sounds: Vec<cues::Sound>,
    #[serde(default)]
    audio_events: BTreeMap<String, cues::Sound>,
    #[serde(default)]
    bursts: Vec<Burst>,
}

fn read(path: &Path, ext: &str, hash: &mut Sha256, budget: &mut usize) -> Result<Vec<u8>, String> {
    read_mapped(&mvs_fighter_format::author::Files::read(path)?, path, ext, hash, budget)
}

fn read_mapped(
    files: &mvs_fighter_format::author::Files,
    path: &Path,
    ext: &str,
    hash: &mut Sha256,
    budget: &mut usize,
) -> Result<Vec<u8>, String> {
    let file = files.resolve(&path.with_extension(ext))?;
    if !fs::symlink_metadata(&file).is_ok_and(|s| s.is_file()) {
        return Err(format!("expected a regular .{ext} file"));
    }
    let mut bytes = Vec::new();
    let limit = (*budget).min(match ext {
        "glb" if path.extension().is_some_and(|s| s == "glb") => 512 << 20,
        "glb" => GLB_BYTES,
        "fasset" => 32 << 20,
        _ if ext.ends_with("wav") && path.file_name().is_some_and(|s| s == "presentation.json") => 3 << 20,
        _ if ext.ends_with("wav") => 1 << 20,
        _ => 8 << 20,
    });
    fs::File::open(file).and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err(format!(".{ext} exceeds file or fighter budget"));
    }
    *budget -= bytes.len();
    hash.update(ext.as_bytes());
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(&bytes);
    Ok(bytes)
}

pub(super) fn load(path: &Path, _moves: &Moves, forms: usize, hash: &mut Sha256) -> Result<Rig, String> {
    let rig = glb::load(path, hash).map_err(|why| format!("{}: {why}", path.with_extension("glb").display()))?;
    if rig.parts.iter().any(|part| part.form.is_some_and(|id| id as usize > forms)) {
        return Err("section references unknown form".into());
    }
    Ok(rig)
}

impl Rig {
    fn triangle_count(&self) -> usize {
        self.native.faces
    }

    pub(super) fn summary(&self) -> serde_json::Value {
        serde_json::json!({
            "format": "glb",
            "bones": self.native.bone_count(),
            "vertices": self.native.vertices,
            "triangles": self.triangle_count(),
            "clips": self.clips.len(),
            "frames": self.clips.values().map(|c| c.frames).sum::<usize>(),
            "effects":self.effects.len(),"samples":self.bank.len(),
            "hide_windows": self.clips.values().map(|c| c.hide_windows.len()).sum::<usize>(),
            "bone_offsets": self.clips.values().map(|c| c.bone_offsets.len()).sum::<usize>(),
        })
    }

    pub(super) fn has_clip(&self, name: &str) -> bool {
        self.clips.contains_key(name)
    }
}

impl Plan {
    pub(super) fn rig(&self, key: &str) -> Option<&Rig> {
        let entry = self.0.iter().find(|e| e.id == key)?;
        entry.rig.as_ref().or_else(|| entry.looks.values().next())
    }
}

fn transform(m: &Mat, [x, y, z]: Point) -> Point {
    [0, 4, 8].map(|i| m[i] * x + m[i + 1] * y + m[i + 2] * z + m[i + 3])
}

// All three sRGB channels use the same transfer function.
fn linear(channel: u8) -> f64 {
    static TABLE: std::sync::LazyLock<[f64; 256]> =
        std::sync::LazyLock::new(|| std::array::from_fn(|i| Canvas::color([u8::try_from(i).unwrap(); 3], 1.)[0]));
    TABLE[usize::from(channel)]
}

struct Pose<'a> {
    clip: &'a Clip,
    frame: usize,
    uid: Option<u32>,
    form: u32,
}

// These are the direction indices in the imported evade table. A back
// dodge turns the fighter before the forward animation plays.
const AIR_DODGES: &[(&str, &str)] = &[
    ("@evade.air.0", "dodge.air.up"),
    ("@evade.air.1", "dodge.air.down"),
    ("@evade.air.4", "dodge.air.neutral"),
    ("@evade.air.6", "dodge.air.up_forward"),
    ("@evade.air.8", "dodge.air.up_forward"),
    ("@evade.air.7", "dodge.air.down_forward"),
    ("@evade.air.9", "dodge.air.down_forward"),
];

impl Rig {
    fn pose(&self, w: &World, id: FighterId) -> Pose<'_> {
        let form = mvs_sim::package::script::active_form(w, id);
        let f = w.fighter(id);
        if let Some(m) = f
            .montages
            .montage
            .as_ref()
            .or_else(|| f.montages.dash_montage.as_ref().filter(|_| f.anim.plain_is_intro))
            .filter(|m| !m.ended && !m.terminated)
            && let Some(name) = mvs_sim::package::script::presented_montage(w, id, w.names.str(m.montage.name))
                .strip_prefix('@')
                .and_then(|s| s.strip_prefix(w.names.str(f.ch)))
                .and_then(|s| s.strip_prefix('.'))
                .or_else(|| {
                    let montage = w.names.str(m.montage.name);
                    AIR_DODGES
                        .iter()
                        .find_map(|&(key, clip)| (key == montage && self.clips.contains_key(clip)).then_some(clip))
                        .or_else(|| mvs_sim::package::dodge_clip(montage))
                })
            && let Some(clip) = self.clips.get(name)
        {
            // Match the inspector's frame-zero convention, including held sections.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let frame = ((m.pos * 60. - 0.5).floor() as usize).min(clip.frames - 1);
            return Pose { form, clip, frame, uid: Some(m.montage.uid) };
        }
        // Derive clip time from the displayed world, including after a
        // rewind. Legacy rigs keep their original looping clips and clocks.
        let hurt = fighter::in_hitstun(w, id);
        let air = fighter::in_air(w, id);
        let tick = f.clock.tick.unsigned_abs() as usize;
        let extra = if hurt {
            Some(("nav.hit", Some(f.hit.hitstun_counted)))
        } else if air && f.wall.wall_sliding {
            Some(("nav.wall", None))
        } else if air && f.fast_fall.fast_falling {
            Some(("nav.fast_fall", None))
        } else if air && f.body.vy > 0. && f.jump.jumps > 0 && f.jump.jump_start_time > 0. {
            let since = (f.clock.time - f.jump.jump_start_time) * 60.;
            Some((if f.jump.jumps > 1 { "nav.double_jump" } else { "nav.jump" }, Some(since.round())))
        } else if !air && f.crouch.crouching {
            Some(("nav.crouch", None))
        } else {
            None
        };
        if let Some((key, elapsed)) = extra
            && let Some(clip) = self.clips.get(key)
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let frame = elapsed.map_or_else(|| tick % clip.frames, |t| (t as usize).min(clip.frames - 1));
            return Pose { form, clip, frame, uid: None };
        }
        let name = if hurt {
            "hurt"
        } else if air {
            "air"
        } else if f.body.vx.abs() > 10. {
            "run"
        } else {
            "idle"
        };
        let clip = self.clips.get(name).unwrap_or(&self.clips["idle"]);
        Pose { form, clip, frame: tick % clip.frames, uid: None }
    }

    pub(super) fn draw(&self, c: &mut Canvas<'_>, w: &World, id: FighterId, [x, y]: [f64; 2], half: f64, hud: bool) {
        let face = f64::from(w.fighter(id).body.facing_dir);
        let p = self.pose(w, id);
        self.effects(&p, w, id, c, [x, y - half], hud);
        if p.clip.burst.is_some() || !p.clip.bursts.is_empty() {
            let pose = self.native.burst_pose(&p);
            let scale = f64::from(w.fighter(id).body.size_scale);
            let at = |[u, v, d]: Point| c.to(x + face * u * scale, y - half + v * scale, d * scale);
            let mut quads = Vec::new();
            cues::draw(p.clip, p.frame, &pose, &at, &mut quads);
            if !quads.is_empty() {
                c.list.push(c.layer, None, DrawEffects::NONE, Element::Mesh(element(quads)));
            }
        }
    }

    fn hidden(&self, part: &Part, p: &Pose<'_>) -> bool {
        part.form.is_some_and(|form| form != p.form)
            || part.clip.as_ref().is_some_and(|name| !std::ptr::eq(&self.clips[name], p.clip))
    }
}

fn element(quads: Vec<[mvs_ui::element::MeshVertex; 4]>) -> MeshEl {
    MeshEl { lab_atlas: None, texture: None, tint: [1.; 4], quads: Arc::new(quads) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn summoned_body_uses_owner_palette_and_its_own_pose_after_rewind() {
        use mvs_sim::world::pawns::{FirstTicks, MinionSpawn, destroy_minion, spawn_minion};
        use mvs_view::ViewPoser;

        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let plan = Plan::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters")).unwrap();
        let name = "mod.example.squall";
        let k = super::super::tests::key(plan.clone(), name, name);
        let mut w = k.bind(k.data(&store).unwrap(), &store).unwrap();
        let mut poser = ViewPoser::new(&store, &w).unwrap();
        let mut present = |w: &World| {
            poser.place(w);
            let mut out = Vec::new();
            plan.present_models(w, &poser, 0.5, &mut out);
            out
        };
        assert_eq!(present(&w).len(), 2);
        let owner = w.players[1];
        let character = w.fighter(owner).ch;
        let child = spawn_minion(
            &mut w,
            MinionSpawn { character, owner, x: 200., y: 300., facing: -1., tree: None, at: FirstTicks::OwnerTick },
        );
        let f = w.fighter_mut(child);
        f.body.prev_x = 180.;
        f.body.x = 200.;
        f.hit.hitstun = 5.;
        let rig = plan.rig(name).unwrap();
        assert!(std::ptr::eq(rig.pose(&w, child).clip, &rig.clips["hurt"]));
        let before = w.clone();
        let out = present(&w);
        assert_eq!(out.len(), 3);
        assert_eq!(out[2].fighter, w.fighter(child).id as u32);
        assert_ne!(out[2].fighter, out[1].fighter);
        let body = &out[2].meshes[0];
        let parent = &out[1].meshes[0];
        assert_eq!(body.to_world[7], -190.);
        assert_eq!(body.custom_stencil, parent.custom_stencil);
        assert_eq!(body.materials[0].scalars[0], parent.materials[0].scalars[0]);
        assert!(!body.bones.is_empty());
        destroy_minion(&mut w, child);
        assert_eq!(present(&w).len(), 2);
        let replay = present(&before);
        assert_eq!(replay[2].meshes[0].to_world, body.to_world);
        assert_eq!(replay[2].meshes[0].bones, body.bones);
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn dodge_clips_follow_the_active_montage() {
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let plan = Plan::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters")).unwrap();
        let name = "mod.example.squall";
        let k = super::super::tests::key(plan.clone(), name, name);
        let mut start = k.bind(k.data(&store).unwrap(), &store).unwrap();
        let idle = mvs_sim::InputState::default();
        for _ in 0..90 {
            start.step(&[idle; 2]);
        }
        let a = start.players[0];
        let mut rig = plan.rig(name).unwrap().clone();
        for key in ["dodge.spot", "dodge.ground", "dodge.air"] {
            let mut c = rig.clips["idle"].clone();
            c.frames = 2;
            rig.clips.insert(key.into(), c);
        }
        let mut extended = rig.clone();
        extended.clips.insert("nav.jump".into(), rig.clips["dodge.air"].clone());
        extended.clips.insert("dodge.air.up".into(), rig.clips["dodge.air"].clone());
        let mut w = start.clone();
        for _ in 0..6 {
            w.step(&[mvs_sim::InputState { jump: true, ..idle }, idle]);
        }
        let p = extended.pose(&w, a);
        assert!(std::ptr::eq(p.clip, &extended.clips["nav.jump"]));
        assert_eq!(p.frame, 1);
        assert!(p.uid.is_none());
        w.step(&[mvs_sim::InputState { y: 1., dodge: true, ..idle }, idle]);
        assert!(std::ptr::eq(extended.pose(&w, a).clip, &extended.clips["dodge.air.up"]));
        assert!(std::ptr::eq(rig.pose(&w, a).clip, &rig.clips["dodge.air"]));
        for (clip, x, jump) in [("dodge.spot", 0., false), ("dodge.ground", -1., false), ("dodge.air", 1., true)] {
            let mut w = start.clone();
            for _ in 0..6 {
                w.step(&[mvs_sim::InputState { jump, ..idle }, idle]);
            }
            for i in 0..5 {
                w.step(&[mvs_sim::InputState { x, dodge: i == 0, ..idle }, idle]);
                let p = rig.pose(&w, a);
                assert!(std::ptr::eq(p.clip, &rig.clips[clip]), "{clip} tick {i}");
                assert!(p.uid.is_some());
                if i == 4 {
                    assert_eq!(p.frame, 1);
                }
                // A package without a dodge clip still renders its locomotion.
                assert!(plan.rig(name).unwrap().pose(&w, a).uid.is_none());
            }
        }
    }
}
