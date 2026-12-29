//! The frame drawn on the back buffer.

#[allow(clippy::wildcard_imports)]
use super::*;

impl MatchLoop {
    /// Motion Smoothing is off: the frame is the latest tick's, as the build draws (one tick a frame, none between).
    /// Slow motion stays smooth: a slowed Lab or replay, the KO cam and the KO zoom.
    fn unsmoothed(&self, settings: &mvs_settings::Settings) -> bool {
        !settings.graphics.motion_smoothing
            && self.highlight.is_none()
            && self.world.ko_zoom().is_none()
            && self.time_scale(settings) >= 1.0
    }

    /// The frame drawn on the back buffer: the views and camera at the step's alpha, the renderer, the HUD or the
    /// results, the fade, the perf line.
    pub(super) fn draw(&mut self, sh: &mut Shell, dt: f64) -> Result<()> {
        if let Some(p) = self.seeking() {
            return self.draw_seeking(sh, p);
        }
        if self.lab.is_some() && self.lab_backdrop_draw(sh, dt)? {
            return Ok(());
        }
        let t0 = Instant::now();
        self.label_types(&sh.devices);
        // (a filmed frame between two ticks is drawn that far before the latest)
        let reviewing = self.attempts.as_ref().is_some_and(|a| a.reviewing());
        let alpha = if reviewing {
            1.
        } else if self.fixed() {
            (1.0 + self.film_back / STEP) as f32
        } else if self.unsmoothed(&sh.settings) {
            1.0
        } else {
            (self.acc / STEP) as f32
        };
        let zoom = self.world.ko_zoom().filter(|_| self.highlight.is_none() && self.film.is_none());
        let age = zoom.map_or(0.0, |z| (z.age as f32 + alpha.clamp(0.0, 1.0)) / 60.0);
        let alpha = zoom.map_or(alpha, |z| z.alpha(alpha));
        // (the port's own, dev) a film's frame: its camera over the rig, its HUD shown or not
        let filmed = match &mut self.film {
            Some(m) if self.started => {
                // (the players' feet, UE cm: the sim's x is UE -Y, its y UE Z)
                let w = &self.world;
                let feet: Vec<[f64; 3]> = w
                    .players
                    .iter()
                    .map(|&f| [0.0, -f64::from(w.fighter(f).body.x), f64::from(w.fighter(f).body.y)])
                    .collect();
                m.players_at(w.flow.tick, &feet);
                m.picture = sh.swap.size;
                m.frame(w.flow.tick).map(|_| (m.camera(&self.cam.game_pov, f64::from(alpha)), m.shot(m.at()).hud))
            }
            _ => None,
        };
        if let (Some((_, hud)), Some(c)) = (&filmed, &mut self.controls) {
            c.hidden = !hud;
        }
        let camera = match &self.highlight {
            // (the port's own) the KO cam's director over the rig, as the free camera is (the dev one set aside)
            Some(h) => {
                let tick = f64::from(self.world.flow.tick - 1) + f64::from(alpha);
                let free = self.cam.free.replace(h.director.frame(tick));
                let camera = self.cam.camera(alpha);
                self.cam.free = free;
                camera
            }
            None => match filmed {
                Some((free, _)) => {
                    let free = self.cam.free.replace(free);
                    let camera = self.cam.camera(alpha);
                    self.cam.free = free;
                    camera
                }
                None => {
                    #[cfg(feature = "custom-fighters")]
                    if (self.lab.is_some() || self.packages.active()) && zoom.is_none() && self.cam.free.is_none() {
                        self.cam.free = crate::packages::time::camera(&self.world, alpha);
                        let camera = self.cam.camera(alpha);
                        self.cam.free = None;
                        camera
                    } else {
                        self.cam.camera(alpha)
                    }
                    #[cfg(not(feature = "custom-fighters"))]
                    self.cam.camera(alpha)
                }
            },
        };
        if self.recorder.is_some() && (self.keep.is_some() || matches!(self.ticks, Ticks::Online(_))) {
            // (the game's view as drawn, the director's frame limit; its lens's fields from the projection's scale)
            let (pivot, dist) = mvs_view::free_cam::pivot_of(&self.cam.game_pov);
            let m = &camera.view_to_clip;
            let (view, tan_half) = (mvs_view::director::GameView { pivot, dist }, [1.0 / m[0][0], 1.0 / m[1][1]]);
            match (&mut self.keep, &self.recorder, &mut self.ticks) {
                (Some(k), Some(r), _) => k.note_view(r.ticks(), view, tan_half),
                // (online, the shown World's ticks stepped: the ticks a re-run of the confirmed line has stepped when
                // it is at the same tick, as `show::prepare` asks for a view; the shown tick, not the confirmed one,
                // because this is the view as the player saw it)
                (None, _, Ticks::Online(o)) => {
                    o.note_view(u32::try_from(self.world.flow.tick).unwrap_or(0), view, tan_half)
                }
                _ => {}
            }
        }
        let (camera, burst) = match zoom {
            Some(z) => ko_zoom::frame(
                &self.world,
                z,
                age,
                &mut self.cam,
                camera,
                self.zoom_contact.filter(|hit| hit.for_hit(z)),
            ),
            None => (camera, None),
        };
        self.poser.set_camera(self.cam.rig.root, self.cam.rig.pov.up);
        self.poser.present(&self.world, alpha, &mut self.fighters, &mut self.actors);
        #[cfg(feature = "custom-fighters")]
        self.packages.present_models(&self.world, &self.poser, alpha, &mut self.fighters);
        if let (Some(z), Some([_, _, _, angle])) = (zoom, burst) {
            ko_zoom::pose(&self.world, z, age, angle, &mut self.fighters, &mut self.actors);
        }
        // (the port's own, dev) a film's hidden players: posed, not drawn
        if let Some(m) = self.film.as_ref().filter(|m| self.started && m.frame(self.world.flow.tick).is_some()) {
            for &f in m.hide.iter().filter_map(|&p| self.world.players.get(p)) {
                let id = self.world.fighter(f).id;
                for p in self.fighters.iter_mut().filter(|p| i64::from(p.fighter) == i64::from(id)) {
                    p.hidden = true;
                }
            }
        }
        let Shell { swap, renderer, perf, audio, ui, settings, .. } = sh;
        let renderer = renderer.as_mut().expect(NO_STORE);
        renderer.ko_zoom = burst;
        // (after the camera: what follows its centre as drawn)
        // (the platforms between the same two ticks as the fighters; the views that are the scenery's meshes)
        if self.world.data.stage_key == self.stage_key {
            renderer.platforms_at(f64::from(alpha));
        }
        let places = self.poser.scenery_places();
        for p in places {
            renderer.scenery_place(p.block, p.part, p.shown.as_ref().map(|(v, m)| (*v, *m)));
        }
        // (a part no view places this frame is hidden: the court's ball after its item goes, a Lab reset, the end)
        if !places.iter().any(|p| (p.block, p.part) == ("court", "ball")) {
            renderer.scenery_place("court", "ball", None);
        }
        renderer.scenery_frame(f64::from(alpha), Some(self.cam.rig.center), Some(&mut self.fx.player));
        if let (Some(u), Some(s)) = (&mut self.ui, ui.as_mut()) {
            u.widgets.paint(renderer, &mut s.ui, &mut u.hud_fonts)?;
        }
        let duck = !reviewing
            && burst.is_some()
            && age * 60.0 < mvs_sim::world::KoZoom::RELEASE as f32
            && self.match_audio.is_some();
        if self.zoom_ducked != duck {
            self.zoom_ducked = duck;
            if duck && let Some(a) = audio {
                let gain = settings.audio.master * settings.audio.sfx;
                a.send(self.world.flow.tick as u32, mvs_audio::Cmd::KoZoom(gain as f32));
            }
            MatchAudio::zoom_music(self.world.flow.tick, settings.audio.music, duck, &mut self.calls);
            play(audio, &mut self.calls);
        }
        self.fx.frame(&self.world, f64::from(alpha));
        // (the modules' frame posts, the scenery's, then the listener at the camera as drawn; none in the KO cam's
        // re-run, which is muted)
        if let Some(m) = &mut self.match_audio
            && self.highlight.is_none()
            && !reviewing
        {
            m.frame(self.world.flow.tick, &self.cam.rig.pov, &mut self.fx, &mut self.calls);
            play(audio, &mut self.calls);
        }
        self.fx.sounds.clear();
        // (the Lab Tools' Hide Effects: the effects' particles, floor decals and component meshes not drawn, the
        // effects group; a stage's placed decals stay with its scenery)
        let hide_fx = settings.lab.tools_on && self.lab_tools().is_some_and(|t| t.hide_fx);
        if hide_fx {
            renderer.floor_decals.clear();
            renderer.set_component_meshes(&mvs_render::cmesh::ComponentMeshes::default());
        } else {
            renderer.floor_decals = self.fx.decals().to_vec();
            renderer.set_component_meshes(&self.fx.components);
        }
        // (the port's own, dev) a film shot in the studio has no stage from its first frame on
        if let Some(m) = &self.film {
            renderer.studio = m.studio.filter(|_| self.started && m.frame(self.world.flow.tick).is_some());
            let n = m.frame(self.world.flow.tick).filter(|_| self.started);
            self.fx.player.hide_level = renderer.studio.is_some() || (n.is_some() && !m.stage_fx);
            renderer.grade = n.map(|_| m.shot(m.at()).grade);
            let lens = crate::film::Lens {
                origin: camera.origin,
                right: [0, 1, 2].map(|i| camera.translated_world_to_view[i][0]),
                up: [0, 1, 2].map(|i| camera.translated_world_to_view[i][1]),
                front: [0, 1, 2].map(|i| camera.translated_world_to_view[i][2]),
                tan: [1.0 / camera.view_to_clip[0][0], 1.0 / camera.view_to_clip[1][1]],
            };
            renderer.rig = n.and(m.lights.as_ref()).map(|l| l.rig(&lens));
            renderer.cards_over = m.cards_over;
        }
        // (the port's own, dev) a film's pictures in the stage: loaded at its first frame, placed each frame
        if let Some(m) = self.film.as_mut().filter(|m| !m.cards.is_empty()) {
            let n = m.frame(self.world.flow.tick).filter(|_| self.started);
            if n.is_some() && m.loaded.is_empty() {
                m.loaded = m
                    .cards
                    .iter()
                    .map(|c| renderer.load_card(&c.image))
                    .collect::<std::result::Result<_, mvs_render::Error>>()?;
            }
            let lens = crate::film::Lens {
                origin: camera.origin,
                right: [0, 1, 2].map(|i| camera.translated_world_to_view[i][0]),
                up: [0, 1, 2].map(|i| camera.translated_world_to_view[i][1]),
                front: [0, 1, 2].map(|i| camera.translated_world_to_view[i][2]),
                tan: [1.0 / camera.view_to_clip[0][0], 1.0 / camera.view_to_clip[1][1]],
            };
            let cards: Vec<mvs_render::card::Card> = match n {
                Some(_) => m
                    .cards
                    .iter()
                    .zip(&m.loaded)
                    .map(|(c, &(image, [w, h]))| {
                        let (alpha, wipe) = c.at_frame(m.at());
                        let feet = m.card_feet(c, f64::from(alpha));
                        let (center, u, v) = c.placed(m.at(), f64::from(h) / f64::from(w.max(1)), &lens, feet);
                        mvs_render::card::Card { image, center, u, v, alpha, gain: c.gain, wipe: [wipe, c.soft] }
                    })
                    .collect(),
                None => Vec::new(),
            };
            renderer.set_cards(&cards);
        }
        // (the FreeForAll shrink, and a reset world's box)
        renderer.set_blast_box(&self.world.stage.blast);
        let forward = [0, 1, 2].map(|i| camera.translated_world_to_view[i][2]);
        self.fx.player.set_view(camera.origin, forward);
        let t1 = Instant::now();
        perf.section("views", ms(t0, t1));
        let (game, real) = if zoom.is_some() {
            (self.fx.player.game_time() + f64::from(alpha) * STEP, self.real)
        } else if self.fixed() {
            let t = f64::from(self.world.flow.tick) * STEP;
            (self.fx.player.game_time() + self.film_back, t + self.film_back)
        } else {
            // The materials' time is the particle player's clock (a step per tick) plus the frame's part of a step, so
            // it moves smoothly between ticks.
            (self.fx.player.game_time() + self.acc, self.real)
        };
        renderer.lava_at = lava_at(&self.world, alpha, game as f32);
        renderer.wind_at = wind_at(&self.world, alpha, game as f32);
        renderer.hole_at = hole_at(&self.world, alpha, game as f32);
        renderer.wheel_fx_at.clear();
        if zoom.is_none() {
            wheel_pulses(&self.world, alpha, &mut renderer.wheel_fx_at);
        }
        renderer.blackout_at = mvs_view::blackout::blackout(&self.world, &self.poser, alpha);
        renderer.flood_at = flood_at(&self.world, alpha, game as f32);
        renderer.winter_at = winter_at(&self.world, alpha, game as f32);
        // (the port's own weather, on the ticks' clock; the player's switch read each frame: a look switched on mid
        // match loads then)
        renderer.weather_at = None;
        if let Some(w) = &mut self.weather
            && settings.weather.effects
            && w.load(renderer)
        {
            renderer.weather_at = Some(w.at(self.world.flow.tick, alpha));
            renderer.set_rave_tier(w.tier.tier());
        }
        // (its sound follows the look drawn, posted at the next frame's audio)
        if let Some(m) = &mut self.match_audio {
            m.set_weather(renderer.weather_at, &self.stage_key, settings.weather.effects);
        }
        let input = FrameInput {
            #[allow(clippy::cast_sign_loss)]
            tick: self.world.flow.tick.max(0) as u32,
            alpha,
            time: FrameTime { game: game as f32, real: real as f32, delta: dt as f32 },
            camera: &camera,
            fighters: &self.fighters,
            actors: &self.actors,
            events: &self.events,
        };
        let back = swap.back_buffer();
        let particles = if hide_fx { None } else { Some(&mut self.fx.player) };
        // (the port's own) a watcher catching up draws its cover alone (over the HUD's place)
        let covered = match &self.ticks {
            Ticks::Online(o) => o.catching_up(),
            _ => None,
        };
        let times = if covered.is_some() {
            mvs_render::FrameTimes::default()
        } else {
            renderer.draw(&input, particles, Some(back))?
        };
        let t2 = Instant::now();
        perf.section("render", ms(t1, t2));
        perf.gpu(times.gpu, &times.passes);
        // (a Rave's tier follows the GPU's frames, drawn ones only)
        if covered.is_none()
            && renderer.weather_at.is_some()
            && let Some(w) = &mut self.weather
        {
            w.frame_drawn(dt, times.gpu);
        }
        let fixed = self.fixed();
        let (Some(u), Some(s)) = (&mut self.ui, ui.as_mut()) else { return Ok(()) };
        s.list.clear();
        let size = swap.size;
        let (gpu, assets) = (renderer.gpu(), renderer.assets());
        let fonts = {
            // Per HUD pawn (the players by index, then the mode pawns bound to a slot after the start): a detached
            // pawn's place, or one the World no longer holds, has none.
            let n = u.hud.pawns().len();
            let mut bottom = Vec::with_capacity(n);
            let mut top = Vec::with_capacity(n);
            let mut ghosts = Vec::with_capacity(n);
            for (k, id) in u.hud.pawns().iter().enumerate() {
                let Some(f) = id.and_then(|id| self.world.by_id(id)) else {
                    bottom.push(None);
                    top.push(None);
                    ghosts.push(false);
                    continue;
                };
                // (the port's own Ghosts: a fighter hidden from this screen has no tag over it and no pop texts)
                let hidden = self.poser.ghost(&self.world, f) == mvs_view::ghost::Ghost::Hidden;
                ghosts.push(hidden);
                let p = self.poser.hud_point(&self.world, f, alpha).filter(|_| !hidden);
                let (zb, zt) = match self.ui_z.get(k) {
                    Some(&z) => z,
                    None => {
                        let key = self.world.names.str(self.world.fighter(f).ch);
                        (widget_z(&self.world.data, key, "Bottom"), widget_z(&self.world.data, key, "Top"))
                    }
                };
                bottom.push(p.map(|p| anchor(&camera, size, &p, zb)));
                top.push(p.map(|p| anchor(&camera, size, &p, polymorph_top(&self.world, f, &p).unwrap_or(zt))));
            }
            let items: Vec<(i32, [f64; 3])> = self
                .world
                .actors
                .items
                .iter()
                .map(|(_, it)| {
                    let a = f64::from(alpha);
                    (
                        it.seq,
                        [
                            0.0,
                            -(f64::from(it.prev_x) + f64::from(it.x - it.prev_x) * a),
                            f64::from(it.prev_y) + f64::from(it.y - it.prev_y) * a,
                        ],
                    )
                })
                .collect();
            let seated: Vec<bool> = (0..self.world.players.len()).map(|i| sh.devices.get(i).is_some()).collect();
            let skillshots = Self::skillshots(&self.world, &seated, matches!(self.ticks, Ticks::Online(_)), alpha);
            let frame = HudFrame {
                size,
                hud_time: self.hud_time + self.acc,
                real,
                bottom: &bottom,
                top: &top,
                ghosts: &ghosts,
                camera: &camera,
                items: &items,
                skillshots: &skillshots,
                round_time_remaining: f64::from(self.world.round_time_remaining()),
                hold: false,
            };
            match covered {
                Some(p) => mvs_ui::hud::catch_up::draw(size, TOP_LAYER - 5, p, &mut u.hud_fonts, &mut s.list),
                // (the port's own) a highlight's re-run has no HUD: the KO cam's tag or the play of the match's card,
                // and the skip hint instead
                None => match &self.highlight {
                    Some(h) => {
                        let t = self.real - h.began;
                        let (fonts, list) = (&mut u.hud_fonts, &mut s.list);
                        match &h.shown {
                            Shown::KoCam => {
                                let slow =
                                    h.out.is_none() && crate::highlight::show::speed(h.playback.ticks(), h.ko) < 1.0;
                                mvs_ui::hud::highlight::draw_ko_cam_tag(size, TOP_LAYER - 5, t, slow, fonts, list)
                            }
                            Shown::Play(card) => {
                                mvs_ui::hud::highlight::draw_play_card(size, TOP_LAYER - 5, t, card, fonts, list);
                            }
                        }
                        mvs_ui::hud::highlight::draw_skip_hint(
                            size,
                            TOP_LAYER - 5,
                            t,
                            None,
                            &mut u.hud_fonts,
                            &mut s.list,
                        );
                    }
                    None if reviewing => {}
                    None => u.hud.draw(&frame, &mut u.hud_fonts, &mut s.list),
                },
            }
            // (the port's own) an online match's away plates and "Reconnecting...", over the HUD
            if let Ticks::Online(o) = &self.ticks
                && covered.is_none()
            {
                let (away, left) = o.away();
                if !away.is_empty() || left.is_some() {
                    let hud = &u.hud;
                    let slot_rect = |p: usize| hud.slot_rect(p);
                    let o = AwayOverlay { size, layer: TOP_LAYER - 5, slot_rect: &slot_rect };
                    mvs_ui::hud::away::draw(&o, &away, left, &mut u.hud_fonts, &mut s.list);
                }
            }
            // (the port's own) the chat's bubbles at the scoreboard's slots and its box, over the HUD
            if let Some(c) = &mut self.chat {
                let hud = &u.hud;
                let slot_rect = |p: usize| hud.slot_rect(p);
                // Unverified: the caret blinks 500 ms on, 500 ms off (Chromium's text field; chat.css sets none).
                #[allow(clippy::cast_possible_truncation)]
                let caret = (real * 2.0).floor() as i64 % 2 == 0;
                let o = ChatOverlay {
                    size,
                    layer: TOP_LAYER - 3,
                    bottom: settings.ui.hud_position_bottom,
                    slot_rect: &slot_rect,
                    caret,
                };
                c.draw(&o, real * 1e3, &mut u.hud_fonts, &mut s.list);
            }
            // UI_Game's posts (PF_Post_Global_Event)
            let sounds = u.hud.take_sounds();
            if let Some(m) = &mut self.match_audio
                && self.highlight.is_none()
            {
                m.hud_sounds(self.world.flow.tick, sounds, &mut self.calls);
                play(audio, &mut self.calls);
            }
            &mut u.hud_fonts
        };
        if zoom.is_some_and(|z| z.age < mvs_sim::world::KoZoom::CONTACT) {
            s.list.clear();
        }
        let tools_on = self.lab.is_some() && settings.lab.tools_on;
        let hide_hud = tools_on && self.lab.as_ref().and_then(|l| l.menu.tools.as_ref()).is_some_and(|t| t.hide_hud);
        if hide_hud {
            s.list.clear();
        }
        #[cfg(feature = "custom-fighters")]
        if self.lab.is_some() || self.packages.active() {
            let mut canvas = mvs_ui::canvas::Canvas {
                camera: &camera,
                size,
                list: &mut s.list,
                fonts: &mut *fonts,
                layer: TOP_LAYER - 2,
            };
            // Stage dimming belongs behind both GPU bodies and the blended overlays.
            let mut dim = mvs_ui::ElementList::default();
            crate::packages::time::dim(
                &self.world,
                &mut mvs_ui::canvas::Canvas {
                    camera: &camera,
                    size,
                    list: &mut dim,
                    fonts: &mut *canvas.fonts,
                    layer: canvas.layer,
                },
                alpha,
            );
            crate::packages::draw(&self.packages, &self.world, &self.poser, &mut canvas, alpha, !hide_hud);
            if !dim.elements.is_empty() {
                s.ui.draw(gpu, assets, canvas.fonts, &dim, back)?;
            }
            self.pulses.flash(&self.world, &mut canvas, reviewing);
            if let Some(log) = &self.inspector {
                log.draw(&mut canvas, &self.world, reviewing);
            }
            if !reviewing && let Some(lab) = &self.lab {
                crate::packages::inspector::notices(
                    &mut canvas,
                    &self.world,
                    self.reload_error.as_deref(),
                    lab.selection_error.as_deref(),
                    if lab.show_catalog_errors { self.packages.warnings() } else { &[] },
                );
            }
        }
        if tools_on {
            let at: Vec<_> = self.world.players.iter().map(|&f| self.poser.hud_point(&self.world, f, alpha)).collect();
            if let Some(t) = self.lab.as_mut().and_then(|l| l.menu.tools.as_mut()) {
                let mut o = crate::shapes::Overlay {
                    canvas: mvs_ui::canvas::Canvas {
                        camera: &camera,
                        size,
                        list: &mut s.list,
                        fonts: &mut *fonts,
                        layer: TOP_LAYER - 1,
                    },
                    at: &at,
                    alpha: f64::from(alpha),
                };
                let show = t.show;
                crate::shapes::draw(&mut o, &mut t.shapes, &mut self.world, &show);
            }
        }
        // (the port's own) a Gauntlet run's held screen over the HUD: the blurred World, the draft or the end text
        if let Some(g) = &self.gauntlet
            && self.gauntlet_screen != crate::gauntlet::Screen::None
            && let Some(status) = mvs_sim::modes::gauntlet::status(&self.world)
        {
            g.draw(self.gauntlet_screen, &status, size, TOP_LAYER - 8, &u.hud.clock_style(), fonts, &mut s.list);
        }
        // (the port's own) the pause menu of a Gauntlet run shows the build beside it
        if self.gauntlet.is_some()
            && self.pause.as_ref().is_some_and(|p| p.pause.paused)
            && let Some(status) = mvs_sim::modes::gauntlet::status(&self.world)
        {
            mvs_ui::menu::gauntlet::draw_build_list(
                size,
                TOP_LAYER - 9,
                &status.build,
                &u.hud.clock_style(),
                fonts,
                &mut s.list,
            );
        }
        // (the port's own) a replay's controls: the HUD hidden with the bar, the bar over the HUD and the fade
        if let Some(c) = &self.controls {
            if c.hidden {
                s.list.clear();
            }
            let from = s.list.elements.len();
            if c.bar_shown()
                && let Ticks::File(p) = &self.ticks
            {
                let bar = c.bar(p.ticks(), p.length(), p.drifted.is_some());
                mvs_ui::hud::replay_bar::draw(size, TOP_LAYER + 2, &bar, None, &s.menu, fonts, &mut s.list);
            }
            self.held_bar = from..s.list.elements.len();
        }
        // PreTravel's fade to black, over everything; (the port's own) the KO cam's in from black and out to it.
        let fade = match &self.highlight {
            Some(h) => {
                let into = 1.0 - ((self.real - h.began) / FADE).clamp(0.0, 1.0);
                Some(h.out.map_or(into, |t| ((self.real - t) / FADE).clamp(0.0, 1.0).max(into)))
            }
            None => self.fade_start.map(|t| ((real - t) / FADE).clamp(0.0, 1.0)),
        };
        if let Some(a) = fade {
            let geometry = PaintGeometry { size: size.map(f64::from), transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
            let el = BoxEl { geometry, tint: [0.0, 0.0, 0.0, a], uv: [0.0, 0.0, 1.0, 1.0], ..BoxEl::default() };
            s.list.push(TOP_LAYER, None, DrawEffects::NONE, Element::Box(el));
        }
        // `stat fps`'s line (Show Framerate) and an online match's ping line; not on a held clock's pictures (an online
        // match runs on the wall clock: its pictures are never compared)
        let online = matches!(self.ticks, Ticks::Online(_));
        let held = !online && (!self.shots.is_empty() || (matches!(self.ticks, Ticks::Replay(_)) && !self.real_pace));
        let fps = crate::fps::line(settings.graphics.show_fps && !held, perf.readout.as_ref());
        let ping = match &self.ticks {
            Ticks::Online(o) if !held => crate::fps::ping_line(o.ping()),
            _ => None,
        };
        // (over the Lab's or the pause menu when one is up: it is drawn after the HUD)
        if self.menu_list.elements.is_empty() {
            crate::fps::draw(&mut s.list, fonts, size, TOP_LAYER + 1, fps.as_ref(), ping.as_ref());
        } else {
            let at = crate::fps::LAYER;
            crate::fps::draw(&mut self.menu_list, &mut s.menu_fonts, size, at, fps.as_ref(), ping.as_ref());
        }
        if let Some(a) = &self.attempts
            && let Some(lab) = &self.lab
            && let Some(overlay) = a.overlay(
                self.real,
                lab.active()
                    || (settings.lab.tools_on
                        && lab.menu.tools.as_ref().is_some_and(|t| t.pad_claimed() || t.hide_hud)),
                &self.world,
                lab.review_key,
                lab.review_pad,
                sh.devices
                    .label_device(0, self.me, false)
                    .filter(|d| d.last_interaction == 0 || (!reviewing && lab.review_key.is_none() && lab.review_pad))
                    .map(|_| {
                        use mvs_ui::hud::lab_review::PadNames;
                        if sh.devices.sony_pad(0) { PadNames::PlayStation } else { PadNames::Xbox }
                    }),
            )
        {
            if self.menu_list.elements.is_empty() {
                mvs_ui::hud::lab_review::draw(overlay, size, &s.menu, fonts, &mut s.list);
            } else {
                mvs_ui::hud::lab_review::draw(overlay, size, &s.menu, &mut s.menu_fonts, &mut self.menu_list);
            }
        }
        let t3 = Instant::now();
        perf.section("hud", ms(t2, t3));
        // The UI materials' View time is the frame's real time.
        s.ui.time = Some(real);
        // (a held clock's pictures wait for their pictures)
        s.ui.stream_pictures = !fixed;
        s.timer.begin_frame(gpu);
        s.ui.draw(gpu, assets, fonts, &s.list, back)?;
        if let Some(t) = &self.tutorial
            && !t.list.elements.is_empty()
        {
            s.ui.draw(gpu, assets, &mut s.menu_fonts, &t.list, back)?;
        }
        if !self.menu_list.elements.is_empty() {
            s.ui.draw(gpu, assets, &mut s.menu_fonts, &self.menu_list, back)?;
        }
        s.timer.mark(gpu, "ui");
        s.timer.end_frame(gpu);
        if let Some(m) = s.timer.read(gpu) {
            for (n, v) in m {
                perf.gpu_pass(n, v);
            }
        }
        perf.section("ui", ms(t3, Instant::now()));
        Ok(())
    }

    /// (the port's own) The stage select's backdrop in the Lab: its frame, and once it has taken the match's level its
    /// stage drawn in the match's place (black while it has none) with the Lab's menu over it. True: the frame is
    /// drawn.
    pub(super) fn lab_backdrop_draw(&mut self, sh: &mut Shell, dt: f64) -> Result<bool> {
        let Some(lab) = &mut self.lab else { return Ok(false) };
        let b = self.lab_backdrop.get_or_insert_with(Default::default);
        let out = b.frame(sh, &mut lab.menu.screen.view, lab.menu.clock, dt);
        if out.took {
            lab.control.take_level();
        }
        if out.resume {
            lab.resume_due = true;
        }
        if !b.taken() {
            return Ok(false);
        }
        let Shell { swap, renderer, perf, ui, settings, .. } = sh;
        let renderer = renderer.as_mut().expect(NO_STORE);
        renderer.ko_zoom = None;
        let back = swap.back_buffer();
        let [w, h] = swap.size;
        // (`stat fps`'s line over the Lab's menu as over the match; not on a shot's picture)
        if let Some(s) = ui.as_mut()
            && !self.menu_list.elements.is_empty()
        {
            let fps = crate::fps::line(settings.graphics.show_fps && self.shots.is_empty(), perf.readout.as_ref());
            crate::fps::draw(&mut self.menu_list, &mut s.menu_fonts, swap.size, crate::fps::LAYER, fps.as_ref(), None);
        }
        let aspect = f64::from(w.max(1)) / f64::from(h.max(1));
        let drawn = b.drawing()
            && match b.draw(renderer, back, aspect) {
                Ok(t) => {
                    perf.gpu(t.gpu, &t.passes);
                    true
                }
                Err(e) => {
                    eprintln!("mvs: the stage select's backdrop: {e}");
                    b.lost(renderer);
                    false
                }
            };
        if !drawn && let Some(rtv) = &back.rtv {
            // SAFETY: a render target view of the swap chain's back buffer, on this device's context.
            unsafe { renderer.gpu().ctx.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.0, 1.0]) };
        }
        if let Some(s) = ui.as_mut()
            && !self.menu_list.elements.is_empty()
        {
            s.ui.time = Some(self.real);
            s.ui.draw(renderer.gpu(), renderer.assets(), &mut s.menu_fonts, &self.menu_list, back)?;
        }
        Ok(true)
    }
}
