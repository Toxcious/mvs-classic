//! A preview and podium actor may share a mounted revision, even for
//! different skins. Keep only the preview's one-shot lines alongside the model.
use super::super::{Entry, rig::Bank};
use mvs_data::CharData;
use mvs_render::menuscene::package::Loaded;
use mvs_store::{Cosmetics, Pack, Store};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, Weak};

struct Mounted {
    data: Arc<CharData>,
    voice: Option<Arc<Voice>>,
    effects: Option<Arc<mvs_vfx::player::PreviewSystems>>,
    // Store bindings are weak. Keep their owner alive through the last draw.
    _assets: Cosmetics,
    // Reuse compiled bytes while a preview of this revision is live.
    _library: Option<super::super::presentation::Library>,
}

struct Revision {
    store: Weak<Pack>,
    digest: [u8; 32],
    mount: Weak<Mounted>,
}

// Scoped to the catalog. Only a live preview can keep data in the cache.
// Check the current files' digest on each request so edits take effect.
#[derive(Clone, Default)]
pub(crate) struct Cache(Arc<Mutex<Vec<Revision>>>);

impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewVoices").finish_non_exhaustive()
    }
}

type Swaps = BTreeMap<String, Arc<BTreeMap<String, String>>>;

pub(crate) struct Voice {
    pub(crate) data: Arc<CharData>,
    pub(crate) bank: Bank,
    swaps: Swaps,
}

impl Voice {
    pub(crate) fn event<'a>(&'a self, skin: &str, name: &'a str) -> Option<(&'a str, f64)> {
        let skin = if skin.is_empty() || skin == "default" { &self.data.fighter.skin.name } else { skin };
        let name = self.swaps.get(skin).and_then(|s| s.get(name)).map_or(name, String::as_str);
        let layers = self.bank.events.get(name)?;
        let duration = layers
            .iter()
            .flat_map(|layer| {
                layer.variants.iter().chain(layer.surfaces.values().flatten()).filter_map(move |slot| {
                    use mvs_audio::package::Pcm16;
                    let frames = match self.bank.samples.get(slot)?.0.as_ref() {
                        Pcm16::Mono(data) => data.len(),
                        Pcm16::Stereo(data) => data.len(),
                    };
                    Some(f64::from(layer.delay_ms) / 1000. + frames as f64 / f64::from(mvs_audio::RATE))
                })
            })
            .reduce(f64::max)?;
        Some((name, duration))
    }
}

// This is the preview loader's own entry. Drop unrelated samples before
// sharing the bank with the screen, and never permit stop or looping actions.
fn preview_bank(rows: &[mvs_data::fighter::VoRow], bank: &mut Bank, swaps: &Swaps) -> Option<Bank> {
    let names: BTreeSet<_> = rows
        .iter()
        .filter(|r| r.0.eq_ignore_ascii_case("chaselect") || r.0.eq_ignore_ascii_case("clickable"))
        .filter_map(|r| r.3.as_ref())
        .flat_map(|name| std::iter::once(name).chain(swaps.values().filter_map(move |m| m.get(name))))
        .collect();
    if names.is_empty() {
        return None;
    }
    let b = Arc::get_mut(bank)?;
    b.events.retain(|name, layers| {
        names.contains(name)
            && !b.stops.contains_key(name)
            && !b.repeat_ms.contains_key(name)
            && !layers.is_empty()
            && layers.iter().all(|l| !l.looping)
    });
    b.stops.clear();
    b.repeat_ms.clear();
    let used: BTreeSet<_> = b
        .events
        .values()
        .flatten()
        .flat_map(|l| l.variants.iter().chain(l.surfaces.values().flatten()))
        .copied()
        .collect();
    b.samples.retain(|slot, _| used.contains(slot));
    (!b.events.is_empty()).then(|| bank.clone())
}

impl Cache {
    // The loader may still be mounting the model. Never wait here on the UI thread.
    pub(crate) fn voice(&self, key: &str) -> Option<Option<Arc<Voice>>> {
        let rows = self.0.try_lock().ok()?;
        rows.iter().rev().filter_map(|r| r.mount.upgrade()).find(|m| m.data.key == key).map(|m| m.voice.clone())
    }

    fn get(
        &self,
        store: &Store,
        digest: [u8; 32],
        make: impl FnOnce() -> Result<Mounted, String>,
    ) -> Result<Arc<Mounted>, String> {
        let pack = store.kind("fighter").map_err(|why| why.to_string())?;
        let key = Arc::downgrade(&pack);
        let mut rows = self.0.lock().map_err(|_| "preview cache lock poisoned")?;
        rows.retain(|r| r.store.strong_count() > 0 && r.mount.strong_count() > 0);
        if let Some(mount) =
            rows.iter().find(|r| r.digest == digest && r.store.ptr_eq(&key)).and_then(|r| r.mount.upgrade())
        {
            return Ok(mount);
        }
        let mount = Arc::new(make()?);
        rows.push(Revision { store: key, digest, mount: Arc::downgrade(&mount) });
        Ok(mount)
    }

    pub(super) fn open(&self, store: &Store, entry: Entry, skin: &str) -> Result<Loaded, String> {
        let mut presentation = entry.presentation.ok_or("missing presentation")?;
        let mount = self.get(store, entry.digest, || {
            let mut data = entry.definition.into_preview_data()?;
            let d = Arc::make_mut(&mut data);
            let mut budget = 512 << 20;
            let assets = presentation.publish(&entry.id, &entry.digest, store, d, &mut budget)?;
            // PreviewView poses the mesh with animation clips alone.
            d.box_data.0 = Vec::new();
            let effects = presentation.effects.preview_systems(store, d)?;
            let voice_rows = d.fighter.vo.as_deref();
            let bank =
                Arc::get_mut(&mut presentation).and_then(|p| preview_bank(voice_rows?, &mut p.bank, &p.costume_audio));
            let voice = bank
                .map(|bank| Arc::new(Voice { data: data.clone(), bank, swaps: presentation.costume_audio.clone() }));
            Ok(Mounted { data, voice, effects, _assets: assets, _library: presentation.library.clone() })
        })?;
        let mut view =
            mvs_view::PreviewView::package(store, mount.data.clone(), skin, &presentation.view, mount.clone())
                .map_err(|why| why.to_string())?;
        view.preview_systems = mount.effects.clone();
        Loaded::modeled(view, &mount.data, &presentation.menu)
    }
}

#[cfg(all(test, feature = "package-parity"))]
#[test]
#[ignore = "needs MVS_STORE"]
fn simultaneous_previews_share_only_a_live_revision_of_the_same_store() {
    let path = std::env::var("MVS_STORE").unwrap();
    let a = Store::open(&path).unwrap();
    let b = Store::open(&path).unwrap();
    let cache = Cache::default();
    let load = |s: &Store, digest| {
        cache
            .get(s, digest, || {
                let d = mvs_sim::package::Definition::new("mod.test.preview", Default::default()).unwrap();
                let refs = Cosmetics::new("mod.test.preview", &digest).unwrap();
                Ok(Mounted { data: d.data().clone(), voice: None, effects: None, _assets: refs, _library: None })
            })
            .unwrap()
    };
    let first = load(&a, [1; 32]);
    let second = load(&a.clone(), [1; 32]);
    assert!(Arc::ptr_eq(&first, &second));
    assert!(!Arc::ptr_eq(&first, &load(&b, [1; 32])));
    assert!(!Arc::ptr_eq(&first, &load(&a, [2; 32])));
    let weak = Arc::downgrade(&first);
    drop(first);
    assert!(weak.upgrade().is_some());
    drop(second);
    assert!(weak.upgrade().is_none());
}

#[test]
fn preview_keeps_only_select_click_and_costume_one_shots() {
    use mvs_audio::package::{Event, Pcm16};
    let mut cues = mvs_audio::package::Bank::default();
    for (slot, name) in [(0, "select"), (1, "click"), (2, "costume"), (3, "loop"), (4, "attack")] {
        let event = Event {
            variants: vec![slot],
            surfaces: BTreeMap::new(),
            avoid_repeat: false,
            chance_percent: 100,
            gain_percent: 100,
            levels: BTreeMap::new(),
            gain_variation_db: 0.,
            settings: Default::default(),
            delay_ms: 125,
            pitch_cents: 0,
            pitch_variation: 0,
            distance: 0,
            voice: true,
            looping: name == "loop",
        };
        cues.events.insert(format!("pkg_{name}"), vec![event]);
        cues.samples.insert(slot, (Arc::new(Pcm16::Mono(Box::default())), String::new()));
    }
    let mut bank = Arc::new(cues);
    let swaps =
        BTreeMap::from([("winter".into(), Arc::new(BTreeMap::from([("pkg_select".into(), "pkg_costume".into())])))]);
    assert!(preview_bank(&[], &mut bank, &swaps).is_none());
    let rows = [("ChaSelect", "select"), ("clickable", "click"), ("chaselect", "loop"), ("attack", "attack")]
        .map(|(alias, event)| (alias.to_owned(), String::new(), 0., Some(format!("pkg_{event}")), None));
    let bank = preview_bank(&rows, &mut bank, &swaps).unwrap();
    assert_eq!(bank.samples.keys().copied().collect::<Vec<_>>(), [0, 1, 2]);
    let data = mvs_sim::package::Definition::new("mod.test.preview", Default::default()).unwrap().data().clone();
    let voice = Voice { data, bank, swaps };
    assert_eq!(voice.event("winter", "pkg_select"), Some(("pkg_costume", 0.125)));
    assert_eq!(voice.event("", "pkg_click"), Some(("pkg_click", 0.125)));
    assert!(voice.event("", "pkg_loop").is_none());
    assert!(voice.event("", "pkg_attack").is_none());
}
