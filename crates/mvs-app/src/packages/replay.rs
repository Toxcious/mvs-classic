//! Replays identify the selected custom fighters, never their paths or the
//! rest of the roster. A cached revision is only eligible during playback.
use super::{
    Catalog, Entry, Plan,
    catalog::{Header, Selection},
    inspector,
    install::Settings,
    online::{Held, hex},
};
use crate::{
    mod_cache,
    replay::{deps::FighterRef, record},
};
use mvs_sim::MatchSetup;
use mvs_ui::menu::custom_text::{REPLAY_FIGHTER_INVALID, replay_fighter_missing};
use mvs_ui::menu::replays::ReplayProblem;
use std::{collections::BTreeSet, fs, path::Path, sync::Arc};

fn picked(setup: &MatchSetup) -> Result<BTreeSet<&str>, String> {
    let mut ids = BTreeSet::new();
    for player in &setup.players {
        if let Some(id) = player.character.as_deref().filter(|s| s.starts_with("mod.")) {
            if player.bot || !mvs_data::is_package_key(id) {
                return Err(REPLAY_FIGHTER_INVALID.into());
            }
            ids.insert(id);
        }
    }
    Ok(ids)
}

fn reference(row: &Header, entry: &Entry) -> FighterRef {
    FighterRef {
        id: entry.id.clone(),
        name: entry.name.clone(),
        version: row.version,
        play: hex(&row.replay_play(entry)),
        visual: hex(&entry.visual),
        revision: hex(&entry.digest),
    }
}

/// Use the original picks, before a variant takes its base's place in the sim.
pub(crate) fn pins(plan: &Plan, setup: &MatchSetup) -> Result<Vec<FighterRef>, String> {
    picked(setup)?
        .into_iter()
        .map(|id| {
            let row = plan.1.rows.iter().find(|r| r.id == id).ok_or(REPLAY_FIGHTER_INVALID)?;
            let entry = plan.0.iter().find(|e| e.id == id).ok_or(REPLAY_FIGHTER_INVALID)?;
            Ok(reference(row, entry))
        })
        .collect()
}

pub(crate) fn capture(data: &Path, plan: &Plan, setup: &MatchSetup) -> Result<Vec<FighterRef>, String> {
    let refs = pins(plan, setup)?;
    if !refs.is_empty() {
        let (data, saved, setup) = (data.to_owned(), refs.clone(), setup.clone());
        match std::thread::Builder::new().name("fighter-replay-cache".into()).spawn(move || {
            remember(&data, &saved, &setup);
        }) {
            Ok(worker) => record::join_on_exit(worker),
            Err(why) => eprintln!("Replay fighter cache: {why}"),
        }
    }
    Ok(refs)
}

/// Read the player's choices without repairing settings or failing playback
/// for unrelated broken, missing or disabled packages.
fn enabled(data: &Path, refs: &[FighterRef]) -> Catalog {
    let Ok(Some(settings)) = Settings::read(data) else { return Catalog::default() };
    if !settings.on {
        return Catalog::default();
    }
    let ids: BTreeSet<_> = refs.iter().filter(|f| settings.enabled.contains(&f.id)).map(|f| f.id.clone()).collect();
    if ids.is_empty() {
        return Catalog::default();
    }
    let root = data.join(crate::launcher::folders::FIGHTERS);
    Catalog::headers(&root, Some(&ids), true).unwrap_or_default()
}

fn matches(row: &Header, pin: &FighterRef) -> bool {
    row.id == pin.id && row.name == pin.name && row.version == pin.version
}

fn cached_header(folder: &Path) -> Result<Header, String> {
    if !fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir() && !m.is_symlink())
        || mvs_pak::mods::manifest_kind(folder) != Some("fighter")
    {
        return Err(REPLAY_FIGHTER_INVALID.into());
    }
    Header::read(folder.join("fighter.toml"))
}

/// Check the very same loaded bytes the sim and renderer will receive. Play
/// alone excludes presentation files, and the short display revision can collide.
fn exact(row: &Header, pin: &FighterRef, setup: &MatchSetup) -> Result<Entry, String> {
    if !matches(row, pin) {
        return Err(REPLAY_FIGHTER_INVALID.into());
    }
    let slots = row.slots(setup).ok_or(REPLAY_FIGHTER_INVALID)?;
    let entry = row.load_slots(inspector::enabled(), slots)?;
    let mut expected = reference(row, &entry);
    if row.base.is_some() && expected.play != pin.play && row.early_variant_play(&pin.play)? {
        expected.play.clone_from(&pin.play);
    }
    if expected != *pin {
        return Err(replay_fighter_missing(&pin.id, &pin.revision));
    }
    Ok(entry)
}

/// A file can change after the loading screen, so verify the copy before it
/// becomes eligible. Failure to cache never discards the recording itself.
fn remember(data: &Path, refs: &[FighterRef], setup: &MatchSetup) {
    let live = enabled(data, refs);
    for pin in refs {
        let Some(source) = live.rows.iter().find(|r| matches(r, pin)).and_then(|r| r.file.parent()) else {
            eprintln!("Replay fighter cache: {} is no longer enabled at that version", pin.id);
            continue;
        };
        if let Err(why) = mod_cache::remember_fighter(data, &pin.id, &pin.revision, &pin.play, source, |copy| {
            exact(&cached_header(copy)?, pin, setup).map(|_| ())
        }) {
            eprintln!("Replay fighter cache: {}: {why}", pin.id);
        }
    }
}

fn checked<'a>(refs: &'a [FighterRef], setup: &MatchSetup) -> Result<Vec<&'a FighterRef>, String> {
    let ids = picked(setup)?;
    if refs.len() != ids.len() || refs.len() > mvs_sim::setup::MAX_PLAYERS {
        return Err(REPLAY_FIGHTER_INVALID.into());
    }
    let mut sorted: Vec<_> = refs.iter().collect();
    sorted.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    if sorted.iter().zip(ids).any(|(pin, id)| !pin.valid() || pin.id != id) {
        return Err(REPLAY_FIGHTER_INVALID.into());
    }
    Ok(sorted)
}

/// The browser checks metadata. Defer expensive assets and scripts until Watch.
pub(crate) fn available(data: &Path, refs: &[FighterRef], setup: &MatchSetup) -> Result<(), ReplayProblem> {
    let mut live = None;
    for pin in checked(refs, setup)? {
        let cached = mod_cache::lookup(data, "fighter", &pin.id, &pin.revision);
        if cached.is_some_and(|p| cached_header(&p).is_ok_and(|row| matches(&row, pin))) {
            continue;
        }
        let catalog = live.get_or_insert_with(|| enabled(data, refs));
        if !catalog.rows.iter().any(|r| matches(r, pin)) {
            return Err(ReplayProblem::Fighter {
                id: pin.id.clone(),
                name: pin.name.clone(),
                revision: pin.revision.clone(),
            });
        }
    }
    Ok(())
}

pub(crate) fn resolve(data: &Path, refs: &[FighterRef], setup: &MatchSetup) -> Result<Held, String> {
    let mut live = None;
    let mut catalog = Catalog::default();
    let mut active = Selection::new();
    super::rig::cache_at(data);
    for pin in checked(refs, setup)? {
        let cached = mod_cache::lookup(data, "fighter", &pin.id, &pin.revision).and_then(|p| cached_header(&p).ok());
        let load = |row: Header| {
            let entry = exact(&row, pin, setup).ok()?;
            Some((row, entry))
        };
        let (row, entry) = cached
            .and_then(load)
            .or_else(|| {
                let catalog = live.get_or_insert_with(|| enabled(data, refs));
                let i = catalog.rows.iter().position(|row| matches(row, pin))?;
                load(catalog.rows.swap_remove(i))
            })
            .ok_or_else(|| replay_fighter_missing(&pin.id, &pin.revision))?;
        active.push(Arc::new(entry))?;
        catalog.rows.push(row);
    }
    active.finish(Arc::new(catalog), setup).map(Held::loaded)
}

#[cfg(test)]
mod tests {
    use super::super::online::tests::{Data, setup};
    use super::*;
    use std::fs;

    const ALT: &str = "mod.example.brook";
    const SCRIPT: &str = "mod.example.spark";
    const MODEL: &str = "mod.example.rivet";

    fn variant(base: &str) -> String {
        format!("format=2\nid='{ALT}'\nname='Alternate'\nversion=1\n[variant]\nbase='{base}'\n")
    }

    fn with_variant(name: &str, opponent: &str) -> Data {
        let data = Data::new(name, &["brook", opponent]);
        let file = data.0.join("mods/brook/fighter.toml");
        fs::remove_dir_all(file.parent().unwrap()).unwrap();
        fs::create_dir(file.parent().unwrap()).unwrap();
        fs::write(&file, variant("shaggy")).unwrap();
        data
    }

    #[test]
    fn variant_replays_keep_the_original_pick_and_only_approved_revisions() {
        let data = with_variant("replay-alt", "eclipse");
        let file = data.0.join("mods/brook/fighter.toml");
        let pair = setup(ALT, ALT);
        let mut plan = Plan::installed(&data.0, false).unwrap().select(&pair).unwrap();
        let refs = pins(&plan, &pair).unwrap();
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].id, ALT);
        // The first format 4 recordings used this variant's online hash.
        let (bytes, source) = mvs_fighter_format::author::load(&file).unwrap();
        let mut manifest: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let fields = manifest.as_object_mut().unwrap();
        fields.remove("name");
        fields.remove("version");
        fields.insert("perks".into(), serde_json::json!([]));
        let legacy = |numerics: u32| {
            use sha2::{Digest, Sha256};
            let mut play = Sha256::new();
            play.update(b"mvs-fighter:variant:1\0");
            play.update(mvs_pak::setup::build_id().unwrap());
            play.update([0]);
            play.update(1_212_780_478_003_u64.to_le_bytes());
            play.update(numerics.to_le_bytes());
            play.update(manifest.to_string());
            play.update((source.len() as u64).to_le_bytes());
            play.update(source.as_bytes());
            let mut old = refs.clone();
            old[0].play = hex(&play.finalize().into());
            old
        };
        let old = legacy(7);
        assert!(resolve(&data.0, &old, &pair).is_ok(), "the previous numerics version");
        assert!(resolve(&data.0, &legacy(3), &pair).is_ok(), "the first variant recording");
        assert!(resolve(&data.0, &legacy(2), &pair).is_err(), "before variants existed");
        // New recordings do not change with the online compatibility hash.
        Arc::make_mut(&mut Arc::make_mut(&mut plan.0)[0]).play[0] ^= 1;
        assert_eq!(pins(&plan, &pair).unwrap(), refs);
        let mut changed = refs.clone();
        changed[0].play = "00".repeat(32);
        assert!(resolve(&data.0, &changed, &pair).is_err());
        fs::remove_dir_all(data.0.join("mods/eclipse")).unwrap();
        assert!(available(&data.0, &refs, &pair).is_ok());
        let load = || resolve(&data.0, &refs, &pair);
        assert_eq!(load().unwrap().select(&pair).unwrap().base_key(ALT), Some("shaggy"));
        assert!(resolve(&data.0, &refs, &setup("shaggy", "shaggy")).is_err());
        assert!(resolve(&data.0, &[refs[0].clone(), refs[0].clone()], &pair).is_err());
        assert!(resolve(&data.0, &[], &pair).is_err());
        let settings = data.0.join("fighters.json");
        let approved = fs::read(&settings).unwrap();
        fs::write(&settings, r#"{"on":false,"enabled":["mod.example.brook"]}"#).unwrap();
        remember(&data.0, &refs, &pair);
        assert!(available(&data.0, &refs, &pair).is_err() && load().is_err());
        fs::write(&settings, approved).unwrap();
        fs::write(&file, variant("taz")).unwrap();
        remember(&data.0, &refs, &pair);
        assert!(load().is_err(), "a swapped source cannot supply the recorded revision");
        fs::write(&file, variant("shaggy")).unwrap();
        remember(&data.0, &refs, &pair);
        fs::write(&file, variant("taz")).unwrap();
        fs::write(&settings, b"broken settings").unwrap();
        assert!(available(&data.0, &refs, &pair).is_ok());
        let held = load().unwrap();
        assert!(resolve(&data.0, &old, &pair).is_ok(), "the old recording uses the approved archive");
        assert_eq!(fs::read(&settings).unwrap(), b"broken settings");
        let copy = mod_cache::lookup(&data.0, "fighter", ALT, &refs[0].revision).unwrap();
        fs::write(copy.join("fighter.toml"), variant("taz")).unwrap();
        assert!(load().is_err(), "revalidate cached bytes on Watch");
        assert!(resolve(&data.0, &old, &pair).is_err(), "legacy pins still check the archived bytes");
        assert_eq!(held.select(&pair).unwrap(), plan, "the admitted match holds its bytes");
    }

    #[test]
    fn a_replay_checks_loaded_script_and_pictures_as_well_as_each_gameplay_pin() {
        let data = Data::new("replay-assets", &["spark", "rivet"]);
        let pair = setup(SCRIPT, MODEL);
        let plan = Plan::installed(&data.0, false).unwrap().select(&pair).unwrap();
        let refs = pins(&plan, &pair).unwrap();
        let load = || resolve(&data.0, &refs, &pair);
        assert_eq!(load().unwrap().select(&pair).unwrap(), plan);
        for i in 0..3 {
            let mut changed = refs.clone();
            let field = match i {
                0 => &mut changed[0].revision,
                1 => &mut changed[0].play,
                _ => &mut changed[0].visual,
            };
            *field = "00".repeat(32);
            assert!(resolve(&data.0, &changed, &pair).is_err());
        }
        let wasm = data.0.join("mods/spark/fighter.wasm");
        let script = fs::read(&wasm).unwrap();
        let mut changed = script.clone();
        changed.extend_from_slice(&[0, 3, 2, b'x', b'y']);
        fs::write(&wasm, changed).unwrap();
        assert!(load().is_err());
        fs::write(&wasm, script).unwrap();
        let solo = setup(SCRIPT, "shaggy");
        remember(&data.0, &pins(&plan, &solo).unwrap(), &solo);
        fs::remove_dir_all(data.0.join("mods/spark")).unwrap();
        assert_eq!(load().unwrap().select(&pair).unwrap(), plan, "mix cached and enabled fighters");
        fs::write(data.0.join("mods/rivet/fighter.portrait.png"), b"new optional picture").unwrap();
        assert!(load().is_err());
    }

    #[test]
    fn costume_picks_share_one_copy_but_a_changed_sound_needs_its_own() {
        let data = Data::new("replay-costumes", &["rivet"]);
        let dir = data.0.join("mods/rivet");
        let path = dir.join("fighter.toml");
        let manifest = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{manifest}\n[[costumes]]\nid='night'\nname='Night'\n")).unwrap();
        fs::copy(dir.join("fighter.glb"), dir.join("fighter.night.glb")).unwrap();
        let pair = setup(MODEL, MODEL);
        let mut mixed = pair.clone();
        mixed.players[1].skin = Some("night".into());
        let save = |setup: &MatchSetup| {
            let plan = Plan::installed(&data.0, false).unwrap().select(setup).unwrap();
            let refs = pins(&plan, setup).unwrap();
            remember(&data.0, &refs, setup);
            let path = mod_cache::lookup(&data.0, "fighter", MODEL, &refs[0].revision).unwrap();
            (refs, path)
        };
        let (default, first) = save(&pair);
        let (night, second) = save(&mixed);
        assert_eq!(default[0].play, night[0].play);
        assert_ne!(default[0].revision, night[0].revision);
        assert_eq!(first, second);

        let path = dir.join("fighter.wav");
        let mut wav = fs::read(&path).unwrap();
        *wav.last_mut().unwrap() ^= 1;
        fs::write(path, wav).unwrap();
        let (changed, third) = save(&mixed);
        assert_eq!(changed[0].play, night[0].play);
        assert_ne!(changed[0].visual, night[0].visual);
        assert_ne!(first, third);
        fs::remove_dir_all(dir).unwrap();
        for (setup, refs) in [(&pair, &default), (&mixed, &night), (&mixed, &changed)] {
            let held = resolve(&data.0, refs, setup).unwrap();
            assert_eq!(pins(&held.select(setup).unwrap(), setup).unwrap(), *refs);
        }
    }

    #[test]
    fn record_and_seek_a_variant_and_a_script_after_removal() {
        use crate::app::MatchKind;
        use crate::replay::{
            file::ReplayKind,
            play::{self, Playback, Played},
            record::{Begin, Recorder},
        };
        use mvs_sim::InputState;
        let root = std::env::var_os("MVS_STORE").map_or_else(mvs_store::dev_store_dir, std::path::PathBuf::from);
        let Ok(store) = mvs_store::Store::open(root) else {
            eprintln!("skip: no store; replay simulation not checked");
            return;
        };
        let data = with_variant("replay-roundtrip", "spark");
        let mut key = super::super::tests::key(Plan::default(), ALT, SCRIPT);
        key.packages = Plan::installed(&data.0, false).unwrap().select(&key.setup).unwrap();
        let mut world = key.bind(key.data(&store).unwrap(), &store).unwrap();
        let begin = Begin {
            kind: ReplayKind::Custom,
            setup: key.setup.clone(),
            seed: key.seed,
            stage: key.stage.clone(),
            map: None,
            weather: mvs_protocol::weather::Weather::DEFAULT,
            me: 0,
            names: vec!["a".into(), "b".into()],
            content: "test".into(),
            data: data.0.clone(),
        };
        let mut recorder = Recorder::for_match(begin, &world, Some(&key.packages)).unwrap();
        assert!(recorder.persists());
        let mut hashes = Vec::new();
        for i in 0..1300 {
            world.events.clear();
            let inputs = [
                InputState { jump: i % 99 == 9, attack: i % 41 == 12, ..Default::default() },
                InputState { attack: i % 31 == 21, special: i % 51 == 7, ..Default::default() },
            ];
            world.step(&inputs);
            recorder.push(&inputs, &world);
            if matches!(i, 744 | 1299) {
                hashes.push(record::hash(&world));
            }
        }
        let file = recorder.finish(&world, None).unwrap();
        assert_eq!(file.header.dependencies.fighters.len(), 2);
        let path = record::write_now(&file, &data.0.join(crate::replay::REPLAY_DIR)).unwrap();
        record::settle();
        fs::remove_dir_all(data.0.join("mods")).unwrap();
        let start = play::start_of_in(&path, "test", &data.0).unwrap();
        let MatchKind::Playback { file: Some(replay) } = start.kind else { panic!("expected playback") };
        assert_eq!(start.setup, key.setup);
        key.packages = start.fighters.unwrap().select(&start.setup).unwrap();
        key.setup = start.setup;
        key.seed = start.seed;
        key.stage = start.stage;
        let mut again = key.bind(key.data(&store).unwrap(), &store).unwrap();
        assert_eq!(mvs_sim::package::roster_key(&again, again.players[0]), ALT);
        let mut playing = Playback::new(*replay);
        let mut inputs = Vec::new();
        while playing.tick(&mut again, &mut [], &mut inputs) == Played::Stepped {}
        assert_eq!(playing.checked(), file.hashes.len());
        assert_eq!(record::hash(&again), hashes[1]);
        playing.seek_to(&mut again, &mut [], 745);
        while playing.seek_steps(&mut again, &mut [], &mut inputs, 60).is_some() {}
        assert_eq!(playing.ticks(), 745);
        assert_eq!(record::hash(&again), hashes[0]);
        while playing.tick(&mut again, &mut [], &mut inputs) == Played::Stepped {}
        assert_eq!(playing.checked(), file.hashes.len());
        assert_eq!(record::hash(&again), hashes[1]);
    }
}
