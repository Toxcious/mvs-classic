//! The Lab in the match loop: its menu's frame, its restarts, map swaps and bots.

#[allow(clippy::wildcard_imports)]
use super::*;

impl MatchLoop {
    /// The Lab's frame: the menu's, its effects on the match. A spawn that changes the roster or the map ends the match
    /// into its restart.
    pub(super) fn lab_frame(&mut self, sh: &mut Shell) -> Result<LabStep> {
        // A roster edited from the tools session already closed its menu. Do not feed another
        // press to the old roster while waiting for the ordinary Lab loader to finish.
        if let Some(roll) = &self.lab_tools_roll {
            return self.lab_swap(sh, roll.clone(), false);
        }
        match self.lab_swap_ready(sh)? {
            LabStep::Stay => {}
            step => return Ok(step),
        }
        // A stage change carries the draft through both halves of the loading cover.
        // Consume it only on a playable frame of the destination level.
        if self.lab.as_ref().is_some_and(|l| l.menu.tools_resume.is_some() && !l.active() && l.can_sandbox(&self.world))
        {
            self.enter_sandbox(sh);
            return Ok(LabStep::Stay);
        }
        let tick = u32::try_from(self.world.flow.tick).unwrap_or(0);
        let Some(lab) = &mut self.lab else { return Ok(LabStep::Stay) };
        let out = lab.frame(sh, &self.world, tick, self.real);
        if let Some(u) = sh.ui.as_mut() {
            self.menu_list.elements = std::mem::take(&mut u.list.elements);
        }
        #[cfg(feature = "custom-fighters")]
        if out.reload && self.lab_next.is_none() && self.lab_effect.is_none() && crate::packages::offline(sh) {
            let active = self.packages.playing(&self.world);
            if !active.is_empty() {
                let rolled = lab.control.rolled().clone();
                let start = crate::lab_setup::start_of(sh, lab.config(), &rolled);
                match crate::packages::prepare_reload(sh, &start) {
                    Ok(reload) => {
                        eprintln!("Lab fighters reloaded: {}", reload.packages.playing(&self.world));
                        let mut carry = self.lab_restart(sh, rolled, false, reload.prepared)?;
                        carry.packages = reload.packages;
                        carry.catalog_reloaded = true;
                        return Ok(LabStep::Restart(carry));
                    }
                    Err(reason) => {
                        eprintln!("Lab reload failed: {reason}. Still playing {active}");
                        if let Some(log) = &mut self.inspector {
                            log.reload_failed(&reason);
                        }
                        self.reload_error = Some(format!("{active}\n{reason}"));
                    }
                }
            }
        }
        if out.config_changed {
            self.sync_lab_config();
        }
        let mut effects = out.effects;
        effects.extend(self.lab_effect.take());
        for e in effects {
            match e {
                LabEffect::Paused(true) => self.rumble.stop_all(&mut sh.devices),
                LabEffect::Paused(false) => {}
                LabEffect::AbductAll => {
                    self.abduct_pending = true;
                    self.lab_ahead(sh);
                }
                LabEffect::Reset { starting_damage } => self.lab_reset_pending = Some(starting_damage),
                LabEffect::MapLoad(roll) => {
                    // OnMapLoadRequested: the cover is up (LabHost); Destroy All Players at the next tick, the music
                    // and ambience out under the cover (the port's own)
                    self.abduct_pending = true;
                    if let Some(m) = &mut self.match_audio {
                        m.map_cover(self.world.flow.tick, &mut self.calls);
                        play(&mut sh.audio, &mut self.calls);
                    }
                    return self.lab_swap(sh, roll, true);
                }
                LabEffect::Restart(roll) => return self.lab_swap(sh, roll, false),
                // (the queue's pre-match screen follows on the return path: OnlineHub::lab_return)
                LabEffect::Leave => return Ok(LabStep::Leave),
            }
        }
        // A second pause during the spawn delay can put back the original
        // bots. The in-place reset then leaves a speculative roster load
        // unused. It must not block Lab Tools on the restored Lab.
        if self.lab_next.as_ref().is_some_and(|n| !n.map_load && !n.asked)
            && self.lab.as_ref().is_some_and(|l| !l.control.spawning())
        {
            self.lab_next = None;
        }
        self.lab_map_ahead(sh);
        // A map or roster change may still be loading. Fork the first playable frame of the chosen setup.
        if !out.leave
            && self.lab_next.is_none()
            && self.lab_reset_pending.is_none()
            && !self.abduct_pending
            && self
                .lab
                .as_ref()
                .is_some_and(|l| l.menu.session.sandbox && !l.active() && !l.control.paused && !l.control.spawning())
        {
            self.enter_sandbox(sh);
        } else if !out.leave {
            self.preload_sandbox(sh);
        }
        Ok(if out.leave { LabStep::Leave } else { LabStep::Stay })
    }

    /// A map picked in the paused menu: its match starts loading on the loader then, ahead of the unpause that asks
    /// for it; a load ahead the menu has left (the map set back, the config changed) is dropped.
    pub(super) fn lab_map_ahead(&mut self, sh: &Shell) {
        let Some(lab) = &mut self.lab else { return };
        // (a restart asked for and waited on is the swap's, never replaced here)
        if self.lab_next.as_ref().is_some_and(|n| n.asked) {
            return;
        }
        let ahead = lab.map_ahead(sh);
        let ours = |n: &LabNext| n.map_load && !n.asked;
        match ahead {
            Some((config, rolled)) => {
                if !self.lab_next.as_ref().is_some_and(|n| ours(n) && n.config == config && n.rolled == rolled) {
                    self.lab_next = self.lab_load(sh, config, rolled, true);
                }
            }
            None if self.lab_next.as_ref().is_some_and(ours) => self.lab_next = None,
            None => {}
        }
    }

    /// Spawn All Players began on another roster: its match starts loading on the loader during the spawn's delay.
    pub(super) fn lab_ahead(&mut self, sh: &Shell) {
        let Some(lab) = &mut self.lab else { return };
        let Some((config, rolled)) = lab.restart_ahead(sh) else { return };
        if !self.lab_next.as_ref().is_some_and(|n| n.config == config && n.rolled == rolled && !n.map_load) {
            self.lab_next = self.lab_load(sh, config, rolled, false);
        }
    }

    /// The match of `config` and `rolled` loading on the loader (None: nothing to load it with).
    pub(super) fn lab_load(&self, sh: &Shell, config: LabConfig, rolled: LabRoll, map_load: bool) -> Option<LabNext> {
        let start = crate::lab_setup::start_of(sh, &config, &rolled);
        let job = PrepareJob::with_packages(
            sh,
            &start,
            !map_load,
            #[cfg(feature = "custom-fighters")]
            Some(&self.packages),
        )?;
        Some(LabNext { config, rolled, map_load, pending: Pending::start(job), asked: false })
    }

    /// The control's restart (a roster change, a map load): into the match loaded ahead when it is this one, else
    /// one loaded now; the match goes on until its load is ready (a scripted run waits for it), and a map load's
    /// until its cover is fully in.
    // A roster restart whose load is not ready at its tick (a fighter met for the first time) comes when it is, the
    // match before running on with its fighters abducted. A map load's match before runs on under the cover.
    pub(super) fn lab_swap(&mut self, sh: &mut Shell, rolled: LabRoll, map_load: bool) -> Result<LabStep> {
        let Some(config) = self.lab.as_ref().map(|l| l.menu.session.config.clone()) else { return Ok(LabStep::Stay) };
        let same =
            self.lab_next.as_ref().is_some_and(|n| n.config == config && n.rolled == rolled && n.map_load == map_load);
        if !same {
            self.lab_next = self.lab_load(sh, config, rolled.clone(), map_load);
        }
        let Some(n) = &mut self.lab_next else {
            return self.lab_unprepared(sh, rolled, map_load);
        };
        n.asked = true;
        self.lab_swap_ready(sh)
    }

    /// The restart asked for, once its load is ready. A load made for a roster or map the menu has since left (the
    /// roster set back to the running one while it loaded) is dropped, never installed; a toggle changed meanwhile
    /// (cooldowns, penalty) does not drop it: the carry takes the menu's config as it is. A load that panicked leaves
    /// the Lab for the menus, which say so (`app::left_with_no_results`): loaded again on the frame thread it would
    /// meet the same panic.
    // (the Lab before the restart is not kept: its fighters are already abducted and its menu holds the new roster or
    // map)
    pub(super) fn lab_swap_ready(&mut self, sh: &mut Shell) -> Result<LabStep> {
        let current = self.lab.as_ref().map(|l| &l.menu.session.config);
        let left = |n: &LabNext| {
            current.is_none_or(|c| {
                c.players != n.config.players
                    || c.selected_map != n.config.selected_map
                    || c.allow_hazards != n.config.allow_hazards
                    || c.mutators != n.config.mutators
                    || c.parry != n.config.parry
                    || c.ko_zoom != n.config.ko_zoom
                    || c.dodge != n.config.dodge
            })
        };
        if self.lab_next.as_ref().is_some_and(|n| n.asked && left(n)) {
            self.lab_next = None;
            return Ok(LabStep::Stay);
        }
        let Some(n) = self.lab_next.as_ref().filter(|n| n.asked) else { return Ok(LabStep::Stay) };
        // (a map load's match before ends once its cover is fully in: the swap is never seen through it)
        if n.map_load && !self.lab.as_ref().is_some_and(LabHost::covered) {
            return Ok(LabStep::Stay);
        }
        let (rolled, map_load, prepared) = if sh.waits_loads() {
            let LabNext { rolled, map_load, pending, .. } = self.lab_next.take().expect("checked above");
            (rolled, map_load, pending.wait())
        } else {
            let Some(prepared) = self.lab_next.as_mut().and_then(|n| n.pending.take()) else {
                return Ok(LabStep::Stay);
            };
            let n = self.lab_next.take().expect("checked above");
            #[cfg(feature = "custom-fighters")]
            if matches!(prepared, Ok(None))
                && let Some(reason) = n.pending.package_error()
            {
                return self.lab_selection_failed(sh, n.map_load, reason);
            }
            (n.rolled, n.map_load, prepared)
        };
        match prepared {
            Ok(None) => self.lab_unprepared(sh, rolled, map_load),
            Ok(prepared) => self.lab_restart(sh, rolled, map_load, prepared).map(LabStep::Restart),
            // (a scripted run fails on it: its frames would not be the run's)
            Err(p) if sh.waits_loads() => Err(Error::Match(format!("the Lab's next match: {p}"))),
            Err(_) => {
                self.load_given_up = true;
                Ok(LabStep::Leave)
            }
        }
    }

    /// Custom stages load on the frame thread. Check the pick before giving up the playable revision.
    fn lab_unprepared(&mut self, sh: &mut Shell, rolled: LabRoll, map_load: bool) -> Result<LabStep> {
        #[cfg(feature = "custom-fighters")]
        if let Some(lab) = &self.lab
            && !lab.menu.session.packages.is_empty()
            && crate::packages::offline(sh)
        {
            let start = crate::lab_setup::start_of(sh, lab.config(), &rolled);
            let packages = match self.packages.select(&start.setup) {
                Ok(plan) => plan,
                Err(reason) => return self.lab_selection_failed(sh, map_load, reason),
            };
            if let Err(reason) = crate::prepare::check_lab_pick(sh, &start, &packages) {
                return self.lab_selection_failed(sh, map_load, reason);
            }
            let mut carry = self.lab_restart(sh, rolled, map_load, None)?;
            carry.packages = packages;
            return Ok(LabStep::Restart(carry));
        }
        self.lab_restart(sh, rolled, map_load, None).map(LabStep::Restart)
    }

    /// The old pawns have already been abducted. Restart the last playable setup with its pinned packages.
    #[cfg(feature = "custom-fighters")]
    fn lab_selection_failed(&mut self, sh: &mut Shell, map_load: bool, reason: String) -> Result<LabStep> {
        if sh.waits_loads() {
            return Err(Error::Match(reason));
        }
        let Some(rolled) = self.lab.as_mut().and_then(LabHost::restore_selection) else {
            return Err(Error::Match(reason));
        };
        eprintln!("Lab fighter selection failed: {reason}");
        let mut carry = self.lab_restart(sh, rolled, map_load, None)?;
        // Lab Tools remaps its edits against the installed lineup, so a failed pick can
        // return to the last playable setup with its recordings intact.
        carry.selection_error = Some(reason);
        Ok(LabStep::Restart(carry))
    }

    /// TrainGameMode Handle Training Config Updated: the World's same-attack penalty and instant cooldowns follow the
    /// config (read at the next hit and the next ability).
    pub(super) fn sync_lab_config(&mut self) {
        let Some(lab) = &self.lab else { return };
        crate::match_lab::config_to_world(&mut self.world, lab.config());
    }

    /// labReset: Spawn All Players on the roster as it is: every fighter takes its slot's starting damage and the World
    /// resets (new pawns), the effects and the sounds but the level's cleared.
    pub(super) fn lab_reset(&mut self, sh: &mut Shell, starting_damage: &[f64]) {
        self.update_lab_bots();
        for (&f, &d) in self.world.players.clone().iter().zip(starting_damage) {
            self.world.fighter_mut(f).stats.starting_damage = mvs_sim::math::narrow(d);
        }
        mvs_sim::world::reset::reset(&mut self.world);
        #[cfg(feature = "custom-fighters")]
        {
            self.samples = Default::default();
            if let Some(a) = &mut sh.audio {
                let banks = self.packages.audio_banks(&self.world);
                a.bind_roster(self.world.flow.tick.unsigned_abs(), banks, Some(crate::audio::STAGE_BANK));
            }
            self.pulses = Default::default();
        }
        // (the port's own 3D feel test: back to the 2D plane)
        if self.world.depth3d.is_some() {
            mvs_sim::world::depth3d::enable(&mut self.world);
        }
        // (the controllers are kept and possess the new pawns: BtBot.respawned)
        for bot in self.bots.iter_mut().flatten() {
            bot.respawned();
        }
        self.sync_lab_config();
        self.fx.clear();
        self.poser.reset();
        if let Some(m) = &mut self.match_audio {
            m.lab_reset(self.world.flow.tick, &mut self.calls);
            play(&mut sh.audio, &mut self.calls);
        }
    }

    /// UpdateBotConfigs at Spawn All Players (the oracle's spawnAllPlayers -> setBotEntry, app/match/lab.ts): a bot
    /// whose slot's behaviour changed in the config gets a new controller of it, with the old one's idle flag and
    /// clock; the others are kept.
    pub(super) fn update_lab_bots(&mut self) {
        let (Some(lab), Some(trees)) = (&self.lab, self.world.bot_trees.clone()) else { return };
        let config = lab.config();
        let slots = crate::lab_setup::lab_slots(config);
        let mut changed = false;
        for (i, bot) in self.bots.iter_mut().enumerate() {
            let (Some(old), Some(&slot)) = (bot.as_mut(), slots.get(i)) else { continue };
            let want = config.players[slot].bot_difficulty;
            if want == 0 || self.lab_bot_behaviors.get(i) == Some(&want) {
                continue;
            }
            let mut new = Self::lab_bot_of(&trees, want);
            changed |= new.expert.is_some() || old.expert.is_some();
            new.idle = old.idle;
            new.ticks = old.ticks;
            new.now = old.now;
            *old = new;
            if let Some(b) = self.lab_bot_behaviors.get_mut(i) {
                *b = want;
            }
        }
        if changed {
            with_workers(&mut self.bots);
        }
    }

    /// The match ends into the Lab's restart on the roll: the menu, camera and music go with it.
    pub(super) fn lab_restart(
        &mut self,
        sh: &mut Shell,
        rolled: LabRoll,
        map_load: bool,
        prepared: Option<Box<Prepared>>,
    ) -> Result<Box<LabCarry>> {
        self.keep_level = !map_load;
        self.finish(sh)?;
        let lab = self.lab.take().expect("a Lab match");
        let size = sh.swap.size;
        let camera =
            std::mem::replace(&mut self.cam, MatchCamera::new(&self.world, f64::from(size[0]) / f64::from(size[1])));
        let music = self.match_audio.as_ref().map(MatchAudio::music_flow).unwrap_or_default();
        let toggles = lab.menu.session.toggles;
        let config = lab.menu.session.config.clone();
        Ok(Box::new(LabCarry {
            #[cfg(feature = "custom-fighters")]
            packages: prepared.as_ref().map_or_else(|| self.packages.clone(), |p| p.key.packages.clone()),
            #[cfg(feature = "custom-fighters")]
            selection_error: None,
            #[cfg(feature = "custom-fighters")]
            catalog_reloaded: false,
            config,
            toggles,
            camera,
            music,
            bot_idle: false,
            rolled,
            menu: lab.menu,
            map_load,
            prepared,
        }))
    }
}
