//! A match's load off the frame thread: what `MatchLoop::new` reads and builds before its first frame (the data, the
//! World's bind, the views, the effects and their level, the GPU half of the warm-up, the sound's begin and its scopes'
//! banks and media, the HUD) built on the loader's threads ([`PrepareJob::run`]) while the frame thread goes on drawing
//! the loading screen or the match before it; `MatchLoop::new` then installs it (`MatchStart::prepared`).
//!
//! What a job built is used only by the match it was made for: [`PrepKey`] holds every input that changes it, and a
//! start whose key differs loads on the frame thread as before. A part whose own inputs moved since the job was made
//! (the HUD's set-up, the scenery's sound events) is made again at the install.

use std::sync::Arc;
use std::time::Instant;

use mvs_audio::tape::post::{Call, Line};
use mvs_audio::{MusicFlow, PreparedMusic, PreparedScope, ScopeSource};
use mvs_data::GameData;
use mvs_load::Panicked;
use mvs_render::fx::Fx;
use mvs_render::fx::surfaces::{level_surfaces, stage_surfaces};
use mvs_render::scenery::level_emitters_with;
use mvs_render::stage::{StageJob, StagePrep};
use mvs_render::warm::{WarmJob, WarmLists, WarmMade};
use mvs_sim::{MatchSetup, World};
use mvs_ui::hud::Hud;
use mvs_ui::text::GameText;
use mvs_view::ViewPoser;
use mvs_view::skins::ViewPrefs;

use crate::app::{MatchKind, MatchStart, Shell};
use crate::audio::scopes::Index;
use crate::audio::{BeginOpts, MatchAudio};
use crate::lab_setup::LabMusic;
use crate::run::{HudInputs, HudMade, hud_inputs, hud_setup};

/// A selection from the immutable catalog or a recording's private copy. The package
/// digest covers gameplay and presentation. Shipped variants have no editable inputs.
#[derive(Clone, Debug)]
pub(crate) struct StagePin {
    map: String,
    digest: Option<String>,
    pub layout: Arc<mvs_stage::Layout>,
}

impl PartialEq for StagePin {
    fn eq(&self, other: &Self) -> bool {
        self.map == other.map && self.digest == other.digest
    }
}

impl MatchStart {
    /// Resolve before launching a job and again when installing it. A package reference
    /// never reaches the ordinary map fallback, even without the menu bundle.
    pub(crate) fn stage_pin(&self, menu: Option<&mvs_ui::Bundle>) -> Result<Option<StagePin>, String> {
        let Some(map) = self.map.as_deref().filter(|m| mvs_stage::is_custom_map(m)) else {
            if self.agreed_stage.is_some() {
                return Err(mvs_ui::menu::custom_text::STAGE_CHANGED.into());
            }
            return Ok(None);
        };
        let unavailable = || format!("{} {map}", mvs_ui::menu::custom_text::STAGE_UNAVAILABLE);
        let historical = matches!(self.kind, MatchKind::Playback { .. });
        if let Some(layout) = &self.layout {
            // A recording may have a different revision or base from the current menu. This
            // layout came from the private cache. Its starts are checked during composition.
            let package = layout.replay.as_deref().ok_or_else(unavailable)?;
            if !historical
                || package.included()
                || package.map != map
                || self.stage != package.layout.base
                || self.agreed_stage.as_ref() != Some(&package.digest)
                || layout.key != package.layout.key
            {
                return Err(unavailable());
            }
            mvs_ui::menu::weather::check_layout(layout)?;
            return Ok(Some(StagePin {
                map: map.to_owned(),
                digest: Some(package.digest.clone()),
                layout: layout.clone(),
            }));
        }
        let layout = mvs_stage::layout_of_map(map).ok_or_else(unavailable)?;
        let package = mvs_stage::package::find(map);
        if let Some(p) = package {
            mvs_ui::menu::weather::check_layout(&layout)?;
            if !historical && !mvs_ui::menu::weather::takes(&layout.base, self.weather) {
                return Err(unavailable());
            }
            match self.kind {
                MatchKind::Lab { .. }
                | MatchKind::Custom { .. }
                | MatchKind::LocalPlay
                | MatchKind::Playback { .. } => {}
                // The offline match sweep also runs the included maps as standalone matches.
                MatchKind::Waves { .. } | MatchKind::Default if p.included() => {}
                MatchKind::Online { .. } | MatchKind::Default if self.agreed_stage.as_ref() == Some(&p.digest) => {}
                _ => return Err(unavailable()),
            }
            if !p.included()
                && menu.is_some_and(|b| !b.match_map_fits(map, self.setup.team_style, self.setup.players.len() > 4))
            {
                return Err(unavailable());
            }
        } else if layout.variant.is_none() && !(historical && map.starts_with(mvs_stage::MAP_PREFIX)) {
            return Err(unavailable());
        }
        let digest = package.map(|p| p.digest.clone());
        if self.agreed_stage.is_some() && self.agreed_stage != digest {
            return Err(mvs_ui::menu::custom_text::STAGE_CHANGED.into());
        }
        Ok(Some(StagePin { map: map.to_owned(), digest, layout: Arc::new(layout) }))
    }
}

/// Only the original store's piece bounds can position collision, even with cosmetics enabled.
pub(crate) fn apply_layout(data: &mut GameData, store: &mvs_store::Store, l: &mvs_stage::Layout) -> Result<(), String> {
    let b = mvs_render::scenery::layout::PieceBounds::read(&store.base(), l).map_err(|e| e.to_string())?;
    mvs_stage::apply(data, l, &|p| b.get(l, p)).map_err(|e| format!("the layout {}: {e}", l.key))
}

/// The inputs a prepared match was built from: a start whose key is the same takes it.
#[derive(Clone, Debug, PartialEq)]
pub struct PrepKey {
    #[cfg(feature = "custom-fighters")]
    pub(crate) packages: crate::packages::Plan,
    pub setup: MatchSetup,
    pub seed: i32,
    /// The stage's key as the match opens it (a map resolved).
    pub stage: String,
    pub(crate) stage_pin: Option<StagePin>,
    pub me: usize,
    pub online: bool,
    pub prefs: ViewPrefs,
    /// The level goes on from the match before (a Lab fighter change): the warm-up read the set stage.
    pub level_kept: bool,
}

/// What a job built for its match.
pub struct Prepared {
    pub key: PrepKey,
    pub world: World,
    pub poser: ViewPoser,
    pub parts: Parts,
    /// The job's steps, ms.
    pub laps: Vec<(&'static str, f64)>,
}

/// What a job built besides the World and the views.
pub struct Parts {
    /// The stage's set, prepared (None: a level that goes on, or no renderer).
    pub stage: Option<StagePrep>,
    /// The match's effects, its level begun (None: a level that goes on, whose player the install resumes).
    pub fx: Option<Fx>,
    /// The warm-up's lists and the GPU work its job did (None: no renderer).
    pub warm: Option<(WarmLists, WarmMade)>,
    /// The sound's glue begun and the calls of its begin (None: no sound engine).
    pub audio: Option<(MatchAudio, Vec<Line>)>,
    /// The sound scopes and music scopes the begin calls for (`Audio::offer_scopes`).
    pub scopes: Vec<PreparedScope>,
    pub music: Vec<PreparedMusic>,
    /// The InitBank's event index and this machine's announcer pack, for a begin made again at the install.
    pub known: Option<Index>,
    pub announcer: Option<mvs_data::AnnouncerPack>,
    /// The HUD (None: no UI).
    pub hud: Option<HudMade>,
}

impl std::fmt::Debug for Prepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prepared").field("key", &self.key).field("laps", &self.laps).finish()
    }
}

/// A match's load for a loader thread: what it reads, taken from the shell on the frame thread.
pub struct PrepareJob {
    key: PrepKey,
    store: mvs_store::Store,
    team_skins: bool,
    stage: Option<StageJob>,
    warm: Option<WarmJob>,
    audio: Option<AudioJob>,
    hud: Option<HudJob>,
}

/// The sound's part of a job: what `MatchAudio::begin` will be given.
struct AudioJob {
    source: ScopeSource,
    announcer_pack: String,
    /// The open scenery's events (a kept level's), else None: the job reads the stage's.
    scenery_events: Option<Vec<String>>,
    net_me: Option<i32>,
    /// `BeginOpts::weather`: the match can play weather sounds.
    weather: bool,
}

/// The HUD's part of a job.
struct HudJob {
    text: Arc<GameText>,
    inputs: HudInputs,
    usernames: Vec<String>,
    /// The renderer's assets, which the HUD's pictures and UI materials are warmed into (None: no renderer).
    assets: Option<Arc<mvs_render::assets::Assets>>,
}

/// The key for this start. Developer traces load through the trace reader.
fn key_of(
    sh: &Shell,
    start: &MatchStart,
    level_kept: bool,
    #[cfg(feature = "custom-fighters")] pinned: Option<&crate::packages::Plan>,
) -> Option<PrepKey> {
    if matches!(start.kind, MatchKind::Replay { .. }) {
        return None;
    }
    let stage_pin = start.stage_pin(sh.ui.as_ref().map(|u| u.menu.as_ref())).ok()?;
    let stage = match (&stage_pin, &start.map) {
        (Some(pin), _) => pin.layout.base.clone(),
        (_, Some(m)) => crate::run::stage_of_map(sh, m, start.stage.clone()),
        (_, None) => start.stage.clone(),
    };
    Some(PrepKey {
        #[cfg(feature = "custom-fighters")]
        packages: match pinned {
            Some(plan) if matches!(start.kind, MatchKind::Lab { .. }) && crate::packages::offline(sh) => plan.clone(),
            _ => crate::packages::Plan::for_start(sh, &start.kind, &start.setup, start.fighters.as_ref()).ok()?,
        },
        setup: start.setup.clone(),
        seed: start.seed,
        stage,
        stage_pin,
        me: start.me,
        online: matches!(start.kind, MatchKind::Online { .. }),
        prefs: crate::run::view_prefs(&sh.settings.ui),
        level_kept,
    })
}

/// A developer layout has no background job. Check contacts and effects against
/// the store before releasing the current Lab so bind errors are recoverable too.
#[cfg(feature = "custom-fighters")]
pub(crate) fn check_lab_pick(sh: &Shell, start: &MatchStart, plan: &crate::packages::Plan) -> Result<(), String> {
    if !start.setup.players.iter().any(|p| p.character.as_deref().is_some_and(|id| plan.contains(id))) {
        return Ok(());
    }
    // A restart reuses the custom stage. Validate the entire fighter, including its
    // pose bindings and particle templates, before releasing the running match.
    let key = key_of(sh, start, true, Some(plan)).ok_or("cannot check this Lab setup")?;
    let store = sh.store().ok_or("missing Lab store")?;
    let mut job = PrepareJob::headless(key, store.clone());
    job.hud = sh.ui.as_ref().map(|u| HudJob {
        text: u.text.clone(),
        inputs: hud_inputs(sh, &start.kind),
        usernames: start.usernames.clone(),
        assets: None,
    });
    job.run().map(|_| ())
}

impl PrepKey {
    pub(crate) fn data(&self, store: &mvs_store::Store) -> Result<GameData, mvs_data::DataError> {
        let keys = mvs_sim_trace::keys_of(&self.setup);
        let refs = keys.iter().map(String::as_str);
        #[cfg(feature = "custom-fighters")]
        let refs = refs.filter_map(|k| if self.packages.contains(k) { self.packages.base_key(k) } else { Some(k) });
        GameData::load(store, &refs.collect::<Vec<_>>(), &self.stage)
    }

    pub(crate) fn bind(&self, data: GameData, _store: &mvs_store::Store) -> Result<World, String> {
        // A replay launched from a file may have no menu. Validate the composed
        // collision here too, before either kind of fighter can spawn.
        if let Some(pin) = &self.stage_pin
            && pin.map.starts_with(mvs_stage::package::MAP_PREFIX)
            && (data.stage.name != pin.layout.stage_name()
                || mvs_stage::package::for_stage(&data.stage).map(|p| &p.digest) != pin.digest.as_ref()
                || !mvs_ui::bundle::small_starts(&data.stage)
                || (self.setup.players.len() > 4
                    && !mvs_sim::world::starts::big_match_starts_ok(
                        &data.stage,
                        mvs_sim::setup::start_style(&self.setup),
                    )))
        {
            return Err(format!("{} {}", mvs_ui::menu::custom_text::STAGE_UNAVAILABLE, pin.map));
        }
        #[cfg(feature = "custom-fighters")]
        let mut data = data;
        #[cfg(feature = "custom-fighters")]
        {
            self.packages.validate(&self.setup)?;
            let defs = self.packages.definitions(&self.setup, _store, &mut data)?;
            if !defs.is_empty() {
                let mut world = mvs_sim::package::lab_world(data, self.seed, &self.setup, &defs)?;
                if world.script_failed() {
                    return Err(mvs_ui::menu::custom_text::FIGHTER_FAILED.to_owned());
                }
                self.packages.mount_presentation(_store, &mut world)?;
                self.packages.validate_audio(&world)?;
                return Ok(world);
            }
        }
        World::new(Arc::new(data), self.seed, &self.setup).map_err(|e| format!("the bind: {e:?}"))
    }
}

impl PrepareJob {
    #[cfg(feature = "custom-fighters")]
    pub(crate) fn headless(key: PrepKey, store: mvs_store::Store) -> Self {
        Self { key, store, team_skins: true, stage: None, warm: None, audio: None, hud: None }
    }

    /// The job of `start` on the shell's store, renderer, sound and UI; `level_kept`: the level the match before
    /// leaves goes on (a Lab fighter change). None for a developer trace or without an open store.
    pub fn of(sh: &Shell, start: &MatchStart, level_kept: bool) -> Option<PrepareJob> {
        Self::with_packages(
            sh,
            start,
            level_kept,
            #[cfg(feature = "custom-fighters")]
            None,
        )
    }

    pub(crate) fn with_packages(
        sh: &Shell,
        start: &MatchStart,
        level_kept: bool,
        #[cfg(feature = "custom-fighters")] pinned: Option<&crate::packages::Plan>,
    ) -> Option<Self> {
        // Developer layouts are deliberately outside the package catalog.
        if start.layout.is_some() && !matches!(start.kind, MatchKind::Playback { .. }) {
            return None;
        }
        let key = key_of(
            sh,
            start,
            level_kept,
            #[cfg(feature = "custom-fighters")]
            pinned,
        )?;
        // (what the job looks up is the new match's: the install's trim lets the rest go)
        sh.begin_load();
        let store = sh.store()?.clone();
        let layout = key.stage_pin.as_ref().map(|p| p.layout.clone());
        let stage =
            sh.renderer.as_ref().filter(|_| !key.level_kept).map(|r| r.stage_job_with(&key.stage, layout.clone()));
        let warm = sh.renderer.as_ref().map(|r| r.warm_job((!key.level_kept).then_some(key.stage.as_str())));
        let scenery_events = match (&sh.renderer, key.level_kept) {
            _ if layout.as_ref().is_some_and(|l| l.blank) => Some(Vec::new()),
            (Some(r), true) => Some(r.scenery_sound_events()),
            _ => None,
        };
        let net_me = if key.online { i32::try_from(key.me).ok() } else { None };
        let own = layout
            .as_deref()
            .map_or_else(Default::default, |l| mvs_ui::menu::weather::map_own(l.time.as_deref(), l.sky.as_deref()));
        let pick = mvs_ui::menu::weather::with_map_default(sh.weather.unwrap_or(start.weather), own);
        let stage_key = mvs_render::stage::stage_key(&key.stage);
        let (time, precip) =
            mvs_ui::menu::weather::resolve(pick, &stage_key, mvs_ui::menu::weather::weather_seed(key.seed));
        // The Lab can change weather on the same stage without loading the match again.
        let weather =
            matches!(start.kind, MatchKind::Lab { .. }) || crate::audio::weather::WeatherSound::sounds(time, precip);
        let audio = sh.audio.as_ref().map(|a| AudioJob {
            source: a.source(),
            announcer_pack: sh.settings.hydra.announcer_pack.path.clone(),
            scenery_events,
            net_me,
            weather,
        });
        let hud = sh.ui.as_ref().map(|u| HudJob {
            text: u.text.clone(),
            inputs: hud_inputs(sh, &start.kind),
            usernames: start.usernames.clone(),
            assets: sh.renderer.as_ref().map(mvs_render::Renderer::assets_shared),
        });
        let team_skins = sh.settings.ui.world_use_team_colored_skins;
        Some(PrepareJob { key, store, team_skins, stage, warm, audio, hud })
    }

    /// Builds the match's parts on this thread (a loader's).
    pub fn run(self) -> Result<Prepared, String> {
        let PrepareJob { key, store, team_skins, stage, warm, audio, hud } = self;
        #[cfg(feature = "custom-fighters")]
        let key = PrepKey { packages: key.packages.select(&key.setup)?, ..key };
        let mut laps = Vec::new();
        let mut t = Instant::now();
        let mut lap = |name: &'static str, laps: &mut Vec<(&'static str, f64)>| {
            let now = Instant::now();
            laps.push((name, (now - t).as_secs_f64() * 1e3));
            t = now;
        };
        let mut data = key.data(&store).map_err(|e| e.to_string())?;
        let layout = key.stage_pin.as_ref().map(|p| p.layout.as_ref());
        if let Some(l) = layout {
            apply_layout(&mut data, &store, l)?;
        }
        lap("data", &mut laps);
        let world = key.bind(data, &store)?;
        lap("world", &mut laps);
        #[cfg(feature = "custom-fighters")]
        let poser =
            ViewPoser::new_local_with_packages(&store, &world, key.me, key.online, &key.prefs, &key.packages.views())
                .map_err(|e| e.to_string())?;
        #[cfg(not(feature = "custom-fighters"))]
        let poser = ViewPoser::new_local(&store, &world, key.me, key.online, &key.prefs).map_err(|e| e.to_string())?;
        lap("poser", &mut laps);
        // The match's effects as `MatchLoop::new` makes them on a new level: the level's Emitter actors spawned
        // before the first step. A level that goes on resumes its player at the install; the warm-up's lists are then
        // a player's of the job's own.
        #[allow(clippy::cast_sign_loss)]
        let mut fx = Fx::new(&store, key.seed as u32).map_err(|e| e.to_string())?;
        #[cfg(feature = "custom-fighters")]
        key.packages.configure_fx(&world, &mut fx)?;
        fx.set_local(key.me, key.online);
        fx.team_skins = team_skins;
        if !key.level_kept {
            let emitters = level_emitters_with(&store, &key.stage, layout).map_err(|e| e.to_string())?;
            let surfaces = if let Some(l) = layout {
                fx.snowy = l.snowy;
                stage_surfaces(&world.data.stage)
            } else {
                level_surfaces(&store, &key.stage).map_err(|e| e.to_string())?
            };
            fx.begin_level(&emitters, surfaces).map_err(|e| e.to_string())?;
        }
        lap("fx", &mut laps);
        let stage = match stage {
            Some(job) => {
                let p = job.run().map_err(|e| e.to_string())?;
                lap("stage", &mut laps);
                Some(p)
            }
            None => None,
        };
        let warm = match warm {
            Some(job) => {
                let lists = WarmLists::of(&world, &poser, &mut fx);
                let made = job.run(&lists).map_err(|e| e.to_string())?;
                lap("warm", &mut laps);
                Some((lists, made))
            }
            None => None,
        };
        let fx = (!key.level_kept).then_some(fx);
        let (audio, scopes, music, known, announcer) = match audio {
            Some(a) => {
                let s = begin_audio(&world, &key, a);
                lap("scopes", &mut laps);
                (Some((s.glue, s.calls)), s.scopes, s.music, Some(s.known), s.announcer)
            }
            None => (None, Vec::new(), Vec::new(), None, None),
        };
        let hud = match hud {
            Some(h) => {
                let bundle = mvs_ui::bundle::Bundle::load(&store, "hud").map_err(|e| e.to_string())?;
                #[cfg(feature = "custom-fighters")]
                let bundle = key.packages.hud_bundle(bundle);
                let setup = hud_setup(&h.inputs, &world, key.me, key.online, &h.usernames);
                let hud = Hud::new(&bundle, &h.text, &world, &setup).map_err(|e| e.to_string())?;
                lap("hud", &mut laps);
                // (the HUD's pictures and UI materials made with the load, so its first frames draw them; a warm that
                // fails leaves it to the install's, which reports it)
                let warmed = h.assets.as_ref().and_then(|a| {
                    let chars = crate::waves::hud_chars(&world);
                    mvs_ui::element::warm_hud(a, &bundle, &chars)
                        .inspect_err(|e| eprintln!("mvs: the HUD warm off the frame: {e}"))
                        .ok()
                });
                lap("hud warm", &mut laps);
                Some(HudMade { bundle, setup, hud, warmed })
            }
            None => None,
        };
        let parts = Parts { stage, fx, warm, audio, scopes, music, known, announcer, hud };
        Ok(Prepared { key, world, poser, parts, laps })
    }
}

/// The sound's begin a job made.
struct AudioBegun {
    glue: MatchAudio,
    calls: Vec<Line>,
    scopes: Vec<PreparedScope>,
    music: Vec<PreparedMusic>,
    known: Index,
    announcer: Option<mvs_data::AnnouncerPack>,
}

/// The match's sound begun (`MatchAudio::begin` but its sink, which the install attaches) and the scopes its calls
/// name prepared: each scope's banks read and media decoded. A scope that fails is left to the call's own load.
fn begin_audio(world: &World, key: &PrepKey, a: AudioJob) -> AudioBegun {
    let known = Index::new(a.source.init().events.keys().cloned());
    let announcer = match mvs_data::stored_announcer_pack(a.source.store(), &a.announcer_pack) {
        Ok(p) => Some(p),
        Err(e) => {
            eprintln!("mvs: the announcer pack {}: {e}", a.announcer_pack);
            None
        }
    };
    // (the stage scope's lists read the scenery's events: the level's own once its stage is set)
    let scenery_events = a.scenery_events.unwrap_or_else(|| {
        mvs_render::scenery::sound_events(a.source.store(), &key.stage).unwrap_or_else(|e| {
            eprintln!("mvs: the scenery's sound events of {}: {e}", key.stage);
            Vec::new()
        })
    });
    // (a level that goes on: its music flow is set at the install, `MatchAudio::resume_music`; the begin's calls do
    // not read it)
    let opts = BeginOpts {
        kept: key.level_kept.then(LabMusic::default),
        net_me: a.net_me,
        me: key.me,
        announcer: announcer.clone(),
        scenery_events,
        // (the podium only follows a match that is not the Lab's)
        podium: world.setup.flow.then(|| crate::audio::podium_montages(a.source.store())),
        weather: a.weather,
        ..BeginOpts::default()
    };
    let mut calls: Vec<Line> = Vec::new();
    let glue = MatchAudio::with_opts(world, known.clone(), &mut calls, opts);
    let (mut scopes, mut music) = (Vec::new(), Vec::new());
    for l in &calls {
        match &l.call {
            Call::Scope { name, keep, lazy } => {
                let keep: Vec<&str> = keep.iter().map(String::as_str).collect();
                let lazy: Vec<&str> = lazy.iter().map(String::as_str).collect();
                match a.source.prepare(name, &keep, &lazy) {
                    Ok(p) => scopes.push(p),
                    Err(e) => eprintln!("mvs: audio: the scope {name} prepared: {e}"),
                }
            }
            Call::ScopeMusic { ev, values, flow } => {
                let values: Vec<&str> = values.iter().map(String::as_str).collect();
                match a.source.prepare_music(ev, &values, flow.as_ref().map(MusicFlow::of)) {
                    Ok(p) => music.push(p),
                    Err(e) => eprintln!("mvs: audio: the music {ev} prepared: {e}"),
                }
            }
            _ => {}
        }
    }
    AudioBegun { glue, calls, scopes, music, known, announcer }
}

/// A job running on the loader, for the match of its key.
pub struct Pending {
    #[cfg(feature = "custom-fighters")]
    package_error: Option<String>,
    pub key: PrepKey,
    ticket: mvs_load::Ticket<Result<Prepared, String>>,
    started: Instant,
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pending").field("key", &self.key).finish()
    }
}

impl Pending {
    /// `job` started on the loader.
    pub fn start(job: PrepareJob) -> Pending {
        let key = job.key.clone();
        Pending {
            #[cfg(feature = "custom-fighters")]
            package_error: None,
            key,
            ticket: mvs_load::spawn(move || job.run()),
            started: Instant::now(),
        }
    }

    /// The job has ended (its parts, its failure or its panic).
    pub fn is_ready(&mut self) -> bool {
        self.ticket.is_ready()
    }

    /// Its parts once it has ended (None: not yet). A job that failed gives Some(Ok(None)) and says why: the start
    /// then loads on the frame thread, which meets the failure itself. A job that panicked gives Some(Err): the start
    /// is given up, never loaded again on the frame thread, where it would meet the same panic.
    pub fn take(&mut self) -> Option<Result<Option<Box<Prepared>>, Panicked>> {
        let r = self.ticket.try_take()?;
        #[cfg(feature = "custom-fighters")]
        if let Ok(Err(reason)) = &r
            && self.key.setup.players.iter().any(|p| p.character.as_deref().is_some_and(mvs_data::is_package_key))
        {
            self.package_error = Some(reason.clone());
        }
        Some(ended(r, self.started, &self.key.stage))
    }

    #[cfg(feature = "custom-fighters")]
    pub(crate) fn package_error(&self) -> Option<String> {
        self.package_error.clone()
    }

    /// Waits for its parts (a scripted run, whose frames must not depend on the load's time); as [`Pending::take`].
    pub fn wait(self) -> Result<Option<Box<Prepared>>, Panicked> {
        ended(self.ticket.wait(), self.started, &self.key.stage)
    }
}

/// A job's result, its whole time noted; a failure and a panic each say why (the match on `stage`).
fn ended(
    r: Result<Result<Prepared, String>, Panicked>,
    started: Instant,
    stage: &str,
) -> Result<Option<Box<Prepared>>, Panicked> {
    match r {
        Ok(Ok(mut p)) => {
            p.laps.push(("prepared", started.elapsed().as_secs_f64() * 1e3));
            Ok(Some(Box::new(p)))
        }
        Ok(Err(e)) => {
            eprintln!("mvs: the match's load off the frame thread: {e}");
            Ok(None)
        }
        Err(p) => {
            eprintln!("mvs: the match's load on {stage} given up: {p}");
            Err(p)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_selection_rejects_missing_or_unagreed_packages_before_loading() {
        let mut start = MatchStart::new(crate::run::default_setup(), MatchKind::LocalPlay, 42);
        assert!(start.stage_pin(None).unwrap().is_none());
        start.map = Some("map_stage_missing".into());
        assert!(start.stage_pin(None).is_err());
        start.map = Some("map_custom_moonbridge".into());
        let pin = start.stage_pin(None).unwrap().unwrap();
        assert_eq!(pin.layout.base, "m011");
        assert_eq!(start.offline_rematch().unwrap().stage_pin(None).unwrap().as_ref(), Some(&pin));
        start.kind = MatchKind::Online { net: None };
        assert!(start.stage_pin(None).is_err());
        start.agreed_stage = Some("old".into());
        assert!(start.stage_pin(None).is_err());
        start.agreed_stage.clone_from(&pin.digest);
        assert_eq!(start.stage_pin(None).unwrap(), Some(pin));
        start.map = Some("map_normal".into());
        assert!(start.stage_pin(None).is_err(), "a package cannot be replaced by a stock map");
    }

    #[test]
    fn a_replay_stage_never_opens_as_a_new_match() {
        use mvs_stage::package;
        let folder = std::env::temp_dir().join(format!("mvs-stage-pin-{}", std::process::id()));
        package::landing(&folder, "archived_landing", "Previous Landing").unwrap();
        let p = package::load(&folder).unwrap();
        let mut start = MatchStart::new(crate::run::default_setup(), MatchKind::Playback { file: None }, 42);
        start.map = Some(p.map.clone());
        start.stage.clone_from(&p.layout.base);
        start.layout = Some(package::replay(&folder, &p.map, &p.digest, &p.layout.base).unwrap());
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(start.stage_pin(None).is_err(), "a playback needs the recorded digest");
        start.agreed_stage = Some(p.digest.clone());
        let pin = start.stage_pin(None).unwrap().unwrap();
        assert_eq!(pin.digest.as_ref(), Some(&p.digest));
        assert!(package::find(&p.map).is_none());
        start.kind = MatchKind::LocalPlay;
        assert!(start.stage_pin(None).is_err());
        start.kind = MatchKind::Online { net: None };
        assert!(start.stage_pin(None).is_err());
    }

    #[test]
    fn a_failed_load_loads_again_and_a_panicked_one_is_given_up() {
        let at = Instant::now();
        assert!(matches!(ended(Ok(Err("no stage".into())), at, "s"), Ok(None)));
        let p = Panicked("boom".into());
        assert_eq!(ended(Err(p.clone()), at, "s").err(), Some(p));
    }
}
