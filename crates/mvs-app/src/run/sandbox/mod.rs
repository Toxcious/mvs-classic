//! Offline Lab Tools. The original Lab stays parked for the duration of a session.

mod build;
mod controls;
mod history;
mod prep;
mod presets;
mod remap;
mod roster;
mod stage;

pub(crate) use roster::Resume;

use super::{MatchKind, MatchLoop, Shell, Ticks, play};
use crate::lab_host::FrameIn;
use crate::match_lab::{LabEffect, LabState};
use crate::shapes::{LabShow, ShapesState, ShowKey};
use mvs_sim::sandbox::{self as sim, Command, Target};
use mvs_ui::menu::custom_text::sandbox as words;
use mvs_ui::menu::screens::sandbox::{Action, Input, SandboxMenu};
use std::panic::{AssertUnwindSafe, catch_unwind};

pub(super) struct Pending(prep::Load);

pub(super) struct Session {
    history: history::History,
    load: Option<prep::Load>,
    presets: presets::Presets,
    roster: Vec<(String, String)>,
    menu: SandboxMenu,
    controls: controls::Controls,
    stage: stage::Stage,
    editor: build::Editor,
    placed: Option<sim::Spawn>,
    single: bool,
    leave_lab: bool,
    roster_change: Option<(crate::lab_setup::LabRoll, bool)>,
    resume: Option<Box<Resume>>,
    parked: Box<LabState>,
    shapes: ShapesState,
    parked_acc: f64,
    root_hash: u64,
    notice_time: f64,
    next_blocked_sound: f64,
}

// Only an offline simulation or edit is disposable. The application's panic hook still records
// the failure. No partially mutated frame may reach presentation or become a checkpoint.
fn guarded<T>(work: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(work)).ok()
}

// An edit is a frame boundary even when the fight stays frozen. Publish each
// pawn's events here, before taking a checkpoint or observing the paused HUD.
fn edit_world(w: &mut mvs_sim::World, command: &Command) -> Result<(), String> {
    w.events.clear();
    sim::notice(w, String::new());
    let result = sim::apply(w, command);
    for f in w.all_ids() {
        mvs_sim::world::pawns::flush_events(w, f);
    }
    result
}

enum Update {
    None,
    Place,
    Restore,
}

impl MatchLoop {
    fn sandbox_allowed(&self, sh: &Shell) -> bool {
        matches!(self.ticks, Ticks::Local)
            && matches!(self.kind, MatchKind::Lab { .. })
            && self.lab.as_ref().is_some_and(|l| l.can_sandbox(&self.world))
            && sh.online.as_ref().is_none_or(|hub| {
                let hub = hub.borrow();
                !hub.queued() && hub.lab_queue().is_none()
            })
            && self.film.is_none()
            && sh.ui.is_some()
    }

    /// Warm the roster against an immutable copy. The Lab is still the live match here.
    /// If this menu is going to restart the match, wait for the new stage and roster first.
    pub(super) fn preload_sandbox(&mut self, sh: &mut Shell) {
        let start = self.lab.as_ref().is_some_and(|lab| lab.control.can_prepare_sandbox(&lab.menu.session))
            && self.lab_next.is_none()
            && self.lab_reset_pending.is_none()
            && !self.abduct_pending
            && self.sandbox_allowed(sh);
        let mut job = self.sandbox_ahead.take();
        if job.as_ref().is_some_and(|p| !start || !p.0.matches(self)) {
            sh.begin_load();
            job = None;
        }
        if start && job.is_none() {
            job = prep::Load::start(self, sh).ok().map(|load| Box::new(Pending(load)));
        }
        let loading = job.as_mut().is_some_and(|p| !p.0.ready(self, sh));
        if let Some(lab) = &mut self.lab {
            lab.menu.session.sandbox_loading = loading;
        }
        self.sandbox_ahead = job;
    }

    /// Enter after Resume and any pending roster swap.
    pub(super) fn enter_sandbox(&mut self, sh: &mut Shell) {
        if self.sandbox.is_some() {
            return;
        }
        let allowed = self.sandbox_allowed(sh);
        let Some(lab) = &mut self.lab else { return };
        let resume = lab.menu.tools_resume.take();
        lab.menu.session.sandbox = false;
        lab.menu.session.sandbox_loading = false;
        if !allowed || lab.control.paused || lab.control.spawning() || self.lab_next.is_some() {
            return;
        }
        let Some(history) = history::History::start(self) else { return };
        let load = self
            .sandbox_ahead
            .take()
            .filter(|p| p.0.matches(self))
            .map(|p| p.0)
            .or_else(|| prep::Load::start(self, sh).map_err(|why| eprintln!("mvs: Lab Tools: {why}")).ok());
        let lab = self.lab.as_mut().expect("checked above");
        let mut local = LabState::new(lab.config().clone(), Some(lab.menu.session.toggles));
        #[cfg(feature = "custom-fighters")]
        local.packages.clone_from(&lab.menu.session.packages);
        local.sandbox = true;
        local.sandbox_running = true;
        local.take_config_changed();
        let parked = Box::new(std::mem::replace(&mut lab.menu.session, local));
        let mut menu = SandboxMenu::default();
        if let Some(ui) = &sh.ui {
            menu.prepare_display(&ui.menu, &ui.text, ShowKey::ALL.map(|k| k.color()));
        }
        menu.open = load.is_none();
        menu.loading = load.is_some();
        menu.size = sh.swap.size.map(|v| v as f32);
        if load.is_none() {
            menu.notice = words::SETUP_FAILED.into();
        }
        Self::script_devices(sh);
        let controls = controls::Controls::new(sh, &mut menu);
        self.menu_list.clear();
        self.sandbox_refresh(sh);
        let mut session = Box::new(Session {
            history,
            load,
            presets: presets::Presets::default(),
            roster: Vec::new(),
            menu,
            controls,
            stage: stage::Stage::default(),
            editor: build::Editor::default(),
            placed: None,
            single: false,
            leave_lab: false,
            roster_change: None,
            resume,
            parked,
            shapes: ShapesState::default(),
            parked_acc: std::mem::take(&mut self.acc),
            root_hash: 0,
            notice_time: 0.,
            next_blocked_sound: 0.,
        });
        session.poll(self, sh);
        self.sandbox = Some(session);
    }

    /// True only when the Lab's own Return Home confirmation was accepted.
    pub(super) fn sandbox_frame(&mut self, sh: &mut Shell, dt: f64) -> bool {
        let Some(mut s) = self.sandbox.take() else { return false };
        self.menu_list.clear();
        if self.sandbox_allowed(sh) && s.frame(self, sh, dt) {
            self.sandbox = Some(s);
            false
        } else {
            let leave = s.leave_lab;
            s.exit(self, sh);
            leave
        }
    }

    pub(super) fn sandbox_step(&mut self, sh: &mut Shell) -> bool {
        let Some(mut s) = self.sandbox.take() else { return false };
        let stepped = guarded(|| {
            s.history.before(self);
            self.world.step(&self.inputs);
            s.presets.step(&self.inputs);
            s.history.stepped(self);
        });
        let success = stepped.is_some() && !self.world.script_failed();
        if success || s.recover(self, sh) {
            self.sandbox = Some(s);
        } else {
            s.exit(self, sh);
        }
        success
    }

    fn sandbox_silence(&mut self, sh: &mut Shell) {
        self.rumble.stop_all(&mut sh.devices);
        if let Some(audio) = &mut self.match_audio {
            audio.lab_reset(self.world.flow.tick, &mut self.calls);
            play(&mut sh.audio, &mut self.calls);
        }
    }

    /// A frame just restored must not inherit contacts, sound loops or a pad press from the future.
    fn sandbox_refresh(&mut self, sh: &mut Shell) {
        self.events.clear();
        self.calls.clear();
        self.zoom_contact = None;
        self.sandbox_silence(sh);
        self.seek_audio(sh);
        sh.devices.resume_sandbox();
        self.fx.clear();
        self.poser.reset();
        #[cfg(feature = "custom-fighters")]
        {
            self.pulses = Default::default();
        }
        let [w, h] = sh.swap.size;
        self.cam.rig.resize(f64::from(w) / f64::from(h.max(1)));
        self.sandbox_place(sh);
    }

    fn sandbox_seek(&mut self, sh: &mut Shell) {
        if let Err(e) = self.fx_again(sh, self.world.flow.tick) {
            eprintln!("mvs: restoring Lab Tools effects: {e}");
        }
        self.sandbox_refresh(sh);
    }

    fn sandbox_place(&mut self, sh: &mut Shell) {
        self.poser.place(&self.world);
        if let Some(renderer) = &mut sh.renderer {
            renderer.scenery_platforms(&self.world);
        }
    }
}

impl Session {
    pub(super) fn exit(mut self, m: &mut MatchLoop, sh: &mut Shell) {
        let mut reenter = false;
        let mut change_stage = false;
        if let Some((roll, checked)) = self.roster_change.take()
            && let Some(lab) = &mut m.lab
        {
            reenter = checked;
            if checked {
                lab.menu.tools_resume = Some(self.roster(&m.world));
            }
            self.parked.config.players = std::mem::take(&mut lab.menu.session.config.players);
            change_stage = self.parked.config.selected_map != lab.menu.session.config.selected_map;
            if change_stage {
                self.parked.config.selected_map = std::mem::take(&mut lab.menu.session.config.selected_map);
                m.lab_effect = Some(LabEffect::MapLoad(roll));
            } else {
                m.lab_tools_roll = Some(roll);
            }
            self.parked.broadcast();
        }
        sh.window.set_cursor_hidden(true);
        sh.begin_load();
        if let Some(load) = self.load {
            load.exit(m, sh);
        }
        self.history.exit(m);
        m.acc = self.parked_acc;
        if let Some(lab) = &mut m.lab {
            lab.menu.session = *self.parked;
            lab.menu.session.sandbox = reenter;
            lab.resume_after_sandbox(self.controls.buttons());
            if change_stage {
                // Raise the ordinary loading cover only after any recording prompt was accepted.
                lab.cover(sh);
            }
        }
        m.menu_list.clear();
        m.sandbox_refresh(sh);
    }

    pub(super) fn speed(&self) -> f64 {
        f64::from(self.menu.speed)
    }

    pub(super) fn paused(&self) -> bool {
        self.menu.loading
            || self.menu.open
            || self.menu.placing
            || self.menu.free
            || self.menu.frozen
            || self.controls.resetting()
    }

    pub(super) fn pad_claimed(&self) -> bool {
        self.controls.claimed() || self.menu.open || self.menu.free
    }

    pub(super) fn take_step(&mut self) -> bool {
        std::mem::take(&mut self.single)
    }

    fn recover(&mut self, m: &mut MatchLoop, sh: &mut Shell) -> bool {
        let message =
            if m.world.script_failed() { mvs_ui::menu::custom_text::MOD_SCRIPT_FAILED } else { words::RECOVERED };
        eprintln!("mvs: Lab Tools at tick {}: {message}", m.world.flow.tick);
        if guarded(|| {
            self.reset(m);
            !m.world.script_failed() && mvs_sim::state::hash_of(&m.world) == self.root_hash
        }) != Some(true)
        {
            eprintln!("mvs: Lab Tools reset did not verify, returning to the Lab");
            // Discard the failed frame before the loader releases its poses, sound and effects.
            m.world = self.history.root_snapshot().world;
            return false;
        }
        self.menu.notice = message.into();
        self.menu.notice_pulse = 1.;
        self.notice_time = 0.;
        self.update(m, sh, Update::Restore);
        self.refresh(m);
        true
    }

    fn update(&mut self, m: &mut MatchLoop, sh: &mut Shell, update: Update) {
        match update {
            Update::Restore => {
                self.reset_build(m);
                self.history.take_restore();
                if let Some(load) = &self.load {
                    load.reset_hud(m, sh);
                }
                m.sandbox_seek(sh);
            }
            Update::Place => m.sandbox_place(sh),
            Update::None => return,
        }
        if let Some(u) = &mut m.ui {
            u.hud.set_wheel(crate::wheel::hud(&m.world));
            u.hud.observe(&m.world, &m.world.events, m.hud_time, m.real);
            let _ = u.hud.take_sounds();
        }
        m.world.events.clear();
    }

    pub(super) fn after(&mut self, m: &mut MatchLoop, sh: &mut Shell) {
        self.history.after(m);
        if let Some(s) = &mut m.world.sandbox
            && !s.message.is_empty()
        {
            self.menu.notice = std::mem::take(&mut s.message);
            self.menu.notice_pulse = 1.;
            self.notice_time = 0.;
        }
        if self.history.take_restore() {
            self.presets.branched();
            self.update(m, sh, Update::Restore);
        } else if self.paused() {
            // A single step can start a loop that would have no later tick to stop it.
            m.sandbox_silence(sh);
        }
        if self.menu.open {
            self.refresh(m);
        } else {
            self.menu.training = self.history.training();
            self.menu.resolve_selection(&m.world);
            self.menu.extras = sim::crowd::extras(&m.world).len();
        }
    }

    pub(super) fn shapes(&mut self) -> (&mut ShapesState, LabShow) {
        let mut show = LabShow::default();
        for (key, enabled) in ShowKey::ALL.into_iter().zip(self.menu.display.shapes) {
            key.set(&mut show, enabled);
        }
        (&mut self.shapes, show)
    }

    pub(super) fn hide_hud(&self) -> bool {
        self.menu.display.hide_hud
    }

    pub(super) fn hide_fx(&self) -> bool {
        self.menu.display.hide_fx
    }

    fn poll(&mut self, m: &mut MatchLoop, sh: &mut Shell) {
        if let Some(result) = self.load.as_mut().and_then(|load| load.poll(m, sh)) {
            match result {
                Ok(roster) => {
                    self.roster = roster;
                    self.menu.loading = false;
                    self.history.rebase(m);
                    self.root_hash = mvs_sim::state::hash_of(&m.world);
                    self.presets.begin(m, &sh.data, &mut self.menu);
                    if let Some(resume) = self.resume.take() {
                        self.restore_roster(m, *resume);
                        self.update(m, sh, Update::Restore);
                    } else {
                        self.update(m, sh, Update::Place);
                    }
                    self.refresh(m);
                }
                Err(why) => {
                    self.menu.loading = false;
                    eprintln!("mvs: Lab Tools: {why}");
                    self.menu.open = true;
                    self.menu.notice = words::SETUP_FAILED.into();
                    if let Some(load) = self.load.take() {
                        load.exit(m, sh);
                    }
                }
            }
        }
    }

    /// The ordinary Lab owns input and paint while paused. A resume with the switch
    /// still checked keeps this fork, its history and all active experiments intact.
    fn lab_menu(&mut self, m: &mut MatchLoop, sh: &mut Shell, input: (FrameIn, bool, bool, bool)) -> bool {
        let Some(lab) = &mut m.lab else { return false };
        let buttons = input.0.pad.map_or(0, |p| p.buttons);
        self.controls.resume_lab(buttons);
        sh.window.set_cursor_hidden(true);
        m.acc = 0.;
        let tick = u32::try_from(m.world.flow.tick).unwrap_or_default();
        let out = lab.frame_with_input(sh, &m.world, tick, m.real, input);
        if let Some(ui) = sh.ui.as_mut() {
            m.menu_list.elements = std::mem::take(&mut ui.list.elements);
        }
        sh.devices.resume_sandbox();
        if lab.control.paused && !out.leave {
            m.rumble.stop_all(&mut sh.devices);
            return true;
        }

        m.menu_list.clear();
        let change = lab.sandbox_roster_change(sh);
        // A stage or roster change gets the pick from its new match. A change to just the
        // time or sky keeps the running fight, including its checkpoints and recordings.
        if change.is_none() && !out.leave && lab.control.unpaused_this_frame {
            let view = &lab.menu.screen.view;
            let map = &lab.menu.session.config.selected_map;
            let key = crate::run::start_stage_key(&view.bundle, Some(map));
            let own = view.map(map).map_or_else(Default::default, |info| info.data.own_weather);
            let pick = sh.weather.unwrap_or_else(|| crate::weather::pick_of(&m.kind, &sh.settings.weather, &key));
            let pick = mvs_ui::menu::weather::with_map_default(pick, own);
            crate::weather::MatchWeather::repick(&mut m.weather, pick, &m.stage_key, m.seed, sh.rave_tier);
        }
        lab.resume_after_sandbox(buttons);
        let checked = lab.menu.session.sandbox;
        self.leave_lab = out.leave || std::mem::take(&mut lab.menu.session.sandbox_quit);
        lab.menu.session.sandbox = true;
        self.menu.pad = buttons != 0
            || (sh.devices.main_pad().is_some()
                && sh.ui.as_ref().is_some_and(|ui| ui.pointer.interaction.last_type == 0));
        if !self.leave_lab
            && let Some(roll) = change
        {
            self.roster_change = Some((roll, checked));
            if checked {
                return false;
            }
        }
        if self.leave_lab || !checked {
            self.menu.training = self.history.training();
            if self.menu.request_exit() == Some(Action::Exit) {
                return false;
            }
            self.menu.open = true;
            self.refresh(m);
            sh.window.set_cursor_hidden(self.menu.pad);
        }
        true
    }

    /// Only the active surface handles the frame's input.
    fn frame(&mut self, m: &mut MatchLoop, sh: &mut Shell, dt: f64) -> bool {
        let Some(lab) = &mut m.lab else { return false };
        let (input, escape, tab, home) = lab.frame_input(sh);
        // Consume script presses before the same menu input gate as for real devices.
        MatchLoop::script_devices(sh);
        self.menu.size = sh.swap.size.map(|v| v as f32);
        let previous_device = (self.menu.pad, self.menu.sony);
        self.menu.sony = sh.devices.sony_pad(0);
        self.menu.hud_bottom = sh.settings.ui.hud_position_bottom;
        self.menu.notice_pulse = (self.menu.notice_pulse - dt as f32 * 3.).max(0.);
        if lab.control.paused {
            return self.lab_menu(m, sh, (input, escape, tab, home));
        }
        if self.load.is_some() && self.menu.typing.is_none() && !self.menu.notice.is_empty() {
            self.notice_time += dt;
            if self.notice_time > 3. {
                self.menu.notice.clear();
            }
        } else {
            self.notice_time = 0.;
        }
        let was_editing = self.menu.open || self.menu.free;
        let was_paused = self.paused();
        let was_loading = self.menu.loading;
        let events = self.controls.read(sh, &mut self.menu, &input, dt);
        if self.menu.open && !was_loading && previous_device != (self.menu.pad, self.menu.sony) {
            self.refresh(m);
        }
        if !was_editing && (!was_loading || self.resume.is_none()) && (escape || events.contains(&Input::Back)) {
            return self.lab_menu(m, sh, (input, escape, tab, home));
        }
        if self.load.is_none() {
            use mvs_ui::menu::screens::sandbox::paint::{Hit, hit};
            return !escape
                && !events.iter().any(|e| match *e {
                    Input::Back | Input::Reset | Input::Toggle => true,
                    Input::Click(p) => matches!(hit(&self.menu, self.menu.size, p), Some(Hit::Back)),
                    _ => false,
                });
        }
        if self.menu.loading {
            if self.resume.is_none() && events.contains(&Input::Reset) {
                return false;
            }
            if events.contains(&Input::Toggle) {
                self.menu.open = !self.menu.open;
            }
            if escape || events.contains(&Input::Back) {
                self.menu.open = false;
            }
            self.poll(m, sh);
        } else if events.contains(&Input::Reset) {
            self.reset(m);
            self.update(m, sh, Update::Restore);
            self.refresh(m);
        } else if self.menu.build.active {
            let mut events = events;
            if escape && !events.contains(&Input::Back) {
                events.push(Input::Back);
            }
            for event in events {
                let Some(update) = guarded(|| self.build_event(m, sh, event)) else { return self.recover(m, sh) };
                self.update(m, sh, update);
                if !self.menu.build.active {
                    self.refresh(m);
                    break;
                }
            }
        } else if self.menu.free {
            if escape || events.iter().any(|e| matches!(e, Input::Accept | Input::Back | Input::Toggle)) {
                self.menu.free = false;
                self.menu.open = true;
            } else {
                self.stage.pan(m, sh, &input, dt);
            }
        } else {
            // A burst of repeats can select several options. Limit expensive edits per input poll.
            let mut edits = 0;
            for event in events.into_iter().take(64) {
                let mut changed = false;
                if let Some(action) = self.menu.input(event) {
                    if action == Action::Exit {
                        return false;
                    }
                    let Some(update) = guarded(|| self.action(m, sh, action)) else { return self.recover(m, sh) };
                    if m.world.script_failed() {
                        return self.recover(m, sh);
                    }
                    self.update(m, sh, update);
                    edits += 1;
                    changed = true;
                }
                // A pointer can move many times in one frame. A stale focus or value on the next press
                // would be wrong, so refresh after each edit, navigation or page switch.
                if changed || !matches!(event, Input::Pointer(_) | Input::Pad(_) | Input::Scroll(_) | Input::Release) {
                    self.refresh(m);
                }
                if self.menu.open != was_editing || self.menu.free || self.menu.build.active || edits >= 4 {
                    break;
                }
            }
        }
        if !self.menu.open || !self.menu.leave_prompt {
            let cancelled_quit = std::mem::take(&mut self.leave_lab);
            if (self.roster_change.take().is_some() || cancelled_quit)
                && let Some(lab) = &mut m.lab
            {
                // Cancelling the recordings prompt keeps the current lineup and stage.
                lab.menu.session.config.clone_from(&self.parked.config);
                lab.menu.session.broadcast();
                sh.devices.reserve_lab_devices(lab.menu.session.guest_devices());
            }
        }
        let editing = self.menu.open || self.menu.free;
        if was_editing || editing || self.controls.claimed() || was_paused != self.paused() {
            sh.devices.resume_sandbox();
        }
        if self.paused() {
            m.acc = 0.0;
            if !was_paused {
                m.sandbox_silence(sh);
            }
        }
        if editing || was_editing {
            m.menu_list.clear();
            if let Some(lab) = &mut m.lab {
                lab.resume_after_sandbox(self.controls.buttons());
            }
        }
        sh.window.set_cursor_hidden(!editing || self.menu.pad);
        true
    }

    fn refresh(&mut self, m: &MatchLoop) {
        if let Some(lab) = &m.lab {
            self.menu.display.combos = lab.menu.session.toggles;
        }
        self.menu.training = self.history.training();
        self.menu.refresh(&m.world, &self.roster);
    }

    fn reset(&mut self, m: &mut MatchLoop) {
        self.reset_build(m);
        self.history.reset(m);
        self.history.take_restore();
        self.presets.reset();
        self.single = false;
        self.stage = stage::Stage::default();
        self.placed = None;
        self.menu.speed = 1.;
        self.menu.camera = Some(Target::All);
        self.menu.target = Target::Me;
        self.menu.free = false;
        self.menu.open = true;
        self.menu.frozen = false;
        self.menu.reset_editor();
        if let Some(lab) = &mut m.lab {
            lab.menu.session.toggles = self.parked.toggles;
        }
        self.menu.notice = words::RESET_DONE.into();
        self.menu.notice_pulse = 1.;
        self.notice_time = 0.;
    }

    fn blocked_sound(&mut self, sh: &mut Shell, now: f64) {
        // Coalesce rapid presses, including while placement has paused the simulation.
        if now >= self.next_blocked_sound {
            self.next_blocked_sound = now + 0.2;
            let mut sink =
                crate::menu_audio::MenuAudio { audio: &mut sh.audio, tick: sh.music.tick, window: None, equip: None };
            sink.post_at(mvs_ui::menu::screens::sandbox::BLOCKED_SOUND, None);
        }
    }

    fn action(&mut self, m: &mut MatchLoop, sh: &mut Shell, action: Action) -> Update {
        self.notice_time = 0.;
        self.menu.notice_pulse = 1.;
        self.menu.notice.clear();
        match action {
            Action::Build => self.enter_build(m),
            Action::Snap => self.menu.build.snap ^= true,
            Action::ClearBuild | Action::UndoBuild | Action::RedoBuild => return self.build_action(m, sh, action),
            Action::Exit => {}
            Action::Display(display) => {
                self.menu.display = display;
                if let Some(lab) = &mut m.lab {
                    lab.menu.session.toggles = display.combos;
                }
            }
            Action::Reset | Action::Sim(Command::Reset) => {
                self.reset(m);
                return Update::Restore;
            }
            Action::Sim(mut cmd) => {
                // Spawn again uses the last manually chosen spot, even if the camera has moved.
                if !self.menu.open
                    && let Command::Spawn(request) = &mut cmd
                    && let Some(previous) = &self.placed
                    && request.kind == previous.kind
                {
                    request.position = previous.position;
                }
                return self.apply(m, sh, &cmd);
            }
            Action::SpawnBlocked(message) => {
                self.blocked_sound(sh, m.real);
                if let Some(text) = message {
                    self.menu.notice = text.into();
                }
            }
            Action::FinishPlacement(points, spawn) => return self.finish_placement(m, sh, points, spawn),
            Action::Place(mut cmd, uv) => {
                if self.stage.place(&m.world, &mut cmd, uv) {
                    let update = self.apply(m, sh, &cmd);
                    if matches!(update, Update::Place) {
                        self.menu.open = false;
                        if let Command::Spawn(request) = cmd {
                            self.placed = Some(request);
                        }
                    }
                    return update;
                }
                self.menu.notice = words::NO_POINT.into();
            }
            Action::Pick(uv) => match self.stage.pick(&m.world, uv) {
                Some(index) => self.menu.target = Target::One(index),
                None => self.menu.notice = words::NO_FIGHTER.into(),
            },
            Action::Train(cmd) => {
                match self.history.train(m, &cmd) {
                    Ok(message) => {
                        if !self.menu.start_drill(cmd) {
                            self.menu.notice = message;
                        }
                    }
                    Err(message) => self.menu.notice = message,
                }
                if self.history.take_restore() {
                    self.presets.branched();
                    return Update::Restore;
                }
            }
            Action::Preset(p) => match self.presets.action(p, m, &mut self.menu, &mut self.history) {
                Ok(Some(msg)) => {
                    self.menu.notice = msg;
                    return Update::Restore;
                }
                Ok(None) => {}
                Err(why) => self.menu.notice = why,
            },
            Action::Speed(v) if v.is_finite() => self.menu.speed = v.clamp(0.01, 4.),
            Action::Speed(_) => {}
            Action::Step => {
                self.menu.open = false;
                self.single = true;
                self.menu.frozen = true;
            }
            Action::Freeze => self.menu.frozen = !self.menu.frozen,
            Action::Camera(target) => {
                self.menu.camera = target;
                if target.is_none() {
                    self.stage.hold(m);
                    self.menu.free = true;
                }
                self.menu.open = false;
            }
        }
        Update::None
    }

    fn apply(&mut self, m: &mut MatchLoop, sh: &mut Shell, cmd: &Command) -> Update {
        let feedback = words::feedback::success(&m.world, cmd);
        match edit_world(&mut m.world, cmd) {
            Ok(()) => {
                self.presets.command(cmd);
                self.history.changed(m, cmd);
                if let Some(s) = &mut m.world.sandbox {
                    self.menu.notice = std::mem::take(&mut s.message);
                    if !self.menu.notice.is_empty() && matches!(cmd, Command::Spawn(_)) {
                        self.blocked_sound(sh, m.real);
                    }
                }
                if self.menu.notice.is_empty()
                    && let Some(message) = feedback
                {
                    self.menu.notice = message;
                }
                return Update::Place;
            }
            Err(why) if matches!(cmd, Command::Spawn(_) | Command::Stream(..)) => {
                self.blocked_sound(sh, m.real);
                self.menu.notice = why;
            }
            Err(why) => self.menu.notice = why,
        }
        Update::None
    }
}
