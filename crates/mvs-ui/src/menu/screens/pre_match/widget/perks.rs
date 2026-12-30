//! The perks (states 6-8).

#[allow(clippy::wildcard_imports)]
use super::*;

impl PreMatch {
    // ---------- the perks (states 6-8) ----------

    /// The loadout's info line from the selection (the selector's character, skin and level). Deviation: the build
    /// shows the server's mastery level; the port shows 49 for a human and its own BOT tag for a bot.
    pub(super) fn selection_of(&self, cx: &Cx<'_>, a: usize) -> Option<LoadoutSelection> {
        let s = &self.sels[a];
        let c = s.character.as_ref()?;
        let skins =
            c.fighter.as_deref().and_then(|f| cx.view.fighters().get(f)).map(|f| f.skins.as_slice()).unwrap_or(&[]);
        let skin = if s.skin.is_empty() { None } else { skins.iter().find(|k| same_skin_name(&k.name, &s.skin)) }
            .or_else(|| skins.iter().find(|k| k.is_default));
        Some(LoadoutSelection {
            name: c.display_name.clone(),
            skin: skin.map(|k| k.display_name.clone()).unwrap_or_default(),
            level: if self.setup.players[s.player].is_bot { None } else { Some(49) },
        })
    }

    /// A player's card: the selection's info and the perks previewed or locked (none yet: empty slots).
    pub(super) fn fill_loadout(&self, cx: &mut Cx<'_>, lo: WidgetId, a: usize, perks: bool) {
        let sel = self.selection_of(cx, a);
        cx.visit::<PerksLoadout, _>(lo, |l, _| l.selection = sel);
        let s = &self.sels[a];
        let fighter = s.character.as_ref().and_then(|c| c.fighter.clone());
        let list = if perks { s.perks.clone() } else { Vec::new() };
        show_loadout(cx, lo, fighter.as_deref(), &list);
    }

    /// ShowPerksNow PM@93369 -> PM@64955: "Select Perks", 40 s; the header's fade in over 0.5 s (a Delay(0) loop,
    /// PM@65284 -> PM@1925); then PM@2489: the page: Toggle Perks Equipper(true) when the equipper is not up PM@3139
    /// / PM@4045; a 2v2: the ally preview shown and entered, ApplyPerkLocations. (UpdatePlayerWidgetStatus and the
    /// plates' SetWaiting draw nothing in the build's tree; the ally mode's info and re-equip are ally sharing: off.)
    pub(super) fn show_perks_now(&mut self, cx: &mut Cx<'_>) {
        let si = Self::state_info(cx);
        let t = cx.view.game_text(TEXT_SELECT_PERKS).to_string();
        cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_info(cx, &t, PERK_TIME_S, false, 10.0, false, ""));
        let hc = cx.view.tree().find_in(si, "StateInfoHeaderContainer");
        wd(cx, hc).opacity = 0.0;
        self.header_fade_start = cx.now();
    }

    pub(super) fn after_header_fade(&mut self, cx: &mut Cx<'_>) {
        if self.state != CHOOSING_PERKS || self.kicked {
            return;
        }
        // The editor can still be open if the server confirmed our fighter at the deadline.
        if self.cards.is_some() {
            set_vis(cx, "perksBGDimmer", Vis::Collapsed);
            self.card_phase(cx, true);
        }
        let eq = self.equipper(cx);
        if !cx.view.visible_in_hierarchy(eq) {
            let fighter = self.me().character.as_ref().and_then(|c| c.fighter.clone());
            cx.visit::<PerksEquipper, _>(eq, |e, cx| e.set_character(cx, fighter.as_deref()));
            let at = self.setup.me;
            self.hold_perk_pictures(cx, &[at]);
            self.toggle_perks_equipper(cx, true);
        }
        // (a 2v2 side of one: no ally preview, `Layout`)
        if self.ally().is_some() {
            let lo = self.loadout(cx, 4);
            wd(cx, lo).vis = Vis::SelfHitTestInvisible;
            cx.visit::<PerksLoadout, _>(lo, |l, cx| l.enter(cx));
            self.apply_perk_locations(cx);
            // PM@3532 -> PM@3840: Delay(0.5) -> Refresh Loadout Stacks PM@3895
            let me = cx.w;
            cx.view.delay(0.5, Handler { owner: me, id: D_REFRESH_STACKS });
            return;
        }
        self.apply_perk_locations(cx);
    }

    /// Refresh Loadout Stacks PM@117595 (2v2 alone): the local loadout (the perk page's, GetEquippedPerks(true)) is
    /// the ally preview's and P2's Ally Equipped Perks, the ally preview's those of P0 and the perk page, and the
    /// two opponents' P1 and P3 each other's. (A 2v2 side of one, `Layout`: that side's half is left out, its player
    /// has no team-mate's loadout to stack.)
    pub(super) fn refresh_loadout_stacks(&mut self, cx: &mut Cx<'_>) {
        if self.setup.team_style != 1 {
            return;
        }
        let layout = self.layout();
        let ids = |l: &mut PerksLoadout, _: &mut Cx<'_>| -> Vec<String> {
            l.equipped_perks(true).into_iter().flatten().map(|p| p.id).collect()
        };
        let eq = find(cx, "UI_Perks_Equipper_P0");
        let ally_lo = find(cx, ALLY_PREVIEW);
        let [p0, p1, p2, p3] = LOADOUTS.map(|n| find(cx, n));
        let set = |cx: &mut Cx<'_>, w: WidgetId, list: &[String]| {
            cx.visit::<PerksLoadout, _>(w, |l, cx| l.set_ally_equipped(cx, list));
        };
        if !layout.lone_own() {
            // PM@117659-117774
            // After match.start the local card holds the accepted slots. The page can have a later edit.
            let own_lo = if self.start_perks.is_some() && matches!(self.state, PERKS_CONFIRMED | REVEALING_PERKS) {
                p0
            } else {
                cx.view.tree().find_in(eq, "UI_Perks_Loadout")
            };
            let own = cx.visit::<PerksLoadout, _>(own_lo, ids).unwrap_or_default();
            set(cx, ally_lo, &own);
            set(cx, p2, &own);
            // PM@117404-117545
            let ally = cx.visit::<PerksLoadout, _>(ally_lo, ids).unwrap_or_default();
            set(cx, p0, &ally);
            cx.visit::<PerksEquipper, _>(eq, |e, cx| e.set_ally_equipped(cx, &ally));
        }
        if layout.lone_enemy() {
            return;
        }
        // PM@117217-117358
        let one = cx.visit::<PerksLoadout, _>(p1, ids).unwrap_or_default();
        set(cx, p3, &one);
        let three = cx.visit::<PerksLoadout, _>(p3, ids).unwrap_or_default();
        set(cx, p1, &three);
    }

    /// HandlePerkSelected / HandlePerksSelected PM@116010-117183 (the page's entry, a pick, a clear): the build's
    /// native tells the local player's allies the perks being chosen (their ally preview's OnPreviewPerksToAlly).
    /// Online the page's four slots ('' an empty one) go to the server as pm.perkPreview (the port's own message),
    /// which passes them on to the team-mates alone; in the perk phase only, before the local lock. Offline the
    /// team-mates are bots, whose perks fill the ally preview at their lock (player_locked_perks).
    /// Unverified: what the native does between HandlePerkSelected and the ally's OnPreviewPerksToAlly (whether it
    /// waits on PerkManager.IsAllySharingUnlocked, debounces, or also runs before the perk phase) is not read: every
    /// call here sends the page's slots at once, in the perk phase alone.
    pub(super) fn handle_perks_selected(&mut self, cx: &mut Cx<'_>) {
        if !self.server() || self.kicked || self.state != CHOOSING_PERKS || self.me().perks_locked {
            return;
        }
        let eq = find(cx, "UI_Perks_Equipper_P0");
        let lo = cx.view.tree().find_in(eq, "UI_Perks_Loadout");
        let slots = cx
            .visit::<PerksLoadout, _>(lo, |l, _| {
                l.perks().iter().map(|p| p.as_ref().map(|p| p.id.clone()).unwrap_or_default()).collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.hook(cx, PreMatchCmd::PerksPreviewed(slots));
    }

    /// Toggle Perks Equipper(Visible) PM@120218: [perksBGDimmer, the equipper] Visible / Collapsed, and Enter(-1).
    pub(super) fn toggle_perks_equipper(&mut self, cx: &mut Cx<'_>, show: bool) {
        let eq = self.equipper(cx);
        let v = if show { Vis::Visible } else { Vis::Collapsed };
        // The large lineup already dims the scene. The editor's dimmer would cover the other players.
        set_vis(cx, "perksBGDimmer", if self.cards.is_some() { Vis::Collapsed } else { v });
        wd(cx, eq).vis = v;
        if show {
            cx.visit::<PerksEquipper, _>(eq, |e, cx| e.enter(cx, -1));
        }
    }

    /// The pictures of the perk page and the cards of these players (pictures held for the screen's life).
    pub(super) fn hold_perk_pictures(&mut self, cx: &mut Cx<'_>, sels: &[usize]) {
        let mut names: Vec<String> = Vec::new();
        for &a in sels {
            let f = self.sels[a].character.as_ref().and_then(|c| c.fighter.clone());
            for n in perk_pictures(cx.view, f.as_deref()) {
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
        let owner =
            format!("prematch-perks-{}", sels.iter().map(|&a| self.sels[a].widget.to_string()).collect::<String>());
        cx.view.hold_pictures(&owner, names.iter().map(String::as_str));
        if !self.held.contains(&owner) {
            self.held.push(owner);
        }
    }

    /// OnPerksButton(0) PM@97308 (EditPerksP0 in states 2-5): not while the page is busy or up; Confirm, the perks
    /// button, the skin strip, the move list and cosmetics Collapsed, the page Visible and Enter(-1).
    pub(super) fn on_perks_button(&mut self, cx: &mut Cx<'_>) {
        let eq = self.equipper(cx);
        let busy = cx.visit::<PerksEquipper, _>(eq, |e, cx| e.is_busy(cx)).unwrap_or(false);
        if busy || shown(cx, eq) {
            return;
        }
        set_vis_all(
            cx,
            &["UI_PM_ConfirmP0", "EditPerksP0", "UI_PM_SkinSelectorP0", "ShowMoveListP0", "UI_PM_Cosmetics"],
            Vis::Collapsed,
        );
        // (the port's: the equipper's character is the previewed one, as the build's selector gives it)
        let fighter = self.previewed.as_ref().and_then(|p| p.fighter.clone());
        cx.visit::<PerksEquipper, _>(eq, |e, cx| e.set_character(cx, fighter.as_deref()));
        let at = self.setup.me;
        self.hold_perk_pictures(cx, &[at]);
        wd(cx, eq).vis = Vis::Visible;
        cx.visit::<PerksEquipper, _>(eq, |e, cx| e.enter(cx, -1));
    }

    /// OnPerksLocked(PresetIndex) PM@65992 (the equipper's PerksSavedEvent): state 2 PM@66453: Confirm, the perks
    /// button, the skin strip, the move list and cosmetics Visible again; 3-5 PM@66218: the perks button and the move
    /// list; (both then the button's focus after 0.2 s PM@66398); state 6 PM@31282: the local OnPlayerLockedPerks,
    /// the local plate's diamond PM@31516, the players' focus dropped PM@31672, then SetState(7).
    pub(super) fn on_perks_locked(&mut self, cx: &mut Cx<'_>, ids: Vec<Option<String>>) {
        let s = self.state;
        if s == CHOOSING_SKIN {
            set_vis_all(
                cx,
                &["UI_PM_ConfirmP0", "EditPerksP0", "UI_PM_SkinSelectorP0", "ShowMoveListP0", "UI_PM_Cosmetics"],
                Vis::Visible,
            );
        } else if (CONFIRMING_CHARACTER..=MATCHMAKING).contains(&s) {
            set_vis_all(cx, &["EditPerksP0", "ShowMoveListP0"], Vis::Visible);
        } else if s == CHOOSING_PERKS {
            if self.start_perks.is_some() {
                // apply_start_perks supplies the local lock once the server has started the match.
                return;
            }
            // HandlePerksLocked (the server's): the four slots, '' an empty one
            self.hook(cx, PreMatchCmd::PerksLocked(ids.iter().map(|x| x.clone().unwrap_or_default()).collect()));
            self.lock_mine(cx, ids);
            return;
        } else {
            return;
        }
        let me = cx.w;
        cx.view.delay(0.2, Handler { owner: me, id: D_PERKS_FOCUS });
    }

    pub(super) fn set_local_loadout(&mut self, cx: &mut Cx<'_>, ids: Vec<Option<String>>) {
        let at = self.setup.me;
        self.sels[at].perks = ids;
        let lo = self.loadout(cx, 0);
        self.fill_loadout(cx, lo, at, true);
        if self.state == PERKS_CONFIRMED
            && let Some(row) = &self.cards
        {
            // A server deadline can accept an earlier preview than our last edit.
            row.loadout(cx, at, &self.sels[at].perks);
        }
    }

    pub(super) fn lock_mine(&mut self, cx: &mut Cx<'_>, ids: Vec<Option<String>>) {
        let p0 = Self::player_info_w(cx, 0);
        cx.visit::<PMPlayerInfo, _>(p0, |p, cx| p.force_show_diamond(cx));
        for p in 0..=3 {
            Manager::unfocus_all(cx, p);
        }
        self.set_local_loadout(cx, ids);
        self.set_state(cx, PERKS_CONFIRMED);
        self.player_locked_perks(cx, self.setup.me);
    }

    /// The bots' perks (a local game): CoopVsAIManager OnPlayersReadyForMatchmaking CO@6475 -> PerkSelectDelay 5.0 s
    /// -> ReadyBots CO@2827, here from OnPlayersReadyToMatchmake (every character locked). Unverified: ReadyBots' lock
    /// reaching OnPlayerLockedPerks is native (not traced). The perks are a custom lobby bot's (lobby_bot_perks), the
    /// list the match takes too (menu/lobby). Deviation: the build's custom-lobby bots lock 9.0 s after
    /// OnAllMatchPlayersRegistered, not 5.0 s.
    pub(super) fn bot_perk_selects(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        for (i, s) in self.sels.iter().enumerate() {
            let p = &self.setup.players[s.player];
            if !p.is_bot || p.team == SPECTATOR_TEAM || s.character.as_ref().and_then(|c| c.fighter.as_ref()).is_none()
            {
                continue;
            }
            cx.view.delay(BOT_PERKS_S, Handler { owner: me, id: D_BOT_PERKS + i as u32 });
        }
    }

    /// Native OnPlayerLockedPerks(AccountID) PM@53598 -> PM@52777: the player's plate SetStatus (no text drawn: the
    /// build's tree), its loadout's ready check PM@53263; then the manager's "every player locked" ->
    /// OnAllPlayersLockedPerks. Deviation: the ally preview is filled here from the ally's selection (a bot's lock
    /// offline; online the last pm.perkPreview, until match.start), where the build leaves it to the native
    /// OnPreviewPerksToAlly alone.
    pub(super) fn player_locked_perks(&mut self, cx: &mut Cx<'_>, a: usize) {
        if self.sels[a].perks_locked {
            return;
        }
        self.sels[a].perks_locked = true;
        let w = self.sels[a].widget;
        if (0..=3).contains(&w) && !self.big() {
            let lo = self.loadout(cx, w as usize);
            cx.visit::<PerksLoadout, _>(lo, |l, cx| l.set_status(cx, true, false));
        }
        if let Some(row) = &self.cards {
            row.ready(cx, a, true);
            if self.state == PERKS_CONFIRMED {
                let n = self.sels.iter().filter(|s| s.perks_locked && self.team_of(s) != SPECTATOR_TEAM).count();
                row.waiting(cx, n);
            }
        }
        if self.ally() == Some(a) {
            let lo = self.loadout(cx, 4);
            self.fill_loadout(cx, lo, a, true);
            // Deviation: stands for the ally preview's AllyPerksPreviewedEvent -> Refresh Loadout Stacks PM@117153
            // (the preview is filled from the ally's selection here, not by OnPreviewPerksToAlly).
            self.refresh_loadout_stacks(cx);
        }
        self.check_all_perks(cx);
    }

    /// OnAllPlayersLockedPerks PM@103318 -> PM@78118: AllPerksSelectedNotificationReceived, CanBack false,
    /// Delay(2.0, an arcade rematch's 0.2) -> SetState(8) (from state 7 alone).
    pub(super) fn on_all_players_locked_perks(&mut self, cx: &mut Cx<'_>) {
        if self.all_perks_selected {
            return;
        }
        self.all_perks_selected = true;
        self.can_back = false;
        let me = cx.w;
        let wait = if self.arcade_rematch() { ARCADE_REMATCH_PERKS_LOCKED_WAIT_S } else { PERKS_LOCKED_WAIT_S };
        cx.view.delay(wait, Handler { owner: me, id: D_ALL_PERKS });
    }

    /// OnTimeExpired's state 6 / 7 PM@58233: Delay(15.0) -> PM@18098: still not every perk in:
    /// BPI_KickBackToMainMenu("A player has disconnected.", true, false) PM@18238. (A Delay node that is running
    /// takes no second start.)
    pub(super) fn perk_backstop(&mut self, cx: &mut Cx<'_>) {
        if self.backstop_pending {
            return;
        }
        self.backstop_pending = true;
        let me = cx.w;
        cx.view.delay(PERK_BACKSTOP_S, Handler { owner: me, id: D_BACKSTOP });
    }

    /// BPI_KickBackToMainMenu PM@74020 and the 15 s waits' error (the main menu with a notification of the text).
    pub(super) fn kick_back_to_main_menu(&mut self, cx: &mut Cx<'_>, text: &str) {
        self.cancel_timer += 1;
        Manager::set_waiting(cx, false, "", false, 0.0);
        Manager::dismiss_all_modals(cx);
        if self.kicked {
            return;
        }
        self.kicked = true;
        self.hook(cx, PreMatchCmd::Kick);
        self.exit = Some(Exit::Kick(text.to_string()));
        Manager::unfocus_all(cx, 0);
        Self::to_main_menu(cx);
    }

    /// BPI_KickBackToMainMenu's travel PGI@83617-83839 (as Back to Lobby's).
    pub(super) fn to_main_menu(cx: &mut Cx<'_>) {
        Manager::transition(
            cx,
            TransitionParams {
                next_level: "New_MainMenu".into(),
                kind: 0,
                delay: 0.0,
                force: true,
                level_options: "Lobby".into(),
                ..TransitionParams::default()
            },
        );
    }

    /// State 9 PM@36345 -> PM@28541 (a DoOnce) -> PM@7791.
    pub(super) fn ready(&mut self, cx: &mut Cx<'_>) {
        if self.ready_once {
            return;
        }
        self.ready_once = true;
        let si = Self::state_info(cx);
        let t = cx.view.game_text(TEXT_MATCH_STARTING).to_string();
        cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_info(cx, &t, 0.0, false, 10.0, true, ""));
        if let Some(row) = &self.cards {
            row.title(cx, &t);
        }
        cx.post("ui_menu_title_ready");
        self.calls.push(PreMatchCall::Announcer(AnnouncerLine::Outro));
        let me = cx.w;
        cx.view.delay(1.0, Handler { owner: me, id: D_READY_1 });
    }

    pub(super) fn ready_after_one_second(&mut self, cx: &mut Cx<'_>) {
        let ml = Self::mode_label_w(cx);
        cx.visit::<PMModeLabel, _>(ml, |m, cx| m.exit(cx));
        Manager::dismiss_all_modals(cx);
        // Save Chosen Characters PM@113061
        if !self.used_backup
            && let Some(slug) = self.me().character.as_ref().map(|c| c.slug.clone())
        {
            set_last_chosen(cx.prefs, slug);
        }
        // the loadouts' Exit (a card never used has nothing to fly out)
        for lo in self.built_loadouts(cx) {
            cx.visit::<PerksLoadout, _>(lo, |l, cx| l.exit(cx));
        }
        let me = cx.w;
        // Deviation (the port's own big matches): the build's FadeOut takes the whole page off the line-up of four;
        // a big match has no line-up, so its cards stay over the map while the rest of the page fades
        // (`CardRow::reveal`), and the level plays the clash with the map's parts alone (`SeqCmd::MapReveal`).
        let big = self.cards.is_some();
        if let Some(r) = &mut self.cards {
            r.begin_reveal(cx);
            self.reveal_start = cx.now();
        } else {
            cx.view.play(me, "FadeOut", false, 1.0);
        }
        // PM@8496: PM_NewSlants plays Seq_Clash (free for all: Seq_Clash_FFA_New), 3.0667 s. No scene: the sounds of
        // its master audio track at their section starts.
        if self.level && big {
            cx.scene(SceneCmd::Sequence(SeqCmd::MapReveal));
        } else if self.level {
            self.transition_hook(cx, "MatchReady");
        } else {
            cx.post("ui_prematch_clash_leadin");
            cx.view.delay(1.0833, Handler { owner: me, id: D_CLASH_IMPACT });
            cx.view.delay(2.0, Handler { owner: me, id: D_CLASH_FLASH });
        }
        // PM@8545 -> BPI_CleanUpAndStartMatch PM@8700
        cx.view.delay(3.0, Handler { owner: me, id: D_START });
    }
}
