//! One preview per selected slot. The application supplies the local catalog
//! and converts the selected skin on the same worker pool as menu views.
use super::format::{
    MirrorWhen, MontageNotify, MontageSection, MontageSegment, Placement, PreviewEntry, ScaledPoint, SceneMontage,
};
use mvs_data::fighter::{Montage, SkinLook};
use mvs_material::menuscene::SpotLight;
use mvs_view::{FighterPose, M4, PreviewView};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::{
    Arc, RwLock,
    atomic::{AtomicBool, Ordering},
};
type Pose = Box<dyn Fn(&str, f64, [f32; 12], u32) -> Option<FighterPose> + Send>;
type Open = Arc<dyn Fn(&mvs_store::Store, &str, &str) -> Result<Loaded, String> + Send + Sync>;

/// Lighting attached to the preview actors. The podium uses its own
/// directional lights by team and place, as for any other fighter.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MenuPoses {
    rigs: BTreeMap<String, Rig>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rig {
    mirror_when: MirrorWhen,
    lights: Vec<SpotLight>,
}

impl MenuPoses {
    pub fn validate(&self, model: &mvs_view::skins::Model) -> Result<(), String> {
        self.check(model.lights())
    }

    fn check<'a>(&self, names: impl Iterator<Item = &'a str>) -> Result<(), String> {
        let used: std::collections::BTreeSet<_> = names.collect();
        for &name in &used {
            if !self.rigs.contains_key(name) {
                return Err(format!("menu.rigs.{name}: missing skin lighting"));
            }
        }
        for (name, rig) in &self.rigs {
            if !used.contains(name.as_str()) {
                return Err(format!("menu.rigs.{name}: no skin refers to this rig"));
            }
            if rig.lights.len() > super::preview::RIG_SPOTS {
                return Err(format!("menu.rigs.{name}.lights: expected at most {} lights", super::preview::RIG_SPOTS));
            }
            for (i, l) in rig.lights.iter().enumerate() {
                let [inverse_radius, outer, falloff] = l.att;
                let unit = l.dir.iter().map(|x| x * x).sum::<f64>();
                if l.name.is_empty()
                    || l.name.len() > 256
                    || l.name.chars().any(char::is_control)
                    || !(0.999..=1.001).contains(&unit)
                    || !l.pos.iter().all(|v| (-65535.0..=65535.0).contains(v))
                    || !l.color.iter().all(|v| (0.0..=1e12).contains(v))
                    || !l.src.iter().all(|v| (0.0..=65535.0).contains(v))
                    || !(1e-8..=1e4).contains(&inverse_radius)
                    || !(0.0..=1.0).contains(&outer)
                    || !(1.0..=1e7).contains(&falloff)
                    || outer + 1. / falloff > 1.00001
                {
                    return Err(format!(
                        "menu.rigs.{name}.lights[{i}]: invalid name, position, direction, colour, source or cone"
                    ));
                }
            }
        }
        Ok(())
    }
}

pub enum Loaded {
    Rig(Pose),
    Model(Box<Model>),
}

pub struct Model {
    pub(super) view: PreviewView,
    pub(super) entry: PreviewEntry,
    pub(super) victory: SceneMontage,
    pub(super) defeat: SceneMontage,
    pub(super) winner: ScaledPoint,
    pub(super) loser: ScaledPoint,
}

impl Loaded {
    /// Resolve the selected skin on the loader, including its own montage
    /// table. The scene can then run its usual montage player and notifies.
    pub fn modeled(view: PreviewView, cd: &mvs_data::CharData, menu: &MenuPoses) -> Result<Self, String> {
        let d = &cd.fighter;
        let skins = d.skins.as_ref();
        let base = skins.and_then(|m| m.get(&d.skin.name));
        let skin = skins.and_then(|m| m.get(&view.skin));
        let find = |pick: fn(&SkinLook) -> &Option<String>| -> Result<Option<SceneMontage>, String> {
            let Some(name) = skin.and_then(|s| pick(s).as_ref()).or_else(|| base.and_then(|s| pick(s).as_ref())) else {
                return Ok(None);
            };
            let m = skin
                .and_then(|s| s.montages.as_ref()?.get(name))
                .or_else(|| base.and_then(|s| s.montages.as_ref()?.get(name)))
                .or_else(|| d.montages.get(name))
                .ok_or_else(|| format!("skin {}: missing montage {name}", view.skin))?;
            scene(m).map(Some)
        };
        let idle = || view.idle_clip().map(|(clip, length)| idle_montage(clip, length));
        let preview_idle = find(|s| &s.preview_idle)?.or_else(idle);
        let homescreen_idle = find(|s| &s.homescreen_idle)?.or_else(|| preview_idle.clone());
        let victory =
            find(|s| &s.victory_montage)?.or_else(|| preview_idle.clone()).ok_or("no victory montage or idle")?;
        let defeat =
            find(|s| &s.defeat_montage)?.or_else(|| preview_idle.clone()).ok_or("no defeat montage or idle")?;
        let mut placements: indexmap::IndexMap<_, _> = base
            .into_iter()
            .chain(skin)
            .filter_map(|s| s.scale.as_ref())
            .flatten()
            .map(|(key, p)| (key.clone(), Placement { loc: p.loc, scale: p.scale }))
            .collect();
        let place = |key: &str| {
            placements
                .get(key)
                .map_or(ScaledPoint { loc: [0.; 3], scale: 1. }, |p| ScaledPoint { loc: p.loc, scale: p.scale[0] })
        };
        let winner = place("EOG_Winner");
        let loser = place("EOG_Loser");
        // bind_preview imports the six preview placements with vec6. The
        // podium above reads the unrounded EOG transform instead.
        let round = |v: f64| (v * 1e6 + 0.5).floor() / 1e6;
        for p in placements.values_mut() {
            p.loc = p.loc.map(round);
            p.scale = p.scale.map(round);
        }
        let name = skin.and_then(|s| s.lighting.as_deref()).or_else(|| base.and_then(|s| s.lighting.as_deref()));
        let rig =
            name.map(|key| menu.rigs.get(key).ok_or_else(|| format!("menu.rigs.{key}: no such rig"))).transpose()?;
        let entry = PreviewEntry {
            skin: view.skin.clone(),
            preview_idle,
            homescreen_idle,
            placements,
            rig: name.unwrap_or_default().into(),
            mirror_when: rig.map_or(MirrorWhen::Left, |r| r.mirror_when),
            lights: rig.map_or_else(Vec::new, |r| r.lights.clone()),
        };
        Ok(Self::Model(Box::new(Model { view, entry, victory, defeat, winner, loser })))
    }
}

#[cfg(feature = "package-parity")]
impl Model {
    pub fn scenes(&self) -> (&PreviewEntry, &SceneMontage, &SceneMontage) {
        (&self.entry, &self.victory, &self.defeat)
    }
}

#[test]
fn lighting_is_local_and_checked_before_the_preview_job() {
    let light = SpotLight {
        name: "key".into(),
        pos: [0.; 3],
        dir: [0., 0., 1.],
        color: [10.; 3],
        src: [0., 0., 1.],
        att: [0.02, 0.5, 4.],
        cast_shadows: false,
        mirror: Some(true),
    };
    let rig = Rig { mirror_when: MirrorWhen::Right, lights: vec![light.clone()] };
    let mut menu = MenuPoses { rigs: BTreeMap::from([("local".into(), rig)]) };
    assert!(menu.check(["local", "local"].into_iter()).is_ok());
    assert!(menu.check(["missing"].into_iter()).unwrap_err().contains("menu.rigs.missing"));
    assert!(menu.check(std::iter::empty()).is_err());
    menu.rigs.get_mut("local").unwrap().lights[0].dir = [0.; 3];
    assert!(menu.check(["local"].into_iter()).unwrap_err().contains("lights[0]"));
    menu.rigs.get_mut("local").unwrap().lights = vec![light; super::preview::RIG_SPOTS + 1];
    assert!(menu.check(["local"].into_iter()).is_err());
}

fn idle_montage(clip: &str, length: f64) -> SceneMontage {
    SceneMontage {
        slot: None,
        blend_in: None,
        blend_out: None,
        notifies: None,
        name: clip.into(),
        length,
        segments: vec![MontageSegment { clip: clip.into(), start: 0., from: 0., to: length, rate: 1. }],
        sections: vec![MontageSection { name: "idle".into(), next: "idle".into(), start: 0. }],
    }
}

fn scene(m: &Montage) -> Result<SceneMontage, String> {
    let slot = m
        .slots
        .first()
        .filter(|s| !s.segments.is_empty())
        .ok_or_else(|| format!("{}: missing menu animation", m.name))?;
    let segments = slot
        .segments
        .iter()
        .map(|g| MontageSegment { clip: g.anim.clone(), start: g.start, from: g.a0, to: g.a1, rate: g.rate })
        .collect();
    let mut sections: Vec<_> = m
        .sections
        .iter()
        .map(|s| MontageSection { name: s.name.clone(), next: s.next.clone().unwrap_or_default(), start: s.t })
        .collect();
    // The podium follows section links even on the last frame.
    if sections.is_empty() {
        sections.push(MontageSection { name: "default".into(), next: String::new(), start: 0. });
    }
    let notifies = m
        .notifies
        .iter()
        .map(|n| MontageNotify {
            name: n.inst.clone(),
            class: Some(n.cls.trim_end_matches("_C").into()),
            state: n.state,
            t: n.t,
            duration: n.dur,
            offset: 0.,
            end_offset: 0.,
            props: serde_json::to_value(&n.p).unwrap_or_default(),
        })
        .collect();
    Ok(SceneMontage {
        slot: Some(slot.slot.clone()),
        blend_in: Some(m.blend_in),
        blend_out: Some(m.blend_out),
        notifies: Some(notifies),
        name: m.name.clone(),
        segments,
        sections,
        length: m.length,
    })
}
static CATALOG: RwLock<Option<Open>> = RwLock::new(None);
pub fn catalog(open: Open) {
    *CATALOG.write().unwrap_or_else(|e| e.into_inner()) = Some(open);
}

struct Ready {
    view: Loaded,
    picker: Option<Box<PreviewEntry>>,
}

pub(super) struct Preview {
    cancel: Arc<AtomicBool>,
    job: Option<mvs_load::Ticket<Option<Ready>>>,
    pose: Option<Pose>,
    pub(super) picker: Option<Box<PreviewEntry>>,
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
impl std::fmt::Debug for Preview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Preview")
    }
}
impl Preview {
    pub(super) fn load(store: &mvs_store::Store, key: &str, skin: &str) -> Self {
        Self::start(store, key, skin, false)
    }

    pub(super) fn for_picker(store: &mvs_store::Store, key: &str, skin: &str) -> Self {
        Self::start(store, key, skin, true)
    }

    fn start(store: &mvs_store::Store, key: &str, skin: &str, picker: bool) -> Self {
        let open = CATALOG.read().unwrap_or_else(|e| e.into_inner()).clone();
        let (store, key, skin) = (store.clone(), key.to_string(), skin.to_string());
        let cancel = Arc::new(AtomicBool::new(false));
        let skipped = cancel.clone();
        let job = mvs_load::spawn(move || {
            if skipped.load(Ordering::Relaxed) {
                return None;
            }
            match open?(&store, &key, &skin) {
                Ok(view) => {
                    let picker = match &view {
                        Loaded::Rig(pose) if picker => rig_picker(&store, pose, skin).map(Box::new),
                        _ => None,
                    };
                    Some(Ready { view, picker })
                }
                Err(e) => {
                    eprintln!("preview {key}: {e}");
                    None
                }
            }
        });
        Self { job: Some(job), pose: None, picker: None, cancel }
    }
    pub(super) fn model(&mut self, wait: bool) -> Option<Box<Model>> {
        let result = if wait {
            self.job.take()?.wait()
        } else {
            let done = self.job.as_mut()?.try_take()?;
            self.job = None;
            done
        };
        let Ready { view, picker } = result.ok().flatten()?;
        self.picker = picker;
        match view {
            Loaded::Model(model) => Some(model),
            Loaded::Rig(pose) => {
                self.pose = Some(pose);
                None
            }
        }
    }
    pub(super) fn pose(&self, clip: &str, time: f64, world: &M4, slot: u32) -> Option<FighterPose> {
        self.pose.as_ref()?(clip, time, crate::stage::to_world(world), slot)
    }
}

/// Short GLBs have no menu placements or spotlights. Measure their mounted
/// idle on the loader, before they can appear under the character grid.
fn rig_picker(store: &mvs_store::Store, pose: &Pose, skin: String) -> Option<PreviewEntry> {
    let world = super::preview::mesh_world([0.; 3], [1.; 3], false);
    let idle = pose("idle", 0., crate::stage::to_world(&world), 0)?;
    let mut bottom = f64::INFINITY;
    let mut top = f64::NEG_INFINITY;
    for mesh in &idle.meshes {
        let Ok(boxes) = mvs_view::mesh::bone_boxes(store, &mesh.mesh) else { continue };
        for (bone, bounds) in mesh.bones.iter().zip(boxes.iter()) {
            let Some([lo, hi]) = bounds else { continue };
            // The rig turns about Z, so the unit preview preserves height.
            let mut min = f64::from(bone[11]);
            let mut max = min;
            for axis in 0..3 {
                let a = f64::from(bone[8 + axis]) * f64::from(lo[axis]);
                let b = f64::from(bone[8 + axis]) * f64::from(hi[axis]);
                min += a.min(b);
                max += a.max(b);
            }
            bottom = bottom.min(min);
            top = top.max(max);
        }
    }
    // Use the player's compact preview lighting. Only the imported lights
    // and their mirror rule apply. The model still plays its own idle clip.
    let mut entry = super::preview::preview_asset(store, "marvin", "")
        .or_else(|_| super::preview::preview_asset(store, "gizmo", ""))
        .ok()?;
    entry.skin = skin;
    entry.preview_idle = None;
    entry.homescreen_idle = None;
    for (name, placement) in &mut entry.placements {
        *placement = rig_placement(name, bottom, top);
    }
    Some(entry)
}

fn rig_placement(name: &str, bottom: f64, top: f64) -> Placement {
    if name.starts_with("FaceOff") {
        return Placement { loc: [0.; 3], scale: [1.; 3] };
    }
    // At CameraTarget_CharSelect the Player1 anchor is 265 cm below
    // centre. Span the open area above the name and the two roster rows.
    let height = top - bottom;
    let (bottom, height) =
        if bottom.abs() <= 1e6 && (0.01..=2e6).contains(&height) { (bottom, height) } else { (0., 180.) };
    let scale = (if name.starts_with("MainMenu") { 200. } else { 216. }) / height;
    Placement { loc: [0., -10., 174. - bottom * scale], scale: [scale; 3] }
}

#[test]
fn short_rigs_fit_the_picker_above_the_grid_and_return_to_the_faceoff_floor() {
    for (bottom, top) in [(0., 179.2), (-100., 100.), (20., 390.)] {
        let p = rig_placement("CharSelect_You", bottom, top);
        let y = |z| 270. + (265. - p.loc[2] - z * p.scale[2]) * 270. / 207.;
        assert!((85.0..120.0).contains(&y(top)));
        assert!((360.0..400.0).contains(&y(bottom)));
        assert_eq!(rig_placement("FaceOff_You", bottom, top).loc, [0.; 3]);
    }
}

#[test]
fn idle_fallback_loops_at_the_loaded_clips_duration() {
    let m = idle_montage("rest", 1.25);
    let (pos, section, _) = super::preview::advance(&m, 1., 0, 0.5);
    assert_eq!((pos, section), (0.25, 0));
    assert_eq!(super::preview::segment_at(&m, pos).unwrap().clip, "rest");
}

#[test]
fn menu_montages_keep_their_sections_slots_and_visibility_changes() {
    let m:Montage=serde_json::from_value(serde_json::json!({
        "name":"selected","length":2.,"blendIn":0.1,"blendOut":0.2,"autoBlendOut":false,
        "blendOutTriggerTime":-1.,"rateScale":1.,
        "sections":[{"name":"in","next":"hold","t":0.},{"name":"hold","next":"hold","t":1.}],
        "slots":[{"slot":"body","segments":[
            {"anim":"start","animType":"AnimSequence","start":0.,"a0":0.,"a1":1.,"rate":1.,"loops":1.},
            {"anim":"hold","animType":"AnimSequence","start":1.,"a0":1.,"a1":3.,"rate":2.,"loops":1.}
        ]}],
        "notifies":[{"cls":"AnimNotify_Equip_C","t":0.5,"dur":1.,"state":true,"tick":"Queued","track":0,"p":{"MeshTag":"glove"}}]
    })).unwrap();
    let m = scene(&m).unwrap();
    assert_eq!(m.slot.as_deref(), Some("body"));
    let (pos, section, _) = super::preview::advance(&m, 1.9, 1, 0.35);
    assert_eq!((pos, section), (1.25, 1));
    let segment = super::preview::segment_at(&m, pos).unwrap();
    assert_eq!((segment.clip.as_str(), segment.from, segment.rate), ("hold", 1., 2.));
    let notify = &m.notifies.unwrap()[0];
    assert_eq!(notify.class.as_deref(), Some("AnimNotify_Equip"));
    assert_eq!(notify.props["MeshTag"], "glove");
}
