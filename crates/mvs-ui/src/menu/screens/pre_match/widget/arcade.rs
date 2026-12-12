//! The arcade.

#[allow(clippy::wildcard_imports)]
use super::*;

impl PreMatch {
    // ---------- the arcade ----------

    /// The solo dialog PM@71585-71996; buttonLeftClicked -> OnArcadeQuitConfirmed PM@121252: SetIsEnabled(false),
    /// BPI_KickBackToMainMenu("", true, false), BPI_PlayMusOST (the main menu's music). The run is dropped, nothing
    /// saved. (The party's dialog PM@70986-71420 is not ported: the arcade is solo.)
    pub(super) fn arcade_leave_dialog(&mut self, cx: &mut Cx<'_>) {
        let [title, body, yes, no] = LEAVE_ARCADE.map(|k| cx.view.game_text(k).to_string());
        let id = Manager::show_dialog(
            cx,
            DialogParams { title, body, button_left_label: yes, button_right_label: no, ..DialogParams::default() },
        );
        let me = cx.w;
        if let Some(d) = cx.view.dialog(id) {
            d.button_left_clicked().add(Handler { owner: me, id: H_LEAVE_ARCADE });
        }
    }

    /// "Is Arcade Rematch?" true PM@7142-7466: RefreshIndexMappings, ShowArcadeProgression PM@7189, the run's fighter
    /// focused and selected (OnCharacterFocused(ArcadeGetLockedCharacter) PM@7271, OnCharacterSelectedBase PM@7345),
    /// SetState(2) PM@7374, HideState PM@7392, the header SelfHitTestInvisible PM@7428, CanBack? false PM@7466: the
    /// fighter stays for the whole run, the skin is picked again.
    pub(super) fn arcade_rematch_entry(&mut self, cx: &mut Cx<'_>) {
        let si = Self::state_info(cx);
        cx.visit::<PMStateInfo, _>(si, |s, cx| s.show_arcade_progression(cx));
        let fighter = cx
            .view
            .session
            .arcade
            .run
            .as_ref()
            .and_then(|r| r.character.clone())
            .or_else(|| self.setup.arcade.as_ref().and_then(|r| r.character.clone()));
        let c = fighter.and_then(|f| cx.view.roster().iter().find(|r| r.fighter.as_deref() == Some(&f)).cloned());
        if let Some(c) = c {
            self.on_character_focused(cx, Some(&c));
            let ss = Self::skin_selector_w(cx);
            cx.visit::<PMSkinSelector, _>(ss, |s, cx| s.set_character(cx, Some(&c)));
            self.set_grid_interactable(cx, false);
        }
        self.show_arcade_map(cx);
        self.set_state(cx, CHOOSING_SKIN);
        cx.visit::<PMStateInfo, _>(si, |s, cx| s.hide_state(cx));
        wd(cx, si).vis = Vis::SelfHitTestInvisible;
        self.can_back = false;
    }

    /// SetupArcadeRivals PM@118900 (arcade, not a rematch): the CoOpVsAIManager's rival list made the slug of
    /// PlayerInfo_0's character's ArcadeRivalSlug PM@119084, then UpdateRivalPortrait PM@119218 and
    /// UpdateArcadeDetails PM@119307. (A party's second rival PM@119558 is not ported.)
    pub(super) fn setup_arcade_rivals(&mut self, cx: &mut Cx<'_>) {
        if self.setup.arcade.is_none() || self.arcade_rematch() {
            return;
        }
        let slug = self.me().character.as_ref().map(|c| c.slug.clone());
        let rival = slug.and_then(|s| {
            let menu = cx.view.bundle.menu.as_ref()?;
            let f = menu.fighters.values().find(|f| f.slug == s)?;
            Some(f.arcade.rival.clone()).filter(|r| !r.is_empty())
        });
        let si = Self::state_info(cx);
        cx.visit::<PMStateInfo, _>(si, |s, cx| {
            s.update_rival_portrait(cx, rival.as_deref());
            s.update_arcade_details(cx);
        });
    }

    /// State 4 in arcade: ArcadeSetLockedCharacter(PlayerInfo_0.Character) PM@43743 (`ArcadeState::lock`: the first
    /// lock draws the run's rounds) and SetupArcadeRivals PM@43311. Then (the port's own) the round's bot on the
    /// screen: the build's comes with the match the backend finds (state 11, RecreateArcadeRun PM@35470, then Handle
    /// All Players Registered); the port's is the run's plan, locked at once, and the round's map.
    pub(super) fn arcade_locked(&mut self, cx: &mut Cx<'_>) {
        let fighter = self.me().character.as_ref().and_then(|c| c.fighter.clone());
        if let Some(f) = fighter {
            let bundle = cx.view.bundle.clone();
            if let Some(menu) = bundle.menu.as_ref() {
                let skin = self.me().skin.clone();
                cx.view.session.arcade.lock(menu, &f, &skin);
            }
        }
        self.setup_arcade_rivals(cx);
        let Some(plan) = cx.view.session.arcade.run.as_ref().and_then(|r| r.plan()).cloned() else { return };
        if self.sels.iter().any(|x| self.setup.players[x.player].is_bot) {
            return;
        }
        self.setup.players.push(PreMatchPlayer {
            account_id: BOT_ID.into(),
            username: plan.bot_name.clone(),
            team: 1,
            is_bot: true,
            character: Some(plan.bot_character.clone()),
            skin: plan.bot_skin.clone(),
            cosmetics: None,
            net_cosmetics: None,
        });
        let entry =
            cx.view.roster().iter().find(|r| r.fighter.as_deref() == Some(plan.bot_character.as_str())).cloned();
        let locked = entry.is_some();
        self.sels.push(Sel {
            player: self.setup.players.len() - 1,
            widget: 1,
            character: entry,
            skin: plan.bot_skin.clone(),
            locked,
            perks_locked: false,
            perks: Vec::new(),
        });
        self.map_players_to_widgets(cx, false);
        if !plan.map.is_empty() {
            let level = cx.view.map(&plan.map).map(|m| m.data.level).unwrap_or_default();
            self.setup.map = Some(plan.map.clone());
            self.setup.level = level;
        }
        self.show_arcade_map(cx);
    }

    /// Unverified: where an arcade round's map shows is not traced (the build's state 1, which names a rematch's map,
    /// is skipped on an arcade rematch, and a first entry's map comes from the backend's match); the port names it
    /// and sends it to the level at the rematch's entry and at the first lock.
    pub(super) fn show_arcade_map(&mut self, cx: &mut Cx<'_>) {
        let Some(md) = self.setup.map.as_deref().and_then(|m| cx.view.map(m)) else { return };
        let (name, exp) = (md.data.display_name.clone(), MapTag::of(&md.data));
        let si = Self::state_info(cx);
        cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_map_name(cx, &name, exp));
        self.transition_hook(cx, &md.data.level);
    }

    pub(super) fn start_match(&mut self, cx: &mut Cx<'_>) {
        if self.kicked {
            return;
        }
        let picks: Vec<PreMatchPick> = self
            .sels
            .iter()
            .filter(|s| {
                self.setup.players[s.player].team != SPECTATOR_TEAM
                    && s.character.as_ref().is_some_and(|c| c.fighter.is_some())
            })
            .map(|s| PreMatchPick {
                account_id: self.setup.players[s.player].account_id.clone(),
                character: s.character.as_ref().and_then(|c| c.fighter.clone()).unwrap_or_default(),
                skin: s.skin.clone(),
                perks: s.perks.clone(),
            })
            .collect();
        // (the round as it is played, for the end of game)
        if self.setup.arcade.is_some() {
            cx.view.session.arcade.keep_round();
        }
        // hooks.startMatch: the screen's end with the picks, then the match's map
        let mine = self.me().character.as_ref().and_then(|c| Self::net_pick(c, &self.me().skin));
        if let Some(p) = mine {
            self.hook(cx, PreMatchCmd::StartMatch(p));
        }
        self.exit = Some(Exit::StartMatch(picks));
        Manager::unfocus_all(cx, 0);
        let level = if self.setup.level.is_empty() { "Map".to_string() } else { self.setup.level.clone() };
        Manager::transition(
            cx,
            TransitionParams {
                next_level: level,
                kind: 0,
                delay: 0.0,
                force: false,
                level_options: "Lobby".into(),
                ..TransitionParams::default()
            },
        );
    }

    /// The leader's Back to Lobby (BPI_TransitionToMainMenu PM@111338).
    pub(super) fn back_to_lobby(&mut self, cx: &mut Cx<'_>) {
        self.hook(cx, PreMatchCmd::BackToLobby);
        self.exit = Some(Exit::BackToLobby);
        Self::to_main_menu(cx);
    }
}
