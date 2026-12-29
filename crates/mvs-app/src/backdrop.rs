//! (the port's own) The stage select screen's backdrop: the stage it asks for (`SceneCmd::Backdrop`) drawn live behind
//! the menus in the menu level's place, its scenery and level effects running with no match, its weather on, seen
//! through a wide camera that drifts slowly. The stage loads on the loader; the screen shows the map's picture until
//! `BackdropState::shown` names what it asked for.

use std::sync::Arc;

use mvs_render::Renderer;
use mvs_render::fx::Fx;
use mvs_render::fx::surfaces::{level_surfaces, stage_surfaces};
use mvs_render::gpu::Texture;
use mvs_render::scenery::level_emitters_with;
use mvs_render::stage::{StageJob, StagePrep, stage_key};
use mvs_render::warm::{WarmJob, WarmLists, WarmMade};
use mvs_render::weather::{Precip, PreviewCam, TimeOfDay, WeatherAt, WeatherKind};
use mvs_ui::menu::scene::{Backdrop, BackdropState};
use mvs_view::camera::{CameraRig, CameraTarget};
use mvs_view::{Camera, FrameInput, FrameTime};

/// How long the wanted stage has to stay the same before its load starts (s): a player running through the maps
/// starts no load per tile.
pub const SETTLE_S: f64 = 0.15;
/// The weather's fade in on a change (s).
const WEATHER_FADE_S: f64 = 0.4;
/// The weather's clock at its start (s): Snow's cover has settled by then.
const WEATHER_START_S: f32 = 600.0;
/// The scenery's and the effects' step (s), a match's tick.
const STEP: f64 = 1.0 / 60.0;
/// The most steps a frame takes after a stall (the rest is dropped, not caught up).
const MOST_STEPS: u32 = 4;
/// The camera's ticks at the stage's set: the rig eases from its CameraCenterPoint to the framing of the starts.
const SETTLE_TICKS: u32 = 900;

/// What the backdrop does about the wanted stage: the newest wanted, the load in flight, the stage installed; no GPU.
#[derive(Debug, Default)]
pub struct Switch {
    wanted: Option<Backdrop>,
    /// The clock (s) when the wanted map last changed.
    since: f64,
    /// The map whose load is in flight.
    loading: Option<String>,
    /// The map installed in the stage slot and drawn while a backdrop is wanted.
    installed: Option<String>,
    /// The maps that did not load (logged once; never tried again).
    failed: Vec<String>,
    /// The weather's seed: a new one each time the wanted backdrop changes, so Random shows a sample.
    seed: u32,
}

/// What became of a load that ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// Still the wanted map: install it.
    Install,
    /// No longer wanted: let it go.
    Discard,
}

impl Switch {
    pub fn new(seed: u32) -> Switch {
        Switch { seed, ..Switch::default() }
    }

    /// The screen asks for `b` at the clock `now`; the newest ask wins.
    pub fn want(&mut self, b: Option<Backdrop>, now: f64) {
        if b == self.wanted {
            return;
        }
        let map = |b: &Option<Backdrop>| b.as_ref().map(|b| b.map.clone());
        if map(&b) != map(&self.wanted) {
            self.since = now;
        }
        self.seed = mix(self.seed.wrapping_add(0x9e37_79b9));
        self.wanted = b;
        if self.wanted.is_none() {
            self.installed = None;
        }
    }

    pub fn wanted(&self) -> Option<&Backdrop> {
        self.wanted.as_ref()
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    /// The map to start loading at `now`: the wanted one once it has stayed for `SETTLE_S`, when it is not installed,
    /// did not fail and no load is in flight (one at a time: the newest starts when the one in flight ends).
    pub fn start(&mut self, now: f64) -> Option<String> {
        let map = &self.wanted.as_ref()?.map;
        if self.loading.is_some()
            || self.installed.as_ref() == Some(map)
            || self.failed.contains(map)
            || now - self.since < SETTLE_S
        {
            return None;
        }
        self.loading = Some(map.clone());
        self.loading.clone()
    }

    /// The load of `map` ended; `ok` false: it failed (true the first time, to log it).
    pub fn ended(&mut self, map: &str, ok: bool) -> (Ended, bool) {
        self.loading = None;
        let wanted = self.wanted.as_ref().is_some_and(|b| b.map == map);
        if !ok {
            let first = !self.failed.iter().any(|m| m == map);
            if first {
                self.failed.push(map.to_owned());
            }
            return (Ended::Discard, first);
        }
        if wanted {
            self.installed = Some(map.to_owned());
            (Ended::Install, false)
        } else {
            (Ended::Discard, false)
        }
    }

    /// The installed stage failed at its install (the slot holds no backdrop now).
    pub fn lost(&mut self) {
        if let Some(m) = self.installed.take()
            && !self.failed.contains(&m)
        {
            self.failed.push(m);
        }
    }

    /// The map drawn behind the menus: the installed one while a backdrop is wanted (the last stage stays drawn under
    /// the next map's picture until the next one installs).
    pub fn drawn(&self) -> Option<&str> {
        self.wanted.as_ref()?;
        self.installed.as_deref()
    }

    /// The wanted backdrop is the one drawn.
    pub fn on_wanted(&self) -> bool {
        matches!((&self.wanted, &self.installed), (Some(b), Some(m)) if &b.map == m)
    }

    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }
}

/// A 32-bit mix (the lowbias32 finalizer).
fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// (dev) `--backdrop <map>[,<weather>][@<frame>]`: the backdrop asked for at that frame of the main menu (a scripted
/// run's frame, else the menu's own from its open; 0 without one), as the stage select screen asks; the weather a
/// pick's name (`Weather::of_name`: `night+rain`, `snow`). `none` for the map asks for none. A name that is no
/// map of the menus is taken as a stage key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevBackdrop {
    pub frame: u32,
    pub backdrop: Option<Backdrop>,
}

impl DevBackdrop {
    pub fn parse(arg: &str) -> Result<DevBackdrop, String> {
        let (what, frame) = match arg.split_once('@') {
            Some((w, f)) => (w, f.parse().map_err(|_| format!("--backdrop: {f} is not a frame"))?),
            None => (arg, 0),
        };
        let (map, weather) = what.split_once(',').unwrap_or((what, "default"));
        let weather = mvs_protocol::weather::Weather::of_name(weather)
            .ok_or_else(|| format!("--backdrop: {weather} is no weather"))?;
        if map.is_empty() {
            return Err("--backdrop: no map".to_owned());
        }
        let backdrop = (map != "none").then(|| Backdrop { map: map.to_owned(), weather });
        Ok(DevBackdrop { frame, backdrop })
    }
}

/// Where a map's stage comes from: its stage key and a custom map's layout over it.
#[derive(Clone, Debug)]
pub struct MapStage {
    pub stage: String,
    pub layout: Option<Arc<mvs_stage::Layout>>,
}

/// The stage `map` opens on as the menus of `view` know it (a name that is no map of theirs: a stage key, as
/// `--backdrop`'s); None: the map has none.
pub fn map_stage(view: &mvs_ui::menu::MenuView, map: &str) -> Option<MapStage> {
    if mvs_stage::is_custom_map(map)
        && let Some(package) = mvs_stage::package::find(map)
    {
        return Some(MapStage { stage: package.layout.base.clone(), layout: Some(Arc::new(package.layout.clone())) });
    }
    match view.map(map) {
        Some(info) => {
            let layout = mvs_stage::layout_of_map(map).map(Arc::new);
            info.stage.map(|stage| MapStage { stage, layout })
        }
        None => Some(MapStage { stage: map.to_ascii_lowercase(), layout: None }),
    }
}

/// A stage's load on the loader.
struct Loaded {
    preview: Option<mvs_stage::camera::Preview>,
    prep: StagePrep,
    fx: Fx,
    lists: WarmLists,
    made: WarmMade,
    /// A custom map: the particles' surfaces are the composed stage's, read at the install.
    custom: bool,
    /// A custom map's own time and sky (its layout's `time` and `sky`; Default for a beta map).
    map_own: mvs_protocol::weather::Weather,
}

struct Job {
    map: String,
    /// When the load started (the install's line gives its time).
    since: std::time::Instant,
    ticket: mvs_load::Ticket<Result<Loaded, String>>,
}

/// The stage drawn: its level's effects, its camera, its clocks.
struct Shown {
    preview: Option<mvs_stage::camera::Preview>,
    last_camera: Option<Camera>,
    key: String,
    fx: Fx,
    rig: CameraRig,
    /// The aspect the rig was settled at.
    aspect: f64,
    cam: PreviewCam,
    /// The view drawn: `cam` fitted inside the stage's blast box.
    fit: Fit,
    /// Seconds since the install (the drift's and the materials' real clock).
    time: f64,
    /// The part of a step not yet taken.
    acc: f64,
    /// The stage's own sea (a custom map's), drawn calm at its middle level; None on a stage with none.
    sea: Option<mvs_render::flood::FloodAt>,
    /// A custom map's own time and sky for the Default picks (its layout's `time` and `sky`).
    map_own: mvs_protocol::weather::Weather,
    /// The first draw is to come (its time is logged).
    first: bool,
}

/// The weather drawn on the backdrop.
#[derive(Debug, Default)]
struct WeatherShown {
    /// The time of day and the fall (either or both), the seed and the stage, None when it draws none.
    on: Option<(Option<TimeOfDay>, Option<Precip>, u32, String)>,
    /// What `on` was worked out from (the pick, the stage, the seed, the switch), so a frame redoes nothing.
    from: Option<(mvs_protocol::weather::Weather, String, u32, bool)>,
    /// Seconds since `on` changed.
    age: f64,
    /// Its looks are compiled (a look that failed is logged once and leaves the backdrop's answer None).
    ready: bool,
    failed: Vec<(WeatherKind, String)>,
}

/// What a frame of the menus hands the backdrop.
pub struct Ask<'a> {
    /// The menus' clock (s) and the frame's step.
    pub now: f64,
    pub dt: f64,
    /// A scripted run: a load is waited for at the frame that starts it.
    pub waits: bool,
    /// A Lab fighter change keeps its level in the stage slot: no backdrop.
    pub blocked: bool,
    /// The player's weather switch (`settings.weather.effects`).
    pub effects: bool,
    /// The picture's width over its height.
    pub aspect: f64,
    /// A match's scenery left open (`Shell::scenery_open`): ended before a backdrop takes the slot.
    pub scenery_open: &'a mut bool,
}

/// The backdrop behind the menus.
pub struct BackdropHost {
    switch: Switch,
    job: Option<Job>,
    shown: Option<Shown>,
    weather: WeatherShown,
    /// When the wanted backdrop last changed, until it is shown (the log's time from the ask to the live stage).
    asked: Option<std::time::Instant>,
}

impl std::fmt::Debug for BackdropHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackdropHost").field("switch", &self.switch).field("drawn", &self.shown.is_some()).finish()
    }
}

impl Default for BackdropHost {
    fn default() -> BackdropHost {
        // (a new sample of Random each run)
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.subsec_nanos() ^ (d.as_secs() as u32));
        BackdropHost::seeded(seed)
    }
}

impl BackdropHost {
    /// A host whose weather and effects start from `seed` (a custom map's picture: the same pixels each time).
    pub fn seeded(seed: u32) -> BackdropHost {
        BackdropHost {
            switch: Switch::new(seed),
            job: None,
            shown: None,
            weather: WeatherShown::default(),
            asked: None,
        }
    }
}

impl BackdropHost {
    /// The screen's `SceneCmd::Backdrop` at the clock `now`.
    pub fn want(&mut self, b: Option<Backdrop>, now: f64) {
        if self.switch.wanted() != b.as_ref() {
            self.asked = b.is_some().then(std::time::Instant::now);
        }
        self.switch.want(b, now);
    }

    /// The frame's work before the draw: a load ended is installed or let go, the next started, the stage's scenery
    /// and effects stepped, the weather set. `map_stage` gives a map's stage (None: the map has none, which counts as
    /// a stage that did not load).
    pub fn frame(&mut self, r: &mut Renderer, mut ask: Ask<'_>, map_stage: impl Fn(&str) -> Option<MapStage>) {
        if self.switch.wanted().is_none() || ask.blocked {
            self.end(r);
            if ask.blocked {
                return;
            }
        }
        self.poll(r, &mut ask);
        if let Some(map) = self.switch.start(ask.now) {
            match map_stage(&map) {
                Some(ms) => {
                    let job =
                        Job { ticket: Self::spawn(r, &ms, self.switch.seed()), map, since: std::time::Instant::now() };
                    self.job = Some(job);
                    if ask.waits {
                        self.poll(r, &mut ask);
                    }
                }
                None => {
                    eprintln!("mvs: the stage select's backdrop {map}: the map opens no stage");
                    self.switch.ended(&map, false);
                }
            }
        }
        if self.switch.drawn().is_none() {
            self.end(r);
            return;
        }
        self.step(r, ask.dt);
        self.set_weather(r, &ask);
        if let Some(t) = self.asked.filter(|_| self.state().shown.is_some()) {
            self.asked = None;
            if let Some(b) = self.switch.wanted() {
                eprintln!(
                    "mvs: the stage select's backdrop {} live {:.0} ms after the ask",
                    b.map,
                    t.elapsed().as_secs_f64() * 1e3
                );
            }
        }
    }

    /// The job in flight taken when it has ended (waited for on a scripted run).
    fn poll(&mut self, r: &mut Renderer, ask: &mut Ask<'_>) {
        let Some(job) = &mut self.job else { return };
        let done = if ask.waits {
            let job = self.job.take().expect("a job");
            Some((job.map, job.since, job.ticket.wait()))
        } else {
            match job.ticket.try_take() {
                Some(v) => {
                    let job = self.job.take().expect("a job");
                    Some((job.map, job.since, v))
                }
                None => None,
            }
        };
        let Some((map, since, loaded)) = done else { return };
        // (a load that panicked goes as a failed one: its stage is not drawn, and not asked for again here)
        let loaded = loaded.map_err(|p| p.to_string()).and_then(|l| l);
        let (ended, first) = self.switch.ended(&map, loaded.is_ok());
        match loaded {
            Err(e) => {
                if first {
                    eprintln!("mvs: the stage select's backdrop {map}: {e}");
                }
            }
            Ok(l) if ended == Ended::Install => {
                if *ask.scenery_open {
                    // (a match's scenery left open ends before the slot changes, as a match's start does)
                    r.scenery_end(None);
                    *ask.scenery_open = false;
                }
                if let Err(e) = self.install(r, l, ask.aspect, since) {
                    eprintln!("mvs: the stage select's backdrop {map}: {e}");
                    self.switch.lost();
                }
            }
            // (a stage no longer wanted: its prep let go; what it read stays in the caches)
            Ok(_) => {}
        }
    }

    /// The stage's load on the loader: its prep, its level's effects begun, the first draws' warm-up.
    fn spawn(r: &Renderer, ms: &MapStage, seed: u32) -> mvs_load::Ticket<Result<Loaded, String>> {
        // (what the load looks up is the backdrop's: the install's trim lets the last stage go)
        r.assets().begin_load();
        let stage = r.stage_job_with(&ms.stage, ms.layout.clone());
        let key = stage_key(&ms.stage);
        let warm = r.warm_job(Some(&key));
        let store = r.assets().store().clone();
        let ms = ms.clone();
        mvs_load::spawn(move || Self::load(&store, &ms, stage, warm, seed).map_err(|e| e.to_string()))
    }

    fn load(
        store: &mvs_store::Store,
        ms: &MapStage,
        stage: StageJob,
        warm: WarmJob,
        seed: u32,
    ) -> crate::Result<Loaded> {
        let prep = stage.run()?;
        // (the stage's statics warmed on the loader too: its first draw makes fewer material passes)
        let warm = warm.with_statics(prep.static_warm(store));
        let emitters = level_emitters_with(store, &ms.stage, ms.layout.as_deref())?;
        let mut fx = Fx::new(store, seed)?;
        fx.begin_level(&emitters, level_surfaces(store, &ms.stage)?)?;
        let key = stage_key(&ms.stage);
        let lists = WarmLists { meshes: Vec::new(), emitters: fx.player.warm(&[key.as_str()]), decals: Vec::new() };
        let made = warm.run(&lists)?;
        let map_own = ms.layout.as_ref().map_or_else(mvs_protocol::weather::Weather::default, |l| {
            mvs_ui::menu::weather::map_own(l.time.as_deref(), l.sky.as_deref())
        });
        let preview = ms.layout.as_ref().and_then(|l| mvs_stage::package::lookup(&l.key)).and_then(|p| p.camera);
        Ok(Loaded { preview, prep, fx, lists, made, custom: ms.layout.is_some(), map_own })
    }

    /// A load taken into the stage slot: the last backdrop's scenery ended, the stage set, its scenery begun, the
    /// warm-up installed, the camera settled; what the last stage held let go.
    fn install(&mut self, r: &mut Renderer, l: Loaded, aspect: f64, since: std::time::Instant) -> crate::Result<()> {
        let loaded = since.elapsed();
        let t0 = std::time::Instant::now();
        self.end(r);
        let Loaded { preview, prep, mut fx, lists, made, custom, map_own } = l;
        r.set_stage_prepared(prep)?;
        let (key, data) = r.shown_stage().ok_or_else(|| crate::Error::Match("no stage set".into()))?;
        let key = key.to_owned();
        if custom {
            fx.player.set_surfaces(Some(stage_surfaces(data)));
        }
        let sea = data.sea.as_ref().map(|s| calm_sea(s, data));
        let cam = mvs_render::weather::stage(&key).camera;
        let mut rig = settled_rig(data, aspect);
        let fit = Fit::of(&mut rig, data, &cam);
        r.scenery_begin(Some(&mut fx.player), None, Some(rig.center));
        r.install_warm(&lists, made)?;
        let trimmed = r.assets().trim();
        eprintln!(
            "mvs: the stage select's backdrop {key}: loaded {:.0} ms, installed {:.1} ms; meshes and textures {} MB ({} \
             let go); zoom {:.2}",
            loaded.as_secs_f64() * 1e3,
            t0.elapsed().as_secs_f64() * 1e3,
            trimmed.kept >> 20,
            trimmed.freed >> 20,
            fit.zoom
        );
        // (a sea whose look fails to compile is left out, as a weather is)
        let sea = sea.filter(|at| match r.load_flood(at.style) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("mvs: the stage select's sea on {key}: {e}");
                false
            }
        });
        self.shown = Some(Shown {
            preview,
            last_camera: None,
            key,
            fx,
            rig,
            aspect,
            cam,
            fit,
            time: 0.0,
            acc: 0.0,
            sea,
            map_own,
            first: true,
        });
        self.weather = WeatherShown { failed: std::mem::take(&mut self.weather.failed), ..WeatherShown::default() };
        Ok(())
    }

    /// The scenery's and the level effects' steps of the frame.
    fn step(&mut self, r: &mut Renderer, dt: f64) {
        let Some(s) = &mut self.shown else { return };
        s.time += dt;
        s.acc += dt;
        let mut n = 0;
        while s.acc >= STEP {
            s.acc -= STEP;
            n += 1;
            if n > MOST_STEPS {
                s.acc = 0.0;
                break;
            }
            // (the scenery's tick before the particles', as a match's)
            r.scenery_tick(STEP, Some(&mut s.fx.player), None);
            s.fx.player.tick(STEP);
        }
        self.weather.age += dt;
    }

    /// The weather of the wanted pick on the drawn stage: `renderer.weather_at` set, its look loaded on a change.
    fn set_weather(&mut self, r: &mut Renderer, ask: &Ask<'_>) {
        let (Some(s), Some(b)) = (&self.shown, self.switch.wanted()) else {
            r.weather_at = None;
            return;
        };
        let w = &mut self.weather;
        let pick = mvs_ui::menu::weather::with_map_default(b.weather, s.map_own);
        let from = (pick, s.key.clone(), self.switch.seed(), ask.effects);
        if w.from.as_ref() != Some(&from) {
            let seed = self.switch.seed();
            let (time, precip) = mvs_ui::menu::weather::resolve(pick, &s.key, seed);
            let on = (ask.effects && (time.is_some() || precip.is_some())).then(|| (time, precip, seed, s.key.clone()));
            // The first answer is worked out even when it is none, so a stage with no weather is ready too.
            if on != w.on || w.from.is_none() {
                w.on = on;
                w.age = 0.0;
                let kinds =
                    w.on.iter().flat_map(|(t, p, ..)| t.map(TimeOfDay::kind).into_iter().chain(p.map(Precip::kind)));
                w.ready = kinds.collect::<Vec<_>>().into_iter().all(|k| match r.load_weather(k, &s.key) {
                    Ok(()) => true,
                    Err(e) => {
                        if !w.failed.contains(&(k, s.key.clone())) {
                            eprintln!("mvs: the stage select's weather {} on {}: {e}", k.name(), s.key);
                            w.failed.push((k, s.key.clone()));
                        }
                        false
                    }
                });
            }
            w.from = Some(from);
        }
        // (a Rave here is the whole rig: the tier switch is a match's)
        r.set_rave_tier(mvs_render::weather::RaveTier::High);
        r.weather_at = match &w.on {
            Some((time, precip, seed, _)) if w.ready => Some(WeatherAt {
                time: *time,
                precip: *precip,
                clock: WEATHER_START_S + w.age as f32,
                seed: *seed,
                fade: (w.age / WEATHER_FADE_S).min(1.0) as f32,
            }),
            _ => None,
        };
    }

    /// A backdrop is drawn this frame in the menu level's place.
    pub fn drawing(&self) -> bool {
        self.shown.is_some() && self.switch.drawn().is_some()
    }

    /// The frame's draw of the stage to `out`: the stage alone (no fighters, no actors) through the backdrop's camera.
    pub fn draw(&mut self, r: &mut Renderer, out: &Texture, aspect: f64) -> crate::Result<mvs_render::FrameTimes> {
        self.draw_with(r, out, aspect, None)
    }

    /// `draw` through a still camera (a custom map's picture, `map_pictures`): the rig's place at the stage's
    /// starts, `zoom` times its match view (nearer where the view has to be to stay inside the blast box), no drift.
    pub fn draw_still(
        &mut self,
        r: &mut Renderer,
        out: &Texture,
        aspect: f64,
        zoom: f64,
    ) -> crate::Result<mvs_render::FrameTimes> {
        self.draw_with(r, out, aspect, Some(zoom))
    }

    /// Camera of the last successful draw of the installed stage, for the creator overlays.
    pub fn camera(&self) -> Option<&Camera> {
        self.switch.drawn()?;
        self.shown.as_ref()?.last_camera.as_ref()
    }

    fn draw_with(
        &mut self,
        r: &mut Renderer,
        out: &Texture,
        aspect: f64,
        still: Option<f64>,
    ) -> crate::Result<mvs_render::FrameTimes> {
        let s = self.shown.as_mut().ok_or_else(|| crate::Error::Match("no backdrop drawn".into()))?;
        if (aspect - s.aspect).abs() > 1e-6 {
            let (_, data) = r.shown_stage().ok_or_else(|| crate::Error::Match("no stage set".into()))?;
            s.rig = settled_rig(data, aspect);
            s.fit = Fit::of(&mut s.rig, data, &s.cam);
            s.aspect = aspect;
        }
        let (camera, center) = match (s.preview, still) {
            (Some(p), _) => stage_camera(p.pose(aspect, s.time, still.is_some()), aspect),
            (None, None) => drift_camera(&mut s.rig, &s.cam, &s.fit, s.time),
            (None, Some(zoom)) => {
                // (no drift: the view only kept inside the blast box, nearer than `zoom` where it has to be)
                #[allow(clippy::cast_possible_truncation)]
                let cam = PreviewCam { zoom: zoom as f32, drift: [0.0; 2], ..s.cam };
                let (_, data) = r.shown_stage().ok_or_else(|| crate::Error::Match("no stage set".into()))?;
                let fit = Fit::of(&mut s.rig, data, &cam);
                drift_camera(&mut s.rig, &cam, &fit, 0.0)
            }
        };
        // (what a match sets each frame: none of it is the backdrop's)
        r.lava_at = None;
        r.wind_at = None;
        r.hole_at = None;
        r.wheel_fx_at.clear();
        r.blackout_at = None;
        r.floor_decals.clear();
        r.set_component_meshes(&mvs_render::cmesh::ComponentMeshes::default());
        // (the court's ball is a sim item's: hidden)
        r.scenery_place("court", "ball", None);
        let alpha = s.acc / STEP;
        r.scenery_frame(alpha, Some(center), Some(&mut s.fx.player));
        let forward = [0, 1, 2].map(|i| camera.translated_world_to_view[i][2]);
        s.fx.player.set_view(camera.origin, forward);
        let game = (s.fx.player.game_time() + s.acc) as f32;
        // (a stage's own sea: drawn calm, on the backdrop's clocks)
        r.flood_at = s.sea.map(|at| mvs_render::flood::FloodAt { age: s.time as f32, time: game, ..at });
        let time = FrameTime { game, real: s.time as f32, delta: STEP as f32 };
        let input =
            FrameInput { tick: 0, alpha: alpha as f32, time, camera: &camera, fighters: &[], actors: &[], events: &[] };
        let t0 = std::time::Instant::now();
        let times = if s.preview.map_or(still.is_some(), |p| !p.border) {
            // The menu has no ringouts. The match border otherwise cuts through
            // a wide stage's square picture and the sides of panoramic previews.
            let border = r.blast_border.take();
            let result = r.draw(&input, Some(&mut s.fx.player), Some(out));
            r.blast_border = border;
            result?
        } else {
            r.draw(&input, Some(&mut s.fx.player), Some(out))?
        };
        s.last_camera = Some(camera);
        // (what the first draw still makes on the frame thread: the stage's warm-up is the load's)
        if std::mem::take(&mut s.first) {
            eprintln!(
                "mvs: the stage select's backdrop {}: first draw {:.1} ms",
                s.key,
                t0.elapsed().as_secs_f64() * 1e3
            );
        }
        Ok(times)
    }

    /// What the screen is told this frame: the wanted backdrop while its stage is drawn and its weather on.
    pub fn state(&self) -> BackdropState {
        let shown = (self.drawing() && self.switch.on_wanted() && self.weather.ready && self.weather.from.is_some())
            .then(|| self.switch.wanted().cloned())
            .flatten();
        BackdropState { shown, drawing: self.drawing() }
    }

    /// The backdrop goes (none wanted, the menus leave, a match starts): its scenery ended and its effects let go,
    /// the weather off. The stage stays in the slot, as a match's does after it.
    pub fn end(&mut self, r: &mut Renderer) {
        if let Some(mut s) = self.shown.take() {
            r.scenery_end(Some(&mut s.fx.player));
        }
        r.weather_at = None;
        self.weather.on = None;
        self.weather.from = None;
    }

    /// The drawn stage failed at a draw: it ends and is not tried again (logged by the caller).
    pub fn lost(&mut self, r: &mut Renderer) {
        self.end(r);
        self.switch.lost();
    }

    /// The menus leave: the backdrop ends and nothing more is loaded for it.
    pub fn leave(&mut self, r: &mut Renderer) {
        self.switch.want(None, 0.0);
        self.job = None;
        self.end(r);
    }
}

/// The rig of `stage` drawn at `aspect`, settled on the stage's starts as a match frames its fighters there.
fn settled_rig(stage: &mvs_data::stage::StageData, aspect: f64) -> CameraRig {
    use mvs_sim::consts::{BF_CAPSULE_HALF, BF_CAPSULE_RADIUS};
    let mut rig = CameraRig::new(stage, f64::from(BF_CAPSULE_HALF), f64::from(BF_CAPSULE_RADIUS));
    rig.resize(aspect);
    let mut targets: Vec<CameraTarget> = stage
        .spawns
        .iter()
        .filter(|s| s.loc.len() >= 3)
        .map(|s| CameraTarget { x: -s.loc[1], y: s.loc[2], facing: 1.0, ..CameraTarget::default() })
        .collect();
    if targets.is_empty() {
        let c = &stage.camera_center;
        targets.push(CameraTarget { x: -c[1], y: c[2], facing: 1.0, ..CameraTarget::default() });
    }
    rig.set_camera_movement(false);
    for _ in 0..SETTLE_TICKS {
        rig.tick(&targets, &[]);
    }
    rig
}

/// How far the drift moves the view at most, as a share of `PreviewCam::drift` (the two sines' weights).
const DRIFT_MOST: f64 = 1.0;
/// What the fitted view keeps clear of the blast box's corners (cm): the torn edge's fringe and, on some stages,
/// the end of the sky's painted plane lie within about this of them.
const EDGE_MARGIN: f64 = 250.0;
/// The nearest the fit draws (a stage whose blast box is narrower than the match's view at this zoom is drawn so).
const ZOOM_MOST: f64 = 1.25;

/// The view the backdrop draws: `PreviewCam::zoom` or nearer, and the lens moved, so the view with its drift stays
/// inside the stage's blast box corners, where a match's camera stays (ClampCameraMoveToBlastBox): past them the
/// blast box's torn edge and the void show.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    zoom: f64,
    /// The lens's move (UE Y, Z) from the rig's place.
    shift: [f64; 2],
}

impl Fit {
    fn of(rig: &mut CameraRig, stage: &mvs_data::stage::StageData, cam: &PreviewCam) -> Fit {
        let camera = rig.place(1.0, mvs_view::wind_cam::Lean::default());
        let (tl, br) = (&stage.blast_box_corners.top_left, &stage.blast_box_corners.bottom_right);
        if tl.len() < 2 || br.len() < 2 {
            return Fit { zoom: f64::from(cam.zoom), shift: [0.0; 2] };
        }
        let drift = [0, 1].map(|i| f64::from(cam.drift[i]) * DRIFT_MOST + EDGE_MARGIN);
        // (the box the view's edges stay in: UE Y left to right is high to low)
        let (left, right) = (tl[0] - drift[0], br[0] + drift[0]);
        let (top, bottom) = (tl[1] - drift[1], br[1] + drift[1]);
        let front = rig.pov.front;
        let pitch = (-front[2]).atan2(-front[0]);
        // (the lens's distance to the blast box's plane, X = 0, and the view's tangents at zoom 1)
        let depth = camera.origin[0];
        let (tx, ty) = (1.0 / camera.view_to_clip[0][0], 1.0 / camera.view_to_clip[1][1]);
        let extent = |zoom: f64| {
            let half_w = depth / pitch.cos() * tx / zoom;
            let half_v = (ty / zoom).atan();
            (half_w, depth * (half_v - pitch).tan(), depth * (half_v + pitch).tan())
        };
        let fits = |zoom: f64| {
            let (w, up, down) = extent(zoom);
            2.0 * w <= left - right && up + down <= top - bottom
        };
        let mut zoom = f64::from(cam.zoom);
        while !fits(zoom) && zoom < ZOOM_MOST {
            zoom = (zoom + 0.01).min(ZOOM_MOST);
        }
        let (w, up, down) = extent(zoom);
        let [y, z] = [camera.origin[1], camera.origin[2]];
        // (into the box; a box too small for the view centres it)
        let into = |at: f64, lo: f64, hi: f64| if lo > hi { (lo + hi) / 2.0 } else { at.clamp(lo, hi) };
        let shift = [into(y, right + w, left - w) - y, into(z, bottom + down, top - up) - z];
        Fit { zoom, shift }
    }
}

fn stage_camera(pose: mvs_stage::camera::Pose, aspect: f64) -> (Camera, [f64; 3]) {
    use mvs_view::camera::{FAR, NEAR, perspective, rotation_axes, view_of_axes};

    let mvs_stage::camera::Pose { origin: [x, y, z], fov } = pose;
    let camera = Camera {
        origin: [x, y, z],
        translated_world_to_view: view_of_axes(rotation_axes([0.0, 180.0, 0.0])),
        view_to_clip: perspective(fov, aspect, NEAR, FAR),
    };
    (camera, [0.0, y, z])
}

/// The rig's view widened by the fit's zoom and its lens moved by the fit and by the drift at `t` (s): two slow sines
/// of unrelated periods on each axis, so the move never reads as a loop. The camera and the centre it shows.
fn drift_camera(rig: &mut CameraRig, cam: &PreviewCam, fit: &Fit, t: f64) -> (Camera, [f64; 3]) {
    let mut camera = rig.place(1.0, mvs_view::wind_cam::Lean::default());
    let tau = std::f64::consts::TAU;
    let p = f64::from(cam.period).max(1.0);
    let wave = |a: f64, b: f64, phase: f64| {
        0.65 * (tau * t / (p * a) + phase).sin() + 0.35 * (tau * t / (p * b) + 2.0 * phase).sin()
    };
    let dy = fit.shift[0] + f64::from(cam.drift[0]) * wave(1.0, 0.618, 0.0);
    let dz = fit.shift[1] + f64::from(cam.drift[1]) * wave(0.773, 0.431, 1.3);
    camera.origin[1] += dy;
    camera.origin[2] += dz;
    camera.view_to_clip[0][0] *= fit.zoom;
    camera.view_to_clip[1][1] *= fit.zoom;
    let c = rig.center;
    (camera, [c[0], c[1] + dy, c[2] + dz])
}

/// (the port's own) A stage's own sea as the stage select draws it: settled halfway between its low and high tide, as
/// a match with hazards off has it, no splashes.
fn calm_sea(sea: &mvs_data::stage::StageSea, data: &mvs_data::stage::StageData) -> mvs_render::flood::FloodAt {
    let (tl, br) = (&data.blast_box_corners.top_left, &data.blast_box_corners.bottom_right);
    let middle = match (tl.first(), br.first()) {
        (Some(a), Some(b)) => (a + b) / 2.0,
        _ => 0.0,
    };
    let level = (sea.low + sea.high) / 2.0;
    mvs_render::flood::FloodAt {
        style: mvs_render::flood::FloodStyle::of_sea(sea),
        level,
        middle,
        risen: 1.0,
        age: 0.0,
        rise: 0.0,
        time: 0.0,
        crossings: [None; 8],
        sea: Some(mvs_render::flood::SeaAt { turn: 0.0, wet: level }),
        geyser: None,
        #[allow(clippy::cast_possible_truncation)]
        across: sea.across.map(|a| a.map(|y| y as f32)),
        ice_break: None,
        top: crate::run::ice_top(data),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_protocol::weather::Weather;

    #[test]
    fn moonbridge_picture_is_still_and_the_menu_keeps_both_ledges() {
        let lens = mvs_stage::package::included().camera.unwrap();
        let picture = stage_camera(lens.pose(1.0, 0.0, true), 1.0).0;
        assert_eq!(picture.origin, [7970., 0., 467.]);
        assert_eq!(picture.origin, lens.pose(1.0, 9.0, true).origin);
        for aspect in [4.0 / 3.0, 1.6, 16.0 / 9.0, 64.0 / 27.0, 32.0 / 9.0] {
            for second in 0..96 {
                let (camera, center) = stage_camera(lens.pose(aspect, f64::from(second), false), aspect);
                let depth = camera.origin[0] - 425.0;
                let half_width = depth / camera.view_to_clip[0][0];
                assert!(half_width > 2500.0 + center[1].abs());
                // Leave the jewel above the lower fifth occupied by the carousel.
                let jewel = (center[2] + 361.0) * camera.view_to_clip[1][1] / depth;
                assert!(jewel < 0.6);
            }
        }
    }

    fn b(map: &str) -> Option<Backdrop> {
        Some(Backdrop { map: map.into(), weather: Weather::DEFAULT })
    }

    #[test]
    fn a_load_starts_once_the_pick_has_settled() {
        let mut s = Switch::new(1);
        s.want(b("a"), 0.0);
        assert_eq!(s.start(0.1), None);
        // (a new map restarts the wait)
        s.want(b("b"), 0.2);
        assert_eq!(s.start(0.3), None);
        assert_eq!(s.start(0.36).as_deref(), Some("b"));
        // one load at a time
        assert_eq!(s.start(1.0), None);
        assert_eq!(s.ended("b", true), (Ended::Install, false));
        assert_eq!(s.drawn(), Some("b"));
        assert!(s.on_wanted());
        // installed: nothing more to load
        assert_eq!(s.start(2.0), None);
    }

    #[test]
    fn the_newest_wins() {
        let mut s = Switch::new(1);
        s.want(b("a"), 0.0);
        assert_eq!(s.start(0.3).as_deref(), Some("a"));
        // the player moves on while a loads: a is let go when it ends, b starts after it
        s.want(b("b"), 0.4);
        s.want(b("c"), 0.5);
        assert_eq!(s.start(0.8), None, "a load is in flight");
        assert_eq!(s.ended("a", true), (Ended::Discard, false));
        assert_eq!(s.drawn(), None);
        assert_eq!(s.start(0.8).as_deref(), Some("c"));
        assert_eq!(s.ended("c", true), (Ended::Install, false));
        // the last stage stays drawn under the next map's picture until the next installs
        s.want(b("d"), 1.0);
        assert_eq!(s.drawn(), Some("c"));
        assert!(!s.on_wanted());
        // back to the installed map before its wait ends: drawn at once, no load
        s.want(b("c"), 1.1);
        assert!(s.on_wanted());
        assert_eq!(s.start(5.0), None);
    }

    #[test]
    fn none_wanted_draws_none() {
        let mut s = Switch::new(1);
        s.want(b("a"), 0.0);
        s.start(0.3);
        s.ended("a", true);
        s.want(None, 1.0);
        assert_eq!(s.drawn(), None);
        assert_eq!(s.start(2.0), None);
        // asked again: loaded again (a backdrop that went let its scenery go)
        s.want(b("a"), 3.0);
        assert_eq!(s.drawn(), None);
        assert_eq!(s.start(3.3).as_deref(), Some("a"));
    }

    #[test]
    fn a_stage_that_fails_is_logged_once_and_not_tried_again() {
        let mut s = Switch::new(1);
        s.want(b("x"), 0.0);
        assert_eq!(s.start(0.3).as_deref(), Some("x"));
        assert_eq!(s.ended("x", false), (Ended::Discard, true));
        assert_eq!(s.start(1.0), None);
        s.want(b("y"), 1.0);
        s.want(b("x"), 1.1);
        assert_eq!(s.start(2.0), None);
        assert!(!s.on_wanted());
        // a load that failed after it was left: not logged again
        s.want(b("y"), 2.0);
        assert_eq!(s.start(2.3).as_deref(), Some("y"));
        s.want(b("x"), 2.4);
        assert!(s.ended("y", false).1);
        assert!(!s.ended("y", false).1);
    }

    #[test]
    fn the_dev_flag_reads() {
        let d = DevBackdrop::parse("M011,snow@30").unwrap();
        assert_eq!(
            d,
            DevBackdrop {
                frame: 30,
                backdrop: Some(Backdrop { map: "M011".into(), weather: Weather::of_name("snow").unwrap() })
            }
        );
        assert_eq!(DevBackdrop::parse("batcave").unwrap().backdrop, b("batcave"));
        assert_eq!(DevBackdrop::parse("none@9").unwrap(), DevBackdrop { frame: 9, backdrop: None });
        assert!(DevBackdrop::parse("m011,fog").is_err());
        assert!(DevBackdrop::parse("m011@x").is_err());
    }

    #[test]
    fn the_weather_seed_changes_with_the_pick() {
        let mut s = Switch::new(7);
        s.want(b("a"), 0.0);
        let first = s.seed();
        s.want(Some(Backdrop { map: "a".into(), weather: Weather::of_name("random").unwrap() }), 0.1);
        assert_ne!(s.seed(), first);
        // (the weather alone changing keeps the map's wait)
        assert_eq!(s.start(0.26).as_deref(), Some("a"));
        let again = s.seed();
        s.want(Some(Backdrop { map: "a".into(), weather: Weather::of_name("random").unwrap() }), 0.5);
        assert_eq!(s.seed(), again, "the same ask is no change");
    }
}
