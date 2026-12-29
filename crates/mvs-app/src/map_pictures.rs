//! (the port's own) The custom maps' pictures: a shot of each custom map's composed stage, made on the player's
//! machine from their own store (never shipped: the game's material) and kept beside the store's packs in
//! `<store>/map-pictures/<map>-<key>.png`. The key holds what the shot is made of (the store's packs, the layout, the
//! program's version and the shot's own version), so a new import, a changed layout or a new release makes it again
//! and a layout added later gets its picture with no work of its own.
//!
//! The shot is the stage select backdrop's stage (`backdrop::BackdropHost`, its weather the map's default, a fixed
//! seed) drawn through a still camera on a renderer of its own, in a process of its own (`mvs --map-pictures`, below
//! normal priority, in a job that ends with the game): the game's frames neither load nor draw it. The game starts
//! that process when its store opens and a picture is missing; until a picture's file is there, and when its file
//! does not read, its map's picture draws its base map's (`mvs_render::assets::Assets::set_map_picture`), and it
//! swaps in once the process has ended and the picture is on the GPU. A match does not run beside it: one that
//! starts ends it ([`MapPictures::pause`]) and the next menu frame starts it again. A failed maker leaves a mark
//! in the folder. Slow batches get another chance on the next launch. A scripted run waits for
//! it, so its frames are the same each run.
//!
//! The holidays' news page's picture is made the same way (`NEWS`): a beta stage (`map_pictures::NEWS_STAGE`) with
//! its Christmas decorations, at night in the snow, at the news page's shape. The launcher's Home picture
//! (`launcher/fort.rs`) is kept in the same folder, by the same key ([`store_key`]) and [`save`].

use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use mvs_protocol::weather::{SkyPick, TimePick, Weather};
use mvs_render::Renderer;
use mvs_render::assets::Assets;
use mvs_render::gpu::{Gpu, TexDesc, TexKind, TexViews};
use mvs_render::map_pictures::{NEWS_HOLIDAYS, NEWS_SIZE, NEWS_STAGE, SIZE};
use mvs_render::renderer::Passes;
use mvs_ui::menu::scene::Backdrop;

use crate::backdrop::{Ask, BackdropHost, MapStage};
use crate::{Error, Result};

/// The pictures' folder in the store's (the import's store cleaning touches only its own file names).
pub const FOLDER: &str = "map-pictures";
/// The shot's own version: a change to how it is taken (its camera, its size, its frames) makes every picture again.
const SHOT_VERSION: u32 = 4;
/// The frames the stage runs before the shot (60 a second): its scenery, its particles and the weather settled.
const FRAMES: u32 = 90;
/// The last frames drawn (the post chain's eye adaptation settles over its frames); the ones before only step.
const DRAWN: u32 = 10;
/// The shot's view: the match camera's at the stage's starts, this many times its zoom (under 1 widens), kept
/// inside the blast box, so the stage fills the picture's width as the build's MapBG_* pictures have their stage.
const ZOOM: f64 = 1.0;
/// The shot's weather and effects seed: the same pixels each time a picture is made.
const SEED: u32 = 1;
/// The step of a frame (s).
const STEP: f64 = 1.0 / 60.0;
/// The longest the maker runs beside the menus before it is ended as hung (it takes about 1 s a map).
const LIVE_TIMEOUT: Duration = Duration::from_secs(120);
/// Limit both the command line and the work covered by one timeout.
const PICTURES_PER_JOB: usize = 16;
/// The longest a scripted run waits for it before it goes on with the base pictures.
const SCRIPTED_TIMEOUT: Duration = Duration::from_secs(30);
/// A temp file of another maker's older than this is left over from one that ended mid-write.
const STALE_TMP: Duration = Duration::from_secs(60);

/// The `--map` of the holidays' news card's picture.
pub const NEWS: &str = "news_holidays";
/// The news picture's view: nearer than the match camera, the decorated stage filling it.
const NEWS_ZOOM: f64 = 1.25;
/// The news picture's weather: night, snowing.
const NEWS_WEATHER: Weather = Weather::new(TimePick::Night, SkyPick::Snow);

/// The process's flag (`mvs --map-pictures`).
pub const FLAG: &str = "--map-pictures";

/// A 64-bit FNV-1a hash of `parts`, each ended by a zero byte.
fn fnv(parts: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for &b in p.as_bytes().iter().chain(&[0]) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// The key of a picture made from `store`: its packs, `parts` (what else the shot is drawn from and how) and the
/// program's version.
pub fn store_key(store: &mvs_store::Store, parts: &[&str]) -> String {
    let mut packs: Vec<String> = store.manifest().kinds.iter().map(|(k, r)| format!("{k}={}", r.file)).collect();
    // A cached picture must not keep showing cosmetics from another profile.
    packs.push("layer".to_owned());
    if let Some(layer) = store.mods_layer() {
        packs.extend(layer.kinds.iter().map(|(k, r)| format!("{k}={}", r.file)));
    }
    let packs = packs.join(",");
    let all: Vec<&str> = std::iter::once(packs.as_str()).chain(parts.iter().copied()).collect();
    format!("{:016x}", fnv(&[all.as_slice(), &[mvs_version::VERSION]].concat()))
}

/// The key of a layout's picture made from `store`: what the shot is drawn from and how.
pub fn key(store: &mvs_store::Store, layout: &mvs_stage::Layout) -> String {
    let mut shot = format!("{SHOT_VERSION} {SIZE} {FRAMES} {DRAWN} {ZOOM} {SEED}");
    if let Some(package) = mvs_stage::package::lookup(&layout.key) {
        // The script can move visible scenery too.
        shot.push_str(&package.digest);
    }
    let layout = serde_json::to_string(layout).unwrap_or_default();
    store_key(store, &[&layout, &shot])
}

/// The key of the holidays' news picture made from `store`.
fn news_key(store: &mvs_store::Store) -> String {
    let shot =
        format!("{SHOT_VERSION} {NEWS_SIZE:?} {FRAMES} {DRAWN} {NEWS_ZOOM} {SEED} {NEWS_STAGE} {NEWS_WEATHER:?}");
    store_key(store, &[NEWS, &shot])
}

/// The file of map `map`'s picture of key `key` in the store at `store_dir`.
pub fn file(store_dir: &Path, map: &str, key: &str) -> PathBuf {
    store_dir.join(FOLDER).join(format!("{map}-{key}.png"))
}

/// The mark of a maker that failed on the pictures `files` (their names hashed) in the store at `store_dir`.
fn failed_mark(store_dir: &Path, files: &[PathBuf]) -> PathBuf {
    let mut names: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
    names.sort_unstable();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    // Previous markers include timeouts while reading the whole library.
    store_dir.join(FOLDER).join(format!("failed-batch-{:016x}", fnv(&names)))
}

/// A custom map's picture as the game wants it.
#[derive(Clone, Debug)]
struct Wanted {
    map: String,
    /// Its picture's name (`mvs_render::map_pictures::name`).
    picture: String,
    /// Its base map's picture's entry, drawn until the file is there.
    base: String,
    file: PathBuf,
}

/// The maker process at work.
#[derive(Debug)]
struct Maker {
    child: Child,
    /// Holds the child: the game's end ends it, as does `kill`.
    job: crate::import::job::Job,
    since: Instant,
    /// Next index in the request list after this job completes.
    through: usize,
}

impl Maker {
    /// Ended now (its job's processes) and reaped.
    fn kill(mut self) {
        self.job.kill();
        let _ = self.child.wait();
        self.job.reaped();
    }
}

/// The game's side: the pictures registered with the assets, the maker started for the missing ones and its end
/// taken.
#[derive(Debug, Default)]
pub struct MapPictures {
    wanted: Vec<Wanted>,
    store_dir: PathBuf,
    data: PathBuf,
    adapter: Option<String>,
    maker: Option<Maker>,
    next: usize,
    priority: Vec<String>,
    changed: Option<Instant>,
    /// The maker was ended for a match: the next menu frame starts it again.
    resume: bool,
    retry_later: bool,
}

impl MapPictures {
    /// The custom maps of `bundle` registered with `assets` (each its file when made, else its base map's picture)
    /// and the holidays' news picture (else the build's own holiday card's), and the maker started (on `adapter`)
    /// when a file is missing.
    pub fn start(assets: &Assets, bundle: &mvs_ui::bundle::Bundle, adapter: Option<&str>, data: &Path) -> MapPictures {
        let store = assets.store();
        let mut wanted: Vec<Wanted> = bundle
            .custom_map_pictures()
            .into_iter()
            .filter_map(|(map, picture, base)| {
                let layout = mvs_stage::layout_of_map(&map)?;
                let file = file(store.dir(), &map, &key(store, &layout));
                Some(Wanted { map, picture, base, file })
            })
            .collect();
        if let Some(base) = mvs_ui::menu::widgets::promo::holidays_base_picture(bundle) {
            let file = file(store.dir(), NEWS, &news_key(store));
            wanted.insert(0, Wanted { map: NEWS.to_string(), picture: NEWS_HOLIDAYS.to_string(), base, file });
        }
        let mut p = MapPictures {
            wanted,
            store_dir: store.dir().to_path_buf(),
            data: data.to_owned(),
            adapter: adapter.map(str::to_string),
            maker: None,
            next: 0,
            priority: Vec::new(),
            changed: None,
            resume: false,
            retry_later: false,
        };
        p.launch(assets);
        p
    }

    /// Each picture registered and the maker started when one is missing, unless it failed on these before.
    fn launch(&mut self, assets: &Assets) {
        let missing = self.register(assets);
        if missing == 0 {
            return;
        }
        let mark = failed_mark(&self.store_dir, &self.missing_files());
        if mark.is_file() {
            eprintln!(
                "mvs: the custom maps' pictures: {missing} missing; the maker failed on them before ({}): not started",
                mark.display()
            );
            return;
        }
        if !self.priority.is_empty() {
            self.wanted[self.next..]
                .sort_by_cached_key(|w| self.priority.iter().position(|name| name == &w.map).unwrap_or(usize::MAX));
        }
        let batch: Vec<_> = self
            .wanted
            .iter()
            .enumerate()
            .skip(self.next)
            .filter(|(_, w)| !w.file.is_file())
            .take(PICTURES_PER_JOB)
            .collect();
        let Some(&(last, _)) = batch.last() else {
            self.mark_failed();
            return;
        };
        let maps: Vec<&str> = batch.iter().map(|(_, w)| w.map.as_str()).collect();
        match spawn(&self.store_dir, &self.data, self.adapter.as_deref(), &maps) {
            Ok(mut m) => {
                eprintln!("mvs: the custom maps' pictures: {missing} to make");
                m.through = last + 1;
                self.maker = Some(m);
            }
            Err(e) => eprintln!("mvs: the custom maps' pictures: the maker did not start: {e}"),
        }
    }

    // A previous failure must not block recreating another stage's deleted thumbnail.
    fn missing_files(&self) -> Vec<PathBuf> {
        self.wanted.iter().filter(|w| !w.file.is_file()).map(|w| w.file.clone()).collect()
    }

    /// Each picture registered with its file when it is there; the count still missing.
    fn register(&self, assets: &Assets) -> usize {
        let mut missing = 0;
        for w in &self.wanted {
            let made = w.file.is_file();
            assets.set_map_picture(&w.picture, &w.base, made.then_some(w.file.as_path()));
            missing += usize::from(!made);
        }
        missing
    }

    /// A menu frame's look at the maker: once it has ended, the pictures it made registered; one ended for a match
    /// started again; one past its time ended as failed.
    pub fn poll(&mut self, assets: &Assets, first: &[String]) {
        if self.priority != first {
            self.priority = first.to_vec();
            self.changed = (!first.is_empty()).then(Instant::now);
        }
        if self.resume && self.maker.is_none() {
            self.resume = false;
            self.launch(assets);
        }
        let Some(m) = &mut self.maker else { return };
        match m.child.try_wait() {
            Ok(None) if m.since.elapsed() > LIVE_TIMEOUT => self.timed_out(assets),
            // Wait for scrolling to settle. If the first missing visible picture
            // is outside this batch, reschedule without losing any completed files.
            Ok(None) if self.changed.is_some_and(|t| t.elapsed() >= Duration::from_millis(500)) => {
                self.changed = None;
                if needs_restart(&self.wanted[self.next..], m.through - self.next, &self.priority)
                    && let Some(m) = self.maker.take()
                {
                    m.kill();
                    self.resume = true;
                }
            }
            Ok(None) => {}
            Ok(Some(status)) => {
                m.job.reaped();
                self.ended(assets, status.success());
            }
            Err(e) => {
                eprintln!("mvs: the custom maps' pictures: the maker: {e}");
                self.ended(assets, false);
            }
        }
    }

    /// The maker waited for (a scripted run, before its first frame; at most `SCRIPTED_TIMEOUT`, then the base
    /// pictures), its pictures registered.
    pub fn wait(&mut self, assets: &Assets) {
        if self.resume && self.maker.is_none() {
            self.resume = false;
            self.launch(assets);
        }
        loop {
            let Some(m) = &mut self.maker else { return };
            match m.child.try_wait() {
                Ok(Some(status)) => {
                    m.job.reaped();
                    return self.ended(assets, status.success());
                }
                Ok(None) if m.since.elapsed() > SCRIPTED_TIMEOUT => return self.timed_out(assets),
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => {
                    eprintln!("mvs: the custom maps' pictures: the maker: {e}");
                    return self.ended(assets, false);
                }
            }
        }
    }

    /// A match starts: the maker, if at work, ended (its pictures made so far kept), and started again at the next
    /// menu frame.
    pub fn pause(&mut self) {
        let Some(m) = self.maker.take() else { return };
        m.kill();
        self.resume = true;
        eprintln!("mvs: the custom maps' pictures: the maker ended for a match; it goes on after it");
    }

    fn timed_out(&mut self, assets: &Assets) {
        let Some(m) = self.maker.take() else { return };
        let secs = m.since.elapsed().as_secs_f64();
        let through = m.through;
        self.retry_later = true;
        m.kill();
        let missing = self.register(assets);
        eprintln!("mvs: the custom maps' pictures: the maker ended after {secs:.0} s, hung; {missing} missing");
        self.finish_batch(through, missing, false);
    }

    fn ended(&mut self, assets: &Assets, ok: bool) {
        let Some(m) = self.maker.take() else { return };
        let missing = self.register(assets);
        eprintln!(
            "mvs: the custom maps' pictures: the maker ended{} after {:.1} s; {missing} missing",
            if ok { "" } else { " with an error" },
            m.since.elapsed().as_secs_f64()
        );
        self.finish_batch(m.through, missing, ok);
    }

    fn finish_batch(&mut self, through: usize, missing: usize, ok: bool) {
        // The worker reads the current profile. A stage disabled or moved
        // since this game started can be absent even after a successful job.
        if ok && self.wanted[self.next..through].iter().any(|w| !w.file.is_file()) {
            self.retry_later = true;
        }
        self.next = through;
        if missing > 0 && self.next < self.wanted.len() {
            self.resume = true;
        } else if missing > 0 {
            self.mark_failed();
        } else {
            clear_failed(&self.store_dir);
        }
    }

    /// The mark that the maker failed on the pictures wanted now: not started for them again.
    fn mark_failed(&self) {
        if self.retry_later {
            return;
        }
        let files = self.missing_files();
        let mark = failed_mark(&self.store_dir, &files);
        let names: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
        if let Err(e) = mvs_store::manage::write_synced(&mark, names.join("\n").as_bytes()) {
            eprintln!("mvs: the custom maps' pictures: {e}");
        }
    }
}

fn needs_restart(todo: &[Wanted], through: usize, first: &[String]) -> bool {
    if through >= todo.len() {
        return false;
    }
    let next = first.iter().find_map(|name| todo.iter().position(|w| &w.map == name && !w.file.is_file()));
    next.is_some_and(|i| i >= through)
}

/// Each mark of a failed maker in the store at `store_dir` removed (its pictures all made).
fn clear_failed(store_dir: &Path) {
    for e in std::fs::read_dir(store_dir.join(FOLDER)).into_iter().flatten().flatten() {
        if e.file_name().to_str().is_some_and(|n| n.starts_with("failed-")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The maker started on the store at `store_dir` for the custom maps `maps`: this program with `--map-pictures`,
/// below normal priority, in a job that ends it with the game.
fn spawn(store_dir: &Path, data: &Path, adapter: Option<&str>, maps: &[&str]) -> Result<Maker> {
    let exe = std::env::current_exe().map_err(|e| Error::Match(format!("the exe's path: {e}")))?;
    let job = crate::import::job::Job::new(crate::import::default_memory_cap())?;
    let mut cmd = crate::import::child_command(&job, &exe);
    cmd.arg(FLAG).arg("--data").arg(data).arg("--store").arg(store_dir);
    if let Some(a) = adapter {
        cmd.arg("--adapter").arg(a);
    }
    for m in maps {
        cmd.arg("--map").arg(m);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| Error::Match(format!("{}: {e}", exe.display())))?;
    // Unverified: the child runs a moment before it is in the job (std starts no process suspended); its first
    // work (the command line, the store's manifest) is small, so nothing of note runs outside the cap.
    if let Err(e) = job.assign(child.id()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    Ok(Maker { child, job, since: Instant::now(), through: 0 })
}

/// The maker's process: `mvs --map-pictures --store <dir> [--adapter <text>] [--map <name>]... [--out <dir>]`
/// makes the missing picture of each custom map named (each shipped one when none is) and of the news card (`--map
/// news_holidays`, or none named); `--out` (dev) writes every one to that folder instead, made or not. The exit code: 0 when each was made, 1 when one failed, 2 on a bad
/// command line.
pub fn maker_main(args: impl Iterator<Item = String>, data: &Path) -> u8 {
    let mut args = args;
    let (mut store, mut adapter, mut out, mut maps) = (None, None, None, Vec::new());
    while let Some(a) = args.next() {
        match (a.as_str(), args.next()) {
            ("--store", Some(v)) => store = Some(PathBuf::from(v)),
            ("--adapter", Some(v)) => adapter = Some(v),
            ("--out", Some(v)) => out = Some(PathBuf::from(v)),
            ("--map", Some(v)) => maps.push(v),
            _ => {
                eprintln!("mvs: usage: mvs {FLAG} --store <dir> [--adapter <text>] [--map <name>]... [--out <dir>]");
                return 2;
            }
        }
    }
    let Some(store) = store else {
        eprintln!("mvs: {FLAG}: no --store");
        return 2;
    };
    match make(&store, data, adapter.as_deref(), out.as_deref(), &maps) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            eprintln!("mvs: the custom maps' pictures: {e}");
            1
        }
    }
}

/// Each named custom map's picture made that is missing (each shipped one when `maps` is empty; all of them to
/// `out`); false when one failed (logged).
fn make(store_dir: &Path, data: &Path, adapter: Option<&str>, out: Option<&Path>, maps: &[String]) -> Result<bool> {
    crate::launcher::activate_pictures(data, maps).map_err(Error::Match)?;
    let store = crate::import::cosmetics::open(store_dir, data)?;
    let mut todo: Vec<(String, Option<mvs_stage::Layout>, PathBuf)> = mvs_ui::bundle::selectable_layouts()
        .into_iter()
        .map(|l| (mvs_stage::map_name(&l.key), l))
        .filter(|(map, _)| maps.is_empty() || maps.contains(map))
        .map(|(map, l)| {
            let to = match out {
                Some(dir) => dir.join(format!("{map}.png")),
                None => file(store_dir, &map, &key(&store, &l)),
            };
            (map, Some(l), to)
        })
        .collect();
    if maps.is_empty() || maps.iter().any(|m| m == NEWS) {
        let to = out.map_or_else(|| file(store_dir, NEWS, &news_key(&store)), |dir| dir.join(format!("{NEWS}.png")));
        todo.push((NEWS.to_string(), None, to));
    }
    todo.retain(|(_, _, to)| out.is_some() || !to.is_file());
    if todo.is_empty() {
        return Ok(true);
    }
    // (a folder that takes no file fails here, before a device is made)
    writable(out.map_or_else(|| store_dir.join(FOLDER), Path::to_path_buf).as_path())?;
    let gpu = Gpu::new(adapter, false)?;
    let assets = Assets::open(store.clone(), &gpu)?;
    let mut r = Renderer::new(gpu, assets, [SIZE, SIZE])?;
    r.passes = Passes::ALL;
    let desc = TexDesc {
        kind: TexKind::D2,
        size: [SIZE, SIZE, 1],
        mips: 1,
        format: mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
        views: TexViews { srv: true, rtv: true, ..Default::default() },
    };
    let target = r.gpu().texture(&desc, &[])?;
    let mut all = true;
    let mut news_target = None;
    for (map, layout, to) in todo {
        let t0 = Instant::now();
        // (a map's tile is the plain stage, as the build's are, whatever the player's switch; the news shows them)
        r.set_decorations(layout.is_none());
        let made = match layout {
            Some(layout) => {
                shot(&mut r, &target, &map, layout).and_then(|px| save(&px, [SIZE, SIZE], &to, out.is_none()))
            }
            None => news_shot(&mut r, &mut news_target).and_then(|px| save(&px, NEWS_SIZE, &to, out.is_none())),
        };
        match made {
            Ok(()) => eprintln!("mvs: the custom maps' pictures: {map} in {:.0} ms", t0.elapsed().as_secs_f64() * 1e3),
            Err(e) => {
                eprintln!("mvs: the custom maps' pictures: {map}: {e}");
                all = false;
            }
        }
    }
    Ok(all)
}

/// The folder `dir` made if missing and a file written and removed in it.
fn writable(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(|e| Error::Match(format!("{}: {e}", dir.display())))?;
    let probe = dir.join(format!(".probe-{}", std::process::id()));
    mvs_store::manage::write_synced(&probe, b"")?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// The shot of `map` (its `layout` over its base stage): the backdrop's load and install waited for, `FRAMES`
/// frames run, the last `DRAWN` drawn and the last read back (RGBA8, rows top first).
fn shot(r: &mut Renderer, target: &mvs_render::gpu::Texture, map: &str, layout: mvs_stage::Layout) -> Result<Vec<u8>> {
    let stage = MapStage { stage: layout.base.clone(), layout: Some(std::sync::Arc::new(layout)) };
    run_shot(r, target, map, &stage, Weather::DEFAULT, 1.0, ZOOM)
}

/// The backdrop of `map` (its stage `stage`, in `weather`) loaded, `FRAMES` frames run, the last `DRAWN` drawn to
/// `target` at `aspect` and `zoom` and the last read back.
fn run_shot(
    r: &mut Renderer,
    target: &mvs_render::gpu::Texture,
    map: &str,
    stage: &MapStage,
    weather: Weather,
    aspect: f64,
    zoom: f64,
) -> Result<Vec<u8>> {
    let mut host = BackdropHost::seeded(SEED);
    host.want(Some(Backdrop { map: map.to_string(), weather }), 0.0);
    let mut scenery_open = false;
    // (the first ask comes past the backdrop's settle wait: its load starts and is waited for at once)
    for k in 0..FRAMES {
        let ask = Ask {
            now: 1.0 + f64::from(k) * STEP,
            dt: STEP,
            waits: true,
            blocked: false,
            effects: true,
            aspect,
            scenery_open: &mut scenery_open,
        };
        host.frame(r, ask, |_| Some(stage.clone()));
        if !host.drawing() {
            host.leave(r);
            return Err(Error::Match("its stage did not load".into()));
        }
        if k + DRAWN >= FRAMES {
            host.draw_still(r, target, aspect, zoom)?;
        }
    }
    let px = r.read_back(target);
    host.leave(r);
    Ok(px?)
}

/// The holidays' news picture: `NEWS_STAGE` as the stage select's backdrop draws a beta stage, its decorations on,
/// through a still camera at the picture's shape; the renderer resized to it and its target made (`target`) on the
/// first.
fn news_shot(r: &mut Renderer, target: &mut Option<mvs_render::gpu::Texture>) -> Result<Vec<u8>> {
    r.resize(NEWS_SIZE)?;
    if target.is_none() {
        let desc = TexDesc {
            kind: TexKind::D2,
            size: [NEWS_SIZE[0], NEWS_SIZE[1], 1],
            mips: 1,
            format: mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
            views: TexViews { srv: true, rtv: true, ..Default::default() },
        };
        *target = Some(r.gpu().texture(&desc, &[])?);
    }
    let target = target.as_ref().expect("the news picture's target");
    let stage = MapStage { stage: NEWS_STAGE.to_string(), layout: None };
    let aspect = f64::from(NEWS_SIZE[0]) / f64::from(NEWS_SIZE[1]);
    run_shot(r, target, NEWS_STAGE, &stage, NEWS_WEATHER, aspect, NEWS_ZOOM)
}

/// The picture written to `to` whole (its PNG written and flushed to a temp file of this process's, renamed into
/// place); `prune`: the map's pictures of other keys in the folder removed (made from an older store or layout),
/// and the temp files a maker left mid-write.
pub fn save(px: &[u8], [w, h]: [u32; 2], to: &Path, prune: bool) -> Result<()> {
    let dir = to.parent().ok_or_else(|| Error::Match(format!("{}: no folder", to.display())))?;
    std::fs::create_dir_all(dir).map_err(|e| Error::Match(format!("{}: {e}", dir.display())))?;
    // (the shot's alpha is the scene's: the picture is opaque)
    let opaque: Vec<u8> = px.as_chunks::<4>().0.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect();
    let png = mvs_render::image::encode_png(w, h, &opaque).map_err(Error::Match)?;
    let stem = to.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let tmp = dir.join(format!("{stem}.{}.png.tmp", std::process::id()));
    let written = mvs_store::manage::write_synced(&tmp, &png).map_err(Error::from).and_then(|()| {
        mvs_store::manage::rename_retried(&tmp, to).map_err(|e| Error::Match(format!("{}: {e}", to.display())))
    });
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if prune && let Some((map, _)) = stem.rsplit_once('-') {
        let ours = to.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(n) = e.file_name().into_string() else { continue };
            let old = n.strip_suffix(".png").and_then(|s| s.rsplit_once('-')).is_some_and(|(m, _)| m == map);
            let stale = n.ends_with(".png.tmp")
                && e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a > STALE_TMP));
            if (old && n != ours) || stale {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_file_is_named_by_its_map_and_key() {
        let f = file(Path::new("store"), "map_custom_rising", "00ff");
        assert_eq!(f, Path::new("store").join("map-pictures").join("map_custom_rising-00ff.png"));
    }

    #[test]
    fn the_hash_parts_are_kept_apart() {
        assert_ne!(fnv(&["ab", "c"]), fnv(&["a", "bc"]));
        assert_eq!(fnv(&[]), 0xcbf2_9ce4_8422_2325);
    }

    #[test]
    fn a_save_keeps_one_picture_per_map() {
        let dir = std::env::temp_dir().join(format!("mvs-map-pictures-{}", std::process::id()));
        let px = vec![10u8; (SIZE * SIZE * 4) as usize];
        let old = file(&dir, "map_custom_a", "1111");
        let other = file(&dir, "map_custom_b", "1111");
        save(&px, [SIZE, SIZE], &old, true).unwrap();
        save(&px, [SIZE, SIZE], &other, true).unwrap();
        // (a temp file a maker left mid-write, old enough to be stale)
        let left = dir.join(FOLDER).join("map_custom_a-0000.99.png.tmp");
        std::fs::write(&left, b"half").unwrap();
        let long_ago = std::time::SystemTime::now() - 2 * STALE_TMP;
        std::fs::File::options().write(true).open(&left).unwrap().set_modified(long_ago).unwrap();
        let new = file(&dir, "map_custom_a", "2222");
        save(&px, [SIZE, SIZE], &new, true).unwrap();
        assert!(!old.exists(), "the older key's picture goes");
        assert!(!left.exists(), "a stale temp file goes");
        assert!(new.is_file() && other.is_file());
        let (w, h, back) = mvs_render::image::read_png(&new).unwrap();
        assert_eq!((w, h), (SIZE, SIZE));
        assert_eq!(&back[..4], &[10, 10, 10, 255]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failure_is_marked_per_set_of_pictures() {
        let a = failed_mark(Path::new("s"), &[PathBuf::from("x-1.png")]);
        let b = failed_mark(Path::new("s"), &[PathBuf::from("x-2.png")]);
        assert_ne!(a, b, "a new key is tried again");
        assert!(a.starts_with(Path::new("s").join(FOLDER)));
        assert_eq!(failed_mark(Path::new("s"), &[a.clone(), b.clone()]), failed_mark(Path::new("s"), &[b, a]));
    }

    #[test]
    fn a_timeout_does_not_permanently_skip_the_missing_pictures() {
        let dir = std::env::temp_dir().join(format!("mvs-slow-pictures-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(FOLDER)).unwrap();
        let mut jobs = MapPictures { store_dir: dir.clone(), retry_later: true, ..Default::default() };
        let mark = failed_mark(&dir, &[]);
        jobs.finish_batch(0, 1, false);
        assert!(!mark.exists());
        jobs.retry_later = false;
        jobs.finish_batch(0, 1, false);
        assert!(mark.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_successful_batch_skipping_a_stage_leaves_it_retryable() {
        let dir = std::env::temp_dir().join(format!("mvs-skipped-pictures-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(FOLDER)).unwrap();
        let wanted = ["first", "second"]
            .map(|map| Wanted {
                map: map.into(),
                picture: String::new(),
                base: String::new(),
                file: file(&dir, map, "1234"),
            })
            .to_vec();
        std::fs::write(&wanted[1].file, b"ready").unwrap();
        let mut jobs = MapPictures { store_dir: dir.clone(), wanted, ..Default::default() };
        let mark = failed_mark(&dir, &jobs.missing_files());
        jobs.finish_batch(1, 1, true);
        assert!(jobs.resume);
        jobs.finish_batch(2, 1, true);
        assert!(!mark.exists());
        // A genuine failure in a prior batch must still be remembered.
        jobs.next = 0;
        jobs.retry_later = false;
        jobs.finish_batch(1, 1, false);
        jobs.finish_batch(2, 1, true);
        assert!(mark.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_new_focus_only_restarts_work_if_its_picture_is_missing_and_outside_the_batch() {
        let wanted = |map: &str, file| Wanted { map: map.into(), picture: String::new(), base: String::new(), file };
        let ready = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let batch = [wanted("one", PathBuf::new()), wanted("two", ready), wanted("three", PathBuf::new())];
        assert!(!needs_restart(&batch, 1, &["one".into(), "three".into()]));
        assert!(!needs_restart(&batch, 1, &["two".into()]));
        assert!(needs_restart(&batch, 1, &["two".into(), "three".into()]));
        assert!(!needs_restart(&batch, 3, &["three".into()]));
    }
}
