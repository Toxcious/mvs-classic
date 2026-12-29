//! Prepare the spawn roster while the Lab menu is open. The worker's copy
//! supplies assets and bindings only. The fight stays on the chosen frame.

use mvs_audio::{PreparedScope, ScopeSource};
use mvs_protocol::roster::CHARACTERS;
use mvs_render::fx::Fx;
use mvs_render::warm::{WarmLists, WarmMade};
use mvs_sim::World;
use mvs_ui::hud::Hud;
use mvs_view::ViewPoser;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use super::{MatchLoop, Shell};
use crate::audio::{Index, posted, scopes};
use crate::run::{HudMade, hud_inputs, hud_setup, label_input, view_prefs};

const SOUND_SCOPE: &str = "sandbox";

type Roster = Vec<(String, String)>;

// A cancelled job can still be building the whole roster. Reserve its slot
// before copying the world so repeated re-entry cannot queue copies or tie up
// other loader threads. Only scripted runs wait here, live frames retry in poll.
static LOADING: Mutex<bool> = Mutex::new(false);
static FINISHED: Condvar = Condvar::new();
struct Permit;

impl Permit {
    fn take(wait: bool) -> Option<Self> {
        let mut busy = LOADING.lock().unwrap_or_else(PoisonError::into_inner);
        if wait {
            busy = FINISHED.wait_while(busy, |b| *b).unwrap_or_else(PoisonError::into_inner);
        }
        if *busy {
            return None;
        }
        *busy = true;
        Some(Self)
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        *LOADING.lock().unwrap_or_else(PoisonError::into_inner) = false;
        FINISHED.notify_one();
    }
}

/// Only the additions of sandbox::prepare::extend cross back from the worker.
/// In particular the Lab may have changed training settings since the toggle.
struct Bindings {
    data: Arc<mvs_data::GameData>,
    names: Arc<mvs_sim::names::Names>,
    fixed: Arc<mvs_sim::world::Fixed>,
    boxes: [Vec<f32>; 3],
}

impl Bindings {
    fn take(w: World) -> Self {
        Self { data: w.data, names: w.names, fixed: w.fixed, boxes: [w.scratch.buf, w.scratch.vbuf, w.scratch.obuf] }
    }

    fn install(self, w: &mut World) {
        w.data = self.data;
        w.names = self.names;
        w.fixed = self.fixed;
        [w.scratch.buf, w.scratch.vbuf, w.scratch.obuf] = self.boxes;
    }
}

struct Ready {
    bindings: Bindings,
    poser: ViewPoser,
    hud: Box<HudMade>,
    sounds: Option<PreparedScope>,
}

struct Loaded {
    ready: Box<Ready>,
    lists: WarmLists,
    made: WarmMade,
}

impl Loaded {
    fn warm(self, sh: &mut Shell) -> Result<Box<Ready>, String> {
        let renderer = sh.renderer.as_mut().ok_or("missing Lab renderer")?;
        warm_rules(renderer).map_err(|e| e.to_string())?;
        if let Some(audio) = &mut sh.audio
            && let Err(e) = audio.prepare_ko_zoom()
        {
            eprintln!("KO Zoom sound unavailable: {e}");
        }
        renderer.install_warm(&self.lists, self.made).map_err(|e| e.to_string())?;
        Ok(self.ready)
    }
}

struct Parked {
    poser: Box<ViewPoser>,
    // The original Lab HUD, alongside the Sandbox widget bundle for seeks.
    hud: Box<HudMade>,
}

pub(super) struct Load {
    data: Arc<mvs_data::GameData>,
    fixed: Arc<mvs_sim::world::Fixed>,
    ticket: Option<mvs_load::Ticket<Result<Box<Loaded>, String>>>,
    staged: Option<Result<Box<Ready>, String>>,
    // The worker has only a weak reference. Cancelling never waits for a load.
    live: Arc<()>,
    parked: Option<Parked>,
}

impl Load {
    pub(super) fn start(m: &MatchLoop, sh: &Shell) -> Result<Self, String> {
        let mut load = Self {
            data: m.world.data.clone(),
            fixed: m.world.fixed.clone(),
            ticket: None,
            staged: None,
            live: Arc::new(()),
            parked: None,
        };
        load.launch(m, sh)?;
        Ok(load)
    }

    pub(super) fn matches(&self, m: &MatchLoop) -> bool {
        Arc::ptr_eq(&self.data, &m.world.data) && Arc::ptr_eq(&self.fixed, &m.world.fixed)
    }

    fn launch(&mut self, m: &MatchLoop, sh: &Shell) -> Result<(), String> {
        let Some(permit) = Permit::take(sh.waits_loads()) else { return Ok(()) };
        let store = sh.store().ok_or("missing Lab store")?.clone();
        let renderer = sh.renderer.as_ref().ok_or("missing Lab renderer")?;
        let warm = renderer.warm_job(None);
        let assets = renderer.assets_shared();
        let text = sh.ui.as_ref().ok_or("missing Lab UI")?.text.clone();
        let inputs = hud_inputs(sh, &m.kind);
        let names = m.usernames.clone();
        let source = sh.audio.as_ref().map(mvs_audio::Audio::source);
        let stage = m.stage_key.clone();
        let prefs = view_prefs(&sh.settings.ui);
        let me = m.me;
        #[cfg(feature = "custom-fighters")]
        let packages = m.packages.clone();
        let mut world = mvs_sim::sandbox::fork(&m.world);
        let check = Arc::downgrade(&self.live);
        self.ticket = Some(mvs_load::spawn(move || {
            let _permit = permit;
            let active = || check.upgrade().map(|_| ()).ok_or("Sandbox load cancelled");
            active()?;
            let data = mvs_data::GameData::load(&store, &CHARACTERS, &stage).map_err(|e| e.to_string())?;
            active()?;
            // Preparation can start on the toggle, before the match has branched.
            mvs_sim::sandbox::enable(&mut world);
            mvs_sim::sandbox::prepare::extend(&mut world, data)?;
            active()?;
            #[cfg(feature = "custom-fighters")]
            let poser = ViewPoser::new_local_with_packages(&store, &world, me, false, &prefs, &packages.views());
            #[cfg(not(feature = "custom-fighters"))]
            let poser = ViewPoser::new_local(&store, &world, me, false, &prefs);
            let poser = poser.map_err(|e| e.to_string())?;
            active()?;
            // This temporary effects player enumerates the added materials. The live
            // particle player owns the level and the scenery's component handles.
            let mut fx = Fx::new(&store, 0).map_err(|e| e.to_string())?;
            #[cfg(feature = "custom-fighters")]
            packages.configure_fx(&world, &mut fx)?;
            fx.set_local(me, false);
            fx.team_skins = prefs.team_skins;
            let lists = WarmLists::of(&world, &poser, &mut fx);
            drop(fx);
            active()?;
            let made = warm.run(&lists).map_err(|e| e.to_string())?;
            active()?;
            let bundle = mvs_ui::Bundle::load(&store, "hud").map_err(|e| e.to_string())?;
            #[cfg(feature = "custom-fighters")]
            let bundle = packages.hud_bundle(bundle);
            let mut setup = hud_setup(&inputs, &world, me, false, &names);
            // The card stays hidden until the first spin. Its pool can then
            // contain any rule, even when the Lab entered without a wheel.
            setup.wheel = Some((0..mvs_mutators::ALL.len()).collect());
            let hud = Hud::new(&bundle, &text, &world, &setup).map_err(|e| e.to_string())?;
            let warmed = mvs_ui::element::warm_hud(&assets, &bundle, &CHARACTERS)
                .inspect_err(|e| eprintln!("mvs: Sandbox HUD warm: {e}"))
                .ok();
            let hud = Box::new(HudMade { bundle, setup, hud, warmed });
            active()?;
            let sounds = source.and_then(|source| sounds(&world, &source));
            active()?;
            let ready = Box::new(Ready { bindings: Bindings::take(world), poser, hud, sounds });
            Ok(Box::new(Loaded { ready, lists, made }))
        }));
        Ok(())
    }

    /// Finish the frame-thread warm-up while browsing the Lab. Save errors for
    /// poll as well, so a failed load never keeps Resume waiting.
    pub(super) fn ready(&mut self, m: &MatchLoop, sh: &mut Shell) -> bool {
        if self.staged.is_none() && self.parked.is_none() {
            self.staged = self.finish(m, sh);
        }
        self.staged.is_some()
    }

    fn finish(&mut self, m: &MatchLoop, sh: &mut Shell) -> Option<Result<Box<Ready>, String>> {
        if !self.matches(m) {
            return Some(Err("the Lab changed during the Sandbox load".into()));
        }
        if self.ticket.is_none()
            && let Err(e) = self.launch(m, sh)
        {
            return Some(Err(e));
        }
        if !sh.waits_loads() && !self.ticket.as_mut()?.is_ready() {
            return None;
        }
        Some(match self.ticket.take()?.wait() {
            Ok(Ok(loaded)) => loaded.warm(sh),
            Ok(Err(reason)) => Err(reason),
            Err(panic) => Err(panic.to_string()),
        })
    }

    pub(super) fn poll(&mut self, m: &mut MatchLoop, sh: &mut Shell) -> Option<Result<Roster, String>> {
        if !self.ready(m, sh) {
            return None;
        }
        Some(self.staged.take()?.and_then(|ready| self.install(m, sh, *ready)))
    }

    fn install(&mut self, m: &mut MatchLoop, sh: &mut Shell, ready: Ready) -> Result<Roster, String> {
        if !self.matches(m) || m.world.sandbox.is_none() {
            return Err("the Lab changed during the Sandbox load".into());
        }
        let Ready { bindings, poser, mut hud, sounds } = ready;
        let ui = m.ui.as_mut().ok_or("missing Lab HUD")?;
        let world = &mut m.world;
        bindings.install(world);
        if let (Some(a), Some(p)) = (&mut sh.audio, sounds) {
            // Match startup drains these diagnostics only once. Discard just
            // this mid-match load's entry each time Sandbox opens.
            let prior = a.scope_stats.len();
            a.install_scope(world.flow.tick.unsigned_abs(), p);
            a.scope_stats.truncate(prior);
        }
        let menu = sh.ui.as_ref().and_then(|u| u.menu.menu.as_ref());
        let roster = CHARACTERS
            .into_iter()
            .map(|k| {
                let row = menu.and_then(|menu| menu.roster.iter().find(|r| r.fighter.as_deref() == Some(k)));
                let name = row.map(|r| r.display_name.as_str()).filter(|s| !s.is_empty()).unwrap_or(k);
                (k.to_owned(), name.to_owned())
            })
            .collect();
        labels(&mut hud.hud, sh, world, m.me);
        std::mem::swap(&mut ui.hud, &mut hud.hud);
        let poser = Box::new(std::mem::replace(&mut m.poser, poser));
        self.parked = Some(Parked { poser, hud });
        Ok(roster)
    }

    /// Seeking discards the outgoing timeline's hit messages and cooldown clocks.
    /// Keep the bundle in memory so loading a checkpoint never needs to open the store.
    pub(super) fn reset_hud(&self, m: &mut MatchLoop, sh: &Shell) {
        let (Some(parked), Some(ui), Some(shared)) = (&self.parked, &mut m.ui, &sh.ui) else { return };
        match Hud::new(&parked.hud.bundle, &shared.text, &m.world, &parked.hud.setup) {
            Ok(mut hud) => {
                labels(&mut hud, sh, &m.world, m.me);
                ui.hud = hud;
            }
            Err(e) => eprintln!("mvs: restoring Sandbox HUD: {e}"),
        }
    }

    pub(super) fn exit(self, m: &mut MatchLoop, sh: &mut Shell) {
        let Some(parked) = self.parked else { return };
        if let Some(a) = &mut sh.audio {
            a.unscope(m.world.flow.tick.unsigned_abs(), SOUND_SCOPE);
        }
        // Kept smoke components and per-pawn maps may refer to a departed spawn.
        // Transfer only the level, as a seek does, before restoring the Lab.
        if let Err(e) = m.fx_again(sh, m.world.flow.tick) {
            eprintln!("mvs: restoring Lab effects: {e}");
        }
        m.poser = *parked.poser;
        if let Some(ui) = &mut m.ui {
            ui.hud = parked.hud.hud;
        }
    }
}

fn labels(hud: &mut Hud, sh: &Shell, w: &World, me: usize) {
    if let Some(s) = &sh.ui {
        let players =
            (0..w.players.len()).map(|p| label_input(&sh.devices, &s.bindings, p, me, w.setup.local_play)).collect();
        let seats: Vec<_> = (0..w.players.len()).filter_map(|i| sh.devices.get(i).map(|d| (i, d.set))).collect();
        if seats.len() > 1 {
            hud.set_local_controllers(&seats);
        }
        hud.set_label_input(&s.menu, players);
    }
    hud.set_wheel(crate::wheel::hud(w));
}

fn warm_rules(r: &mut mvs_render::Renderer) -> mvs_render::Result<()> {
    r.load_lava()?;
    r.load_wind()?;
    r.load_hole()?;
    r.load_ko_zoom()?;
    r.load_wheel_fx()?;
    r.load_blackout()?;
    r.load_flood(mvs_render::flood::FloodStyle::Tropical)?;
    r.load_flood(mvs_render::flood::FloodStyle::Storm)
}

/// Load the extra banks in a dedicated scope. Decode their short sounds on
/// first use so an idle roster does not hold 23 fighters' decoded audio.
fn sounds(w: &World, source: &ScopeSource) -> Option<PreparedScope> {
    let known = Index::new(source.init().events.keys().cloned());
    let mut events = Vec::new();
    for k in CHARACTERS {
        let Some(cd) = w.data.chars.get(k) else { continue };
        let lists = scopes::char_events(
            k,
            &w.data.default_character,
            &cd.fighter,
            cd.skin_audio.as_ref(),
            &known,
            posted::POSTED,
            mvs_render::fx::chars::render_sounds(k),
        );
        events.extend(lists.keep);
        events.extend(lists.lazy);
    }
    if let Some(items) = &w.data.items {
        events.extend(scopes::item_events(&serde_json::to_string(items).unwrap_or_default(), &known));
    }
    // A spawned fighter can post voices directly from sim code, outside the
    // fighter tables (ball recovery and Jerry taking a hit, for example).
    for &(event, areas) in posted::POSTED {
        if event.starts_with("vo_") && areas.contains(&"sim") && known.has(event) {
            events.push(event.to_owned());
        }
    }
    events.extend(scopes::lab_rule_events(&known).map(str::to_owned));
    events.push(mvs_ui::menu::screens::sandbox::BLOCKED_SOUND.to_owned());
    events.extend(mvs_ui::hud::WHEEL_SOUNDS.iter().map(|s| (*s).to_owned()));
    events.sort_unstable();
    events.dedup();
    let lazy: Vec<_> = events.iter().map(String::as_str).collect();
    source.prepare(SOUND_SCOPE, &[], &lazy).inspect_err(|e| eprintln!("mvs: Sandbox sound: {e}")).ok()
}

#[test]
fn reentry_defers_until_the_previous_roster_job_finishes() {
    let permit = Permit::take(false).unwrap();
    assert!(Permit::take(false).is_none());
    assert!(Permit::take(false).is_none());
    drop(permit);
    assert!(Permit::take(false).is_some());
}

#[test]
fn restoring_then_spawning_a_different_fighter_replaces_the_old_mesh() {
    use mvs_sim::sandbox::{self, Side, Spawn, SpawnKind, crowd};
    use mvs_view::skins::{FighterDraws, skin_of};

    let root = std::env::var_os("MVS_STORE").map_or_else(mvs_store::dev_store_dir, std::path::PathBuf::from);
    let Ok(store) = mvs_store::Store::open(root) else {
        eprintln!("no dev store: skipped");
        return;
    };
    let stage = "trainingroomsmall";
    let setup = mvs_sim::MatchSetup { flow: false, rules: None, ..crate::run::default_setup() };
    let data = mvs_data::GameData::load(&store, &["shaggy"], stage).unwrap();
    let mut at = World::new(Arc::new(data), 7, &setup).unwrap();
    let mut worker = sandbox::fork(&at);
    sandbox::enable(&mut worker);
    sandbox::prepare::extend(&mut worker, mvs_data::GameData::load(&store, &CHARACTERS, stage).unwrap()).unwrap();
    let mut poser = ViewPoser::new(&store, &worker).unwrap();
    // The menu changed a Lab rule after the toggle. Resume uses that rule
    // and the live frame, while all 23 fighters use the worker's bindings.
    let f = at.players[0];
    at.fighter_mut(f).abilities.instant_cooldowns = true;
    sandbox::enable(&mut at);
    let hash = mvs_sim::state::hash_of(&at);
    Bindings::take(worker).install(&mut at);
    assert_eq!(mvs_sim::state::hash_of(&at), hash);
    assert_eq!(sandbox::settings(&at, f).cooldown, 0.0);
    let warm = poser.warm_meshes(&at);
    let mut fighters = Vec::new();
    let mut actors = Vec::new();
    for (i, key) in CHARACTERS.into_iter().enumerate() {
        let mut branch = sandbox::fork(&at);
        let side = if i % 2 == 0 { Side::Ally } else { Side::Enemy };
        let request = Spawn { kind: SpawnKind::Bot(key.into()), side, ..Spawn::default() };
        crowd::spawn(&mut branch, &request).unwrap();
        poser.reset();
        poser.place(&branch);
        poser.present(&branch, 1.0, &mut fighters, &mut actors);
        let cd = &at.data.chars[key];
        let draws = FighterDraws::shared_for(&store, cd).unwrap();
        let skin = skin_of(&cd.fighter, &draws, None).unwrap();
        assert!(warm.iter().any(|m| m.mesh.as_deref() == Some(skin.mesh.as_str())), "{key}");
        assert_eq!(fighters.len(), 3, "{key}");
        assert_eq!(&*fighters[2].meshes[0].mesh, skin.mesh, "{key}");
    }
    poser.reset();
    poser.place(&at);
    poser.present(&at, 1.0, &mut fighters, &mut actors);
    assert_eq!(fighters.len(), 2);
}
