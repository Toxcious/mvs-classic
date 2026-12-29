//! A replay's controls in the match loop.

#[allow(clippy::wildcard_imports)]
use super::*;

impl MatchLoop {
    /// (the port's own) A replay's controls' frame: the window's input (a script's controls too) read into asks and done,
    /// the seek under way stepped for at most SEEK_BUDGET of the frame, the presentation made again once it lands.
    /// True: the player left.
    pub(super) fn replay_frame(&mut self, sh: &mut Shell, dt: f64) -> Result<bool> {
        use crate::replay::controls::{Ask, Controls};
        // Recorded inputs drive the fighters. The script drives the controls, including pointer drags.
        let input = match &mut sh.script {
            Some(s) => s.screen_input(),
            None => crate::pause::menu_input(sh, true),
        };
        let size = sh.swap.size;
        let Some(c) = &mut self.controls else { return Ok(false) };
        let asks = c.frame(&input, dt, size, |id| sh.devices.pads_mut().is_sony(id));
        let Ticks::File(p) = &self.ticks else { return Ok(false) };
        if p.drifted.is_some() {
            c.show_drift();
        }
        let (mut tick, length) = (p.seek.map_or(p.ticks(), |s| s.to), p.length());
        // (the frame's seeks come to one: each moves the tick the one seek goes to, from where the last left it)
        let mut ended = self.controls.as_ref().is_some_and(|c| c.ended);
        let mut target = None;
        for ask in asks {
            match ask {
                Ask::Leave => return Ok(true),
                // (at the end, play goes again from the start)
                Ask::Toggle if ended => {
                    (tick, ended, target) = (0, false, Some(0));
                    if let Some(c) = &mut self.controls {
                        c.paused = false;
                    }
                }
                ask => {
                    if let Some(to) = Controls::target(ask, tick, length) {
                        (tick, ended, target) = (to, to >= length, Some(to));
                    }
                }
            }
        }
        self.seek_quiet = if target.is_some() { 0.0 } else { self.seek_quiet + dt };
        if let Some(to) = target {
            self.seek(sh, to)?;
        }
        // (the pointer shows with the bar, to take the timeline)
        let shown = self.controls.as_ref().is_some_and(Controls::bar_shown);
        sh.window.set_cursor_hidden(!shown);
        self.seek_frame(sh)?;
        if self.world.script_failed() {
            sh.session.replays.watch_error = Some(mvs_ui::menu::custom_text::MOD_SCRIPT_FAILED.into());
            return Ok(true);
        }
        Ok(false)
    }

    /// (the port's own) How far the replay's seek under way has come (0 to 1); None with none. A seek that has landed
    /// is still under way (1) while its presentation waits for the seeks to settle.
    pub(super) fn seeking(&self) -> Option<f64> {
        match &self.ticks {
            Ticks::File(p) => p
                .seek
                .map(|s| {
                    let (done, all) = (p.ticks().saturating_sub(s.from), s.to.saturating_sub(s.from).max(1));
                    f64::from(done) / f64::from(all)
                })
                .or(self.reshow.then_some(1.0)),
            _ => None,
        }
    }

    /// (the port's own) A seek of the replay to tick `to` begun: what is shown of the World now ends (the effects, the
    /// sounds but the level's ambience, the rumble), the World and the bots are put back to the kept World before it
    /// when it is behind, and the steps on to it go on in `seek_frame`.
    pub(super) fn seek(&mut self, sh: &mut Shell, to: u32) -> Result<()> {
        let Ticks::File(p) = &self.ticks else { return Ok(()) };
        if p.seek.is_none() && to == p.ticks() {
            return Ok(());
        }
        let ended = to >= p.length();
        if p.seek.is_none() && !self.reshow {
            // (a seek under way, or landed and not yet shown, has ended them already)
            let seed = p.file.header.seed;
            self.rumble.stop_all(&mut sh.devices);
            self.fx_again(sh, seed)?;
            if let Some(m) = &mut self.match_audio {
                m.lab_reset(self.world.flow.tick, &mut self.calls);
                play(&mut sh.audio, &mut self.calls);
            }
        }
        let Ticks::File(p) = &mut self.ticks else { return Ok(()) };
        p.seek_to(&mut self.world, &mut self.bots, to);
        self.reshow = true;
        self.events.clear();
        self.fade_start = None;
        if let Some(c) = &mut self.controls {
            c.ended = ended;
        }
        Ok(())
    }

    /// (the port's own) The replay's seek under way stepped headless for at most SEEK_BUDGET (its hashes compared, its
    /// events dropped); once it lands and no seek has been asked for SEEK_SETTLE, the presentation made again on the
    /// World as it is (`reshow`): a burst of skips (a key held or pressed fast) makes it once, at the burst's end.
    pub(super) fn seek_frame(&mut self, sh: &mut Shell) -> Result<()> {
        let Ticks::File(p) = &mut self.ticks else { return Ok(()) };
        if p.seek.is_none() && !self.reshow {
            return Ok(());
        }
        let t0 = Instant::now();
        while p.seek.is_some() && t0.elapsed() < SEEK_BUDGET {
            p.seek_steps(&mut self.world, &mut self.bots, &mut self.inputs, 30);
        }
        self.seek_ms += t0.elapsed().as_secs_f64() * 1e3;
        if p.seek.is_some() || self.seek_quiet < SEEK_SETTLE {
            return Ok(());
        }
        self.reshow(sh)
    }

    /// A deliberate seek or Lab restore starts a new timeline for stage and fighter posts.
    /// Keep the mixer's pause state paired with Samples until the next live tick.
    pub(super) fn seek_audio(&mut self, sh: &mut Shell) {
        let Some(audio) = &mut sh.audio else { return };
        let tick = self.world.flow.tick.unsigned_abs();
        audio.seek_banks(tick);
        if let Some(m) = &mut self.match_audio {
            m.stage_seek(&self.world);
        }
        #[cfg(feature = "custom-fighters")]
        if self.packages.active() {
            self.samples.seek(audio, tick);
        }
    }

    /// (the port's own) After a replay's seek, what is shown of the match made again on the World as it is, as a
    /// match's load makes it: the views, the camera, the effects (begun at the seek), the HUD with the scores and lives
    /// the World holds; the frame's events and the clock's part of a step dropped.
    // Deviation: the base scenery, music and weather keep their own clocks during a seek. The HUD's ability
    // cooldowns and timed texts start empty and fill from the next events. Custom stage audio follows the seek.
    pub(super) fn reshow(&mut self, sh: &mut Shell) -> Result<()> {
        let t0 = Instant::now();
        self.show_again(sh)?;
        self.cam.after_seek(&self.world);
        self.seek_audio(sh);
        self.reshow = false;
        eprintln!(
            "mvs: replay: at tick {} ({:.0} ms stepping, {:.0} ms shown again)",
            self.world.flow.tick,
            std::mem::take(&mut self.seek_ms),
            ms(t0, Instant::now())
        );
        Ok(())
    }

    /// (the port's own) What is shown of the match made again on the World as it is (`reshow`, the KO cam's re-run).
    pub(super) fn show_again(&mut self, sh: &mut Shell) -> Result<()> {
        // A replay seek or a new highlight starts its own timeline. A rollback in a live
        // match still keeps its normal confirmation and duplicate suppression.
        #[cfg(feature = "custom-fighters")]
        if self.packages.active() && self.lab.is_none() {
            self.pulses = Default::default();
        }
        // A paused seek and the first frame of a highlight can draw before the next scenery tick.
        if self.world.data.stage_key == self.stage_key {
            sh.renderer.as_mut().expect(NO_STORE).scenery_platforms(&self.world);
        }
        let store = sh.store().ok_or_else(|| Error::Match(NO_STORE.into()))?;
        let prefs = view_prefs(&sh.settings.ui);
        #[cfg(feature = "custom-fighters")]
        let poser =
            ViewPoser::new_local_with_packages(store, &self.world, self.me, false, &prefs, &self.packages.views())?;
        #[cfg(not(feature = "custom-fighters"))]
        let poser = ViewPoser::new_local(store, &self.world, self.me, false, &prefs)?;
        self.poser = poser;
        let free = self.cam.free.take();
        let size = sh.swap.size;
        self.cam = MatchCamera::new(&self.world, f64::from(size[0]) / f64::from(size[1]));
        self.cam.free = free;
        self.fighters.clear();
        self.actors.clear();
        self.events.clear();
        self.acc = 0.0;
        // (the effects begun anew never saw the mode pawns that left before this tick: their colours, for what they
        // own that is still in the World)
        self.fx.know_gone_pawns(&self.world);
        if let (Some(u), Some(s)) = (&mut self.ui, &sh.ui) {
            let bundle = mvs_ui::bundle::Bundle::load(store, "hud")?;
            #[cfg(feature = "custom-fighters")]
            let bundle = self.packages.hud_bundle(bundle);
            let setup = hud_setup(&hud_inputs(sh, &self.kind), &self.world, self.me, false, &self.usernames);
            u.hud = Hud::new(&bundle, &s.text, &self.world, &setup)?;
            // (its versus card as far on as the replay has played: over, past the match's first seconds)
            if let Ticks::File(p) = &self.ticks {
                u.hud.start_card(self.real - f64::from(p.ticks()) * STEP);
            }
            u.hud.set_waves(mvs_sim::modes::waves::status(&self.world).map(|s| crate::waves::hud_of(&s)));
            u.hud.set_gauntlet(
                mvs_sim::modes::gauntlet::status(&self.world).map(|s| crate::gauntlet::hud_of(&s, &self.world)),
            );
            u.hud.set_wheel(crate::wheel::hud(&self.world));
            u.hud.observe(&self.world, &score_events(&self.world), self.hud_time, self.real);
            let _ = u.hud.take_sounds();
        }
        Ok(())
    }

    /// (the port's own) The effects ended (the actors' and the modules'), the level's going on in new ones of the
    /// match's `seed`: a seek's, the KO cam's rewind and its end.
    pub(super) fn fx_again(&mut self, sh: &mut Shell, seed: i32) -> Result<()> {
        self.fx.end(&self.world);
        let store = sh.store().ok_or_else(|| Error::Match(NO_STORE.into()))?;
        let kept = self.fx.keep_level(store)?;
        let (snowy, team_skins) = (self.fx.snowy, self.fx.team_skins);
        #[allow(clippy::cast_sign_loss)]
        let seed = seed as u32;
        self.fx = Fx::resume_level(store, seed, kept)?;
        #[cfg(feature = "custom-fighters")]
        self.packages.configure_fx(&self.world, &mut self.fx).map_err(Error::Match)?;
        self.fx.set_local(self.me, false);
        (self.fx.snowy, self.fx.team_skins) = (snowy, team_skins);
        Ok(())
    }

    /// (the port's own) Hold the match picture and its UI while a seek steps on and settles. Redraw the
    /// replay bar at the destination, with a long seek's progress beside it.
    pub(super) fn draw_seeking(&mut self, sh: &mut Shell, progress: f64) -> Result<()> {
        let Shell { swap, renderer, ui, .. } = sh;
        let renderer = renderer.as_mut().expect(NO_STORE);
        let (Some(u), Some(s)) = (&mut self.ui, ui.as_mut()) else { return Ok(()) };
        let size = swap.size;
        renderer.draw_held(swap.back_buffer())?;
        let mut bar_list = mvs_ui::element::ElementList::default();
        if let (Some(c), Ticks::File(p)) = (&self.controls, &self.ticks) {
            let seeking = (p.seek.is_some() && self.seek_ms >= SEEK_SAID_MS).then_some(progress);
            // Keep a long seek's progress visible past the idle timeout unless the player hid the HUD.
            if c.bar_shown() || (seeking.is_some() && !c.hidden) {
                let bar = c.bar(p.seek.map_or(p.ticks(), |s| s.to), p.length(), p.drifted.is_some());
                mvs_ui::hud::replay_bar::draw(
                    size,
                    TOP_LAYER + 2,
                    &bar,
                    seeking,
                    &s.menu,
                    &mut u.hud_fonts,
                    &mut bar_list,
                );
            }
        }
        // (the list is the last drawn frame's: the bar's elements make way for the new ones)
        let len = s.list.elements.len();
        let at = self.held_bar.start.min(len)..self.held_bar.end.min(len);
        self.held_bar = at.start..at.start + bar_list.elements.len();
        s.list.elements.splice(at, bar_list.elements);
        s.ui.time = Some(self.real);
        s.ui.draw(renderer.gpu(), renderer.assets(), &mut u.hud_fonts, &s.list, swap.back_buffer())?;
        Ok(())
    }

    /// (the port's own) The match's replay written off the frame (once: at its end or its leave). An online match's
    /// is its confirmed line, taken before the session goes.
    pub(super) fn write_replay(&mut self) {
        let _ = self.take_replay(false);
    }

    /// `write_replay`, and the replay written when `keep` (the KO cam re-runs its inputs).
    pub(super) fn take_replay(&mut self, keep: bool) -> Option<crate::replay::file::ReplayFile> {
        let r = self.recorder.take()?;
        let line = match &self.ticks {
            Ticks::Online(o) => Some(o.line()),
            _ => None,
        };
        if !r.persists() {
            return if keep { r.finish_for_highlights(&self.world, line) } else { None };
        }
        let folder = r.folder().to_path_buf();
        let f = r.finish(&self.world, line)?;
        let kept = keep.then(|| f.clone());
        crate::replay::record::write(f, folder);
        kept
    }
}
