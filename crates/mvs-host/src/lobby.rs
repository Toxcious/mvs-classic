//! The custom lobby's rules and a player's own messages (hello, ping, profile.icon and the lobby.*
//! handlers). The messages are named after the native calls of the build's lobby: "lobby.<call>". Every change goes
//! to all members as "lobby.state" { id, ev, data }: the whole lobby and the event it stands for.

use mvs_protocol::agreement::{MAX_STAGES, package_map};
use mvs_protocol::fighters::{MAX_DISABLED_MODS, ModKey, ModKind, admission, mods_admission};
use mvs_protocol::lobby_rules::{
    BLOCKER_NOT_READY, BOT_DIFFICULTY_EXPERT, BOT_DIFFICULTY_MIN, DodgeOptions, LobbyPlayer, LobbyRules, LobbyStyle,
    MatchShape, MutatorSet, OptionKey, OptionValue, RotationStop, WheelOptions, bot_name,
};
use mvs_protocol::messages::{ClientMessage, HostWhy, LobbyErrorWhy, LobbyRefusedWhy, RefusedWhy, ServerMessage};
use mvs_protocol::names::clean_name;
use mvs_protocol::online::{PmKind, QueuePlayer, SEED_MAX, app_of, compat_note, compat_of};
use mvs_protocol::queue_rules::pick_bots;
use mvs_protocol::roster::CHARACTERS;
use mvs_protocol::setup::{MatchPlayerWire, MatchRulesWire, MatchSetupWire, SpectatorWire};
use mvs_protocol::version::PROTOCOL;
use mvs_protocol::weather::Weather;
use serde_json::{Map, Value};

use crate::HostEvent;
use crate::core::{Core, Due, INVITED_MAX, Lobby, PmId, PmPhase, RENAME_MS, asset_name, int, map_name, text};
use crate::link::ConnKey;
use crate::roster::Offer;

/// A setting's value as a member sends it: the key's value when the row takes it (optionValue).
fn option_value(key: Option<&Value>, value: Option<&Value>) -> Option<(OptionKey, OptionValue)> {
    let key = OptionKey::of_wire_name(key?.as_str()?)?;
    match key {
        OptionKey::Mutators => {
            // (a set of listed mutators' bits)
            let bits = u32::try_from(value?.as_u64()?).ok()?;
            MutatorSet::of(bits).map(|m| (key, OptionValue::Set(m)))
        }
        OptionKey::Wheel => {
            let o: WheelOptions = serde_json::from_value(value?.clone()).ok()?;
            Some((key, OptionValue::Wheel(o)))
        }
        OptionKey::Physics => Some((key, OptionValue::Physics(serde_json::from_value(value?.clone()).ok()?))),
        OptionKey::Dodge => {
            let o: DodgeOptions = serde_json::from_value(value?.clone()).ok()?;
            Some((key, OptionValue::Dodge(o)))
        }
        // (a count the rules hold to `TEAM_COUNTS`)
        OptionKey::Teams => u8::try_from(value?.as_u64()?).ok().map(|n| (key, OptionValue::Count(n))),
        _ => value?.as_bool().map(|b| (key, OptionValue::Bool(b))),
    }
}

/// A number in base 36, as JavaScript's toString(36).
pub(crate) fn base36(mut n: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[usize::try_from(n % 36).expect("below 36")]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).expect("ascii digits")
}

/// The UTF-16 length of a string (JavaScript's .length).
pub(crate) fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// A bot's difficulty of a lobby.addBot / lobby.updateSettingsForBot: Very Easy (2) to the port's own Expert (6),
/// Medium (4) when it has none.
fn bot_difficulty(m: &Map<String, Value>) -> i32 {
    i32::try_from(int(m.get("difficulty"), BOT_DIFFICULTY_MIN.into(), BOT_DIFFICULTY_EXPERT.into(), 4))
        .expect("clamped")
}

/// The lobby's match set-up on the wire (LobbyRules.matchSetup's MatchSetupWire); `spectators` the ids of the
/// lobby's spectators who watch it, in their order.
fn setup_wire(r: &LobbyRules, spectators: &[String]) -> (MatchSetupWire, Vec<String>, Vec<String>) {
    let m = r.match_setup();
    let s = m.setup;
    let players = s
        .players
        .iter()
        .enumerate()
        .map(|(slot, p)| MatchPlayerWire {
            bot: p.bot,
            difficulty: p.bot.then_some(p.difficulty),
            character: p.character.clone(),
            team: p.wire_team(slot, s.team_style, s.players.len(), s.teams),
            perks: Some(Vec::new()),
            ..MatchPlayerWire::default()
        })
        .collect();
    let setup = MatchSetupWire {
        team_style: s.team_style,
        players,
        rules: Some(MatchRulesWire {
            knockouts_to_win: i32::try_from(s.rules.knockouts_to_win).unwrap_or(i32::MAX),
            duration: s.rules.duration,
            stocks: s.rules.stocks.then_some(true),
        }),
        flow: Some(s.flow),
        allow_hazards: Some(s.allow_hazards),
        local_play: None,
        mutators: (!s.mutators.is_empty()).then_some(s.mutators),
        wheel: s.wheel,
        parry: s.parry,
        teams: s.teams,
        friendly_fire: s.friendly_fire,
        ko_zoom: s.ko_zoom,
        dodge: s.dodge,
        physics: s.physics,
        spectators: spectators
            .iter()
            .filter_map(|id| r.find(id))
            .map(|p| SpectatorWire { account_id: p.account_id.clone(), username: p.username.clone() })
            .collect(),
    };
    (setup, m.usernames, m.ids)
}

impl Core {
    fn lobby_ref(&self) -> &Lobby {
        self.lobby.as_ref().expect("host core: the session's lobby")
    }

    fn lobby_mut(&mut self) -> &mut Lobby {
        self.lobby.as_mut().expect("host core: the session's lobby")
    }

    /// An id into the lobby's invited set, the newest (at most INVITED_MAX: the oldest goes).
    fn invite(&mut self, id: &str) {
        self.invited.shift_remove(id);
        self.invited.insert(id.to_string());
        if self.invited.len() > INVITED_MAX {
            self.invited.shift_remove_index(0);
        }
    }

    /// A hello's protocol: another than this host's PROTOCOL is answered `refused` with this one's and the link
    /// closed (the game checks the host's first message first, so a game of this repo meets this only when it
    /// skipped that). False: refused.
    fn protocol_fits(&mut self, k: ConnKey, m: &Map<String, Value>) -> bool {
        if m.get("proto").and_then(Value::as_f64) == Some(f64::from(PROTOCOL)) {
            return true;
        }
        self.send(k, &ServerMessage::Refused { why: RefusedWhy::Protocol, server: PROTOCOL });
        self.drop_link(k, HostWhy::Protocol);
        false
    }

    /// Compare a join or return to the lobby before admitting it. A member trying to
    /// return with a changed build must not change the comparison for later guests.
    fn admit(&mut self, k: ConnKey, m: &Map<String, Value>) -> Option<Offer> {
        let admitted = self.check_admission(k, m);
        if admitted.is_none() && self.c(k).in_lobby {
            // A failed return cannot retain a ready seat with the old roster.
            self.on_lobby_leave(k);
        }
        admitted
    }

    fn check_admission(&mut self, k: ConnKey, m: &Map<String, Value>) -> Option<Offer> {
        let compat = compat_of(m.get("compat").unwrap_or(&Value::Null));
        if compat.is_empty() {
            self.send(k, &ServerMessage::LobbyError { why: LobbyErrorWhy::CompatMissing, name: None });
            return None;
        }
        if let Some(first) = self.lobby.as_ref().and_then(|l| l.members.values().next())
            && self.c(*first).compat != compat
        {
            let (ca, cb) = (self.c(k), self.c(*first));
            let why = compat_note(&ca.app, &cb.app).into();
            let line =
                format!("compat mismatch {} {} {} / {} {} {}", ca.name, ca.app, compat, cb.name, cb.app, cb.compat);
            let name = cb.name.clone();
            self.send(k, &ServerMessage::LobbyError { why, name: Some(name) });
            self.note(&line);
            return None;
        }
        let Some((mut rows, mods)) = admission(m.get("fighters")).zip(mods_admission(m.get("mods"))) else {
            self.send(k, &ServerMessage::LobbyError { why: LobbyErrorWhy::Fighters, name: None });
            return None;
        };
        // Neither the lobby nor a match needs creator links.
        for row in &mut rows {
            row.page.clear();
        }
        let c = self.c(k);
        let offer = if !c.in_lobby {
            Offer::Joined
        } else if c.lobby_fighters != rows || c.lobby_mods != mods {
            Offer::Changed
        } else {
            Offer::Unchanged
        };
        // A fresh join can request a whole room's offers. A return only replaces this member's.
        let snapshot = matches!(offer, Offer::Joined)
            && (!rows.is_empty()
                || !mods.is_empty()
                || self.lobby.as_ref().is_some_and(|l| l.members.values().any(|&p| self.c(p).has_mods())));
        let now = self.now;
        let c = self.cm(k);
        if (snapshot && !c.join.take(1.0, now)) || (matches!(offer, Offer::Changed) && !c.change.take(1.0, now)) {
            self.drop_link(k, HostWhy::TooManyMessages);
            return None;
        }
        c.compat = compat;
        c.lobby_fighters = rows;
        c.lobby_mods = mods;
        Some(offer)
    }

    // ---------- the lobby ----------

    /// (the port's own) The leader is ready while their lobby screen is up, whoever the leader is by now; the others
    /// are by their READY button alone (lobby.setReady). `only`: to that member alone.
    pub(crate) fn lobby_state(&mut self, ev: &str, who: Option<LobbyPlayer>, only: Option<ConnKey>) {
        let ended = self.rotation_upkeep();
        self.send_lobby_state(ev, who, only);
        // (Winner Stays On ended by this change: every member's settings show it off)
        if ended && (ev != "options" || only.is_some()) {
            self.send_lobby_state("options", None, None);
        }
        // A join's states go out one at a time. Publish only after the last of those.
        if !matches!(ev, "started" | "joined") {
            self.publish_checks(None);
        }
        // (the port's own) a change past Winner Stays On's stop (a seat filled again, a screen up): its next game
        if self.lobby.as_ref().is_some_and(|l| l.rules.stop.is_some() && l.stop_timer.is_none()) {
            self.rotation_try();
        }
    }

    /// A spectator may never receive pm.begin. Keep their lobby usable until a compatible game
    /// starts. Observe the settled state so handoffs between picks, play and votes stay busy.
    pub(crate) fn publish_lobby_activity(&mut self) {
        let Some(l) = self.lobby.as_mut() else { return };
        let busy = l.busy();
        if self.ended || l.reported_busy == busy {
            return;
        }
        l.reported_busy = busy;
        let waiting: Vec<_> = l.up.iter().filter_map(|id| l.members.get(id).copied()).collect();
        for k in waiting {
            self.send_lobby_state("activity", None, Some(k));
        }
        if !busy {
            self.publish_checks(None);
        }
    }

    pub(crate) fn send_lobby_state(&mut self, ev: &str, who: Option<LobbyPlayer>, only: Option<ConnKey>) {
        let l = self.lobby_mut();
        let leader = l.rules.leader_id.clone();
        if !l.busy() && l.up.contains(&leader) && !l.rules.ready.contains(&leader) {
            l.rules.ready.push(leader);
        }
        let mut data = l.rules.data();
        data.proposal = l.checks.proposal != Default::default();
        data.busy = l.busy();
        data.disabled_mods.clone_from(&l.disabled_mods);
        let msg = ServerMessage::LobbyState { id: l.id.clone(), ev: ev.to_string(), data, who };
        let to: Vec<ConnKey> = match only {
            Some(k) => vec![k],
            None => l.members.values().copied().collect(),
        };
        let text = msg.text();
        for k in to {
            self.send_text(k, &text);
        }
    }

    /// A member's request: the change goes to all members; a request that changed nothing (a full team, a full
    /// lobby, the same settings) is answered to its sender alone, whose screen waits for the echo.
    fn lobby_change(&mut self, k: ConnKey, ev: &str, change: impl FnOnce(&mut LobbyRules)) {
        let l = self.lobby_mut();
        let before = l.rules.data();
        change(&mut l.rules);
        let same = l.rules.data() == before;
        self.lobby_state(ev, None, same.then_some(k));
    }

    /// A member's change of its own place (ready, team): under its change budget, else answered to it alone
    /// unchanged.
    fn own_change(&mut self, k: ConnKey, ev: &str, change: impl FnOnce(&mut LobbyRules)) {
        let now = self.now;
        if self.cm(k).change.take(1.0, now) {
            self.lobby_change(k, ev, change);
        } else {
            self.lobby_state(ev, None, Some(k));
        }
    }

    pub(crate) fn leave_lobby(&mut self, k: ConnKey) {
        if !self.c(k).in_lobby {
            return;
        }
        // (a spectator who leaves watches no more: when it is the leader, the match ends, before the lobby changes
        // hands)
        self.leave_watch(k);
        // (a member who leaves during the lobby's pre-match ends it for the others; a spectator only leaves it)
        if self.c(k).pm.is_some_and(|p| self.pms.get(&p).is_some_and(|p| p.lobby)) {
            self.leave_pre_match(k);
        }
        self.leave_watch_pm(k);
        let id = self.c(k).id.clone();
        let c = self.cm(k);
        c.in_lobby = false;
        c.lobby_mods = Default::default();
        c.lobby_fighters.clear();
        let l = self.lobby_mut();
        l.members.shift_remove(&id);
        l.up.shift_remove(&id);
        l.rules.remove_player(&id);
        if l.members.is_empty() {
            // (the port's own) Winner Stays On ends with its lobby: no stop left to run out
            l.rules.end_rotation();
            if let Some(t) = l.stop_timer.take() {
                self.cancel(t);
            }
            return;
        }
        // OnPlayerLeftCustomGameLobby (and OnNewLeader when the leader went: the members see the new leaderId)
        self.lobby_state("left", None, None);
        self.rotation_try();
    }

    /// A joiner invited as a spectator lands in the spectators, anyone else on a team.
    fn join_lobby(&mut self, k: ConnKey) -> bool {
        let c = self.c(k);
        let (id, name, icon) = (c.id.clone(), c.name.clone(), c.icon.clone());
        let spectator = self.spectator_invites.contains(&id);
        let l = self.lobby_mut();
        let joined =
            if spectator { l.rules.add_spectator(&id, &name, &icon) } else { l.rules.add_player(&id, &name, &icon) };
        if !joined {
            return false;
        }
        l.members.insert(id, k);
        self.cm(k).in_lobby = true;
        true
    }

    /// The lobby screen of this member is up (the leader is ready by it, lobby_state).
    fn enter_lobby(&mut self, k: ConnKey, offer: Offer) {
        let id = self.c(k).id.clone();
        self.lobby_mut().up.insert(id);
        self.lobby_state("started", None, Some(k));
        let others: Vec<ConnKey> = self.lobby_ref().members.values().copied().filter(|&m| m != k).collect();
        for &m in &others {
            self.lobby_state("joined", None, Some(m));
        }
        self.publish_checks(Some(k));
        self.publish_mods(k, &others, offer);
        // (the port's own) a spectator whose screen is up while the lobby's match runs watches it
        self.watch_late(k);
        // (the port's own) Winner Stays On's next game waits past its stop for the pair's lobby screens
        self.rotation_try();
    }

    /// A leader's request on a lobby that is not in a match, its pre-match or (the port's own) its rematch vote.
    pub(crate) fn leader_of(&self, k: ConnKey) -> bool {
        let c = self.c(k);
        c.in_lobby && self.lobby.as_ref().is_some_and(|l| l.rules.leader_id == c.id && !l.busy())
    }

    fn pm_kind(&self, k: ConnKey) -> Option<PmKind> {
        self.c(k).pm.and_then(|p| self.pms.get(&p)).map(|p| p.kind)
    }

    /// In a lobby's pre-match before its match starts (the pick and the perks). A lobby set's later phases (its match,
    /// the vote, the wait for the rematch) are left by going back to the lobby (gone_on).
    fn in_lobby_pre_match(&self, k: ConnKey) -> bool {
        self.c(k)
            .pm
            .and_then(|p| self.pms.get(&p))
            .is_some_and(|p| p.kind == PmKind::Lobby && matches!(p.phase, PmPhase::Pick | PmPhase::Perks))
    }

    /// In the queue or a found match (inQueue).
    pub(crate) fn in_queue(&self, k: ConnKey) -> bool {
        self.c(k).queued.is_some() || self.pm_kind(k) == Some(PmKind::Queue)
    }

    // ---------- the handlers ----------

    /// hello { proto, name, icon, app }: names the player, or takes a new name. Another protocol is refused
    /// (protocol_fits). In a custom session a name is one person's (compared without case); a queue session takes
    /// strangers, whose names no one keeps apart, so two of one name are both let in. A name that is refused changes
    /// nothing: a player who was not named stays so.
    pub(crate) fn on_hello(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.protocol_fits(k, m) {
            return;
        }
        let name = clean_name(m.get("name").and_then(Value::as_str).unwrap_or(""));
        if name.is_empty() {
            return self.send(k, &ServerMessage::NameTaken { name });
        }
        if self.name_refused.refuses(&name) {
            return self.send(k, &ServerMessage::NameRefused { name });
        }
        // (a new name sooner than RENAME_MS after the last: welcome with the name kept, core.rs RENAME_MS)
        let c = self.c(k);
        let renamed = c.named && name != c.name;
        if renamed && self.now - c.renamed_at < RENAME_MS {
            let (id, name) = (c.id.clone(), c.name.clone());
            return self.send(k, &ServerMessage::Welcome { id, name });
        }
        let lower = name.to_lowercase();
        if self.custom
            && self.clients.iter().any(|(&x, o)| x != k && o.listed && o.named && o.name.to_lowercase() == lower)
        {
            return self.send(k, &ServerMessage::NameTaken { name });
        }
        let now = self.now;
        let c = self.cm(k);
        if renamed {
            c.renamed_at = now;
        }
        c.name.clone_from(&name);
        c.icon = asset_name(m.get("icon")).unwrap_or_default();
        c.app = app_of(m.get("app").unwrap_or(&Value::Null));
        c.rematch = m.get("rematch") == Some(&Value::Bool(true));
        c.named = true;
        let (id, icon, in_lobby) = (c.id.clone(), c.icon.clone(), c.in_lobby);
        self.send(k, &ServerMessage::Welcome { id: id.clone(), name: name.clone() });
        // a new name (or icon) shows in the lobby
        if !in_lobby {
            return;
        }
        let Some(me) = self.lobby_mut().rules.find_mut(&id) else { return };
        if me.username != name || me.icon != icon {
            me.username = name;
            me.icon = icon;
            if self.cm(k).change.take(1.0, now) {
                self.lobby_state("teams", None, None);
            }
        }
    }

    pub(crate) fn on_ping(&mut self, k: ConnKey, m: &Map<String, Value>) {
        match m.get("n") {
            Some(n) => self.send(k, &ServerMessage::Pong { n: n.clone() }),
            // (no n sent: none in the answer, as JSON drops an undefined)
            None => self.send_text(k, r#"{"t":"pong"}"#),
        }
    }

    /// The equipped profile icon changed (set_profile_icon in the build): the lobby row shows the new one. No store.
    pub(crate) fn on_profile_icon(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let icon = asset_name(m.get("icon"));
        let c = self.c(k);
        let Some(icon) = icon else { return };
        if !c.named || icon == c.icon {
            return;
        }
        let (id, in_lobby) = (c.id.clone(), c.in_lobby);
        self.cm(k).icon.clone_from(&icon);
        // (past the change budget the row has it, and shows it with the lobby's next change)
        if in_lobby && self.lobby_mut().rules.set_icon(&id, &icon) {
            let now = self.now;
            if self.cm(k).change.take(1.0, now) {
                self.lobby_state("teams", None, None);
            }
        }
    }

    /// BPI_StartCustomGameLobby, and the return to the lobby after a match: the lobby screen is up. The host's player
    /// makes the session's lobby with their first one, its first member and leader.
    pub(crate) fn on_lobby_enter(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let c = self.c(k);
        if !c.named
            || c.match_id.is_some()
            || c.watch_pm.is_some()
            || c.watching.is_some()
            || self.in_lobby_pre_match(k)
        {
            return;
        }
        self.gone_on(k);
        if self.in_queue(k) {
            return self.send(k, &ServerMessage::LobbyError { why: LobbyErrorWhy::QueuedSelf, name: None });
        }
        let creating = !self.c(k).in_lobby;
        if creating && (!self.custom || self.c(k).id != self.host || self.lobby.is_some()) {
            return self.send(k, &ServerMessage::LobbyError { why: LobbyErrorWhy::NoLobby, name: None });
        }
        let Some(offer) = self.admit(k, m) else { return };
        if creating {
            let id = match self.lobby_id.clone() {
                Some(id) => id,
                None => base36(self.rand.int(1, 0x7fff_ffff)),
            };
            // Online backends supply a lobby id. The offline fallback has no listing.
            let mut rules = LobbyRules::new();
            rules.options.public = self.lobby_id.is_some();
            self.lobby = Some(Lobby {
                id,
                rules,
                members: Default::default(),
                up: Default::default(),
                match_id: None,
                pm: None,
                set: None,
                start_maps: Vec::new(),
                stop_timer: None,
                stop_at: 0.0,
                reported_busy: false,
                disabled_mods: Vec::new(),
                checks: Default::default(),
            });
            self.join_lobby(k);
        }
        self.enter_lobby(k, offer);
    }

    /// JoinCustomGameLobby { lobby }: the session's lobby, by its id. Who reaches the core was let in by the link (a
    /// lobby code); a player kicked from it is not let back. (the port's own) While the lobby's invitedOnly option is
    /// on, a joiner who is not a member and whom no member invited is answered lobby.refused and its link closed.
    pub(crate) fn on_lobby_join(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let asked = text(m.get("lobby"), 64);
        let id = self.c(k).id.clone();
        let l = self.lobby.as_ref().is_some_and(|l| asked == l.id) && !self.kicked.contains(&id);
        let c = self.c(k);
        if !c.named
            || c.match_id.is_some()
            || c.watch_pm.is_some()
            || c.watching.is_some()
            || self.in_lobby_pre_match(k)
        {
            return;
        }
        if l {
            let lo = self.lobby_ref();
            if lo.rules.options.invited_only && !lo.members.contains_key(&id) && !self.invited.contains(&id) {
                self.send(k, &ServerMessage::LobbyRefused { why: LobbyRefusedWhy::InvitedOnly });
                return self.drop_link(k, HostWhy::NotInvited);
            }
        }
        self.gone_on(k);
        if self.in_queue(k) {
            return self.send(k, &ServerMessage::LobbyError { why: LobbyErrorWhy::QueuedSelf, name: None });
        }
        // Deviation: the texts of these two errors are the port's
        if !l {
            return self.send(k, &ServerMessage::LobbyError { why: LobbyErrorWhy::NoLobby, name: None });
        }
        let joining = !self.c(k).in_lobby;
        if joining {
            let r = &self.lobby_ref().rules;
            let room =
                if self.spectator_invites.contains(&id) { r.has_spectator_room() } else { r.has_room_for_joiner() };
            if !room {
                return self.send(k, &ServerMessage::LobbyError { why: LobbyErrorWhy::LobbyFull, name: None });
            }
        }
        let Some(offer) = self.admit(k, m) else { return };
        if joining && !self.join_lobby(k) {
            return self.send(k, &ServerMessage::LobbyError { why: LobbyErrorWhy::LobbyFull, name: None });
        }
        self.enter_lobby(k, offer);
    }

    /// (a custom session is the host's lobby: their leave ends it for everyone)
    pub(crate) fn on_lobby_leave(&mut self, k: ConnKey) {
        let c = self.c(k);
        if self.custom && c.id == self.host && c.in_lobby {
            return self.end_session(HostWhy::HostLeft);
        }
        self.leave_lobby(k);
    }

    pub(crate) fn on_lobby_set_team_style(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.leader_of(k) {
            return;
        }
        let r = &mut self.lobby_mut().rules;
        let previous = r.team_style;
        let last = i64::from(u8::from(LobbyStyle::FreeForAll));
        let style = int(m.get("style"), 0, last, i64::from(u8::from(r.team_style)));
        r.set_team_style(
            u8::try_from(style).ok().and_then(|n| LobbyStyle::try_from(n).ok()).expect("a style: clamped"),
        );
        if previous != r.team_style {
            r.reset_guest_ready();
        }
        self.lobby_state("teamStyle", None, None);
    }

    pub(crate) fn on_lobby_set_match_duration(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.leader_of(k) {
            return;
        }
        let r = &mut self.lobby_mut().rules;
        let sec = int(m.get("sec"), 0, 3600, i64::from(r.match_duration));
        let previous = r.match_duration;
        r.set_match_duration(u32::try_from(sec).expect("clamped to 0..=3600"));
        if previous != r.match_duration {
            r.reset_guest_ready();
        }
        self.lobby_state("matchDuration", None, None);
    }

    pub(crate) fn on_lobby_set_ringouts(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.leader_of(k) {
            return;
        }
        let r = &mut self.lobby_mut().rules;
        let n = int(m.get("n"), 1, 99, i64::from(r.num_ringouts_for_win));
        let n = u32::try_from(n).expect("clamped to 1..=99");
        if r.num_ringouts_for_win != n {
            r.num_ringouts_for_win = n;
            r.reset_guest_ready();
        }
        self.lobby_state("numRingoutsForWin", None, None);
    }

    pub(crate) fn on_lobby_set_hazards(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.leader_of(k) {
            return;
        }
        let r = &mut self.lobby_mut().rules;
        let Some(on) = m.get("on").and_then(Value::as_bool) else { return };
        if r.allow_hazards != on {
            r.allow_hazards = on;
            r.reset_guest_ready();
        }
        self.lobby_state("allowHazards", None, None);
    }

    /// SetMaps { maps }: plain MapData names. A package name requires a proposal with its revision.
    /// (the port's own) `weathers`: the weather pick of each map (the rule is `LobbySetMaps`'s doc).
    pub(crate) fn on_lobby_set_maps(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.can_propose(k) {
            return;
        }
        let sent: Option<&Vec<Value>> = m.get("weathers").and_then(Value::as_array);
        let mut maps: Vec<String> = Vec::new();
        let mut weathers: Vec<Weather> = Vec::new();
        if let Some(Value::Array(a)) = m.get("maps") {
            if a.len() > MAX_STAGES || a.iter().any(|v| v.as_str().is_some_and(package_map)) {
                return self.send(k, &ServerMessage::LobbyStartFailed);
            }
            for (i, v) in a.iter().enumerate() {
                let Some(map) = map_name(v) else { continue };
                let kept = self.lobby_ref().rules.weather_of(&map);
                let pick = match sent {
                    Some(w) => w.get(i).map_or(kept, |v| serde_json::from_value(v.clone()).unwrap_or_default()),
                    None => kept,
                };
                maps.push(map);
                weathers.push(pick);
            }
        }
        self.lobby_mut().replace_rotation(&maps, &weathers, Default::default());
        self.lobby_state("enabledMaps", None, None);
    }

    /// (the port's own) SetName { name }: the leader's name of the game, cleaned and kept unless it holds a word of the
    /// bad-words list (then the lobby stays as it was, and the asker alone is answered).
    pub(crate) fn on_lobby_set_name(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.leader_of(k) {
            return;
        }
        let name = text(m.get("name"), 256);
        let refused = self.name_refused.clone();
        self.lobby_change(k, "name", |r| r.set_name(&name, &refused));
    }

    /// The leader edits the room's list between sets. A mod can be restored even if the
    /// last member offering it has left. A repeated request only needs a reply to its sender.
    pub(crate) fn on_lobby_set_mod(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.can_propose(k) {
            return;
        }
        let now = self.now;
        let Ok(ClientMessage::LobbySetMod { kind, id, enabled }) = serde_json::from_value(Value::Object(m.clone()))
        else {
            return self.send(k, &ServerMessage::LobbyStartFailed);
        };
        if !self.cm(k).change.take(1.0, now) {
            return self.send(k, &ServerMessage::LobbyStartFailed);
        }
        let key = ModKey { kind, id };
        let l = self.lobby_ref();
        match (enabled, l.disabled_mods.binary_search(&key)) {
            (true, Ok(i)) => {
                self.lobby_mut().disabled_mods.remove(i);
            }
            (false, Err(i)) => {
                // Selected packages may outlive their owner or fall outside the display list.
                // The validated proposal carries revisions only for package stages.
                let proposal = &l.checks.proposal;
                let selected = match kind {
                    ModKind::Fighter => false,
                    ModKind::Stage => proposal.stages.iter().any(|s| s.map == key.id && s.revision.is_some()),
                    ModKind::Rule => proposal.rules.iter().any(|r| r.id == key.id),
                };
                if l.disabled_mods.len() >= MAX_DISABLED_MODS
                    || (!selected && !l.members.values().any(|&p| self.c(p).offers_mod(&key)))
                {
                    return self.send(k, &ServerMessage::LobbyStartFailed);
                }
                self.lobby_mut().disabled_mods.insert(i, key);
            }
            _ => return self.lobby_state("mods", None, Some(k)),
        }
        self.lobby_mut().rules.reset_guest_ready();
        self.lobby_state("mods", None, None);
    }

    /// (the port's own) SetOption { key, value }: one of the lobby's settings, as its row allows.
    pub(crate) fn on_lobby_set_option(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let leader = self.leader_of(k);
        if !leader {
            return;
        }
        let v = option_value(m.get("key"), m.get("value"));
        let was = self.lobby_ref().rules.options.invited_only;
        self.lobby_change(k, "options", |r| {
            if let Some((key, value)) = v {
                if let OptionValue::Physics(p) = value
                    && p.has_player_overrides()
                    && m.get("slots") != Some(&serde_json::json!(r.match_ids()))
                {
                    return;
                }
                let previous = r.options.gameplay();
                if r.set_option(key, value) && previous != r.options.gameplay() {
                    r.reset_guest_ready();
                }
            }
        });
        // (the port's own) invitedOnly turned on: the members of that moment are invited, so a lost link lets them
        // back
        if !was && self.lobby_ref().rules.options.invited_only {
            let ids: Vec<String> = self.lobby_ref().members.keys().cloned().collect();
            for id in ids {
                self.invite(&id);
            }
        }
    }

    pub(crate) fn on_lobby_add_bot(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.leader_of(k) {
            return;
        }
        let character = asset_name(m.get("character"));
        let skin = asset_name(m.get("skin"));
        let last = i64::try_from(self.lobby_ref().rules.team_count()).expect("a team count") - 1;
        let team = usize::try_from(int(m.get("team"), 0, last, 0)).expect("clamped");
        let difficulty = bot_difficulty(m);
        self.lobby_change(k, "teams", |r| {
            if let (Some(c), Some(s)) = (character, skin) {
                r.add_bot(team, &c, &s, difficulty);
            }
        });
    }

    pub(crate) fn on_lobby_update_bot(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.leader_of(k) {
            return;
        }
        let character = asset_name(m.get("character"));
        let skin = asset_name(m.get("skin"));
        let id = text(m.get("id"), 64);
        let difficulty = bot_difficulty(m);
        self.lobby_change(k, "teams", |r| {
            if let (Some(c), Some(s)) = (character, skin) {
                r.update_settings_for_bot(&id, &c, difficulty, &s);
            }
        });
    }

    /// KickPlayer { id }: a bot, or another member (OnKickedFromCustomGameLobby to that one,
    /// OnPlayerKickedFromCustomGameLobby to the rest). (the port's own) Not the host's player: their lobby is the
    /// session.
    pub(crate) fn on_lobby_kick(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let leader = self.leader_of(k);
        let id = text(m.get("id"), 64);
        if !leader || id == self.c(k).id || id == self.host {
            return;
        }
        let l = self.lobby_mut();
        let who = l.rules.remove_player(&id);
        let out = l.members.get(&id).copied();
        l.up.shift_remove(&id);
        if let Some(out) = out {
            self.lobby_mut().members.shift_remove(&id);
            self.leave_watch_pm(out);
            let c = self.cm(out);
            c.in_lobby = false;
            c.lobby_mods = Default::default();
            c.lobby_fighters.clear();
            self.kicked.insert(id.clone());
            self.invited.shift_remove(&id);
            self.spectator_invites.shift_remove(&id);
            self.send(out, &ServerMessage::LobbyKicked);
            self.event(HostEvent::Kicked(id));
        }
        match who {
            Some(who) => self.lobby_state("kicked", Some(who), None),
            None => self.lobby_state("teams", None, Some(k)),
        }
    }

    /// (the port's own) lobby.invite { id, spectator }: any member invited this id (the invite itself goes over the
    /// net process's link): kept for the invitedOnly option. A kick takes the id off; a member's invite of a kicked
    /// id lets it back (a kick is undone only by a deliberate invite). `spectator`
    /// (InvitePlayerToCurrentCustomGameLobby's IsSpectator): the id's join lands in the spectators; the latest invite
    /// of an id says which.
    /// Unverified: the build's invite as a spectator is the backend's; which of two invites counts is the port's.
    pub(crate) fn on_lobby_invite(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let id = text(m.get("id"), 65);
        if !self.c(k).in_lobby || self.lobby.is_none() || id.is_empty() || js_len(&id) > 64 {
            return;
        }
        self.kicked.shift_remove(&id);
        self.invite(&id);
        if m.get("spectator") == Some(&Value::Bool(true)) {
            self.spectator_invites.shift_remove(&id);
            self.spectator_invites.insert(id);
            if self.spectator_invites.len() > INVITED_MAX {
                self.spectator_invites.shift_remove_index(0);
            }
        } else {
            self.spectator_invites.shift_remove(&id);
        }
    }

    pub(crate) fn on_lobby_promote(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if !self.leader_of(k) {
            return;
        }
        let id = text(m.get("id"), 64);
        self.lobby_change(k, "leader", |r| {
            r.promote_new_leader(&id);
        });
    }

    /// (the port's own) SetReady { on }: the READY button of a member who is not the leader and whose lobby screen
    /// is up; not while the lobby's match is on. The sender's button waits for the answer.
    pub(crate) fn on_lobby_set_ready(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let c = self.c(k);
        let Some(l) = self.lobby.as_ref().filter(|_| c.in_lobby) else { return };
        let Some(on) = m.get("on").and_then(Value::as_bool) else { return };
        if l.busy() || !l.up.contains(&c.id) {
            return;
        }
        let id = c.id.clone();
        // A Ready sent before a host edit can arrive afterwards. Echo the current
        // state to release the pending button, and always allow withdrawing a vote.
        let revision = m.get("revision").and_then(Value::as_u64);
        self.own_change(k, "ready", |r| {
            if !on || revision == Some(r.revision) {
                r.set_ready(&id, on);
            }
        });
    }

    /// JoinTeam { team }: the sender changes teams.
    pub(crate) fn on_lobby_join_team(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let c = self.c(k);
        let Some(l) = self.lobby.as_ref().filter(|_| c.in_lobby) else { return };
        if l.busy() {
            return;
        }
        let id = c.id.clone();
        let last = i64::try_from(l.rules.team_count()).expect("a team count") - 1;
        let team = usize::try_from(int(m.get("team"), 0, last, 0)).expect("clamped");
        self.own_change(k, "teams", |r| r.join_team(&id, team));
    }

    /// JoinSpectators: the sender leaves its team for the spectators (refused: a full spectator block).
    /// (the port's own) While the lobby's match or pre-match runs the join is let in for a member not in it, who then
    /// watches the match (watch_late: at once, or from the match's start); a member in the pre-match or the match, and
    /// anyone during the lobby's rematch vote and wait, is refused.
    pub(crate) fn on_lobby_join_spectators(&mut self, k: ConnKey) {
        let c = self.c(k);
        let Some(l) = self.lobby.as_ref().filter(|_| c.in_lobby) else { return };
        // (refused to a member in the pre-match, its match or the lobby's rematch vote and wait; one in none of them
        // watches the match from its start, or from now when it runs)
        // (the set runs from its match's start: the vote and the wait are a set with its match over)
        let voting = l.set.is_some() && l.match_id.is_none();
        if c.pm.is_some() || c.watch_pm.is_some() || c.match_id.is_some() || c.watching.is_some() {
            return;
        }
        if voting {
            // A late arrival can ask to watch while the match changes to a vote.
            // Their lobby waits for the answer even when their seat cannot change.
            return self.send_lobby_state("teams", None, Some(k));
        }
        let id = c.id.clone();
        self.own_change(k, "teams", |r| {
            r.join_spectators(&id);
        });
        self.watch_late(k);
    }

    /// JoinPlayers: the sender, a spectator, takes a player's place (refused: no team has room).
    pub(crate) fn on_lobby_join_players(&mut self, k: ConnKey) {
        let c = self.c(k);
        let Some(l) = self.lobby.as_ref().filter(|_| c.in_lobby) else { return };
        if l.busy() {
            return;
        }
        let id = c.id.clone();
        self.own_change(k, "teams", |r| {
            r.join_players(&id);
        });
    }

    /// StartMatch: the leader's, with no blocker standing and every member's lobby screen up. The players of the
    /// match are the lobby's in player-index order; each human is the peer of its slot. The match starts after its
    /// pre-match (pm.begin: the build's rematch-started event, PGI_MatchmakingHandler @40271; UI_PreMatch on the
    /// rematch path), whose picks are its fighters. A bot's character is resolved here to one of CHARACTERS (a lobby
    /// row's that the port lacks is drawn from them, as a queue's bots: one pick for every game). The lobby's ready
    /// list and screens are cleared as at a match's start; the lobby stays (a pre-match that ends sends its members
    /// to the main menu).
    /// (the port's own) `maps`: the enabled maps the leader's game says hold the match (those whose rotation holds
    /// the match's team style, a big match's stages: map data only the games have): the map is drawn from those of
    /// them the lobby has enabled, every enabled one when it is absent (an older game) from a start of four or fewer;
    /// none left, or none sent for a bigger lobby (the leader's game judged a stale copy of the lobby), refuses the
    /// start. `shape`: the match shape the maps were judged for; a lobby that has another now refuses the start
    /// (`LobbyRules::start_shape_holds`).
    /// Only the players are waited for to be ready (NotAllPlayersReady; a spectator need not be); those whose lobby screen is up and who are
    /// in nothing else watch the match, in the lobby's order (their watcher index); the others are left out of it.
    /// None picks in the pre-match or is waited for there.
    /// Unverified: the build's spectators are the backend's; who of them watches is the port's rule.
    /// (the port's own) Refused in Winner Stays On's stop: the rotation starts its next game itself.
    pub(crate) fn on_lobby_start(&mut self, k: ConnKey, m: &Map<String, Value>) {
        // (the referee has no room for one more match: the relay's limit)
        if !self.leader_of(k) || !self.room() {
            return self.send(k, &ServerMessage::LobbyStartFailed);
        }
        let l = self.lobby_ref();
        let r = &l.rules;
        if r.stop.is_some()
            || !r.can_start_match()
            || l.members.keys().any(|id| !r.is_spectator(id) && !r.ready.contains(id))
        {
            return self.send(k, &ServerMessage::LobbyStartFailed);
        }
        // (a shape sent that does not read is as good as a different one)
        let shape = m.get("shape").filter(|v| !v.is_null()).map(|v| serde_json::from_value::<MatchShape>(v.clone()));
        if shape.as_ref().is_some_and(Result::is_err) || !r.start_shape_holds(shape.and_then(Result::ok)) {
            return self.send(k, &ServerMessage::LobbyStartFailed);
        }
        let maps: Vec<String> = match m.get("maps") {
            Some(Value::Array(a)) => {
                if a.len() > MAX_STAGES {
                    return self.send(k, &ServerMessage::LobbyStartFailed);
                }
                let sent: Vec<String> = a.iter().filter_map(map_name).collect();
                // Every member checked the complete ordered proposal. A stale
                // start request must not silently narrow the set's rotation.
                if l.checks.proposal != Default::default() && (sent.len() != a.len() || sent != r.enabled_maps) {
                    return self.send(k, &ServerMessage::LobbyStartFailed);
                }
                r.enabled_maps.iter().filter(|x| sent.contains(x)).cloned().collect()
            }
            _ if r.is_big() => Vec::new(),
            _ => r.enabled_maps.clone(),
        };
        // A start must name the original selection. Only the host can narrow it from current replies.
        let Some(maps) = l.agreed_maps(maps) else {
            return self.send(k, &ServerMessage::LobbyStartFailed);
        };
        if maps.is_empty() || !self.lobby_go(maps) {
            self.send(k, &ServerMessage::LobbyStartFailed);
        }
    }

    /// The lobby's match goes to its pre-match on `maps` (on_lobby_start's, from its watchers on); false: refused,
    /// nothing changed (no human player, or one busy).
    fn lobby_go(&mut self, maps: Vec<String>) -> bool {
        let watching = self.lobby_watching();
        let r = &self.lobby_ref().rules;
        let (setup, usernames, ids) = setup_wire(r, &watching);
        // (the sim's team count: a player's team is its slot modulo it, where the set-up names none)
        let teams = setup.team_count();
        let rows: Vec<Option<LobbyPlayer>> = ids.iter().map(|id| r.find(id).cloned()).collect();
        // (a lobby whose humans are all spectators has no match to play)
        if rows.iter().all(|r| r.as_ref().is_none_or(|r| r.is_bot)) {
            return false;
        }
        let mut taken: Vec<String> = Vec::new();
        let mut players: Vec<QueuePlayer> = Vec::new();
        for (slot, id) in ids.iter().enumerate() {
            let team = setup.players[slot].team.unwrap_or(u32::try_from(slot).expect("a lobby's slot") % teams);
            let row = rows[slot].as_ref().filter(|r| r.is_bot);
            let Some(row) = row else {
                players.push(QueuePlayer {
                    id: id.clone(),
                    name: usernames[slot].clone(),
                    team,
                    character: String::new(),
                    skin: String::new(),
                    bot: false,
                    ..QueuePlayer::default()
                });
                continue;
            };
            let mut character = CHARACTERS.iter().find(|&&x| x == row.character).map(|x| (*x).to_string());
            let mut skin = row.skin.clone();
            let mut name = usernames[slot].clone();
            if character.is_none() {
                let pool: Vec<String> = CHARACTERS.iter().map(|x| (*x).to_string()).collect();
                let rand = &mut self.rand;
                let c =
                    pick_bots(&pool, &taken, 1, &mut |n| u32::try_from(rand.int(0, u64::from(n))).expect("below n"))
                        .remove(0);
                skin = String::new();
                name = bot_name(&c);
                character = Some(c);
            }
            let character = character.expect("resolved above");
            taken.push(character.clone());
            let seed = self.draw_seed(None);
            players.push(QueuePlayer {
                id: id.clone(),
                name,
                team,
                character,
                skin,
                bot: true,
                seed: Some(seed),
                ..QueuePlayer::default()
            });
        }
        let l = self.lobby_ref();
        let busy = ids.iter().any(|id| {
            l.members
                .get(id)
                .and_then(|&p| self.clients.get(&p))
                .is_some_and(|c| c.pm.is_some() || c.match_id.is_some() || c.watch_pm.is_some() || c.watching.is_some())
        });
        if busy {
            return false;
        }
        let mut peers: Vec<ConnKey> = Vec::new();
        for (slot, id) in ids.iter().enumerate() {
            let Some(&p) = self.lobby_ref().members.get(id) else { continue };
            self.cm(p).slot = i32::try_from(slot).expect("a lobby's slot");
            peers.push(p);
        }
        let l = self.lobby_mut();
        l.rules.ready.clear();
        l.up.retain(|id| watching.contains(id));
        let mut base = setup;
        for (slot, p) in base.players.iter_mut().enumerate() {
            if players[slot].bot {
                p.character = Some(players[slot].character.clone());
            }
        }
        let team_style = base.team_style;
        // (Deviation, the backend's rule is not in the build: any of the enabled maps, each as likely; told at pm.all,
        // the build's reveal)
        let pm = self.new_pre_match(PmKind::Lobby, None, true, team_style, Some(&maps), players, base, &peers, None);
        let fighters = self.shared_fighters(&peers);
        // A spectator missing a possible pick can still join at the reveal.
        // Filter the names and links together so watcher indexes agree.
        let l = self.lobby_ref();
        let watchers: Vec<_> = watching
            .iter()
            .filter_map(|id| l.members.get(id).copied())
            .filter(|&k| l.can_watch(k, &self.pm(pm).map) && self.c(k).can_play(&fighters))
            .collect();
        let ids: Vec<_> = watchers.iter().map(|&k| self.c(k).id.clone()).collect();
        self.pm_mut(pm).setup.spectators.retain(|s| ids.contains(&s.account_id));
        let l = self.lobby_mut();
        l.up.retain(|id| !ids.contains(id));
        l.checks.pinned = !l.checks.proposal.stages.is_empty();
        // (the port's own) the maps a rematch draws from: those the start held to the match's shape
        self.lobby_mut().start_maps.clone_from(&maps);
        let p = self.pm_mut(pm);
        p.fighters = fighters;
        p.maps_played = vec![p.map.clone()];
        p.maps = maps;
        self.set_lobby_watchers(pm, &watchers);
        // (the port's own) the leader's weather pick of the drawn map, told at match.start
        let weather = self.lobby_ref().rules.weather_of(&self.pm(pm).map);
        self.pm_mut(pm).weather = weather;
        self.lobby_mut().pm = Some(pm);
        for &p in &peers {
            self.cm(p).pm = Some(pm);
        }
        self.begin_pre_match(pm);
        true
    }

    /// The lobby's spectators who watch its next match: those whose lobby screen is up and who are in nothing else,
    /// in the lobby's order.
    pub(crate) fn lobby_watching(&self) -> Vec<String> {
        let l = self.lobby_ref();
        let free = |id: &String| {
            l.up.contains(id)
                && l.members.get(id).and_then(|p| self.clients.get(p)).is_some_and(|c| {
                    c.pm.is_none() && c.match_id.is_none() && c.watch_pm.is_none() && c.watching.is_none()
                })
        };
        l.rules.spectators.iter().map(|p| p.account_id.clone()).filter(free).collect()
    }

    /// A lobby pre-match's spectators, by watcher index.
    pub(crate) fn set_lobby_watchers(&mut self, pm: PmId, watchers: &[ConnKey]) {
        self.pm_mut(pm).watchers = watchers.iter().copied().map(Some).collect();
        for (i, &w) in watchers.iter().enumerate() {
            let c = self.cm(w);
            c.watch_pm = Some(pm);
            c.watcher = u32::try_from(i).expect("a watcher index");
        }
    }

    /// (the port's own) A lobby set's rematch, before its pm.begin: the next map drawn from the start's maps (each
    /// as likely, none played again before every one was, as a queue set's next game), the leader's weather pick of
    /// it, the spectators who watch it chosen as at a start (`setup.spectators` theirs), the lobby's ready list
    /// and screens of the set's players and the chosen spectators cleared. The players, teams, bots and rules are the set's: the lobby's options as
    /// the set's first match started.
    /// Unverified: a lobby rematch is the port's own (the build's custom games end to the lobby); its map rule is the
    /// port's.
    pub(crate) fn lobby_rematch(&mut self, pm: PmId) {
        let p = self.pm(pm);
        let mut left: Vec<String> = p.maps.iter().filter(|m| !p.maps_played.contains(m)).cloned().collect();
        if left.is_empty() {
            let last = p.map.clone();
            left = p.maps.iter().filter(|m| **m != last).cloned().collect();
            self.pm_mut(pm).maps_played = vec![last];
        }
        if left.is_empty() {
            left.clone_from(&self.pm(pm).maps);
        }
        if !left.is_empty() {
            let n = u64::try_from(left.len()).expect("a map count");
            let map = left.swap_remove(usize::try_from(self.rand.int(0, n)).expect("below the count"));
            let p = self.pm_mut(pm);
            p.maps_played.push(map.clone());
            p.map = map;
        }
        let l = self.lobby_ref();
        let watching: Vec<_> = self
            .lobby_watching()
            .into_iter()
            .filter(|id| {
                l.members
                    .get(id)
                    .is_some_and(|&k| l.can_watch(k, &self.pm(pm).map) && self.c(k).can_play(&self.pm(pm).fighters))
            })
            .collect();
        let r = &l.rules;
        let weather = r.weather_of(&self.pm(pm).map);
        let spectators: Vec<SpectatorWire> = watching
            .iter()
            .filter_map(|id| r.find(id))
            .map(|p| SpectatorWire { account_id: p.account_id.clone(), username: p.username.clone() })
            .collect();
        let watchers: Vec<ConnKey> =
            watching.iter().filter_map(|id| self.lobby_ref().members.get(id).copied()).collect();
        let p = self.pm_mut(pm);
        p.weather = weather;
        p.setup.spectators = spectators;
        self.set_lobby_watchers(pm, &watchers);
        // (only the set's players and the spectators who watch leave the lobby screen: a member who came in meanwhile
        // keeps its screen and its READY)
        let mut gone: Vec<String> = self.pm(pm).players.iter().filter(|x| !x.bot).map(|x| x.id.clone()).collect();
        gone.extend(watching);
        let l = self.lobby_mut();
        l.rules.ready.retain(|id| !gone.contains(id));
        l.up.retain(|id| !gone.contains(id));
        l.set = None;
        l.pm = Some(pm);
    }

    // ---------- (the port's own) Winner Stays On (lobby_rules `LobbyRules::rotate`) ----------
    // A rotation's match runs as a set (its record waits for the result) with no vote. Its result rotates the seats
    // (`rotation_over`): a leaver of the match is its loser (both, when both left); else the seated player whose team
    // did not win; a draw, or a match with no agreed result, keeps both. Then the lobby's stop (`HostTimes::
    // rotation_ms`, its `rules.stop` naming the next pair): the leader may end the rule, a member step out of the line
    // or back in, and no start is the leader's. At its end the next game goes to its pre-match by itself, with no
    // ready, on the maps of the rotation's last start, once both seated players' lobby screens are up (it waits past
    // the stop for one still on its results). The rule ends (a plain lobby) when the rotation falls under three, or
    // when the next game cannot start.
    // Deviation: the port's own rule; the build's custom games have no rotation.

    /// Between games: an empty seat takes the next of the line, the rule ends under three (and its stop); the stop's
    /// pair and time left as they are now. True: the rule ended now.
    pub(crate) fn rotation_upkeep(&mut self) -> bool {
        let now = self.now;
        let l = self.lobby_mut();
        if l.match_id.is_none() && l.pm.is_none() && l.set.is_none() {
            l.rules.fill_seats();
        }
        let ended = l.rules.keep_rotation();
        if !l.rules.options.rotation || l.rules.stop.is_none() {
            l.rules.stop = None;
            if let Some(t) = l.stop_timer.take() {
                self.cancel(t);
            }
            return ended;
        }
        let seats = l.rules.seats();
        let at = l.stop_at;
        if let Some(stop) = l.rules.stop.as_mut() {
            stop.pair = seats;
            // (whole ms left, 0 past the end)
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let ms = (at - now).max(0.0).ceil() as u32;
            stop.ms = ms;
        }
        ended
    }

    /// A rotation's game is over (its pre-match record, `team` the agreed winner, None: no result): the seats
    /// rotate and the stop begins, or the rule ends.
    pub(crate) fn rotation_over(&mut self, pm: PmId, team: Option<i32>) {
        let p = self.pm(pm);
        let id_of = |slot: &i32| usize::try_from(*slot).ok().and_then(|s| p.players.get(s)).filter(|x| !x.bot);
        // (a leave while the match was played; not a game back on the lobby screen before the result settled, nor
        // any leave of a match that went out of sync)
        let quit: Vec<String> = p.quit.iter().filter_map(id_of).map(|x| x.id.clone()).collect();
        let losers: Vec<String> = match team {
            _ if p.desync => Vec::new(),
            _ if !quit.is_empty() => quit,
            Some(t) if t >= 0 => {
                p.players.iter().filter(|x| !x.bot && i64::from(x.team) != i64::from(t)).map(|x| x.id.clone()).collect()
            }
            _ => Vec::new(),
        };
        let line = format!("rotation over: {}", if losers.is_empty() { "a draw".into() } else { losers.join(" / ") });
        self.log(&line);
        self.drop_pre_match(pm);
        let (ms, now) = (self.times.rotation_ms, self.now);
        let l = self.lobby_mut();
        l.rules.rotate(&losers);
        l.rules.fill_seats();
        if l.rules.options.rotation && l.rules.rotation_holds() {
            l.rules.stop = Some(RotationStop::default());
            l.stop_at = now + ms;
            let t = self.later(ms, Due::RotationStop, false);
            self.lobby_mut().stop_timer = Some(t);
        }
        self.lobby_state("rotation", None, None);
    }

    /// The stop's time is over: the next game, or (a seated player's lobby screen not up yet) the wait for it.
    pub(crate) fn rotation_stop_over(&mut self) {
        let Some(l) = self.lobby.as_mut() else { return };
        l.stop_timer = None;
        if !self.rotation_try() && self.lobby.as_ref().is_some_and(|l| l.rules.stop.is_some()) {
            self.lobby_state("rotation", None, None);
        }
    }

    /// The stop is over and both seats' players are on the lobby screen and in nothing else: their game goes to its
    /// pre-match (none can: the rule ends). True: it went, or the rule ended.
    pub(crate) fn rotation_try(&mut self) -> bool {
        let Some(l) = self.lobby.as_ref() else { return false };
        if l.rules.stop.is_none() || l.stop_timer.is_some() {
            return false;
        }
        if self.rotation_upkeep() {
            self.send_lobby_state("options", None, None);
            return true;
        }
        let l = self.lobby_ref();
        let seats = l.rules.seats();
        let free = |id: &String| {
            l.up.contains(id)
                && l.members.get(id).and_then(|p| self.clients.get(p)).is_some_and(|c| {
                    c.pm.is_none() && c.match_id.is_none() && c.watch_pm.is_none() && c.watching.is_none()
                })
        };
        if seats.len() < 2 || !seats.iter().all(free) {
            return false;
        }
        let r = &l.rules;
        let maps = if l.checks.proposal == Default::default() {
            l.start_maps.iter().filter(|m| r.enabled_maps.contains(m)).cloned().collect()
        } else {
            // The leader may have replaced an unavailable stage in the stop.
            // The new pair already checked every row for this exact split.
            r.enabled_maps.clone()
        };
        let Some(maps) = l.agreed_maps(maps) else { return false };
        let blocked = r.get_start_match_blockers().iter().any(|b| *b != BLOCKER_NOT_READY);
        self.lobby_mut().rules.stop = None;
        // (the port's own) a start that cannot go (a blocker, no map, no room for a match on this core's referee, a
        // refused pre-match) ends the rule: no stop again and again on a lobby that cannot play
        if blocked || maps.is_empty() || !self.room() || !self.lobby_go(maps) {
            self.lobby_mut().rules.end_rotation();
            self.lobby_state("options", None, None);
        } else {
            // (the stop is over for every member)
            self.lobby_state("rotation", None, None);
        }
        true
    }

    /// (the port's own) lobby.sitOut { on }: a member of a Winner Stays On lobby steps out of its line (it only
    /// watches) or back in; a seated player only between games (it goes to the line's back). The next game's pair
    /// follows.
    pub(crate) fn on_lobby_sit_out(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let c = self.c(k);
        let Some(l) = self.lobby.as_ref().filter(|_| c.in_lobby) else { return };
        let Some(on) = m.get("on").and_then(Value::as_bool) else { return };
        let busy = l.busy();
        if !l.rules.options.rotation || (busy && l.rules.find_player(&c.id).is_some()) {
            return;
        }
        let id = c.id.clone();
        self.own_change(k, "teams", |r| {
            r.sit_out(&id, on);
        });
        self.rotation_try();
    }

    /// A seed or a pick: a queue match's from its generator, else the host's own (drawSeed).
    pub(crate) fn draw_seed(&mut self, pm: Option<u32>) -> u32 {
        if let Some(r) = pm.and_then(|p| self.pms.get_mut(&p)).and_then(|p| p.rand.as_mut()) {
            return 1 + r.int(u64::from(SEED_MAX));
        }
        u32::try_from(self.rand.int(1, u64::from(SEED_MAX) + 1)).expect("below SEED_MAX + 1")
    }
}
