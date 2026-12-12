//! The queue.

#[allow(clippy::wildcard_imports)]
use super::*;

impl PreMatch {
    // ---------- the queue ----------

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
        let mut mine = self.me().clone();
        mine.player = reg.me;
        self.setup.players = reg.players.clone();
        self.setup.me = reg.me;
        self.setup.map = Some(reg.map.clone()).filter(|m| !m.is_empty());
        self.setup.level = reg.map.clone();
        let restyled = self.setup.team_style != reg.team_style;
        self.setup.team_style = reg.team_style;
        if restyled {
            self.update_header_layout(cx);
        }
        self.sels.clear();
        // the local pick stays; the others' as the queue sent them, all locked
        self.map_players_keep(cx, true, Some(mine));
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
        if self.match_found {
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
        let Some(c) = Self::roster_of(cx, &pick.character) else { return };
        self.on_character_focused(cx, Some(&c));
        if !pick.skin.is_empty() && pick.skin != self.previewed_skin {
            self.previewed_skin = pick.skin.clone();
            self.last_valid_skin = pick.skin.clone();
            let team = self.team_of(self.me());
            self.change_fighter(cx, self.preview_index(0), &c, &pick.skin, team);
        }
        // (the lock the queue holds: no OnConfirmP0, no sound, no matchmaking start)
        let at = self.setup.me;
        self.lock(cx, at, &c, &pick.skin);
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
