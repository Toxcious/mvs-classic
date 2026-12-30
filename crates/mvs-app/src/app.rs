//! The program from its start to its quit: the parts every screen shares (the window,
//! the GPU, the devices, the store's renderer, sound and UI, the settings) and the screen that runs on them, the
//! title, the menus, a match's load or the match, one at a time, each frame's answer naming the next. The launcher
//! is a program of its own (`mvs-launcher`, crate::launcher) that starts this one on its store.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use mvs_audio::{Audio, Backend};
use mvs_render::gpu::{Gpu, GpuTimer};
use mvs_render::{Assets, Passes, Renderer, SwapChain};
use mvs_settings::Settings;
use mvs_sim::MatchSetup;
use mvs_store::Store;
use mvs_ui::Ui;
use mvs_ui::bindings::Bindings;
use mvs_ui::bundle::Bundle;
use mvs_ui::element::ElementList;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::lobby::LocalLobby;
use mvs_ui::menu::session::Session;
use mvs_ui::text::{Fonts, GameText};

use crate::apply::SettingsApply;
use crate::input::{DeviceKind, Devices};
use crate::lab_setup::LabCarry;
use crate::loading::Loading;
use crate::menu_audio::MenuMusic;
use crate::menus::MenuHost;
use crate::perf::{Perf, Totals};
use crate::platform::Window;
use crate::run::{MatchLoop, MatchOptions, default_setup};
use crate::script::ScriptRun;
use crate::{Error, Result};

/// A paced script frame's shortest length, s (60 a second).
const SCRIPT_FRAME_S: f64 = 1.0 / 60.0;

/// The frames the menus run after a match before what it left is let go (`Shell::trim_unused`): their screen and
/// level have looked up what they draw, the stage music has played out.
const MENU_TRIM_FRAMES: u32 = 120;

/// How the shell opens.
#[derive(Debug)]
pub struct ShellOptions {
    /// The store opened at the start (None: a load bench's own, or none).
    pub store: Option<PathBuf>,
    /// The data folder (settings.json, saves): mvs_settings::data_dir.
    pub data: PathBuf,
    /// The client area's size (the monitor's in full screen).
    pub size: [u32; 2],
    pub full_screen: bool,
    pub adapter: Option<String>,
    /// The HUD, the menus, the fade and the results drawn (the mvs-ui crate).
    pub ui: bool,
    /// The sound played on the default device (off with `--no-audio`).
    pub audio: bool,
    /// The sound mixed to a buffer nobody hears, not to the device (`--load-bench`).
    pub audio_offline: bool,
    /// The release's online defaults (`online.json` beside the program; `--online-defaults`): read by a normal run's
    /// sign-in and the launcher's Online tab.
    pub online_defaults: PathBuf,
    /// (dev) `--fake-device-lost <frame>`: the graphics device taken as lost from that present of the window's swap
    /// chain on (counted from 1), as a driver update or crash would leave it (`SwapChain::fake_device_lost_at`).
    pub fake_device_lost: Option<u64>,
}

/// What the UI crate's screens share, loaded once with the store: the element batches, the menus' widget bundle,
/// its fonts, the game's text.
pub struct UiShared {
    pub ui: Ui,
    pub menu: Arc<Bundle>,
    pub menu_fonts: Fonts,
    pub text: Arc<GameText>,
    /// The frame's elements (cleared by whoever draws).
    pub list: ElementList,
    pub timer: GpuTimer,
    /// The menus' key bindings (LoadInputBindings: the saved ones, else the build's defaults).
    pub bindings: Bindings,
    /// The window's pointer as the menu screens share it.
    pub pointer: Pointer,
    /// Camera shortcuts and the spectator display preference last used this session.
    pub watch: mvs_ui::spectator::Preferences,
}

/// The parts every screen runs on.
pub struct Shell {
    pub swap: SwapChain,
    /// The GPU while no store is open; it moves into the renderer when one opens (exactly one of the two is set).
    gpu: Option<Gpu>,
    /// The store's renderer (its Assets hold the store).
    pub renderer: Option<Renderer>,
    pub devices: Devices,
    pub perf: Perf,
    /// The sound engine (None with `--no-audio` or before a store opens).
    pub audio: Option<Audio>,
    /// The UI crate's shared parts (None with `--no-ui` or before a store opens).
    pub ui: Option<UiShared>,
    pub settings: Settings,
    /// What the settings' targets were last given, and the save (apply.rs).
    pub apply: SettingsApply,
    /// The data folder.
    pub data: PathBuf,
    /// The release's online defaults (ShellOptions::online_defaults).
    pub online_defaults: PathBuf,
    /// What the menus keep across screens (the homescreen queue, the Local Play flag, the kept lobby): handed to a
    /// menu view when it opens and taken back when it ends.
    pub session: Session,
    /// The menu music's flow.
    pub music: MenuMusic,
    /// A scripted run's script and tape (`--input-script`): the menus take their input and clock from it.
    pub script: Option<ScriptRun>,
    /// `--press-results`: the V key (the menus' OnSubmit3: NEXT) pressed on every results screen of the run this
    /// many seconds after it opens.
    pub results_press: Option<f64>,
    /// `--real-pace` on a scripted run: its frames at 60 a second on the wall clock, presented synced.
    pub real_pace: bool,
    /// The directory a scripted run's pictures go to.
    pub script_out: PathBuf,
    /// How far a scripted run is from its first frame (the menus' settling).
    pub script_gate: crate::menus::ScriptGate,
    /// A match's scenery has begun and not ended (the next match's stage change and the match's end end it).
    pub scenery_open: bool,
    /// The effects of a level a Lab fighter change keeps, from the match's finish to the next match's start
    /// (run.rs: the scenery's blocks hold ids on its particle player).
    pub kept_level: Option<mvs_render::fx::KeptLevel>,
    /// Which controller ids had a pad at the menus' last poll (a change is a pad plugged in or out).
    pub pads_seen: [bool; crate::input::pad::SLOTS],
    /// The menus' online client and the net service under it (None: no `--online-config`).
    pub online: Option<std::rc::Rc<std::cell::RefCell<crate::online::hub::OnlineHub>>>,
    pub net: Option<mvs_net::service::NetHandle>,
    /// `--feed` with `--online-config`: a menus' online match's local inputs are that trace's.
    pub online_feed: Option<String>,
    /// (the port's own, dev) `--wheel`: the matches of `crate::wheel::switched` run this Chaos Wheel rule.
    pub wheel: Option<mvs_sim::setup::Wheel>,
    /// (the port's own, dev) `--free-cam`: the matches draw through a free camera that starts this far from the
    /// game's view: yaw and pitch (degrees) and the distance factor.
    pub free_cam: Option<[f64; 3]>,
    /// (the port's own, dev) `--test-3d`: the local matches run the 3D feel test (`mvs_sim::world::depth3d`), Q / E
    /// or L3 with the left stick's up and down to strafe.
    pub test_3d: bool,
    /// (the port's own, dev) `--ko-cam`: the KO cam in any local match (the command line's, a custom lobby's, Local
    /// Play's), its lobby option or not.
    pub ko_cam: bool,
    /// (the port's own, dev) `--play-of-match`: the play of the match in any local match, as `ko_cam`.
    pub play_of_match: bool,
    /// (the port's own, dev) `--backdrop`: the stage select screen's backdrops asked for on the main menu, in order
    /// (`crate::backdrop::DevBackdrop`), each taken once.
    pub dev_backdrops: Vec<crate::backdrop::DevBackdrop>,
    /// (the port's own, dev) `--weather <pick>`: every match of the run takes this weather pick, a replay's too.
    pub weather: Option<mvs_protocol::weather::Weather>,
    /// (the port's own, dev) `--rave-tier high|low`: every Rave match keeps this tier, no frame lowers it.
    pub rave_tier: Option<mvs_render::weather::RaveTier>,
    /// (the port's own) The custom maps' pictures: registered with the renderer's assets when the store opens, their
    /// maker started for the missing ones (`crate::map_pictures`).
    pub map_pictures: crate::map_pictures::MapPictures,
    want_ui: bool,
    want_audio: bool,
    audio_backend: Backend,
    /// Last, so it drops after the swap chain and renderer that draw to it (a Wayland surface has to outlive its
    /// swap chain).
    pub window: Window,
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell").field("size", &self.swap.size).field("store", &self.renderer.is_some()).finish()
    }
}

impl Shell {
    /// A load is waited for at the frame that asks for it: a scripted run's (its frames and tape, for the
    /// compare), unless
    /// it runs with `--live-loads`. Else the frames run on while it loads on the loader.
    pub fn waits_loads(&self) -> bool {
        self.script.as_ref().is_some_and(|s| !s.live_loads)
    }

    /// The window, the GPU and its swap chain, the devices, the settings; the store's parts when `o.store` is given.
    pub fn new(o: &ShellOptions) -> Result<Box<Shell>> {
        let window = Window::new("MVS Classic", o.size, o.full_screen)?;
        let gpu = Gpu::new(o.adapter.as_deref(), false);
        // (Linux: no Vulkan driver DXVK can use is said in a box; the error then ends the program)
        #[cfg(not(windows))]
        let gpu = gpu.inspect_err(|e| crate::platform::no_device(&window, e));
        let gpu = gpu?;
        crate::crash::context::set_gpu(&gpu);
        let mut swap = SwapChain::new(&gpu, window.hwnd, window.size)?;
        if let Some(frame) = o.fake_device_lost {
            swap.fake_device_lost_at(frame);
        }
        let perf = Perf::new(&gpu, true);
        let mut settings = Settings::load(&o.data);
        // (the settings as on disk are the saved ones; an update's new default background is then given once, and
        // saved with the next change)
        let apply = SettingsApply::new(&settings, &o.data);
        settings.ui.offer_menu_background();
        let mut shell = Box::new(Shell {
            window,
            swap,
            gpu: Some(gpu),
            renderer: None,
            devices: Devices::default(),
            perf,
            audio: None,
            ui: None,
            apply,
            settings,
            data: o.data.clone(),
            online_defaults: o.online_defaults.clone(),
            session: Session::new(mvs_settings::stats::StatsFile::open(&o.data)),
            music: MenuMusic::default(),
            script: None,
            results_press: None,
            script_out: PathBuf::from("."),
            script_gate: crate::menus::ScriptGate::default(),
            real_pace: false,
            scenery_open: false,
            kept_level: None,
            pads_seen: [false; crate::input::pad::SLOTS],
            online: None,
            net: None,
            online_feed: None,
            wheel: None,
            free_cam: None,
            test_3d: false,
            ko_cam: false,
            play_of_match: false,
            dev_backdrops: Vec::new(),
            weather: None,
            rave_tier: None,
            map_pictures: crate::map_pictures::MapPictures::default(),
            want_ui: o.ui,
            want_audio: o.audio,
            audio_backend: if o.audio_offline { Backend::Offline } else { Backend::Wasapi },
        });
        if let Some(dir) = &o.store {
            shell.open_store(dir)?;
        }
        Ok(shell)
    }

    /// The online client's events and timers run (a screen that shows no menu: its view is kept for the next).
    pub fn online_poll(&mut self) {
        if let Some(h) = &self.online {
            let mut h = h.borrow_mut();
            let now = h.clock();
            h.poll(now);
        }
    }

    /// A scripted run's frame on a screen the script does not drive (`ScriptRun::passive`), drawn and not yet
    /// presented: the picture of it written to the script's `--out` when one is due.
    pub fn script_frame(&mut self, in_play: bool) -> Result<()> {
        if self.script.is_none() {
            return Ok(());
        }
        let renderer = self.renderer.as_ref().ok_or_else(|| Error::Match("no store is open".into()))?;
        let hub = self.online.as_ref().map(|h| h.borrow());
        script_frame(&mut self.script, &self.script_out, renderer, &self.swap, in_play, hub.as_deref())
    }

    /// The store at `dir` opened: the renderer on it (every pass), the sound engine, the UI's shared parts. Each part
    /// is built before the shell takes it: on any failure the shell keeps its GPU and no store, as before the call.
    pub fn open_store(&mut self, dir: &Path) -> Result<()> {
        let Some(gpu) = self.gpu.as_ref() else {
            return Err(Error::Match("a store is open already".into()));
        };
        eprintln!("mvs: {} on {}", dir.display(), gpu.adapter);
        if !dir.join("store.json").is_file() {
            return Err(Error::Match(format!(
                "no store at {}: the launcher builds a player's; from the source, build the dev store with `cargo run \
                 --release -p mvs-import -- import --store content/.store` (docs/development.md)",
                dir.display()
            )));
        }
        // (one store for every part: its packs and its cache shared)
        let store = crate::import::cosmetics::open(dir, &self.data)?;
        crate::crash::context::set_store(&store);
        let assets = Assets::open(store.clone(), gpu)?;
        let audio = if self.want_audio {
            match Audio::new(Arc::new(store), self.audio_backend) {
                Ok(a) => Some(a),
                // (the port's own) A PC with no sound device, or one that will not open, plays without sound, as
                // `--no-audio` does; what the store's sound data lacks still stops the start.
                Err(e @ mvs_audio::AudioError::Output(_)) => {
                    eprintln!("mvs: {e}; playing without sound");
                    None
                }
                Err(e) => return Err(Error::Match(format!("audio: {e} (--no-audio runs without sound)"))),
            }
        } else {
            None
        };
        let gpu = self.gpu.take().expect("checked above");
        let mut renderer = match Renderer::try_new(gpu, assets, self.swap.size) {
            Ok(r) => r,
            Err(b) => {
                let (e, gpu, _) = *b;
                self.gpu = Some(gpu);
                return Err(e.into());
            }
        };
        renderer.passes = Passes::ALL;
        // (the main menu's backgrounds the home screen's switch offers; the chosen one reaches the renderer in
        // `apply_settings`)
        self.session.menu_backgrounds = renderer.menu_background_options().unwrap_or_else(|e| {
            eprintln!("mvs: the main menu's backgrounds: {e}: the home screen shows no background switch");
            Vec::new()
        });
        let ui = if self.want_ui {
            match ui_shared(&renderer, &self.settings) {
                Ok(u) => Some(u),
                Err(e) => {
                    self.gpu = Some(renderer.into_gpu());
                    return Err(e);
                }
            }
        } else {
            None
        };
        if let Some(u) = &ui {
            self.map_pictures = crate::map_pictures::MapPictures::start(
                renderer.assets(),
                &u.menu,
                Some(&renderer.gpu().adapter),
                &self.data,
            );
        }
        self.renderer = Some(renderer);
        self.audio = audio;
        // (the base scope, held from the sound engine's start)
        crate::audio::scope_base(&mut self.audio);
        self.ui = ui;
        // (the settings' scalability and volumes reach the renderer and the sound engine before the first picture)
        if let Err(e) = self.apply_settings() {
            self.close_store();
            return Err(e);
        }
        Ok(())
    }

    /// The open store closed: the sound engine, the UI's shared parts and the renderer dropped with their hold on
    /// the store's packs (an import switches them: Windows removes no pack still open), the GPU kept for the next
    /// `open_store`.
    pub fn close_store(&mut self) {
        // (a maker at work ends with its job: it reads the store's packs)
        self.map_pictures = crate::map_pictures::MapPictures::default();
        self.audio = None;
        self.ui = None;
        self.apply.store_closed();
        if let Some(r) = self.renderer.take() {
            self.gpu = Some(r.into_gpu());
        }
    }

    /// The GPU (the renderer's once a store is open).
    pub fn gpu(&self) -> &Gpu {
        match (&self.gpu, &self.renderer) {
            (Some(g), _) => g,
            (None, Some(r)) => r.gpu(),
            (None, None) => unreachable!("the GPU is the shell's or its renderer's"),
        }
    }

    /// The open store.
    pub fn store(&self) -> Option<&Store> {
        self.renderer.as_ref().map(|r| r.assets().store())
    }

    /// A load begins (a match's, or the menus' after a match): what it looks up from now on is its own, and
    /// [`Shell::trim_unused`] lets the rest go.
    pub fn begin_load(&self) {
        if let Some(r) = &self.renderer {
            r.assets().begin_load();
        }
    }

    /// Lets go what the screen now running does not use (kept only while something holds it): the content the store
    /// built, the decoded sound no scope holds, the effects, meshes and textures nothing looked up since the load
    /// began. Nothing is kept for a later screen: a load reads again what it needs. The line of what is kept.
    pub fn trim_unused(&mut self) -> String {
        let (content, content_freed) = self.store().map_or((0, 0), |s| {
            let freed = s.trim();
            (s.cache().stats().bytes, freed)
        });
        let media_freed = self.audio.as_ref().map_or(0, |a| a.media().trim());
        let media = self.audio.as_ref().map_or(0, |a| a.media().stats().bytes);
        let mut line = format!(
            "content kept {} MB ({} let go), sound {} MB ({} let go)",
            content >> 20,
            content_freed >> 20,
            media >> 20,
            media_freed >> 20
        );
        if let Some(r) = &mut self.renderer {
            let t = r.trim_unused();
            line += &format!(
                ", meshes and textures {} MB ({} let go), materials {} ({} let go; {} particle materials, {} mesh \
                 streams, {} decal materials)",
                t.assets.kept >> 20,
                t.assets.freed >> 20,
                t.assets.materials_kept,
                t.assets.materials_freed,
                t.particle_materials,
                t.mesh_streams,
                t.decal_materials
            );
        }
        line
    }

    /// The frame's start: waits for the swap chain to take a frame (latency 1), then for the frame rate limit.
    pub fn wait(&mut self) {
        self.swap.wait(1000);
    }

    /// The swap chain and the renderer's targets at the window's new size.
    pub fn resize(&mut self, size: [u32; 2]) -> Result<()> {
        match (&self.gpu, &mut self.renderer) {
            (Some(g), _) => self.swap.resize(g, size)?,
            (None, Some(r)) => {
                self.swap.resize(r.gpu(), size)?;
                r.resize(size)?;
            }
            (None, None) => unreachable!("the GPU is the shell's or its renderer's"),
        }
        Ok(())
    }
}

/// One frame's input to the screen that runs it.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// The real time since the last frame, s.
    pub dt: f64,
    /// The window's new client size when it changed this frame (the shell's swap chain and renderer resized already).
    pub resized: Option<[u32; 2]>,
    /// When the frame's work began (before the window's messages).
    pub cpu_start: Instant,
}

/// A Lab match's state carried through its restart, and the custom lobby a custom match returns to.
pub type LobbyKept = LocalLobby;

/// What kind of match runs, and what it keeps for its end.
#[derive(Debug, Default)]
pub enum MatchKind {
    /// No menu picked it: `default_setup` or the command line's.
    #[default]
    Default,
    /// A trace match whose set-up, seed and inputs drive the loop (`--replay`); its Rust trace written with
    /// `--trace-out`.
    Replay { name: String },
    /// The Lab: a restart's carry, None for the Lab's first match.
    Lab { carry: Option<Box<LabCarry>> },
    /// A custom lobby's match: the lobby the match returns to.
    Custom { lobby: Box<LobbyKept> },
    /// Local Play: back to the main menu at its end.
    LocalPlay,
    /// An arcade round: the run in the session, advanced at its end.
    Arcade,
    /// An online match (the command line's): its tick source, taken by the match loop.
    Online { net: Option<Box<crate::online::Online>> },
    /// A tutorial (Map_TrophyRoom_Tutorial's TutorialGameMode): its widgets over
    /// the match, back to the main menu at its end screen.
    Tutorial,
    /// A Waves run (`waves.rs`): its result page at its end.
    Waves { variant: mvs_sim::setup::WavesVariant },
    /// A Gauntlet run (`gauntlet.rs`): its draft held over the World, its end text over it.
    Gauntlet,
    /// (the port's own) A replay file played (`--play-replay`): its inputs drive the match, its hashes check it; the
    /// file taken by the match loop.
    Playback { file: Option<Box<crate::replay::file::ReplayFile>> },
}

/// A match to load and run (a lobby's match, the Lab's first set-up).
#[derive(Debug)]
pub struct MatchStart {
    pub setup: MatchSetup,
    /// Only the rules agreed for this custom game or named by this recording.
    pub custom_rules: mvs_sim::world::custom_rules::ActiveRules,
    pub kind: MatchKind,
    /// The World's seed (a replay's: its trace's).
    pub seed: i32,
    /// The stage's key (StageName): the trace stage's unless a map, `--stage` or the host's set-up names another.
    pub stage: String,
    /// The match's MapData (None: a dev room on `stage`).
    pub map: Option<String>,
    /// The package digest agreed by this lobby or pinned by this recording.
    pub(crate) agreed_stage: Option<String>,
    /// The local player.
    pub me: usize,
    /// Each player's name ('' where none is given).
    pub usernames: Vec<String>,
    /// The local humans: (player slot, device, binding set) each (Local Play); None: `me` alone on the keyboard and
    /// pad 0.
    pub humans: Option<Vec<(usize, DeviceKind, usize)>>,
    /// Its parts built on a loader thread (`crate::prepare`): taken when their key is this start's.
    pub prepared: Option<Box<crate::prepare::Prepared>>,
    /// A new Lab's menu built on the loading screen (`crate::lab_host::LabAhead`).
    pub lab_ahead: Option<Box<crate::lab_host::LabAhead>>,
    /// A developer preview (`--stage-layout`) or the archived stage for this playback.
    pub layout: Option<Arc<mvs_stage::Layout>>,
    /// (the port's own) The weather picked for the match's stage (`crate::weather::pick_of`): a picture only, never
    /// in `setup` (the sim, the prepared parts' key and the trace headers never see it).
    pub weather: mvs_protocol::weather::Weather,
    /// (the port's own) The highlights shown before the results (a lobby's KO cam and play of the match options): a
    /// picture only, never in `setup`. Default: none.
    pub highlights: mvs_protocol::online::Highlights,
    /// The fighters pinned for an online match or restored from a recording.
    #[cfg(feature = "custom-fighters")]
    pub(crate) fighters: Option<crate::packages::online::Held>,
}

impl MatchStart {
    /// A match on `setup` in the trace stage, `me` 0 with the keyboard and pad 0.
    pub fn new(setup: MatchSetup, kind: MatchKind, seed: i32) -> MatchStart {
        MatchStart {
            setup,
            custom_rules: Default::default(),
            kind,
            seed,
            stage: mvs_sim_trace::TRACE_STAGE.to_owned(),
            map: None,
            agreed_stage: None,
            me: 0,
            usernames: Vec::new(),
            humans: None,
            prepared: None,
            lab_ahead: None,
            layout: None,
            weather: mvs_protocol::weather::Weather::DEFAULT,
            highlights: mvs_protocol::online::Highlights::default(),
            #[cfg(feature = "custom-fighters")]
            fighters: None,
        }
    }

    /// A fresh seed for a round started from the menus, including an offline rematch.
    pub(crate) fn menu_seed() -> i32 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| (d.as_nanos() & 0x7fff_ffff) as i32)
    }

    /// Keep the picks as they were loaded, before the match spends lives or swaps controllers.
    /// The loader builds a fresh world and recorder. The previous round's prepared data belongs to it alone.
    pub(crate) fn offline_rematch(&self) -> Option<Box<Self>> {
        let kind = match &self.kind {
            MatchKind::LocalPlay => MatchKind::LocalPlay,
            MatchKind::Custom { lobby } => MatchKind::Custom { lobby: lobby.clone() },
            _ => return None,
        };
        let mut next = Self::new(self.setup.clone(), kind, self.seed);
        next.custom_rules.clone_from(&self.custom_rules);
        next.stage.clone_from(&self.stage);
        next.map.clone_from(&self.map);
        next.agreed_stage.clone_from(&self.agreed_stage);
        next.layout.clone_from(&self.layout);
        next.me = self.me;
        next.usernames.clone_from(&self.usernames);
        next.humans.clone_from(&self.humans);
        next.weather = self.weather;
        next.highlights = self.highlights;
        Some(Box::new(next))
    }

    /// The match no menu picks (`default_setup`).
    pub fn default_match(seed: i32) -> MatchStart {
        MatchStart::new(default_setup(), MatchKind::Default, seed)
    }

    /// A trace match replayed (its set-up and seed are the trace's).
    pub fn replay(name: &str) -> MatchStart {
        MatchStart::new(MatchSetup::default(), MatchKind::Replay { name: name.to_owned() }, 0)
    }
}

/// How a match ended: where the program goes next.
#[derive(Debug)]
pub enum MatchEnd {
    /// The main menu.
    Home,
    /// Back to the custom lobby it started from.
    Lobby(Box<LobbyKept>),
    /// The Lab's Spawn All Players on another roster: the match made anew on the carry.
    LabRestart(Box<LabCarry>),
    /// (the port's own) A Gauntlet run's Play Again: the next run's match.
    Again(Box<MatchStart>),
    /// The results screen over the podium, then the end it holds.
    Results(Box<crate::results::ResultsStart>),
    /// The window closed.
    Quit,
}

/// Where the menus open (the return from a match).
#[derive(Debug, Default)]
pub struct MenuReturn {
    /// The custom lobby to show again.
    pub lobby: Option<Box<LobbyKept>>,
}

/// A screen's answer at the end of its frame.
#[derive(Debug)]
pub enum Go {
    Stay,
    /// The title screen (UI_Welcome).
    Title,
    /// The menus.
    Menu(MenuReturn),
    /// The pre-match screen over the PreMatch level (a custom lobby's Start).
    PreMatch(Box<mvs_ui::menu::screens::pre_match::setup::PreMatchStart>),
    /// The loading screen, then the match.
    Load(Box<MatchStart>),
    /// Resolve a saved match and its exact packages behind the loading screen.
    Watch(PathBuf),
    /// The match at once (no loading screen).
    Match(Box<MatchStart>),
    /// The results screen over the podium after a match.
    Results(Box<crate::results::ResultsStart>),
    Quit,
}

/// The screen running.
pub enum State {
    Title(Box<MenuHost>),
    Menu(Box<MenuHost>),
    Loading(Box<Loading>),
    Match(Box<MatchLoop>),
    Results(Box<crate::results::ResultsHost>),
}

impl State {
    /// The screen's frame.
    fn frame(&mut self, shell: &mut Shell, f: &Frame) -> Result<StateOut> {
        // (the online client runs under every screen: the menus take its view, the others its timers alone)
        if !matches!(self, State::Title(_) | State::Menu(_)) {
            shell.online_poll();
        }
        Ok(match self {
            State::Title(m) | State::Menu(m) => StateOut::Go(m.frame(shell, f)?),
            State::Loading(l) => StateOut::Go(l.frame(shell, f)?),
            State::Match(m) => m.frame(shell, f)?.map_or(StateOut::Go(Go::Stay), StateOut::End),
            State::Results(r) => StateOut::Go(r.frame(shell, f)?),
        })
    }

    /// The program leaves while the screen runs (the window closed, a timed run's end).
    fn leave(&mut self, shell: &mut Shell) -> Result<()> {
        match self {
            State::Match(m) => m.end(shell),
            State::Title(_) | State::Menu(_) | State::Loading(_) | State::Results(_) => Ok(()),
        }
    }
}

enum StateOut {
    Go(Go),
    End(MatchEnd),
}

/// How the program runs.
#[derive(Debug, Default)]
pub struct RunOptions {
    /// The first screen's: a match's shots, replay pace and throttle (the later matches take the defaults).
    pub first: MatchOptions,
    /// `--press-results` (`Shell::results_press`).
    pub results_press: Option<f64>,
    /// One match and out (the command line's match): every match end quits.
    pub once: bool,
    /// `--bench <secs>`: the frames counted from the first drawn one for that long, one `mvs: bench` line, out.
    pub bench: Option<f64>,
    /// `--input-script`, `--menu-tape`, `--shot-frames`: a scripted menu run (script.rs).
    pub script: crate::script::ScriptOptions,
    /// `--relay`, `--host`, `--join`, `--key`: an online match first (None: none).
    pub online: Option<crate::online::OnlineOptions>,
}

/// The program: the shell and its screen.
pub struct App {
    /// Boxed: the shell is a large value, and the program's start-up frames of a debug build each held copies of it.
    pub shell: Box<Shell>,
    state: State,
    once: bool,
}

impl App {
    /// The first screen opened on the shell.
    pub fn new(mut shell: Box<Shell>, first: Go, o: &RunOptions) -> Result<App> {
        shell.script = crate::script::ScriptRun::new(&o.script, shell.swap.size)?;
        shell.results_press = o.results_press;
        if let Some(s) = &shell.script {
            shell.script_out = o.first.out.clone();
            shell.real_pace = o.first.real_pace;
            shell.devices.script_pads(None);
            shell.script_gate = crate::menus::ScriptGate::new(s.player.script().start == crate::script::Start::Menu);
        }
        let state = match first {
            Go::Match(start) => State::Match(Box::new(MatchLoop::new(&mut shell, *start, &o.first)?)),
            go => enter(&mut shell, go)?.ok_or_else(|| Error::Match("no first screen".into()))?,
        };
        Ok(App { shell, state, once: o.once })
    }

    /// Frames until the program quits.
    pub fn run(&mut self, o: &RunOptions) -> Result<()> {
        let clock = Instant::now();
        let mut last = 0.0;
        // (the screen's first frame: its load is not caught up)
        let mut first = true;
        let mut bench_start = None;
        // (--real-pace on a script: the due time of the frame, seconds)
        let mut due = clock.elapsed().as_secs_f64();
        let mut notes = crate::audio::NoteLog::default();
        let mut setup = crate::input::controller::Setup::default();
        self.shell.devices.load_controllers(&self.shell.settings.controllers);
        // (a scripted run's frames: the online client's clock, 60 a second)
        let mut frames = 0u32;
        let mut window_mode = self.shell.window.mode();
        let mut focus = None;
        // (back in the menus after a match: the frames until what the match left is let go)
        let mut trim_in: Option<u32> = None;
        let bench_line = |shell: &Shell| {
            if let Some(t) = &shell.perf.totals {
                eprintln!("mvs: bench {}", t.line());
            }
        };
        loop {
            self.shell.wait();
            let now = clock.elapsed().as_secs_f64();
            let cpu_start = Instant::now();
            let mut resized = None;
            if !self.shell.window.pump(&mut self.shell.devices, &mut resized) {
                self.shell.window.hide();
                self.state.leave(&mut self.shell)?;
                bench_line(&self.shell);
                return Ok(());
            }
            // A resize or the first frame back can itself fail. Record changes before touching the back buffer.
            let window = &self.shell.window;
            if resized.is_some() || window.mode() != window_mode {
                window_mode = window.mode();
                crate::crash::context::set_window(window.size, window_mode);
            }
            let state = if window.minimized() {
                "minimized"
            } else if window.foreground() {
                "foreground"
            } else {
                "background"
            };
            if focus != Some((state, window.last_blur)) {
                crate::crash::context::set_focus(state, window.last_blur);
                focus = Some((state, window.last_blur));
            }
            if let Some(size) = resized {
                self.shell.resize(size)?;
            }
            // (the window's pointer follows the mouse whatever shows; no screen has owned it or taken input yet. A
            // scripted run takes no real mouse or keyboard: its script drives the screens.)
            let scripted = self.shell.script.is_some();
            if let Some(ui) = self.shell.ui.as_mut() {
                ui.pointer.begin_frame();
                if !scripted {
                    ui.pointer.window_moves(self.shell.window.menu_input());
                }
            }
            // (a scripted run over the net service: real time, its frames at most 60 a second, so the script's frames
            // and the host core's clock keep together; else the fake queue's clock is the script's frames)
            let paced = self.shell.script.is_some() && self.shell.net.is_some();
            if paced {
                // Deviation: the port's own pace of a scripted run with --online-config (the two-exe runs).
                let left = SCRIPT_FRAME_S - cpu_start.elapsed().as_secs_f64();
                if left > 0.0 {
                    std::thread::sleep(std::time::Duration::from_secs_f64(left));
                }
            } else if self.shell.script.is_some() && self.shell.real_pace {
                // A scripted run at real time (--real-pace): frame n is due at n / 60 s on the wall clock (the
                // script's own frame counter is unchanged), the present synced.
                due += SCRIPT_FRAME_S;
                let late = clock.elapsed().as_secs_f64() - due;
                if late > 0.25 {
                    // (a load or a stall: the schedule restarts here, not a burst of frames to catch up)
                    due += late;
                }
                loop {
                    let left = due - clock.elapsed().as_secs_f64();
                    if left <= 0.0 {
                        break;
                    }
                    if left > 0.002 {
                        std::thread::sleep(std::time::Duration::from_secs_f64(left - 0.002));
                    } else {
                        std::hint::spin_loop();
                    }
                }
            } else if self.shell.script.is_some()
                && let Some(h) = &self.shell.online
            {
                h.borrow_mut().script_clock = Some(f64::from(frames) * 1000.0 / 60.0);
            }
            frames += 1;
            setup.frame(&mut self.shell.devices, &mut self.shell.settings.controllers);
            let out = self.state.frame(&mut self.shell, &Frame { dt: now - last, resized, cpu_start })?;
            // (`--crash-test`: its crash once the title has drawn)
            if matches!(self.state, State::Title(_)) {
                crate::crash::test::title_drawn();
            }
            match &mut trim_in {
                Some(0) => {
                    trim_in = None;
                    eprintln!("mvs: back in the menus: {}", self.shell.trim_unused());
                }
                Some(n) => *n -= 1,
                None => {}
            }
            // (the device the player last touched: an active screen that took the frame's input wrote it, else the
            // window's touches do, a match's play and the title's included; the input no screen took is dropped)
            let touches = self.shell.devices.take_touches();
            if let Some(ui) = self.shell.ui.as_mut()
                && !ui.pointer.input_taken()
                && !scripted
            {
                ui.pointer.touched(&touches);
            }
            // (the game's cursor moved the pointer: the OS pointer goes there, SetMouseLocation, and a screen measures
            // the next mouse move from it. A scripted run leaves the user's pointer alone.)
            if let Some(ui) = self.shell.ui.as_mut()
                && let Some(at) = ui.pointer.take_warp()
                && !scripted
                && let Some(moved) = self.shell.window.warp_pointer(at)
            {
                ui.pointer.mouse = Some(moved);
            }
            self.shell.window.take_menu_input();
            // (every screen's sound, the menus' and the match's: once a frame)
            if crate::audio::drain_notes(&mut self.shell.audio, &mut notes) {
                self.shell.music.restart(&mut self.shell.audio);
            }
            // (an online pre-match runs two minutes of its own timers: a `win` gate's wait for its match does
            // not count them, the match's load and the rest of the menus do)
            let pre_match = matches!(&self.state, State::Menu(m) if m.in_pre_match());
            if let Some(s) = &mut self.shell.script
                && !(pre_match && s.player.waiting() == Some(crate::script::Gate::Win))
            {
                s.player.frame_passed().map_err(Error::Match)?;
            }
            // (the settings the screen's frame wrote, applied: apply.rs)
            self.shell.apply_settings()?;
            last = now;
            // (a script's end on a screen it does not drive: the menus end theirs themselves)
            let script_over = !matches!(self.state, State::Title(_) | State::Menu(_))
                && self.shell.script.as_ref().is_some_and(crate::script::ScriptRun::done);
            if script_over && let Some(s) = self.shell.script.take() {
                s.finish()?;
                self.state.leave(&mut self.shell)?;
                bench_line(&self.shell);
                return Ok(());
            }
            // (a local online match's end: its result and match.leave, OnlineHub::local_over; the return path of a
            // match left with no results, `left_with_no_results`)
            let back = match (&self.state, &out) {
                (State::Match(m), StateOut::End(MatchEnd::Home | MatchEnd::Quit)) => {
                    let note = m.load_given_up().then_some(mvs_ui::menu::custom_text::MATCH_NOT_LOADED);
                    left_with_no_results(&mut self.shell, None, note)
                }
                (State::Match(_), StateOut::End(end)) => {
                    if let Some(h) = &self.shell.online {
                        let podium = match end {
                            MatchEnd::Results(s) => Some(&s.eog.players[..]),
                            _ => None,
                        };
                        h.borrow_mut().local_over(podium);
                    }
                    None
                }
                _ => None,
            };
            let out = match back {
                Some(start) if matches!(out, StateOut::End(MatchEnd::Home)) => StateOut::Go(Go::PreMatch(start)),
                _ => out,
            };
            let go = match out {
                // (one match and out: the results screen's end quits)
                StateOut::Go(go) if self.once && matches!(self.state, State::Results(_)) && !matches!(go, Go::Stay) => {
                    Go::Quit
                }
                StateOut::Go(go) => go,
                StateOut::End(MatchEnd::Results(start)) => Go::Results(start),
                StateOut::End(_) if self.once => Go::Quit,
                StateOut::End(end) => go_of(&self.shell, end),
            };
            match go {
                Go::Stay => {}
                Go::Quit => {
                    // (gone from the screen at once: the program's teardown, the online service's sign-out
                    // included, takes a moment after)
                    self.shell.window.hide();
                    bench_line(&self.shell);
                    return Ok(());
                }
                go => {
                    // (after a match and its results: the stage's music is let go as it plays out under
                    // the menu's)
                    if matches!(self.state, State::Match(_) | State::Results(_))
                        && matches!(go, Go::Menu(_) | Go::PreMatch(_))
                    {
                        crate::audio::release_stage_music(&mut self.shell.audio);
                        // (what the menus look up from here is theirs; the match's rest goes once they have drawn)
                        self.shell.begin_load();
                        trim_in = Some(MENU_TRIM_FRAMES);
                    }
                    if let Some(s) = enter(&mut self.shell, go)? {
                        self.state = s;
                    }
                    first = true;
                    last = clock.elapsed().as_secs_f64();
                    continue;
                }
            }
            if first {
                // The screen's clock starts after its first frame's draw and present (after the
                // warm-up): that frame's lazy work is not caught up in steps.
                first = false;
                last = clock.elapsed().as_secs_f64();
                if o.bench.is_some() && bench_start.is_none() {
                    self.shell.perf.totals = Some(Totals::default());
                    bench_start = Some(last);
                }
            }
            self.shell.perf.frame(clock.elapsed().as_secs_f64());
            if let (Some(secs), Some(s)) = (o.bench, bench_start)
                && clock.elapsed().as_secs_f64() - s >= secs
            {
                bench_line(&self.shell);
                self.state.leave(&mut self.shell)?;
                return Ok(());
            }
            if self.shell.ui.is_none() {
                // Without the UI the perf line is the window's title.
                if let Some(r) = self.shell.perf.readout.take() {
                    self.shell.window.set_title(&format!("MVS Classic  {}", r.line()));
                }
            }
        }
    }
}

/// A match left for the menus with no results (Leave Match, the Lab's quit, a load given up): its online ticks
/// finished (`net`: a match whose load was given up; a played match's end finishes its own), then the session's
/// steps (`OnlineHub::left_with_no_results`). Gives the queue's pre-match screen when a Lab's queue goes on (no note
/// then); else the main menu's note is `note`, or the queue's own.
pub(crate) fn left_with_no_results(
    shell: &mut Shell,
    net: Option<Box<crate::online::Online>>,
    note: Option<&str>,
) -> Option<Box<mvs_ui::menu::screens::pre_match::setup::PreMatchStart>> {
    if let Some(o) = net {
        o.finish();
    }
    let mut back = None;
    let mut kick = None;
    if let Some(h) = &shell.online {
        let mut h = h.borrow_mut();
        let now = h.clock();
        match h.left_with_no_results(now) {
            crate::online::hub::LabReturn::PreMatch { modes, resume } => {
                back = Some(Box::new(crate::menus::queue_pre_match(&h, &shell.settings, modes, Some(resume))));
            }
            crate::online::hub::LabReturn::Note(n) => kick = Some(mvs_ui::menu::online_text::kick_text(&n)),
            crate::online::hub::LabReturn::None => {}
        }
    }
    if back.is_none()
        && let Some(text) = note.map(str::to_owned).or(kick)
    {
        shell.session.main_menu.note = text;
    }
    back
}

/// The screen a match's end goes to.
pub(crate) fn go_of(shell: &Shell, end: MatchEnd) -> Go {
    match end {
        MatchEnd::Home => Go::Menu(MenuReturn::default()),
        MatchEnd::Lobby(lobby) => Go::Menu(MenuReturn { lobby: Some(lobby) }),
        MatchEnd::LabRestart(carry) => Go::Match(Box::new(crate::lab_setup::restart(shell, *carry))),
        MatchEnd::Again(start) => Go::Match(start),
        MatchEnd::Results(start) => Go::Results(start),
        MatchEnd::Quit => Go::Quit,
    }
}

/// `Shell::script_frame` on the shell's parts, for a screen that holds them apart: the back buffer of `swap` drawn,
/// not yet presented.
pub fn script_frame(
    script: &mut Option<ScriptRun>,
    out: &Path,
    renderer: &Renderer,
    swap: &SwapChain,
    in_play: bool,
    hub: Option<&crate::online::hub::OnlineHub>,
) -> Result<()> {
    let Some(s) = script else { return Ok(()) };
    let Some(n) = s.passive(in_play, hub) else { return Ok(()) };
    let px = renderer.read_back(swap.back_buffer())?;
    let [w, h] = swap.size;
    let path = out.join(format!("{}-f{n}.png", s.player.script().name));
    mvs_render::image::write_png(&path, w, h, &px).map_err(Error::Match)?;
    eprintln!("mvs: {}", path.display());
    Ok(())
}

/// The screen `go` opens (None: Stay and Quit open none).
fn enter(shell: &mut Shell, go: Go) -> Result<Option<State>> {
    crate::crash::context::set_screen_of(&go);
    Ok(Some(match go {
        Go::Stay | Go::Quit => return Ok(None),
        Go::Title => State::Title(Box::new(MenuHost::title(shell)?)),
        Go::Menu(ret) => State::Menu(Box::new(MenuHost::new(shell, ret)?)),
        Go::PreMatch(start) => State::Menu(Box::new(MenuHost::pre_match(shell, *start)?)),
        Go::Load(start) => State::Loading(Box::new(Loading::new(shell, *start))),
        Go::Watch(path) => State::Loading(Box::new(Loading::watch(shell, path))),
        Go::Match(start) => {
            // A package can change or disappear after selection. This is the
            // common install point for loading jobs and custom stages.
            let mut online = None;
            let replay = matches!(start.kind, MatchKind::Playback { .. }) && shell.session.replays.reopen;
            let packaged = start.custom_rules.is_active() || start.map.as_deref().is_some_and(mvs_stage::is_custom_map);
            #[cfg(feature = "custom-fighters")]
            let packaged = packaged
                || start.fighters.is_some()
                || start.setup.players.iter().any(|p| p.character.as_deref().is_some_and(mvs_data::is_package_key));
            let recover = if !shell.waits_loads() && (packaged || replay) {
                match &start.kind {
                    MatchKind::Playback { .. } if replay => Some(MenuReturn::default()),
                    MatchKind::Custom { lobby } => Some(MenuReturn { lobby: Some(lobby.clone()) }),
                    MatchKind::LocalPlay | MatchKind::Lab { .. } => Some(MenuReturn::default()),
                    // A joiner that cannot load its pinned set must also leave the match on the host.
                    MatchKind::Online { .. } | MatchKind::Default if shell.online.is_some() => {
                        online = shell.online.clone();
                        Some(MenuReturn::default())
                    }
                    _ => None,
                }
            } else {
                None
            };
            match MatchLoop::new(shell, *start, &MatchOptions::default()) {
                Ok(game) => State::Match(Box::new(game)),
                Err(reason) if recover.is_some() => {
                    let reason = reason.to_string();
                    eprintln!("mvs: modded match could not start: {reason}");
                    let detail: String = reason.chars().take(240).collect();
                    let note = format!("{} {detail}", mvs_ui::menu::custom_text::MATCH_NOT_LOADED);
                    if let Some(h) = online {
                        h.borrow_mut().match_not_loaded();
                        let _ = left_with_no_results(shell, None, Some(&note));
                    } else if replay {
                        shell.session.replays.watch_error = Some(note);
                    } else {
                        shell.session.main_menu.note = note;
                    }
                    State::Menu(Box::new(MenuHost::new(shell, recover.expect("match return"))?))
                }
                Err(e) => return Err(e),
            }
        }
        Go::Results(start) => State::Results(Box::new(crate::results::ResultsHost::new(shell, *start)?)),
    }))
}

/// The UI's shared parts on a renderer's GPU and store; the key bindings the settings saved.
fn ui_shared(renderer: &Renderer, settings: &Settings) -> Result<UiShared> {
    let (gpu, store) = (renderer.gpu(), renderer.assets().store());
    let menu = Bundle::load(store, "menu")?;
    let menu_fonts = Fonts::new(store, &menu)?;
    let defaults: mvs_data::InputDefaults = mvs_data::entry(&*store.kind(mvs_data::KIND)?, mvs_data::path::INPUT)?;
    let mut ui = Ui::new(gpu, renderer.assets())?;
    // (the menus', HUD's and results' pictures load off the frame thread: an element shows once its picture is made;
    // each screen turns it off for a frame whose picture is written: a held clock, a shot, an unpaced script)
    ui.stream_pictures = true;
    Ok(UiShared {
        ui,
        menu: Arc::new(menu),
        menu_fonts,
        text: Arc::new(GameText::load(store)?),
        list: ElementList::default(),
        timer: GpuTimer::new(gpu, 2)?,
        bindings: Bindings::load(&defaults, settings.input.bindings.as_ref()),
        pointer: Pointer::default(),
        watch: Default::default(),
    })
}
