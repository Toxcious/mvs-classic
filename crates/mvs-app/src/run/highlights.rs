//! The highlights at the match's end, in the match loop.

#[allow(clippy::wildcard_imports)]
use super::*;

impl MatchLoop {
    /// (the port's own) The highlights at Travel: the replay written as at any end, the dry runs of the last seconds
    /// (`highlight::show::prepare`) and of the best moment (`prepare_play`), then the first of them shown
    /// (`highlight_show`), the play of the match kept for after the KO cam. With no match-winning ring-out (a time
    /// up, a leave) no KO cam, and the play of the match alone; with no moment, the KO cam's own moment, or a re-run
    /// that is not the match, no play of the match: one `mvs:` line each, and the results as ever when neither shows.
    pub(super) fn highlight_begin(&mut self, sh: &mut Shell) -> Result<()> {
        use crate::highlight::show::{LEAD, PLAY_LEAD, SLOW_BEFORE};
        let Some(keep) = self.keep.take() else { return Ok(()) };
        if keep.saves > 0 {
            eprintln!(
                "mvs: highlights: {} saves, {:.3} ms each; {} pinned",
                keep.saves,
                keep.save_s * 1e3 / f64::from(keep.saves),
                keep.pins
            );
        }
        let Some(file) = self.take_replay(true) else {
            eprintln!("mvs: highlights: none (no replay of the match)");
            return Ok(());
        };
        let t0 = Instant::now();
        // (the game camera's distance at the shown part's start; where the keep holds none, the one drawn last)
        let last_dist = mvs_view::free_cam::pivot_of(&self.cam.game_pov).1;
        let ko = if self.shown.ko_cam {
            let dist = keep
                .win()
                .and_then(|w| keep.view(w.tick.saturating_sub(SLOW_BEFORE + LEAD)))
                .map_or(last_dist, |v| v.dist);
            crate::highlight::show::prepare(&file, &keep, dist)
                .map_err(|why| eprintln!("mvs: ko cam: none ({why})"))
                .ok()
        } else {
            None
        };
        let play = if self.shown.play {
            let dist = keep
                .play()
                .and_then(|(m, p)| p.view(m.first.saturating_sub(PLAY_LEAD).max(p.kept.tick)))
                .map_or(last_dist, |v| v.dist);
            let moment = keep.play().map(|(m, _)| m);
            // (the KO cam's own moment: its victim, ending within the KO cam's re-run, whoever hit it)
            let own = |k: &crate::highlight::show::Rerun| {
                moment.is_some_and(|m| k.victim == m.victim && (k.start..=k.end).contains(&m.end()))
            };
            match crate::highlight::show::prepare_play(&file, &keep, dist) {
                Ok(_) if ko.as_ref().is_some_and(own) => {
                    eprintln!("mvs: play of the match: none (the KO cam's own moment)");
                    None
                }
                Ok(r) => Some(r),
                Err(why) => {
                    eprintln!("mvs: play of the match: none ({why})");
                    None
                }
            }
        } else {
            None
        };
        let moment = keep.play().map(|(m, _)| m);
        let play = play.map(|r| {
            let card = self.play_card(sh, r.hitter, moment.as_ref());
            (r, Shown::Play(Box::new(card)))
        });
        let first = match ko {
            Some(k) => {
                self.next_highlight = play.map(Box::new);
                (k, Shown::KoCam)
            }
            None => match play {
                Some(p) => p,
                None => return Ok(()),
            },
        };
        self.rumble.stop_all(&mut sh.devices);
        self.highlight_show(sh, first.0, first.1, t0)
    }

    /// (the port's own) A highlight's re-run shown: the live World and bots set aside, the re-run's in their place,
    /// what is shown made again on them, and `Phase::Highlight`. `t0` when its dry runs began.
    pub(super) fn highlight_show(
        &mut self,
        sh: &mut Shell,
        r: crate::highlight::show::Rerun,
        shown: Shown,
        t0: Instant,
    ) -> Result<()> {
        let dry = ms(t0, Instant::now());
        self.fx_again(sh, r.playback.file.header.seed)?;
        let crate::highlight::show::Rerun { playback, world, bots, path, start, ko, end, .. } = r;
        let live_world = std::mem::replace(&mut self.world, world);
        let live_bots = std::mem::replace(&mut self.bots, bots);
        self.show_again(sh)?;
        self.fade_start = None;
        eprintln!(
            "mvs: {}: ticks {start}..{end}, the key tick {ko} at {:.0?} cm, the game camera {:.0} cm out ({dry:.0} ms \
             dry run, {:.0} ms shown again)",
            shown.what(),
            path.blast,
            path.game_dist,
            ms(t0, Instant::now()) - dry
        );
        let (director, shot) = match shown {
            Shown::KoCam => (mvs_view::director::Director::new(path), self.ko_cam_shot.is_some()),
            Shown::Play { .. } => (mvs_view::director::Director::moment(path), self.play_shot.is_some()),
        };
        self.highlight = Some(Box::new(Highlight {
            shown,
            playback,
            director,
            ko,
            end,
            live_world,
            live_bots,
            began: self.real,
            out: None,
            pads: Vec::new(),
            shot,
        }));
        self.phase = Phase::Highlight;
        Ok(())
    }

    /// (the port's own) The play of the match's card for the fighter `id` and its `moment`: the player's name, the
    /// fighter's display name, the combo's damage and its ring-out, in the colour of the player's team.
    pub(super) fn play_card(
        &self,
        sh: &Shell,
        id: Option<i32>,
        moment: Option<&crate::highlight::pick::Moment>,
    ) -> mvs_ui::hud::highlight::PlayCard {
        let i = id.and_then(|h| usize::try_from(h).ok());
        let key = i
            .and_then(|i| self.world.players.get(i))
            .map(|&f| {
                #[cfg(feature = "custom-fighters")]
                let key = mvs_sim::package::roster_key(&self.world, f);
                #[cfg(not(feature = "custom-fighters"))]
                let key = self.world.names.str(self.world.fighter(f).ch);
                key.to_owned()
            })
            .unwrap_or_default();
        let fighters = crate::lab_setup::fighters_of(sh);
        let fighter = match fighters.get(&key) {
            Some(f) if !f.display_name.is_empty() => f.display_name.clone(),
            _ => mvs_protocol::lobby_rules::bot_name(&key),
        };
        #[cfg(feature = "custom-fighters")]
        let fighter = self.packages.roster().into_iter().find(|f| f.slug == key).map_or(fighter, |f| f.display_name);
        let combo = moment.map(|m| (m.damage, m.ko.is_some()));
        let color = i.and_then(|i| self.ui.as_ref().and_then(|u| u.hud.player_color(i)));
        let color = color.unwrap_or([0.12, 0.44, 0.88, 1.0]);
        mvs_ui::hud::highlight::PlayCard::new(self.player_name(sh, id), &fighter, combo, color)
    }

    /// (the port's own) The play of the match's card's name for the fighter `id`: its player's name; for a bot
    /// without one the game's "BOT" text (the pre-match screen's), for this game's own unnamed player the local
    /// player's word.
    pub(super) fn player_name(&self, sh: &Shell, id: Option<i32>) -> String {
        use mvs_ui::menu::screens::pre_match::widget::TEXT_BOT_NAME;
        let Some(i) = id.and_then(|h| usize::try_from(h).ok()) else { return String::new() };
        let bot = self.world.setup.players.get(i).is_some_and(|p| p.bot);
        match self.usernames.get(i).filter(|n| !n.is_empty()) {
            Some(n) => n.clone(),
            None if bot => sh.ui.as_ref().and_then(|u| u.text.get("", TEXT_BOT_NAME)).unwrap_or_default().to_owned(),
            None if i == self.me => mvs_ui::menu::custom_text::LOCAL_PLAYER_NAME.to_owned(),
            None => String::new(),
        }
    }

    /// (the port's own) A frame of a highlight: a skip, the re-run's ticks due at its speed, the draw; once
    /// it has faded out, its end, then the play of the match where one waits, else the match's end (`over`).
    pub(super) fn highlight_frame(&mut self, sh: &mut Shell, f: &Frame) -> Result<Option<MatchEnd>> {
        let dt = if self.fixed() { STEP } else { f.dt.clamp(0.0, MAX_DT) };
        self.real += dt;
        self.events.clear();
        if let Some(size) = f.resized {
            self.cam.rig.resize(f64::from(size[0]) / f64::from(size[1]));
        }
        let skip = self.highlight_skip(sh);
        let Some(h) = &mut self.highlight else { return self.over(sh) };
        if skip && h.out.is_none() {
            eprintln!("mvs: {}: skipped", h.shown.what());
            h.out = Some(self.real);
        }
        if h.out.is_none() {
            let speed = match h.shown {
                Shown::KoCam => crate::highlight::show::speed(h.playback.ticks(), h.ko),
                Shown::Play { .. } => crate::highlight::show::play_speed(h.playback.ticks(), h.ko),
            };
            self.acc += dt * speed;
            while self.acc >= STEP && self.highlight.as_ref().is_some_and(|h| h.playback.ticks() < h.end) {
                self.highlight_tick(sh)?;
                self.acc -= STEP;
            }
            if let Some(h) = &mut self.highlight
                && h.playback.ticks() >= h.end
            {
                h.out = Some(self.real);
            }
        }
        if self.highlight.as_ref().and_then(|h| h.out).is_some_and(|t| self.real - t >= FADE) {
            self.highlight_end(sh)?;
            if let Some(next) = self.next_highlight.take() {
                let (r, shown) = *next;
                self.highlight_show(sh, r, shown, Instant::now())?;
                self.draw(sh, 0.0)?;
                sh.swap.present(!self.fixed())?;
                return Ok(None);
            }
            // (a dev picture whose highlight never came: the run ends)
            if self.ko_cam_shot.is_some() || self.play_shot.is_some() {
                self.finish(sh)?;
                return Ok(Some(MatchEnd::Quit));
            }
            return self.over(sh);
        }
        self.draw(sh, dt)?;
        let shot = self.highlight.as_ref().and_then(|h| {
            let (after, file) = match h.shown {
                Shown::KoCam => (self.ko_cam_shot, "ko-cam.png"),
                Shown::Play { .. } => (self.play_shot, "play.png"),
            };
            let at = i64::from(h.ko) + i64::from(after.unwrap_or(0));
            (h.shot && i64::from(h.playback.ticks()) >= at).then_some(file)
        });
        if let Some(file) = shot {
            let px = sh.renderer.as_ref().expect(NO_STORE).read_back(sh.swap.back_buffer())?;
            let [w, hgt] = sh.swap.size;
            std::fs::create_dir_all(&self.out).map_err(|e| Error::Match(format!("{}: {e}", self.out.display())))?;
            let path = self.out.join(file);
            mvs_render::image::write_png(&path, w, hgt, &px).map_err(Error::Match)?;
            eprintln!("mvs: {}", path.display());
            self.highlight_end(sh)?;
            self.finish(sh)?;
            return Ok(Some(MatchEnd::Quit));
        }
        sh.script_frame(self.started)?;
        sh.swap.present(!self.fixed())?;
        Ok(None)
    }

    /// (the port's own) Any key, mouse button or pad button gone down this frame skips the highlight shown (a pad's
    /// buttons held from before it do not: its first frame only notes them).
    pub(super) fn highlight_skip(&mut self, sh: &mut Shell) -> bool {
        let input = crate::pause::menu_input(sh, true);
        let Some(h) = &mut self.highlight else { return false };
        let mut skip = false;
        for i in &input {
            match *i {
                MenuInput::Key { down: true, repeat: false, .. } | MenuInput::MouseButton { down: true, .. } => {
                    skip = true;
                }
                MenuInput::Pad { pad, state, .. } => {
                    if h.pads.len() <= pad {
                        h.pads.resize(pad + 1, None);
                    }
                    if h.pads[pad].is_some_and(|was| state.buttons & !was != 0) {
                        skip = true;
                    }
                    h.pads[pad] = Some(state.buttons);
                }
                _ => {}
            }
        }
        skip
    }

    /// (the port's own) One tick of a highlight's re-run: the playback's step (its bots think again, its hashes are
    /// compared), then the views, the scenery, the effects and the camera as `present_tick` does them. Not the HUD's
    /// observe, the rumble, the sound, the end's events (`event`) or the recorder: the re-run is a picture.
    // Deviation: the re-run is muted (no MatchAudio tick, its effects' sounds dropped); the match's sound is left as
    // its end set it (the music's PreTravel transition goes on; no listener or ambience update).
    pub(super) fn highlight_tick(&mut self, sh: &mut Shell) -> Result<()> {
        let Some(h) = &mut self.highlight else { return Ok(()) };
        // Consume recorded inputs during a KO Zoom without slowing a highlight twice.
        loop {
            let held = self.world.holding();
            h.playback.tick(&mut self.world, &mut self.bots, &mut self.inputs);
            if !held {
                break;
            }
            if h.playback.ticks() >= h.end {
                return Ok(());
            }
        }
        self.poser.place(&self.world);
        #[cfg(feature = "custom-fighters")]
        if self.packages.active() {
            // Draw the timeline flash from the re-run. Highlights are muted.
            let _ = self.pulses.live(&self.world);
        }
        let mut intro_sounds = Vec::new();
        self.poser.intro_sounds(&mut intro_sounds);
        self.poser.set_camera(self.cam.rig.root, self.cam.rig.pov.up);
        self.poser.present(&self.world, 1.0, &mut self.fighters, &mut self.actors);
        let renderer = sh.renderer.as_mut().expect(NO_STORE);
        let shown = self.world.data.stage_key == self.stage_key;
        renderer.scenery_tick(STEP, Some(&mut self.fx.player), shown.then_some(&self.world));
        if shown {
            renderer.scenery_platforms(&self.world);
        }
        // (the scenery's pops are the HUD's)
        let _ = renderer.scenery_pops();
        self.fx.show_di = sh.settings.ui.world_show_di;
        self.fx.camera = Some(mvs_render::fx::CameraRoot::of(&self.cam.rig));
        self.fx.step(&self.world, &self.fighters, &self.actors)?;
        for a in self.fx.ko_anchors.drain(..) {
            self.cam.ko_anchor(a.y, a.z, a.hold);
        }
        self.cam.step(&self.world);
        self.fx.ko_picks.clear();
        self.fx.sounds.clear();
        self.events.append(&mut self.world.events);
        Ok(())
    }

    /// (the port's own) A highlight over: the re-run's effects ended, the live World and bots back for the match's
    /// end (or the next highlight's start).
    // Deviation: the scenery's blocks and the weather's look run on through the rewind and the re-run on their own
    // clocks (the weather's reads the re-run's ticks); the match's own load would begin them anew.
    pub(super) fn highlight_end(&mut self, sh: &mut Shell) -> Result<()> {
        let Some(h) = self.highlight.take() else { return Ok(()) };
        let seed = h.playback.file.header.seed;
        self.fx_again(sh, seed)?;
        self.world = h.live_world;
        self.bots = h.live_bots;
        if self.world.data.stage_key == self.stage_key {
            sh.renderer.as_mut().expect(NO_STORE).scenery_platforms(&self.world);
        }
        self.fighters.clear();
        self.actors.clear();
        self.events.clear();
        self.acc = 0.0;
        self.phase = Phase::Over;
        Ok(())
    }
}

/// (the port's own) The longest a frame steps a replay's seek headless before it draws (the held frame, while it
/// goes on): the bar keeps 20 frames a second while it steps.
pub(super) const SEEK_BUDGET: std::time::Duration = std::time::Duration::from_millis(50);
/// (the port's own) The ms a replay's seek has stepped before its plate says how far it has come: a skip of a few
/// seconds lands well within it and shows none.
pub(super) const SEEK_SAID_MS: f64 = 300.0;
/// (the port's own) How long (s) a replay's landed seek waits with no new seek asked before what is shown is made
/// again: a held key's repeats come well within it, so they pay for one presentation, and a press on its own shows
/// its spot at once to the eye (measured, 2 players: a 5 s skip steps in about 10 ms and is shown again in 20).
pub(super) const SEEK_SETTLE: f64 = 0.1;

/// (the port's own) The events that put a new HUD's scores and lives where `world` has them, after a replay's seek:
/// each team's score as UpdateTeamScore gives it (Free For All's leader and ties), each player's lives under the stock
/// rule.
pub(super) fn score_events(world: &World) -> Vec<Event> {
    let mut w = world.clone();
    w.events.clear();
    let teams = i32::try_from(w.flow.team_knockouts.len()).unwrap_or(0);
    // (Free For All's every team at one call)
    let calls = if w.setup.team_style == TeamStyle::FreeForAll { teams.min(1) } else { teams };
    for t in 0..calls {
        mvs_sim::world::flow::update_team_score(&mut w, t, 0.0);
    }
    if let Some(stocks) = w.flow.stocks.clone() {
        for (i, &f) in w.players.clone().iter().enumerate() {
            let fighter = w.fighter(f).id;
            w.events.push(Event::Stocks { fighter, stocks: stocks.get(i).copied().unwrap_or(0) });
        }
    }
    w.events
}

/// The bots of a match on `world` as the match loop makes them (none in a Lab), for a replay's playback.
pub fn match_bots(world: &mut World) -> Vec<Option<BtBot>> {
    MatchLoop::bots_of(world, None, false).0
}

pub(super) fn ms(a: Instant, b: Instant) -> f64 {
    (b - a).as_secs_f64() * 1e3
}

/// (the port's own) The highlights a match of `kind` shows at its end: a custom lobby's options (`lobby`: an online
/// lobby's match.start carries them, a queue's never) or the command line's (`dev`: `--ko-cam`,
/// `--play-of-match`) in a lobby's match and an online one; in Local Play the KO cam (it has no options page)
/// and `dev`'s play of the match; none in the other kinds. An
/// online lobby's match with no other human runs as this game's alone, a default match with the lobby's options
/// (`glue::match_start_of`); every other default match's are none.
pub(super) fn highlights_shown(
    kind: &MatchKind,
    lobby: mvs_protocol::online::Highlights,
    dev: mvs_protocol::online::Highlights,
) -> mvs_protocol::online::Highlights {
    match kind {
        MatchKind::Custom { .. } | MatchKind::Online { .. } | MatchKind::Default => {
            mvs_protocol::online::Highlights { ko_cam: lobby.ko_cam || dev.ko_cam, play: lobby.play || dev.play }
        }
        MatchKind::LocalPlay => mvs_protocol::online::Highlights { ko_cam: true, play: dev.play },
        _ => mvs_protocol::online::Highlights::default(),
    }
}
