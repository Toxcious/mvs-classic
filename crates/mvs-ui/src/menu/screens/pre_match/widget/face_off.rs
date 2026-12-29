//! The face-off and the exit.

#[allow(clippy::wildcard_imports)]
use super::*;

impl PreMatch {
    // ---------- the face-off and the exit ----------

    /// OnPlayersReadyToMatchmake PM@103042 -> PM@83376 -> PlayersFound PM@88016.
    pub(super) fn on_players_ready_to_matchmake(&mut self, cx: &mut Cx<'_>) {
        if self.queue() {
            if self.state == CHARACTER_CONFIRMED && !self.kicked {
                self.start_matchmaking(cx);
            }
            return;
        }
        if self.all_characters_chosen {
            return;
        }
        self.all_characters_chosen = true;
        // The arcade (not a rematch PM@88323: CanBack? false, then state 11 and RecreateArcadeRun PM@35470, state 5's
        // ShowArcadeProgression PM@41457). Deviation: the port's run is made already, so states 11 and 5 (the
        // spinner, the search) are skipped: the pips show here and the face-off follows at once, as a rematch's.
        if self.setup.arcade.is_some() {
            self.can_back = false;
            let si = Self::state_info(cx);
            cx.visit::<PMStateInfo, _>(si, |s, cx| {
                s.show_arcade_progression(cx);
                s.update_arcade_details(cx);
            });
        }
        self.players_found(cx);
        // PM@83430-84054: the cards' info, their perks hidden until their Enter, no ready check, no spinner
        self.reset_loadouts(cx, true);
        self.bot_perk_selects(cx);
    }

    /// PlayersFound's loadout set-up: a rematch's PM@83430-84054 (readyCheck): Update Character Info of P0-P3 and the
    /// ally preview, Toggle Perks Display(false) on P0-P3 and (true) on the ally preview; the rematch's
    /// ShowReadyCheck(false) and ShowStatusSpinner(false) on P0-P3.
    pub(super) fn reset_loadouts(&mut self, cx: &mut Cx<'_>, ready_check: bool) {
        for i in 0..4 {
            let lo = self.loadout(cx, i);
            let sel = self.sels.iter().position(|x| x.widget == i as i32).and_then(|a| self.selection_of(cx, a));
            cx.visit::<PerksLoadout, _>(lo, |l, cx| {
                if sel.is_some() {
                    l.selection = sel;
                }
                l.update_character_info(cx);
                l.toggle_perks_display(cx, false);
                if ready_check {
                    l.set_status(cx, false, false);
                }
            });
        }
        let ally = self.loadout(cx, 4);
        let sel = self.ally().and_then(|a| self.selection_of(cx, a));
        cx.visit::<PerksLoadout, _>(ally, |l, cx| {
            if sel.is_some() {
                l.selection = sel;
            }
            l.update_character_info(cx);
            l.toggle_perks_display(cx, true);
        });
    }

    /// PlayersFound PM@88016: a rematch's at once (PM@83376).
    pub(super) fn players_found(&mut self, cx: &mut Cx<'_>) {
        if self.found_once {
            return;
        }
        self.found_once = true;
        // Before the reveal a queue knows the local offers, and a shared picker knows the common
        // roster. Only the actual picks and stage determine the match's label.
        if self.server()
            && (self.setup.map.as_deref().is_some_and(mvs_protocol::agreement::external_map)
                || self.sels.iter().any(|s| {
                    s.character.as_ref().and_then(|c| c.fighter.as_deref()).is_some_and(mvs_data::is_package_key)
                }))
        {
            let si = Self::state_info(cx);
            cx.visit::<PMStateInfo, _>(si, |s, cx| s.show_modded(cx));
        }
        if self.queue() {
            cx.post("ui_map_matchfound");
            // MatchFoundState, not a rematch PM@107827
            let si = Self::state_info(cx);
            let t = cx.view.game_text(TEXT_MATCH_FOUND).to_string();
            let hint = self
                .me()
                .character
                .as_ref()
                .filter(|_| self.used_backup)
                .map(|c| custom_text::backup_selected(&c.display_name))
                .unwrap_or_default();
            cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_info(cx, &t, -1.0, false, 10.0, false, &hint));
        }
        // MatchFoundState PM@77509 -> PM@107981 (no header text in a rematch), PM@77559
        set_vis_all(
            cx,
            &[
                "UI_PM_CharacterInfo_V2_P0",
                "UI_PM_ConfirmP0",
                "UI_PM_SkinSelectorP0",
                "UI_PM_GameplayTips",
                "buttonClaim",
                "ShowMoveListP0",
                "EditPerksP0",
                "UI_PM_Cosmetics",
                "UI_RestedXPBar",
                "VO_Clickable",
                "CharGridShadow",
                "UI_Perks_LoadoutAllyPreview",
                "UI_PM_BoostInfo",
            ],
            Vis::Collapsed,
        );
        Manager::dismiss_all_modals(cx);
        // ExitGlobalNav PM@108622, then HideWaitInLab PM@108637
        self.exit_global_nav(cx);
        self.hide_wait_in_lab(cx);
        let b = Self::back_to_lobby_w(cx);
        wd(cx, b).vis = Vis::Collapsed;
        let me = cx.w;
        cx.view.delay(2.0, Handler { owner: me, id: D_PLAYERS_FOUND });
    }

    /// PlayersFound's Delay(2) PM@18791: the opponents are revealed here.
    pub(super) fn opponents_revealed(&mut self, cx: &mut Cx<'_>) {
        self.map_players_to_widgets(cx, true);
        self.players_found = true;
        if self.big() {
            self.big_face_off(cx);
            return;
        }
        if self.solo() {
            self.solo_face_off(cx);
            return;
        }
        if self.level {
            // The level's: the game state's skin data by preview slot (SkinDataReceived), then PlayersFound, whose
            // sequence shows each preview's fighter (BPI_ShowPlayer)
            let mut d = PreMatchSkinData {
                teammates: vec![None; 4],
                enemies: vec![None; 4],
                usernames: vec![String::new(); 4],
                held: vec![false; 4],
            };
            let my_team = self.team_of(self.me());
            for s in &self.sels {
                let i = self.preview_index(s.widget);
                if s.widget < 0 || i > 3 {
                    continue;
                }
                let p = &self.setup.players[s.player];
                d.usernames[i] = p.username.clone();
                d.held[i] = true;
                if let Some(c) = &s.character {
                    let spec = spec_of(c, &s.skin, p.team);
                    if p.team == my_team {
                        d.teammates[i] = spec;
                    } else {
                        d.enemies[i] = spec;
                    }
                }
            }
            let names = d.usernames.clone();
            cx.scene(SceneCmd::Sequence(SeqCmd::SkinData(Box::new(d))));
            self.set_plates(cx, &names);
            self.send_banners(cx);
            self.transition_hook(cx, "PlayersFound");
            return;
        }
        self.timed_face_off(cx);
    }

    /// (the port's own) The solo layout's face-off: none. Deviation: the build's 1v1 sends the level PlayersFound,
    /// whose Seq_AnimInRed puts the two banners and VS up; alone, the fighter stays where the character select put
    /// it, with no banner, and the screen goes on as the sequence's events would: the local plate's diamond (event
    /// "1" PM@86534), the face-off's end (BPI_TransitionComplete("FaceOff")) and the perks after ShowVS's Delay(2.0)
    /// PM@87518, here at once.
    pub(super) fn solo_face_off(&mut self, cx: &mut Cx<'_>) {
        let p0 = Self::player_info_w(cx, 0);
        cx.visit::<PMPlayerInfo, _>(p0, |p, cx| p.force_show_diamond(cx));
        self.diamond_once = true;
        self.transition_complete(cx, "FaceOff");
        let me = cx.w;
        cx.view.delay(0.0, Handler { owner: me, id: D_TO_PERKS });
    }

    /// (the port's own big matches) The face-off past four players: the cards (`card_row`), every player's
    /// portrait, name and card grouped by team, in place of the level's line-up; two teams' VS between them.
    /// Deviation: the build's screen has four places and sends the level PlayersFound, whose sequence shows the
    /// four fighters and their banners; here the local fighter the character select put up leaves the scene (no
    /// fighter or banner under the cards), and the screen goes on as the sequence's ShowVS would: the mode label,
    /// then the perks after its Delay(2.0) PM@87518.
    pub(super) fn big_face_off(&mut self, cx: &mut Cx<'_>) {
        let by_place = self.setup.team_style == 2;
        let by_team = !by_place && many_teams(&self.setup);
        let mine = self.team_of(self.me());
        let team = |a: usize| self.setup.players[self.sels[a].player].team;
        let order = card_order(&self.setup, &self.sels);
        let shown: Vec<usize> = order.iter().map(|&(a, _)| a).collect();
        let names: Vec<String> = shown
            .iter()
            .map(|&a| {
                let p = &self.setup.players[self.sels[a].player];
                if p.username.is_empty() { cx.view.game_text(TEXT_BOT_NAME).to_string() } else { p.username.clone() }
            })
            .collect();
        let colors: Vec<_> = shown.iter().map(|&a| card_color(cx, by_place, by_team, mine, team(a))).collect();
        let players: Vec<CardPlayer<'_>> = shown
            .iter()
            .enumerate()
            .map(|(i, &a)| CardPlayer {
                sel: a,
                name: &names[i],
                character: self.sels[a].character.as_ref(),
                color: colors[i],
                team_end: order[i].1,
            })
            .collect();
        let grouping = if self.setup.team_style == 2 {
            Grouping::FreeForAll
        } else if many_teams(&self.setup) {
            Grouping::Teams
        } else {
            Grouping::Versus
        };
        let under = find(cx, LOADOUTS[1]);
        let ml = Self::mode_label_w(cx);
        let vs = (grouping == Grouping::Versus).then_some(ml);
        let row = CardRow::new(cx, under, grouping, &players, vs);
        row.show(cx, true);
        for (a, lo) in row.loadouts() {
            self.fill_loadout(cx, lo, a, false);
            cx.visit::<PerksLoadout, _>(lo, |l, cx| {
                // at once, not after Update Character Info's 0.2 s: the cards come up whole (they showed the
                // widget's placeholder text until then)
                l.show_character_info(cx);
                l.toggle_perks_display(cx, false);
            });
        }
        self.hold_perk_pictures(cx, &shown);
        // the entrance: the fighter select darkens, the scene cuts under the dark (`big_face_off_cut`), the cards
        // rise in
        row.enter(cx, 0.0);
        self.cards = Some(row);
        self.enter_start = cx.now();
        // the local plate goes with the scene's line-up
        let p0 = Self::player_info_w(cx, 0);
        wd(cx, p0).vis = Vis::Collapsed;
        self.diamond_once = true;
        self.transition_complete(cx, "FaceOff");
        let me = cx.w;
        cx.view.delay(CardRow::CUT_S, Handler { owner: me, id: D_CARDS_CUT });
    }

    /// (the port's own big matches) The cards' entrance has darkened the fighter select: the local fighter leaves
    /// the scene, the level drops the slants (`SeqCmd::CardView`), the mode label comes in (two teams' VS between
    /// the sides, `CardRow` places it; not free for all's or more teams' over the cards), and the perks follow
    /// after ShowVS's Delay(2.0) PM@87518.
    pub(super) fn big_face_off_cut(&mut self, cx: &mut Cx<'_>) {
        if self.cards.is_none() {
            return;
        }
        let versus = self.setup.team_style != 2 && !many_teams(&self.setup);
        let ml = Self::mode_label_w(cx);
        cx.visit::<PMModeLabel, _>(ml, |m, cx| {
            m.enter(cx);
            if versus {
                set_vis(cx, "FFAText", Vis::Collapsed);
            } else {
                set_vis_all(cx, &["UI_DetailedText_VS_PM", "FFAText"], Vis::Collapsed);
            }
        });
        cx.scene(SceneCmd::Preview { slot: 0, spec: None });
        if self.level {
            cx.scene(SceneCmd::Sequence(SeqCmd::CardView));
        }
        let me = cx.w;
        cx.view.delay(2.0, Handler { owner: me, id: D_TO_PERKS });
    }

    /// (the port's own big matches) A row card's perks shown: the player's lock.
    pub(super) fn reveal_card(&mut self, cx: &mut Cx<'_>, a: usize) {
        let Some(lo) = self.cards.as_ref().and_then(|r| r.loadout(a)) else { return };
        self.fill_loadout(cx, lo, a, true);
        cx.visit::<PerksLoadout, _>(lo, |l, cx| l.enter(cx));
    }

    /// bannerSlugOf: the local player's equipped banner, another's as the server handed it
    /// on (net_cosmetics), a bot's drawn one. The icon: a queue bot's by its account id (`queue_bot_icon`).
    pub(super) fn send_banners(&mut self, cx: &mut Cx<'_>) {
        let queue = self.queue();
        let own = crate::menu::lobby::loadout::local_banner(&cx.prefs.hydra);
        for (at, s) in self.sels.iter().enumerate() {
            let i = self.preview_index(s.widget);
            if s.widget < 0 || i > 3 {
                continue;
            }
            let p = &self.setup.players[s.player];
            let slug = if at == self.setup.me {
                own.clone()
            } else if let Some(c) = &p.net_cosmetics {
                c.banner.slug.clone()
            } else {
                p.cosmetics.as_ref().map(|c| c.banner.clone()).unwrap_or_default()
            };
            cx.scene(SceneCmd::Banner { slot: i, slug: (!slug.is_empty()).then_some(slug) });
            let path = {
                let bundle = cx.view.bundle.clone();
                let mine = cx.prefs.hydra.profile_icon.slug.clone();
                let bot_icon = if queue && p.is_bot { queue_bot_icon(&p.account_id) } else { None };
                let of = if at == self.setup.me {
                    BannerIconOf::Slug(&mine)
                } else if let Some(icon) = bot_icon {
                    BannerIconOf::Asset(icon)
                } else if let Some(c) = &p.net_cosmetics {
                    // (a bot's drawn from its seed carries the slug alone: cosmetics_of_loadout)
                    if c.icon.asset.is_empty() {
                        BannerIconOf::Slug(&c.icon.slug)
                    } else {
                        BannerIconOf::Asset(&c.icon.asset)
                    }
                } else {
                    BannerIconOf::Slug(p.cosmetics.as_ref().map_or("", |c| c.icon.as_str()))
                };
                crate::menu::hydra::cosmetics_in(&bundle).and_then(|c| {
                    banner_icon_texture(c, of, |name| bundle.textures.get(name).map(|t| t.entry().to_string()))
                })
            };
            cx.scene(SceneCmd::BannerIcon { slot: i, path });
        }
    }

    /// No level (or one that failed after PlayersFound went to it): the opponents' previews, and the level's
    /// Seq_AnimInRed / Seq_AnimInFFA_New event times, each ShowPlayer(index) sending BPI_SequenceEvent(index).
    pub fn timed_face_off(&mut self, cx: &mut Cx<'_>) {
        if self.kicked {
            return;
        }
        for i in 0..self.sels.len() {
            let s = self.sels[i].clone();
            if s.widget > 0
                && let Some(c) = &s.character
            {
                self.change_fighter(cx, self.preview_index(s.widget), c, &s.skin, self.team_of(&s));
            }
        }
        let me = cx.w;
        let times = if self.setup.team_style == 2 { &FACE_OFF_TIMES_FFA } else { &FACE_OFF_TIMES };
        for (i, (_, t)) in times.iter().enumerate() {
            cx.view.delay(*t, Handler { owner: me, id: D_SEQ + i as u32 });
        }
        // the sequence's end at 2.0 s -> the level's OnAnimInComplete @38233: BPI_TransitionComplete("FaceOff")
        cx.view.delay(2.0, Handler { owner: me, id: D_FACE_OFF_DONE });
    }

    /// BPI_SequenceEvent(Name) PM@85647, from the level's sequences.
    pub fn sequence_event(&mut self, cx: &mut Cx<'_>, name: &str) {
        if matches!(name, "1" | "2" | "3") {
            // PM@86534: the index's Player Info (in 1v1: 1 -> 2, 2 -> 1), and once the local one's PM@31516.
            // Deviation (a 2v2 side of one, `Layout`): the Player Info of the player in that preview slot, none for
            // an empty slot; the build's 2v2 takes the index as it is.
            let n: usize = name.parse().unwrap_or(0);
            if let Some(at) = self.layout().event_widget(n) {
                let pi = Self::player_info_w(cx, at);
                cx.visit::<PMPlayerInfo, _>(pi, |p, cx| p.force_show_diamond(cx));
            }
            if !self.diamond_once {
                self.diamond_once = true;
                let p0 = Self::player_info_w(cx, 0);
                cx.visit::<PMPlayerInfo, _>(p0, |p, cx| p.force_show_diamond(cx));
            }
            return;
        }
        if name == "ShowFFA" {
            // PM@87170
            let w = Self::mode_label_w(cx);
            let x = wd(cx, w);
            x.anchors = [1.0, 0.5, 1.0, 0.5];
            x.align = [0.5, 0.5];
            x.offsets.l = -200.0;
            x.offsets.t = 0.0;
        }
        if name != "ShowVS" && name != "ShowFFA" {
            // "ToCharSelectFinished" (PM@85939 -> @85954): BPI_PreMatchTransition("UpdateLocations"), then
            // UI_Perks_LoadoutP2 ShowStatusSpinner(IsPartyFull || bIsRematch) PM@86391-86451 and ShowReadyCheck(false)
            // PM@86496. Any other name ("" from the camera lerp's end) ends at @85953.
            // Unverified: IsPartyFull (GetPartyData, native) is read as being in a party of two (the port's queue
            // party role), as the build's NumJoined > 1.
            if name == "ToCharSelectFinished" {
                self.transition_hook(cx, "UpdateLocations");
                let spinner = super::super::is_rematch(&self.setup) || self.party_role().is_some();
                let p2 = find(cx, LOADOUTS[2]);
                cx.visit::<PerksLoadout, _>(p2, |l, cx| {
                    l.show_status_spinner(cx, spinner);
                    l.show_ready_check(cx, false);
                });
            }
            return;
        }
        // PM@87518 (a rematch): every Player Info's diamond, the mode label, Delay(2.0) -> SetState(6) PM@21826
        // (a 2v2 side of one: not the Player Info no player fills, `Layout`)
        let layout = self.layout();
        for i in 0..4 {
            if self.queue() {
                break;
            }
            if layout.absent(i) {
                continue;
            }
            let pi = Self::player_info_w(cx, i);
            cx.visit::<PMPlayerInfo, _>(pi, |p, cx| p.force_show_diamond(cx));
        }
        let ml = Self::mode_label_w(cx);
        cx.visit::<PMModeLabel, _>(ml, |m, cx| m.enter(cx));
        let me = cx.w;
        cx.view.delay(2.0, Handler { owner: me, id: D_TO_PERKS });
    }

    /// BPI_TransitionComplete(Type) PM@110261: "FaceOff" PM@109798 shows the loadouts P0 and P1, and P2 / P3 but in
    /// 1v1, then ApplyPerkLocations. Unverified: what fills them is native (OnPerksDetermined, not decoded); the port
    /// gives P0 the local player's saved loadout here and the others theirs at the reveal.
    pub fn transition_complete(&mut self, cx: &mut Cx<'_>, name: &str) {
        if name != "FaceOff" || self.kicked {
            return;
        }
        let solo = self.setup.team_style == 0;
        // (the port's solo layout: the local player's card alone; a 2v2 side of one: no card for the missing player)
        let alone = self.solo();
        let layout = self.layout();
        for i in 0..4 {
            let lo = self.loadout(cx, i);
            // (a big match: none, the row of cards has every player's)
            let hide = (i >= 2 && solo) || (i >= 1 && alone) || layout.absent(i) || self.big();
            wd(cx, lo).vis = if hide { Vis::Collapsed } else { Vis::Visible };
            let a = self.sels.iter().position(|x| x.widget == i as i32);
            let sel = a.and_then(|a| self.selection_of(cx, a));
            let fighter = a.and_then(|a| self.sels[a].character.as_ref().and_then(|c| c.fighter.clone()));
            cx.visit::<PerksLoadout, _>(lo, |l, cx| {
                l.selection = sel;
                l.update_character_info(cx);
            });
            if i == 0 {
                if let Some(a) = a {
                    self.sels[a].perks = remembered_perks(cx, fighter.as_deref());
                }
                let f = fighter.clone();
                cx.visit::<PerksLoadout, _>(lo, |l, cx| {
                    l.character = f.clone();
                    l.set_character(cx, f.as_deref());
                });
            } else {
                show_loadout(cx, lo, fighter.as_deref(), &[]);
            }
        }
        self.apply_perk_locations(cx);
    }
}

/// (the port's own big matches) The cards: the selections of every player but a spectator; in free for all in player
/// order, else each team's together, the local player's team first (the build's 2v2 puts it on the left), then
/// the others in team order, with whether the next card is another team's.
pub(super) fn card_order(setup: &PreMatchSetup, sels: &[Sel]) -> Vec<(usize, bool)> {
    let team = |a: usize| setup.players[sels[a].player].team;
    let teams = setup.team_style != 2;
    let mine = setup.players.get(setup.me).map(|p| p.team);
    let mut shown: Vec<usize> = (0..sels.len()).filter(|&a| team(a) != SPECTATOR_TEAM).collect();
    if teams {
        shown.sort_by_key(|&a| (Some(team(a)) != mine, team(a), a));
    }
    (0..shown.len())
        .map(|i| (shown[i], teams && shown.get(i + 1).is_some_and(|&b| team(b) != team(shown[i]))))
        .collect()
}
