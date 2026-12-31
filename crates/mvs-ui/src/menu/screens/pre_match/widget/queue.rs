//! The queue.

#[allow(clippy::wildcard_imports)]
use super::*;

impl PreMatch {
    // ---------- the queue ----------

    /// Only the final confirmation locks a pick. The backup uses the same grid and skin controls,
    /// with the original roster, and belongs only to this search.
    pub(super) fn confirm_queue_pick(&mut self, cx: &mut Cx<'_>, c: &RosterEntry, skin: &str) -> bool {
        let Some(pick) = Self::net_pick(c, skin) else { return false };
        if let Some(primary) = self.pending_primary.take() {
            if !cx.view.roster().iter().any(|r| r.fighter.as_deref() == Some(pick.character.as_str())) {
                self.kick_back_to_main_menu(cx, custom_text::FIGHTER_QUEUE_ERROR);
                return false;
            }
            if !self.display_primary(cx, &primary, true) {
                return false;
            }
            self.hook(cx, PreMatchCmd::QueueLocked { primary, backup: pick });
            return true;
        }
        if !mvs_data::is_package_key(&pick.character) {
            self.lock(cx, self.setup.me, c, skin);
            return true;
        }
        // The last pick and the current focus can both be custom. Seed a legal preview before
        // the grid takes focus, including when a mouse is active and the focus event won't fire.
        let Some(first) = cx.view.roster().iter().find(|r| r.fighter.is_some()).cloned() else {
            self.kick_back_to_main_menu(cx, custom_text::FIGHTER_QUEUE_ERROR);
            return false;
        };
        self.pending_primary = Some(pick);
        self.on_character_focused(cx, Some(&first));
        self.set_state(cx, CHOOSING_CHARACTER);
        false
    }

    /// Restore the exact fighter and skin when leaving the backup grid or coming back from the Lab.
    pub(super) fn display_primary(&mut self, cx: &mut Cx<'_>, pick: &NetPick, locked: bool) -> bool {
        let Some(c) = self.roster_of(cx, &pick.character) else {
            self.kick_back_to_main_menu(cx, custom_text::FIGHTER_QUEUE_ERROR);
            return false;
        };
        self.display_pick(cx, &c, &pick.skin);
        self.me_mut().skin.clone_from(&pick.skin);
        self.me_mut().locked = locked;
        true
    }

    /// HandleSelectionsUnlock for the local pick: the character select manager lets go of it.
    pub(super) fn unlock_mine(&mut self, cx: &mut Cx<'_>) {
        if !self.me().locked {
            return;
        }
        self.me_mut().locked = false;
        self.hook(cx, PreMatchCmd::LocalUnlocked);
    }

    /// OnPlayersReadyToMatchmake, not a rematch PM@88323 -> PM@68200: CanBack false; the party owner:
    /// MatchmakingStartTime PM@66969, SetState(11) PM@68346, StartMatchmaking PM@68410. A member (GetIAmPartyOwner
    /// false PM@68332 -> PM@66752): MatchmakingStartTime alone; its state stays 4 ("Waiting for Party Member") until
    /// the party's OnMatchmakingStarted.
    /// Deviation: a party's page runs this at its own lock (a page sees only its own: the program tells the other
    /// with the party's says) and stays in state 4 with CanBack kept, so its Back takes the pick back while the
    /// party's search has not started; the leader's state 11 comes with PartyStarted, once both picks are locked.
    pub(super) fn start_matchmaking(&mut self, cx: &mut Cx<'_>) {
        self.matchmaking_start = cx.now();
        if self.party_role().is_some() {
            return self.hook(cx, PreMatchCmd::StartMatchmaking);
        }
        self.can_back = false;
        self.set_state(cx, STARTING_MATCHMAKING);
        self.hook(cx, PreMatchCmd::StartMatchmaking);
    }

    /// (the port's own) The party leader's search starting, both picks locked (partyGo): the owner's PM@68200 path.
    pub(super) fn party_started(&mut self, cx: &mut Cx<'_>) {
        if self.state != CHARACTER_CONFIRMED || self.kicked || self.match_found {
            return;
        }
        self.can_back = false;
        self.set_state(cx, STARTING_MATCHMAKING);
    }

    /// (the port's own) The party's search stopped by the other member (partyStopped): the unasked
    /// OnMatchmakingCancel (PM@81099: state 4, the lock kept); from state 11, the same before the search has started.
    pub(super) fn party_stopped(&mut self, cx: &mut Cx<'_>) {
        if self.kicked || self.match_found {
            return;
        }
        if self.state == MATCHMAKING {
            return self.on_matchmaking_cancel(cx);
        }
        if self.state != STARTING_MATCHMAKING {
            return;
        }
        self.set_state(cx, CHARACTER_CONFIRMED);
        self.can_back = true;
    }

    /// Native OnMatchmakingStarted PM@115610: SetState(5), then PM@113705 CanBack = not MatchFound. (A party member's
    /// comes in state 4: it sets no state 11, start_matchmaking.)
    pub(super) fn on_matchmaking_started(&mut self, cx: &mut Cx<'_>) {
        let from =
            if self.party_role() == Some(PartyRole::Member) { CHARACTER_CONFIRMED } else { STARTING_MATCHMAKING };
        if self.state != from || self.kicked {
            return;
        }
        self.set_state(cx, MATCHMAKING);
        self.can_back = !self.match_found;
    }

    /// Native OnMatchmakingCancel PM@103338, in state 5 only -> PM@81502. Unverified: the queue's cancel is read as
    /// Status 3 (cancelled); a found match takes no cancel (PM@80668: the wait ends, nothing else).
    pub(super) fn on_matchmaking_cancel(&mut self, cx: &mut Cx<'_>) {
        if self.state != MATCHMAKING || self.kicked {
            return;
        }
        self.cancel_timer += 1;
        if self.match_found {
            Manager::set_waiting(cx, false, "", false, 0.0);
            self.requested_cancel = false;
            return;
        }
        // PM@80861
        self.can_back = false;
        if self.requested_cancel {
            // the player's own: BPI_PreMatchTransition("CancelMatchmaking"), HandleSelectionsUnlock PM@81070 ->
            // PM@81147 CanBack true, SetWaiting(false), SetState(1)
            self.transition_hook(cx, "CancelMatchmaking");
            self.unlock_mine(cx);
            self.can_back = true;
            Manager::set_waiting(cx, false, "", false, 0.0);
            self.requested_cancel = false;
            self.set_state(cx, CHOOSING_CHARACTER);
        } else {
            // PM@81099: not asked for: back to the confirmed state
            self.set_state(cx, CHARACTER_CONFIRMED);
            self.requested_cancel = false;
            self.can_back = true;
        }
    }

    /// CancelMatchmakingNoResponse PM@81408 -> PM@79624: the wait ends, Back works again, the state stays, and
    /// BPI_PreMatchTransition("CancelMatchmaking") PM@79858.
    pub(super) fn cancel_no_response(&mut self, cx: &mut Cx<'_>, count: u32) {
        if self.cancel_timer & 0xFF != count {
            return;
        }
        Manager::set_waiting(cx, false, "", false, 0.0);
        self.can_back = true;
        self.requested_cancel = false;
        self.transition_hook(cx, "CancelMatchmaking");
    }

    /// The host has kept the match and opened fighter select for everyone. Reopen this level on that
    /// pre-match so neither a saved lock nor the queue's wider grid carries over, even on a return from the Lab.
    pub(super) fn repick(&mut self, cx: &mut Cx<'_>) {
        if !self.queue() || self.match_found || self.kicked {
            return;
        }
        self.match_found = true;
        self.can_back = false;
        self.cancel_timer += 1;
        self.requested_cancel = false;
        Manager::set_waiting(cx, false, "", false, 0.0);
        Manager::dismiss_all_modals(cx);
        Manager::dismiss_all_dialogs(cx);
        Manager::dismiss_all_notifications(cx);
        Manager::transition(cx, TransitionParams { next_level: "PreMatch".into(), kind: 3, ..Default::default() });
    }

    /// Native Handle All Players Registered PM@113900 (OnAllPlayersRegistered): MapPlayersToWidgets(Selections, true)
    /// at once, then PM@80421: MatchFound, CanBack false, the wait and the cancel timer ended, PlayersFound,
    /// CancelMM_Ghost and UI_PM_BoostInfo Collapsed, DismissModals. players[i] is fighter slot i, me the local one's;
    /// the team style is the found match's (the multiqueue's search drew the first selected mode's until now).
    /// Not ported: the map's preload (PM@85401-85627), which the level does when it opens.
    pub(super) fn on_all_players_registered(&mut self, cx: &mut Cx<'_>, reg: &Registered) {
        if self.match_found || !self.queue() || self.kicked {
            return;
        }
        // (the return from the Lab, a find inside state 0's 1.5 s: the build's Selections already hold the local lock)
        self.restore_pick(cx);
        if self.kicked {
            return;
        }
        let mut mine = self.me().clone();
        mine.player = reg.me;
        let Some(row) = reg.players.get(reg.me) else {
            return self.kick_back_to_main_menu(cx, custom_text::FIGHTER_QUEUE_ERROR);
        };
        // The host can have chosen our backup. Use the registered skin too. Keep the primary as
        // the last chosen fighter even for a party member who skipped STARTING_MATCHMAKING.
        let mut changed = None;
        if let Some(key) = row.character.as_deref()
            && (mine.character.as_ref().and_then(|c| c.fighter.as_deref()) != Some(key) || mine.skin != row.skin)
        {
            let Some(c) = self.roster_of(cx, key) else {
                return self.kick_back_to_main_menu(cx, custom_text::FIGHTER_QUEUE_ERROR);
            };
            if let Some(primary) = mine.character.as_ref()
                && primary.fighter.as_deref().is_some_and(mvs_data::is_package_key)
                && !mvs_data::is_package_key(key)
            {
                self.used_backup = true;
                set_last_chosen(cx.prefs, primary.slug.clone());
            }
            mine.character = Some(c.clone());
            mine.skin.clone_from(&row.skin);
            changed = Some(c);
        }
        self.setup.players = reg.players.clone();
        self.setup.me = reg.me;
        self.setup.map = Some(reg.map.clone()).filter(|m| !m.is_empty());
        self.setup.level = reg.map.clone();
        self.setup.team_style = reg.team_style;
        self.sels.clear();
        // Map the new slots before updating the preview so it gets the found match's team.
        self.map_players_keep(cx, true, Some(mine));
        // Even when the mode stays the same, a queue fills previously
        // empty player slots. Show their badge columns after mapping them.
        self.update_header_layout(cx);
        if let Some(c) = changed {
            self.display_pick(cx, &c, &row.skin);
            // An editor opened while searching may still have the primary's perks. The perk
            // phase will open it with the resolved fighter's own loadout.
            if self.equipper_bound {
                let eq = self.equipper(cx);
                if shown(cx, eq) {
                    cx.visit::<PerksEquipper, _>(eq, |e, cx| e.exit(cx));
                }
            }
        }
        for s in &mut self.sels {
            s.locked = true;
        }
        self.match_found = true;
        self.can_back = false;
        Manager::set_waiting(cx, false, "", false, 0.0);
        self.cancel_timer += 1;
        self.requested_cancel = false;
        self.players_found(cx);
        self.reset_loadouts(cx, false);
        // (the reveal's cards: every player's perk pictures from Match Found)
        let all: Vec<usize> = (0..self.sels.len()).collect();
        self.hold_perk_pictures(cx, &all);
        let cancel = Self::cancel_button_w(cx);
        wd(cx, cancel).vis = Vis::Collapsed;
        set_vis(cx, "UI_PM_BoostInfo", Vis::Collapsed);
        Manager::dismiss_all_modals(cx);
    }

    /// State 0's restore path PM@5079, a queue's screen opened with its search running (the return from the Lab):
    /// the local entry with its Character and Skin (restore_pick); UI_PM_StateInfo SelfHitTestInvisible PM@6887; then
    /// AreAllPlayersRegistered PM@6925: Handle All Players Registered PM@7015, else SetState(5) PM@7048 (states 11 and
    /// StartMatchmaking skipped).
    pub(super) fn restore_selections(&mut self, cx: &mut Cx<'_>) {
        self.restore_pick(cx);
        let si = Self::state_info(cx);
        wd(cx, si).vis = Vis::SelfHitTestInvisible;
        if self.match_found || self.kicked {
            return;
        }
        let Some(reg) = cx.view.session.online.pre_match.as_ref().and_then(|p| p.registered.clone()) else {
            return self.set_state(cx, MATCHMAKING);
        };
        self.on_all_players_registered(cx, &reg);
        if let Some(perks) = reg.perks {
            self.all_players_locked_perks(cx, perks);
        }
    }

    /// The restore's local pick (PM@5709-6770), once: a screen opened on the return with the queue's lock.
    pub(super) fn restore_pick(&mut self, cx: &mut Cx<'_>) {
        let pick = self
            .setup
            .net
            .as_ref()
            .and_then(|n| n.queue.as_ref())
            .and_then(|q| q.resume.as_ref())
            .and_then(|x| x.pick.clone());
        if self.me().locked {
            return;
        }
        let Some(pick) = pick else { return };
        // Display only. The queue holds the original lock, including any backup.
        self.display_primary(cx, &pick, true);
    }

    /// BPI_TransitionToTraining PGI@488 (the click PM@115633 and OnSubmit3's PM@110788): DismissAllModals,
    /// DismissAllDialogs, DismissAllNotifications, Transition{TrainingContainer, type 0, options "Training"}. Not
    /// ported: SetDefaultTaunts(false) PGI@534, SetIsJoinable(false) PGI@1161, TryInLab = false PGI@1362, Remove Main
    /// Menu PGI@1302 (the queue's screen is not hosted in the main menu).
    pub(super) fn transition_to_training(&mut self, cx: &mut Cx<'_>) {
        Manager::dismiss_all_modals(cx);
        Manager::dismiss_all_dialogs(cx);
        Manager::dismiss_all_notifications(cx);
        Manager::transition(
            cx,
            TransitionParams {
                next_level: "TrainingContainer".into(),
                kind: 0,
                delay: 0.0,
                force: false,
                level_options: "Training".into(),
                ..TransitionParams::default()
            },
        );
    }
}
