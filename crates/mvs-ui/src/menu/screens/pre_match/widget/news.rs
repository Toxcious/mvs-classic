//! The online pre-match's news.

#[allow(clippy::wildcard_imports)]
use super::*;

impl PreMatch {
    // ---------- the online pre-match's news ----------

    /// What the program's online client tells the screen this frame (preMatchSession.live's calls).
    pub(super) fn take_online(&mut self, cx: &mut Cx<'_>) {
        if !self.server() || cx.view.session.online.events.is_empty() {
            return;
        }
        let events: Vec<PreMatchEvent> = cx
            .view
            .session
            .online
            .events
            .iter()
            .filter_map(|e| if let OnlineEvent::PreMatch(p) = e { Some(p.clone()) } else { None })
            .collect();
        for e in events {
            match e {
                PreMatchEvent::Previewed { account, pick } => self.player_previewed(cx, &account, &pick),
                PreMatchEvent::Cosmetics { account, cosmetics } => self.player_cosmetics(cx, &account, cosmetics),
                PreMatchEvent::Locked { account, pick } => self.online_player_locked(cx, &account, &pick),
                PreMatchEvent::PlayersReady { picks, map } => self.online_players_ready(cx, &picks, &map),
                PreMatchEvent::ReadyPerks { account } => self.player_ready_perks(cx, &account),
                PreMatchEvent::PerksPreviewed { account, perks } => self.ally_perks_previewed(cx, &account, &perks),
                PreMatchEvent::AllLockedPerks { perks } => self.all_players_locked_perks(cx, perks),
                PreMatchEvent::Kick(note) => self.kick_back_to_main_menu(cx, &kick_text(&note)),
                PreMatchEvent::MatchmakingStarted => self.on_matchmaking_started(cx),
                PreMatchEvent::MatchmakingCancel => self.on_matchmaking_cancel(cx),
                PreMatchEvent::Repick => self.repick(cx),
                PreMatchEvent::AllRegistered(reg) => {
                    self.on_all_players_registered(cx, &reg);
                    if let Some(perks) = reg.perks {
                        self.all_players_locked_perks(cx, perks);
                    }
                }
                PreMatchEvent::PartyStarted => self.party_started(cx),
                PreMatchEvent::PartyStopped => self.party_stopped(cx),
            }
        }
    }

    pub(super) fn sel_of_account(&self, account: &str) -> Option<usize> {
        self.sels.iter().position(|s| self.setup.players[s.player].account_id == account)
    }

    /// Native OnPlayerLockedCharacter PM@102623 for another account (the online side's entry): see player_locked.
    pub(super) fn online_player_locked(&mut self, cx: &mut Cx<'_>, account: &str, pick: &NetPick) {
        let Some(at) = self.sel_of_account(account) else { return };
        let Some(c) = self.roster_of(cx, &pick.character) else { return };
        if self.is_me(at) {
            return;
        }
        self.sels[at].character = Some(c);
        self.sels[at].skin = pick.skin.clone();
        self.player_locked(cx, at);
    }

    /// Native OnPlayerPreviewedCharacter PM@102033 / OnPlayerPreviewedSkin PM@102246 for another account (online,
    /// pm.preview): on the rematch path a team-mate's alone, on its plate and its preview (slot 2) until its lock.
    pub(super) fn player_previewed(&mut self, cx: &mut Cx<'_>, account: &str, pick: &NetPick) {
        let Some(at) = self.sel_of_account(account) else { return };
        let Some(c) = self.roster_of(cx, &pick.character) else { return };
        if self.is_me(at) || self.sels[at].widget != 2 || self.sels[at].locked || self.all_characters_chosen {
            return;
        }
        let pi = Self::player_info_w(cx, 2);
        cx.visit::<PMPlayerInfo, _>(pi, |p, cx| p.set_character(cx, Some(&c)));
        let team = self.team_of(&self.sels[at]);
        self.change_fighter(cx, 2, &c, &pick.skin, team);
        self.update_confirm_button_state(cx);
    }

    /// Online: every slot locked (pm.all, OnPlayersReadyToMatchmake PM@103042 with the server's Selections), picks by
    /// fighter slot, and the map. The server's picks stand over the page's (a lock the server took at its deadline,
    /// or one of its own that came late); a local player it locked goes to state 10 as HandleTimerExpired's
    /// SetState(10).
    /// Deviation: the map shows here (the build knows it from the rematch start, RematchMapPath; the server tells it
    /// with the reveal).
    pub(super) fn online_players_ready(&mut self, cx: &mut Cx<'_>, picks: &[NetPick], map: &str) {
        if !self.online_rematch() || self.all_characters_chosen || self.kicked {
            return;
        }
        if !map.is_empty() {
            self.setup.map = Some(map.to_string());
            self.setup.level = map.to_string();
            if let Some(md) = cx.view.map(map) {
                let (name, exp, level) = (md.data.display_name.clone(), MapTag::of(&md.data), md.data.level.clone());
                let si = Self::state_info(cx);
                cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_map_name(cx, &name, exp));
                self.transition_hook(cx, &level);
            }
        }
        for at in 0..self.sels.len() {
            let Some(p) = picks.get(at) else { continue };
            let Some(c) = self.roster_of(cx, &p.character) else { continue };
            if self.team_of(&self.sels[at]) == SPECTATOR_TEAM {
                continue;
            }
            if !self.is_me(at) {
                let s = &mut self.sels[at];
                s.character = Some(c);
                s.skin = p.skin.clone();
                s.locked = true;
                continue;
            }
            let was = self.sels[at].locked;
            let same =
                self.sels[at].character.as_ref().map(|x| &x.slug) == Some(&c.slug) && self.sels[at].skin == p.skin;
            if !was || !same {
                let s = &mut self.sels[at];
                s.character = Some(c.clone());
                s.skin = p.skin.clone();
                s.locked = true;
                self.previewed = Some(c.clone());
                self.previewed_skin = p.skin.clone();
                let pi = Self::player_info_w(cx, 0);
                cx.visit::<PMPlayerInfo, _>(pi, |pl, cx| pl.set_character(cx, Some(&c)));
                let team = self.team_of(&self.sels[at]);
                self.change_fighter(cx, self.preview_index(0), &c, &p.skin, team);
            }
            if !was && self.state < CHARACTER_CONFIRMED {
                self.set_state(cx, IDLE);
            }
        }
        self.on_players_ready_to_matchmake(cx);
    }

    /// Online: a player's banner, badges and icon as the server handed them on (pm.locked, pm.all): kept on its
    /// MapPlayersToWidgets data (PreMatchPlayer.net_cosmetics).
    pub(super) fn player_cosmetics(
        &mut self,
        cx: &mut Cx<'_>,
        account: &str,
        cosmetics: mvs_protocol::online::PlayerCosmetics,
    ) {
        let Some(at) = self.sel_of_account(account) else { return };
        let player = self.sels[at].player;
        self.setup.players[player].net_cosmetics = Some(cosmetics);
        // (the port's) a player's badges arrive with its cosmetics, after MapPlayersToWidgets: its plate takes them then
        let w = self.sels[at].widget;
        if (0..=3).contains(&w) {
            let badges = self.badges_of(cx, at);
            let pi = Self::player_info_w(cx, w as usize);
            cx.visit::<PMPlayerInfo, _>(pi, |p, cx| p.set_stat_badge_info(cx, &badges));
        }
        // hooks.cosmetics: the level reads the banners again
        if self.found_once {
            self.send_banners(cx);
        }
    }

    /// Online pm.ready: a human's perks are in (OnPlayerLockedPerks PM@53598, the "Ready" status); the perks come with
    /// match.start.
    pub(super) fn player_ready_perks(&mut self, cx: &mut Cx<'_>, account: &str) {
        let Some(at) = self.sel_of_account(account) else { return };
        if !self.online_rematch() || self.is_me(at) || self.kicked {
            return;
        }
        self.player_locked_perks(cx, at);
    }

    /// Online pm.perkPreview (the port's own message): the ally's perks while it picks reach the ally preview
    /// (native OnPreviewPerksToAlly on UI_Perks_LoadoutAllyPreview): its AllyPerksPreviewedEvent -> Refresh Loadout
    /// Stacks PM@117153 first, then the preview's slots (UI_Perks_Loadout @9206). Kept as the ally's selection's
    /// Perks too, which its lock shows until match.start brings the perks it locked.
    pub(super) fn ally_perks_previewed(&mut self, cx: &mut Cx<'_>, account: &str, perks: &[String]) {
        let Some(at) = self.sel_of_account(account) else { return };
        if self.kicked || self.is_me(at) || self.ally() != Some(at) || self.sels[at].perks_locked {
            return;
        }
        let slots: Vec<String> = perks.iter().take(4).cloned().collect();
        self.sels[at].perks = slots.iter().map(|x| Some(x.clone()).filter(|x| !x.is_empty())).collect();
        self.hold_perk_pictures(cx, &[at]);
        let lo = self.loadout(cx, 4);
        self.refresh_loadout_stacks(cx);
        cx.visit::<PerksLoadout, _>(lo, |l, cx| l.preview_perks_to_ally(cx, &slots));
    }

    /// The manager's "every player locked": the server's word (match.start) where it rules.
    pub(super) fn check_all_perks(&mut self, cx: &mut Cx<'_>) {
        if self.server() && self.start_perks.is_none() {
            return;
        }
        if self.sels.iter().all(|x| self.setup.players[x.player].team == SPECTATOR_TEAM || x.perks_locked) {
            self.on_all_players_locked_perks(cx);
        }
    }

    /// The queue's match.start, standing for the native locks and OnAllPlayersLockedPerks (the server starts when
    /// every human's perks are in, or at PREMATCH_MS): each player's four slots by fighter slot, '' an empty one (a
    /// bot's as the server made it). A start that comes before state 6 (the face-off, a page behind a hidden tab) is
    /// held until state 6's entry; the page then runs through 7 and 8.
    pub(super) fn all_players_locked_perks(&mut self, cx: &mut Cx<'_>, perks: Vec<Vec<String>>) {
        if !self.server() || self.kicked || self.start_perks.is_some() {
            return;
        }
        self.start_perks = Some(perks);
        if (CHOOSING_PERKS..=REVEALING_PERKS).contains(&self.state) {
            self.apply_start_perks(cx);
        }
    }

    pub(super) fn apply_start_perks(&mut self, cx: &mut Cx<'_>) {
        let Some(perks) = self.start_perks.clone() else { return };
        if self.kicked {
            return;
        }
        let slots = |i: usize| -> Vec<Option<String>> {
            perks
                .get(i)
                .map(|p| p.iter().take(4).map(|x| Some(x.clone()).filter(|x| !x.is_empty())).collect())
                .unwrap_or_default()
        };
        for i in 0..self.sels.len() {
            if self.is_me(i) {
                continue;
            }
            // (online a human's status came with pm.ready, its perks come here)
            if self.sels[i].perks_locked && !self.online_rematch() {
                continue;
            }
            self.sels[i].perks = slots(i);
            if self.sels[i].perks_locked && self.ally() == Some(i) {
                let lo = self.loadout(cx, 4);
                self.fill_loadout(cx, lo, i, true);
            }
            self.player_locked_perks(cx, i);
        }
        self.check_all_perks(cx);
        let mine = slots(self.setup.me);
        // A local lock can cross match.start. The server may have taken an earlier preview at the deadline.
        if self.me().perks_locked {
            if self.me().perks != mine {
                self.set_local_loadout(cx, mine);
                self.refresh_loadout_stacks(cx);
            }
            return;
        }
        if self.state != CHOOSING_PERKS {
            return;
        }
        // Ready saves the page's choices for next time. This match uses the server's slots.
        if self.equipper_bound {
            let eq = self.equipper(cx);
            if cx.view.visible_in_hierarchy(eq) {
                cx.visit::<PerksEquipper, _>(eq, |e, cx| e.ready(cx, true));
            }
        }
        self.lock_mine(cx, mine);
    }
}
