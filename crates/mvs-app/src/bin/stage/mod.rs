//! The installed game's offline stage tools. Only an explicit preview or trial activates a package.

mod examples;
mod preview;
mod trial;
mod watch;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use examples::create;
use mvs_app::launcher::{archive, setup_os};
use mvs_release::zip;
use mvs_render::scenery::layout as scenery;
use mvs_stage::package::{self, Package};
use mvs_store::Store;
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const HELP: &str = "\
mvs stage new <folder> [--id <id>] [--name <title>] [--example landing|blank|switchyard|moonbridge]
    Make a playable stage. Choose blank for a deck and sky made from editable blocks.
    Use a fresh folder. By default the lower-case folder name is the ID.
mvs stage assets [filter]
    Find local object names, material slots, dimensions in cm, audio events and fighter keys.
mvs stage check <folder> [--source-only]
    Validate the source and, when available, the imported objects.
mvs stage preview <folder> --out <dir> [--view card|fly|match] [--tick <n>] [--overlay]
    Write a card or fly-through frame, or a match screenshot. A tick is 1/60 s.
    Fly accepts --frames <1..600> to write consecutive PNGs from the chosen tick.
    --watch <seconds> makes a live HTML preview. Match accepts --hazards and --fighters <keys>.
mvs stage trial <folder> [--ticks <n>] [--shape 1v1,2v2,4v4,ffa8] [--seed <n>] [--script <file>]
    Play bots or scripted inputs twice, with hazards off and on. Recheck every tick after rewind.
    A new folder includes an example trial.json. Use --script to run it.
    Use --fighters <keys> for a comma-separated roster or --watch <seconds> to rerun on edits.
mvs stage pack <folder> <output.zip>
    Recheck, pack just the referenced files, then verify the archive with the launcher.
All commands return JSON. A failure sets a nonzero exit code.
Use --store <dir> to read another import, or --data <dir> for another launcher profile.
";

pub(super) fn main(args: Vec<String>) -> ExitCode {
    if args.is_empty() || args[0] == "help" || args.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let (ok, body) = match run(&args) {
        Ok(v) => (true, v),
        Err(e) => (false, json!({"error":e.to_string()})),
    };
    println!("{}", json!({"schema":1,"command":args[0],"ok":ok,"result":body}));
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[derive(Default)]
struct Options<'a> {
    args: Vec<&'a str>,
    flags: BTreeMap<&'a str, &'a str>,
}

impl<'a> Options<'a> {
    fn parse(args: &'a [String]) -> Result<Self> {
        let allowed: &[&str] = match args[0].as_str() {
            "new" => &["--id", "--name", "--example"],
            "assets" | "pack" => &[],
            "check" => &["--source-only"],
            "preview" => &["--out", "--view", "--tick", "--frames", "--overlay", "--watch", "--hazards", "--fighters"],
            "trial" => &["--ticks", "--shape", "--seed", "--script", "--watch", "--fighters"],
            other => return Err(format!("unknown stage command {other}, see mvs stage --help").into()),
        };
        let mut options = Self::default();
        let mut it = args[1..].iter().map(String::as_str);
        while let Some(k) = it.next() {
            if !k.starts_with("--") {
                options.args.push(k);
                continue;
            }
            if !allowed.contains(&k) && !matches!(k, "--data" | "--store") {
                return Err(format!("stage {} has no option {k}", args[0]).into());
            }
            let v = match k {
                "--source-only" | "--overlay" | "--hazards" => "",
                _ => it
                    .next()
                    .filter(|s| !s.starts_with("--") && !s.is_empty())
                    .ok_or_else(|| format!("{k}: missing value"))?,
            };
            if options.flags.insert(k, v).is_some() {
                return Err(format!("{k} given twice").into());
            }
        }
        Ok(options)
    }

    fn get(&self, flag: &str) -> Option<&'a str> {
        self.flags.get(flag).copied()
    }

    fn fighters(&self, script: Option<Vec<String>>) -> Result<Vec<String>> {
        use mvs_protocol::{
            lobby_rules::MAX_LOBBY_PLAYERS,
            roster::{CHARACTERS, DEFAULT_CHARACTER},
        };
        let keys = self
            .get("--fighters")
            .map(|s| s.split(',').map(str::to_owned).collect())
            .or(script)
            .unwrap_or_else(|| vec![DEFAULT_CHARACTER.to_owned()]);
        if !(1..=MAX_LOBBY_PLAYERS).contains(&keys.len()) {
            return Err(format!("choose from 1 to {MAX_LOBBY_PLAYERS} fighters").into());
        }
        if let Some(key) = keys.iter().find(|k| !CHARACTERS.contains(&k.as_str())) {
            return Err(format!("unknown fighter {key}, use a roster key from stage assets").into());
        }
        Ok(keys)
    }

    fn store(&self) -> PathBuf {
        if let Some(path) = self.get("--store") {
            return path.into();
        }
        let data = mvs_settings::data_dir(self.get("--data").map(Path::new));
        setup_os::store_dir(&setup_os::data_root(&mvs_settings::Settings::load(&data), &data))
    }
}

fn run(args: &[String]) -> Result<Value> {
    let o = Options::parse(args)?;
    let cmd = args[0].as_str();
    if cmd == "assets" && o.args.len() <= 1 {
        return assets(&Store::open(o.store())?.base(), o.args.first().copied().unwrap_or(""));
    }
    if cmd == "assets" || o.args.len() != if cmd == "pack" { 2 } else { 1 } {
        return Err(format!("wrong number of paths for stage {cmd}, see mvs stage --help").into());
    }
    let folder = Path::new(o.args[0]);
    if cmd == "new" {
        let title = folder.file_name().and_then(|s| s.to_str()).ok_or("choose a new folder name")?;
        let key = title.to_ascii_lowercase().replace([' ', '-'], "_");
        create(
            folder,
            o.get("--id").unwrap_or(&key),
            o.get("--name").unwrap_or(title),
            o.get("--example").unwrap_or("landing"),
        )?;
        let p = read(folder)?;
        return Ok(json!({"folder":folder,"id":p.id,"name":p.name,"revision":p.revision}));
    }
    if cmd == "preview" {
        return preview::run(folder, &o.store(), &o);
    }
    if let Some(seconds) = o.get("--watch") {
        return watch::run(folder, seconds.parse()?, o.get("--script").map(Path::new), None);
    }
    let p = read(folder)?;
    if cmd == "trial" {
        return trial::run(&Store::open(o.store())?.base(), p, &o);
    }
    let source_only = o.get("--source-only").is_some();
    if source_only && o.get("--store").is_some() {
        return Err("choose --store or --source-only".into());
    }
    let store =
        (!source_only).then(|| o.store()).filter(|s| s.join("store.json").is_file() || o.get("--store").is_some());
    let mut pending = vec!["device preview", "trial"];
    let teams = if let Some(store) = &store {
        Some(trial::teams(&validate(&Store::open(store)?.base(), &p, &[])?.stage))
    } else {
        pending.push("local import");
        None
    };
    let layout = &p.layout;
    let bytes = p.files.values().map(|b| b.len()).sum::<usize>();
    let scene = p.scene.as_ref();
    let draws = scene.map(|s| s.draws(&p.files)).transpose()?.unwrap_or_default();
    let tracks = scene.map_or(0, |s| s.nodes.iter().filter(|n| !n.track.is_empty()).count());
    let particles = scene.map_or(&[][..], |s| s.particles.as_slice());
    let skinned = draws.iter().filter_map(|d| d.animation.as_ref()).filter(|a| a.is_skinned()).count();
    let mut report = json!({
        "folder":folder, "id":p.id, "name":p.name, "version":p.version, "author":p.author,
        "revision":p.revision, "gameplay":p.gameplay, "presentation":p.presentation, "digest":p.digest,
        "blank":layout.blank, "base":(!layout.blank).then_some(&layout.base),
        "start_tags":mvs_stage::START_STYLES, "teams":teams, "checked_import":store.is_some(),
        "pending":pending, "resources":{"bytes":bytes, "files":p.files.len(), "pieces":layout.pieces.len(),
            "platforms":layout.platforms.len(), "solids":layout.solids.len(),
            "lights":layout.lights.len()+scene.map_or(0,|s|s.lights.len()),
            "node_tracks":tracks, "particle_emitters":particles.len(),
            "max_particles":particles.iter().map(|e|e.capacity()).sum::<usize>(),
            "pbr_draws":draws.iter().filter(|d|d.pbr.is_some()).count(),
            "animated_draws":draws.iter().filter(|d|d.animation.is_some()).count(), "skinned_draws":skinned,
            "stage_objects":p.logic.as_ref().map_or(0,|l|l.objects.len()),
            "sound_sources":p.audio.sources().count()+usize::from(p.audio.music.is_some()),
            "script_bytes":p.script.as_ref().map_or(0,|s|s.len()),"scene_draws":draws.len(),
            "scene_triangles":draws.iter().map(|d|d.geometry.indices.len()/3).sum::<usize>(),
            "waypoints":layout.waypoints.len(), "spawns":layout.spawns.len(), "respawns":layout.respawns.len()}
    });
    if cmd == "pack" {
        report["archive"] = pack(&p, Path::new(o.args[1]))?;
    }
    Ok(report)
}

fn read(folder: &Path) -> Result<Package> {
    let p = package::load(folder)?;
    mvs_ui::menu::weather::check_layout(&p.layout)?;
    Ok(p)
}

fn validate(store: &Store, p: &Package, fighters: &[&str]) -> Result<mvs_data::GameData> {
    scenery::check_layout(store, &p.layout)?;
    scenery::check_scene(store, p)?;
    let mut data = mvs_data::GameData::load(store, fighters, &p.layout.base)?;
    let bounds = scenery::PieceBounds::read(store, &p.layout)?;
    mvs_stage::apply(&mut data, &p.layout, &|piece| bounds.get(&p.layout, piece))?;
    // Check and pack run before the game has an active stage library. Give the
    // start checks the same initial collision switches as a prepared match.
    if p.logic.is_some() {
        data.stage.replay_package = Some(std::sync::Arc::new(p.clone()));
    }
    if !mvs_ui::bundle::small_starts(&data.stage) {
        return Err("give each team style separate, grounded starts and respawns for two to four players".into());
    }
    Ok(data)
}

fn assets(store: &Store, filter: &str) -> Result<Value> {
    let needle = filter.to_lowercase();
    let matches = |s: &str| s.to_lowercase().contains(&needle);
    let mut pieces = Vec::new();
    let mut meshes = BTreeMap::new();
    let mut materials = BTreeMap::new();
    let mut effects = Vec::new();
    let mut blocks = BTreeMap::new();
    for stage in scenery::stage_keys(store)? {
        let keys: Vec<_> =
            scenery::blocks(store, &stage)?.into_iter().filter(|k| matches(&stage) || matches(k)).collect();
        if !keys.is_empty() {
            blocks.insert(stage.clone(), keys);
        }
        for item in scenery::effects(store, &stage)? {
            if matches(&stage) || matches(&item.name) {
                effects
                    .push(json!({"stage":stage,"instance":item.name,"loc":item.loc,"rot":item.rot,"scale":item.scale}));
            }
        }
        for item in scenery::palette(store, &stage)? {
            if !matches(&stage)
                && !matches(&item.name)
                && !matches(&item.mesh)
                && !item.materials.iter().flatten().any(|s| matches(s))
            {
                continue;
            }
            if !meshes.contains_key(&item.mesh) {
                let b = scenery::mesh_bounds(store, &item.mesh)?;
                meshes.insert(item.mesh.clone(), json!({"origin":b.origin,"size":b.extent.map(|d| d*2.0)}));
            }
            for name in item.materials.iter().flatten() {
                let path = name.split_once('?').map_or(name.as_str(), |v| v.0);
                if !materials.contains_key(path)
                    && let Some(info) = scenery::surface_info(store, path)?
                {
                    materials.insert(path.to_owned(), info);
                }
            }
            pieces.push(json!({"stage":stage, "instance":item.name, "mesh":item.mesh,"materials":item.materials,
                "movable":item.movable,"floating":item.floating,"loc":item.loc,"rot":item.rot,"scale":item.scale}));
        }
    }
    let events = |list: &'static [&'static str]| list.iter().copied().filter(|s| matches(s)).collect::<Vec<_>>();
    Ok(json!({"pieces":pieces,"meshes":meshes,"materials":materials,"effects":effects,"blocks":blocks,
        "loops":events(mvs_stage::audio::LOOPS),"cues":events(mvs_stage::audio::CUES),
        "fighters":events(&mvs_protocol::roster::CHARACTERS)}))
}

/// The launcher's ZIP checks run in an empty profile, with no route to a player's switches or files.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
        // Parallel trials can observe the same Windows clock reading.
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mvs-stage-{}-{nonce}-{id}", std::process::id()));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn pack(p: &Package, to: &Path) -> Result<Value> {
    if !to.extension().is_some_and(|s| s.eq_ignore_ascii_case("zip")) {
        return Err("choose a .zip output file".into());
    }
    if to.try_exists()? {
        return Err(format!("{} already exists, choose another archive name", to.display()).into());
    }
    let parent = to.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if let Some(folder) = &p.folder
        && parent.canonicalize()?.starts_with(folder.canonicalize()?)
    {
        return Err("save the ZIP outside the stage's source folder".into());
    }
    let temp = Scratch::new()?;
    let path = temp.0.join("stage.zip");
    let entries: Vec<_> = p
        .files
        .iter()
        .map(|(name, data)| zip::Entry { name: format!("{}/{name}", p.id), data: data.to_vec(), executable: false })
        .collect();
    let bytes = zip::write(&entries)?;
    drop(entries);
    fs::write(&path, &bytes)?;
    let batch = archive::unpack(&temp.0, &path)?;
    if !batch.failed.is_empty() || !batch.left.is_empty() {
        return Err(format!("archive rejected: {:?} {:?}", batch.failed, batch.left).into());
    }
    let [root] = batch.files.as_slice() else {
        return Err("expected one stage in the archive".into());
    };
    let folder = if root.is_dir() { root.as_path() } else { root.parent().ok_or("stage manifest has no folder")? };
    let reopened = package::load(folder)?;
    if reopened.revision != p.revision || reopened.files != p.files {
        return Err("stage files differ after installation".into());
    }
    let mut out = File::create_new(to).map_err(|e| format!("{}: {e}", to.display()))?;
    if let Err(e) = out.write_all(&bytes).and_then(|()| out.sync_all()) {
        drop(out);
        let _ = fs::remove_file(to);
        return Err(format!("{}: {e}", to.display()).into());
    }
    Ok(json!({"path":to, "bytes":bytes.len(),"verified":true}))
}
