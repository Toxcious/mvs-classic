//! The custom game's online lobby: a session of its own, hosted by this player's
//! net service or joined by its code. Every request is a message named after the native call (`lobby.<call>`); the
//! session's host core answers its members with the whole lobby and the event it stands for (`lobby.state`).
//!
//! There are no promises or listeners: the program's `OnlineView` of each frame (`feed`) and the commands the lobby
//! queues for the program (`take_cmds`) stand for them; the listeners' calls are `LobbyEvent`s the widget drains
//! (`take_events`).
//!
//! Not ported here: the match the lobby starts (NetLobby.matchSetup and `preMatch`, the pre-match session):
//! the program's online client owns the pre-match; the lobby only says a start began
//! (`LobbyEvent::MatchStarting`, `started_match`).

mod rotation;

use indexmap::IndexMap;
use mvs_net::service::api::{ClosedWhy, SessionTarget};
use mvs_protocol::chat::{CHAT_LIMIT, ChatGate, clean_chat};
use mvs_protocol::fighters::{MAX_DISABLED_MODS, ModKey, ModKind, mod_disabled};
use mvs_protocol::lobby_rules::{LobbyOptions, LobbyPlayer, LobbyRules, LobbyStyle, OptionKey, OptionValue};
use mvs_protocol::messages::{ChatTo, ClientMessage, LobbyErrorWhy, OptionWire, ServerMessage};
use mvs_protocol::online::PmKind;
use serde_json::Value;

use super::{LobbyEvent, LobbyNote};
use crate::menu::custom_text;
use crate::menu::online::{OnlineCmd, OnlineEvent, OnlineView};

/// A lobby log's join / leave notes of one human: one per this long (ms) at the most (NOTE_AGAIN_MS).
const NOTE_AGAIN_MS: f64 = 10_000.0;
/// The lines a chat log keeps at the most.
pub const CHAT_KEPT: usize = 100;
/// What the page takes of the chat its host core passes on: each sender has RECEIVE_TIMES the
/// send budget, all senders together RECEIVE_ALL_TIMES it; the budgets of RECEIVE_SENDERS senders are kept.
const RECEIVE_TIMES: f64 = 2.0;
const RECEIVE_ALL_TIMES: f64 = 4.0;
const RECEIVE_SENDERS: usize = 8;

/// What a chat line is: a message in the lobby channel, or the lobby's note of a player who joined, left, or went
/// between the teams and the spectators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatKind {
    Lobby,
    Joined,
    Left,
    Spectating,
    Playing,
}

/// A line of a chat log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatLine {
    /// The sender's id.
    pub from: String,
    pub name: String,
    pub to: ChatKind,
    pub text: String,
    pub mine: bool,
}

/// The result of `NetLobby::say` (sendChat: the cleaned text as sent; '' nothing to send; null over the budget).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Say {
    /// Nothing to send (no session, or nothing left of the text).
    Nothing,
    Sent(String),
    /// Sent too fast.
    TooFast,
}

#[derive(Clone, Debug)]
struct Noted {
    here: bool,
    at: f64,
    name: String,
    /// A spectator, and when the log last said so or that it plays.
    watching: bool,
    watch_at: f64,
}

impl Noted {
    fn new(here: bool, name: &str, watching: bool) -> Noted {
        Noted { here, at: f64::NEG_INFINITY, name: name.to_owned(), watching, watch_at: f64::NEG_INFINITY }
    }
}

/// The session the lobby stands on once it opened.
#[derive(Clone, Debug, Default)]
struct Taken {
    me: String,
    code: String,
    /// On a backend of the sign-in (false: a direct code's join).
    chosen: bool,
    /// (the port's own) A local lobby: this game hosts it with no connection under it.
    local: bool,
}

impl Taken {
    fn of(view: &OnlineView) -> Taken {
        let s = view.session.as_ref();
        Taken {
            me: s.map(|s| s.me.clone()).unwrap_or_default(),
            code: s.map(|s| s.code.clone()).unwrap_or_default(),
            chosen: s.is_some_and(|s| s.chosen),
            local: s.is_some_and(|s| s.local()),
        }
    }
}

/// The host can edit another field before the previous whole-physics echo arrives.
#[derive(Debug)]
struct PendingPhysics {
    wanted: mvs_mutators::Physics,
    // Count distinct writes still in flight: an early echo can have the same value as the last.
    remaining: u64,
    // A roster change can invalidate an earlier write even if the last one reset the overrides.
    slots: Option<Vec<String>>,
}

/// The custom game's online lobby.
#[derive(Debug)]
pub struct NetLobby {
    pending_physics: Option<PendingPhysics>,
    /// The id of the last lobby.state (the lobby's).
    pub id: String,
    rules: LobbyRules,
    rotation: rotation::Rotation,
    disabled_mods: Vec<ModKey>,
    signed_in_as: String,
    join_code: Option<String>,
    /// A lobby joined by a code, kept after the open takes `join_code`.
    by_code: bool,
    compat: String,
    session: Option<Taken>,
    /// The lobby is playing a set. A spectator waiting on picks may still be on this screen.
    pub busy: bool,
    opening: bool,
    /// Closed for good (left, kicked, lost).
    gone: bool,
    attached: bool,
    /// The code the open in flight joins (None: it hosts).
    opening_join: Option<String>,
    /// The commands for the program, in order.
    out: Vec<OnlineCmd>,
    events: Vec<LobbyEvent>,
    /// The lobby's chat since this player came in, kept across its matches.
    pub chat: Vec<ChatLine>,
    noted: Option<IndexMap<String, Noted>>,
    /// The chat's budgets: each lobby has its own (the match's is mvs-app match_chat.rs ChatBudget), made at its
    /// first use.
    send_gate: Option<ChatGate>,
    received: IndexMap<String, ChatGate>,
    received_all: Option<ChatGate>,
    /// A pm.begin of kind lobby came: the match is starting (the program runs its pre-match).
    pub started_match: bool,
    /// The pm.begin this lobby's spectator was sent (its `watcher` set): the spectator's pre-match screen reads
    /// the players, teams and map from it. None: a player's start.
    pub watch_begin: Option<Box<mvs_protocol::online::PmBegin>>,
    /// This player's name (the sign-in's), for a chat line of its own before the lobby lists it.
    name: String,
}

impl NetLobby {
    /// `signed_in_as`: the sign-in's id; `join`: the lobby code to join (None: a lobby of this player's own);
    /// `compat`: the game's compatibility id.
    pub fn new(signed_in_as: &str, join: Option<String>, compat: &str, name: &str) -> NetLobby {
        NetLobby {
            id: String::new(),
            rules: LobbyRules::new(),
            pending_physics: None,
            rotation: rotation::Rotation::default(),
            disabled_mods: Vec::new(),
            signed_in_as: signed_in_as.to_string(),
            by_code: join.is_some(),
            join_code: join,
            compat: compat.to_string(),
            session: None,
            busy: false,
            opening: false,
            gone: false,
            attached: true,
            opening_join: None,
            out: Vec::new(),
            events: Vec::new(),
            chat: Vec::new(),
            noted: None,
            send_gate: None,
            received: IndexMap::new(),
            received_all: None,
            started_match: false,
            watch_begin: None,
            name: name.to_string(),
        }
    }

    pub fn attach(&mut self) {
        self.attached = true;
    }

    /// The widget is gone (a match is on): the echoes have nobody to reach.
    pub fn detach(&mut self) {
        self.attached = false;
        self.events.clear();
    }

    pub fn rules(&self) -> &LobbyRules {
        &self.rules
    }

    /// The lobby's session is on the chosen backend, so online going off ends it (a direct code's join is not; before
    /// its session opens, a join is let run).
    pub fn on_chosen(&self) -> bool {
        // (the port's own) a local lobby stands on no backend: online going off or on leaves it be
        self.session.as_ref().map_or(!self.by_code, |s| s.chosen && !s.local)
    }

    /// (the port's own) The lobby is local: this game hosts it with no connection, for this PC's players alone.
    pub fn local(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.local)
    }

    /// This player's id in the lobby: the session's own once it opened, the sign-in's before.
    pub fn my_id(&self) -> &str {
        match &self.session {
            Some(s) if !s.me.is_empty() => &s.me,
            _ => &self.signed_in_as,
        }
    }

    pub fn alive(&self) -> bool {
        !self.gone && (self.opening || self.session.is_some())
    }

    /// The lobby's code (what a friend pastes to join), '' before the session stands.
    pub fn code(&self) -> &str {
        self.session.as_ref().map_or("", |s| &s.code)
    }

    pub fn is_open(&self) -> bool {
        self.session.is_some()
    }

    pub fn online(&self) -> bool {
        true
    }

    /// (a spectator is not waited for: no READY button)
    pub fn has_ready_button(&self) -> bool {
        !self.busy && !self.am_i_leader() && !self.rules.is_spectator(self.my_id())
    }

    pub fn am_i_leader(&self) -> bool {
        self.rules.leader_id == self.my_id()
    }

    pub fn is_ready(&self, account_id: &str) -> bool {
        self.rules.ready.iter().any(|r| r == account_id)
    }

    /// Every human has to be ready (the leader: back from the last match; the others: their READY button).
    pub fn can_start_match(&self) -> bool {
        !self.busy
            && self.rules.can_start_match()
            && self.rules.players().iter().all(|p| p.is_bot || self.is_ready(&p.account_id))
            && self.content_blocker().is_none()
    }

    /// The commands for the program since the last take.
    pub fn take_cmds(&mut self) -> Vec<OnlineCmd> {
        std::mem::take(&mut self.out)
    }

    /// The listeners' calls since the last take.
    pub fn take_events(&mut self) -> Vec<LobbyEvent> {
        std::mem::take(&mut self.events)
    }

    fn emit(&mut self, e: LobbyEvent) {
        if self.attached {
            self.events.push(e);
        }
    }

    fn send(&mut self, m: ClientMessage) {
        if self.session.is_some() {
            self.out.push(OnlineCmd::Send(Box::new(m)));
        }
    }

    // ---------- the program's frame ----------

    /// The frame's view: the session's answers and messages, and a connection lost. The messages are timed by the
    /// view's clock (`OnlineView::now`), which a lobby kept across its matches can rely on.
    pub fn feed(&mut self, view: &OnlineView) {
        let now = view.now;
        for e in &view.events {
            match e {
                OnlineEvent::Opened => self.opened(view),
                OnlineEvent::Server(m) if self.session.is_some() => self.message(m, now),
                OnlineEvent::FighterFiles(why) if self.session.is_some() => {
                    self.emit(LobbyEvent::Error(LobbyNote::FighterFiles(why.clone())));
                }
                // Unverified: listeners are taken to belong to the session opened; a Closed here carries no session,
                // so while opening, the previous lobby's Close and an open's replace (`Replaced`) are taken
                // as the previous session's and the open goes on. A later open by another screen that replaces this
                // one's leaves it opening.
                OnlineEvent::Closed(ClosedWhy::Left | ClosedWhy::Replaced) if self.opening => {}
                OnlineEvent::Closed(why) => {
                    if self.opening {
                        self.open_failed(why);
                    } else if self.session.is_some() && !self.gone {
                        self.connection_lost();
                    }
                }
                _ => {}
            }
        }
        // online going off ends a lobby on the chosen backend (online.onChanged in the widget's OnInitialized)
        if self.session.is_some() && !view.connected && self.on_chosen() {
            self.connection_lost();
        }
    }

    fn opened(&mut self, view: &OnlineView) {
        if !self.opening {
            return;
        }
        self.opening = false;
        if self.gone {
            self.out.push(OnlineCmd::Close);
            return;
        }
        self.session = Some(Taken::of(view));
        self.rotation = rotation::Rotation::default();
        self.disabled_mods.clear();
        // the greeting of the open: lobby.join with the code, or lobby.enter (each carries the compatibility id)
        let m = match self.opening_join.take() {
            Some(lobby) => ClientMessage::LobbyJoin {
                lobby,
                compat: self.compat.clone(),
                fighters: Vec::new(),
                mods: Default::default(),
            },
            None => ClientMessage::LobbyEnter {
                compat: self.compat.clone(),
                fighters: Vec::new(),
                mods: Default::default(),
            },
        };
        self.send(m);
    }

    /// `online.session` threw: the lobby is over before it began.
    fn open_failed(&mut self, why: &ClosedWhy) {
        self.opening = false;
        if self.gone {
            return;
        }
        self.gone = true;
        self.close();
        self.emit(LobbyEvent::Error(LobbyNote::Closed(why.clone())));
    }

    fn message(&mut self, m: &ServerMessage, now: f64) {
        match m {
            ServerMessage::LobbyAgreement(a) => self.proposed(a),
            ServerMessage::LobbyChecked { id, reply } => self.checked(id, reply),
            ServerMessage::LobbyState { id, ev, data, who } => self.state(id, ev, data, who.as_ref(), now),
            ServerMessage::LobbyKicked => {
                self.close();
                self.emit(LobbyEvent::Kicked);
            }
            ServerMessage::LobbyError { why, name } => {
                self.emit(LobbyEvent::Error(LobbyNote::Lobby { why: *why, name: name.clone() }));
            }
            // (the port's own) the lobby's invitedOnly option kept this player out; the connection closes after it
            ServerMessage::LobbyRefused { .. } => {
                if self.gone {
                    return;
                }
                self.gone = true;
                self.close();
                self.emit(LobbyEvent::Error(LobbyNote::InvitedOnlyRefused));
            }
            ServerMessage::LobbyStartFailed => {
                self.cancel_proposal();
                self.emit(LobbyEvent::StartMatchFailed);
            }
            ServerMessage::Chat { from, to, text } => {
                if *to != ChatTo::Lobby {
                    return;
                }
                let Some(text) = self.receive_chat(from, text, now) else { return };
                let name = self.rules.find(from).map(|p| p.username.clone()).unwrap_or_default();
                self.add_chat(ChatLine { from: from.clone(), name, to: ChatKind::Lobby, text, mine: false });
            }
            // The match start: every client's Matchmaking_HandleOnRematchStarted: the pre-match on the rematch path.
            ServerMessage::PmBegin(pm) => {
                if pm.kind != PmKind::Lobby {
                    return;
                }
                self.started_match = true;
                self.watch_begin = pm.watcher.is_some().then(|| Box::new(pm.clone()));
                self.emit(LobbyEvent::MatchStarting);
            }
            _ => {}
        }
    }

    fn state(
        &mut self,
        id: &str,
        ev: &str,
        data: &mvs_protocol::lobby_rules::LobbyData,
        who: Option<&LobbyPlayer>,
        now: f64,
    ) {
        let was_leader = self.rules.leader_id.clone();
        self.id = id.to_string();
        let mods_changed = self.disabled_mods != data.disabled_mods;
        self.expect_proposal(ev == "started", data, mods_changed);
        if mods_changed {
            self.disabled_mods.clone_from(&data.disabled_mods);
        }
        let votes_changed = self.rules.ready != data.ready;
        let revisions = data.revision.wrapping_sub(self.rules.revision);
        let changed = self.rules.options.physics != data.options.physics;
        self.rules.load(data);
        if !self.am_i_leader()
            || data.busy
            || ev == "started"
            || self
                .pending_physics
                .as_ref()
                .and_then(|p| p.slots.as_ref())
                .is_some_and(|slots| *slots != self.rules.match_ids())
        {
            self.pending_physics = None;
        } else if let Some(p) = &mut self.pending_physics {
            // A single unrelated revision (e.g. a map change) acknowledges no physics edit.
            // A combined snapshot can cover several edits, even a return to the original value.
            if changed || revisions > 1 {
                p.remaining = p.remaining.saturating_sub(revisions.max(1));
                if p.remaining == 0 && p.wanted == data.options.physics {
                    self.pending_physics = None;
                }
            }
        }
        let busy_changed = self.busy != data.busy;
        self.busy = data.busy;
        self.note_members(now);
        let r = &self.rules;
        let e = match ev {
            "started" => {
                self.started();
                None
            }
            "teamStyle" => Some(LobbyEvent::TeamStyleUpdated(r.team_style)),
            "matchDuration" => Some(LobbyEvent::MatchDurationUpdated(r.match_duration)),
            "numRingoutsForWin" => Some(LobbyEvent::NumRingoutsForWinUpdated(r.num_ringouts_for_win)),
            "allowHazards" => Some(LobbyEvent::AllowHazardsUpdated(r.allow_hazards)),
            "enabledMaps" => Some(LobbyEvent::EnabledMapsUpdated(r.enabled_maps.clone())),
            "options" => Some(LobbyEvent::OptionsUpdated),
            "ready" => Some(LobbyEvent::ReadyPlayersUpdated),
            "mods" => None,
            "kicked" if who.is_some() => who.cloned().map(LobbyEvent::PlayerKicked),
            _ => Some(LobbyEvent::TeamsUpdated),
        };
        if let Some(e) = e {
            self.emit(e);
        }
        // The host can clear votes as part of a rules edit. Refresh the cards and Ready button too.
        if votes_changed
            && matches!(ev, "matchDuration" | "numRingoutsForWin" | "allowHazards" | "enabledMaps" | "mods")
        {
            self.emit(LobbyEvent::ReadyPlayersUpdated);
        }
        if busy_changed || mods_changed {
            self.emit(LobbyEvent::AgreementUpdated);
        }
        if ev != "started" && self.rules.leader_id != was_leader {
            self.cancel_proposal();
            self.emit(LobbyEvent::NewLeader(self.rules.leader_id.clone()));
        }
    }

    /// The lobby's creation answer: the teams, then the settings.
    fn started(&mut self) {
        let r = &self.rules;
        let es = [
            LobbyEvent::LobbyStarted,
            LobbyEvent::TeamStyleUpdated(r.team_style),
            LobbyEvent::MatchDurationUpdated(r.match_duration),
            LobbyEvent::NumRingoutsForWinUpdated(r.num_ringouts_for_win),
            LobbyEvent::AllowHazardsUpdated(r.allow_hazards),
            LobbyEvent::EnabledMapsUpdated(r.enabled_maps.clone()),
            LobbyEvent::OptionsUpdated,
        ];
        for e in es {
            self.emit(e);
        }
    }

    /// The session ended under the lobby (the host left, the link was lost, online went off).
    pub fn connection_lost(&mut self) {
        if self.gone {
            return;
        }
        self.gone = true;
        self.close();
        self.emit(LobbyEvent::Closed);
    }

    fn close(&mut self) {
        // (Lobby.kept is not touched here: the carry's net slot is the widget's to clear)
        self.pending_physics = None;
        self.session = None;
    }

    // ---------- the chat ----------

    /// Sends a chat message to the lobby: the cleaned text (the lobby reads no channel).
    pub fn say(&mut self, text: &str, now: f64) -> Say {
        if self.session.is_none() {
            return Say::Nothing;
        }
        let t = clean_chat(&Value::from(text));
        if t.is_empty() {
            return Say::Nothing;
        }
        if !self.send_gate.get_or_insert_with(|| ChatGate::new(1.0, now)).allow(now) {
            return Say::TooFast;
        }
        self.out.push(OnlineCmd::Send(Box::new(ClientMessage::Chat { text: t.clone(), all: true })));
        // (`rules.find(myId)?.username ?? identity.name ?? ''`: a listed player's name even when it is '')
        let name = self.rules.find(self.my_id()).map_or_else(|| self.name.clone(), |p| p.username.clone());
        let mine = self.my_id().to_string();
        self.add_chat(ChatLine { from: mine, name, to: ChatKind::Lobby, text: t.clone(), mine: true });
        Say::Sent(t)
    }

    fn add_chat(&mut self, line: ChatLine) {
        self.chat.push(line.clone());
        if self.chat.len() > CHAT_KEPT {
            let over = self.chat.len() - CHAT_KEPT;
            self.chat.drain(..over);
        }
        self.emit(LobbyEvent::Chat(line));
    }

    /// A message the host core passed on, as it is shown: the cleaned text, or None when it is empty, its sender is
    /// not named, or it is past the sender's or all senders' budget.
    fn receive_chat(&mut self, from: &str, text: &str, now: f64) -> Option<String> {
        if from.is_empty() {
            return None;
        }
        let t = clean_chat(&Value::from(text));
        if t.is_empty() {
            return None;
        }
        if !self.received.contains_key(from) {
            if self.received.len() >= RECEIVE_SENDERS {
                self.received.shift_remove_index(0);
            }
            self.received.insert(from.to_string(), ChatGate::new(RECEIVE_TIMES, now));
        }
        let all = self.received_all.get_or_insert_with(|| ChatGate::new(RECEIVE_ALL_TIMES, now));
        let a = self.received.get_mut(from).is_some_and(|g| g.allow(now));
        // (`gate() && receivedAll()`: the all-senders budget is spent only when the sender's allows)
        (a && all.allow(now)).then_some(t)
    }

    /// The lobby's humans, its spectators among them, against the notes so far: a note per human who came in or went
    /// (none at the first state), and one per human who went between the teams and the spectators. Winner Stays On
    /// moves its line between the two at every match, which gets no notes.
    fn note_members(&mut self, t: f64) {
        let people = |watching: bool, list: Vec<&LobbyPlayer>| {
            list.into_iter()
                .filter(|p| !p.is_bot)
                .map(|p| (p.account_id.clone(), (p.username.clone(), watching)))
                .collect::<Vec<_>>()
        };
        let mut now: IndexMap<String, (String, bool)> = people(false, self.rules.players()).into_iter().collect();
        now.extend(people(true, self.rules.spectators.iter().collect()));
        let rotation = self.rules.options.rotation;
        let Some(noted) = &mut self.noted else {
            self.noted = Some(now.iter().map(|(id, (name, w))| (id.clone(), Noted::new(true, name, *w))).collect());
            return;
        };
        let mut ids: Vec<String> = now.keys().cloned().collect();
        for k in noted.keys() {
            if !now.contains_key(k) {
                ids.push(k.clone());
            }
        }
        let mut lines = Vec::new();
        for id in ids {
            let here = now.get(&id);
            let mut n = noted.get(&id).cloned().unwrap_or_else(|| Noted::new(false, "", false));
            if let Some((name, _)) = here {
                n.name.clone_from(name);
            }
            if here.is_some() == n.here {
                let moved = here.map(|h| h.1).filter(|w| *w != n.watching);
                if here.is_none() && t - n.at >= NOTE_AGAIN_MS {
                    noted.shift_remove(&id);
                    continue;
                }
                if let Some(w) = moved {
                    if rotation {
                        n.watching = w;
                    } else if t - n.watch_at >= NOTE_AGAIN_MS {
                        (n.watching, n.watch_at) = (w, t);
                        let to = if w { ChatKind::Spectating } else { ChatKind::Playing };
                        lines.push(ChatLine {
                            from: id.clone(),
                            name: n.name.clone(),
                            to,
                            text: String::new(),
                            mine: false,
                        });
                    }
                }
                noted.insert(id, n);
                continue;
            }
            if t - n.at < NOTE_AGAIN_MS {
                continue;
            }
            (n.here, n.at) = (here.is_some(), t);
            n.watching = here.is_some_and(|h| h.1);
            let to = if n.here { ChatKind::Joined } else { ChatKind::Left };
            lines.push(ChatLine { from: id.clone(), name: n.name.clone(), to, text: String::new(), mine: false });
            noted.insert(id, n);
        }
        for l in lines {
            self.add_chat(l);
        }
    }

    // ---------- the requests ----------

    /// Opens the lobby's session and enters it: this player's net service makes the lobby, a guest's joins it by its
    /// code.
    fn open(&mut self, join: Option<String>) {
        self.busy = false;
        self.opening = true;
        self.opening_join = join.clone();
        self.out.push(OnlineCmd::Open(match join {
            Some(code) => SessionTarget::Join(code),
            None => SessionTarget::Host,
        }));
    }

    /// The lobby screen is up: creates the lobby (BPI_StartCustomGameLobby), joins the one of an invitation
    /// (JoinCustomGameLobby), or is back in it after a match.
    pub fn start(&mut self) {
        let join = self.join_code.take();
        if self.session.is_some() && join.is_none() {
            let compat = self.compat.clone();
            self.send(ClientMessage::LobbyEnter { compat, fighters: Vec::new(), mods: Default::default() });
        } else if !self.opening {
            self.open(join);
        }
    }

    pub fn set_team_style(&mut self, style: LobbyStyle) {
        self.send(ClientMessage::LobbySetTeamStyle { style });
    }
    pub fn set_match_duration(&mut self, sec: u32) {
        self.send(ClientMessage::LobbySetMatchDuration { sec });
    }
    pub fn set_num_ringouts_for_win(&mut self, n: u32) {
        self.send(ClientMessage::LobbySetNumRingoutsForWin { n });
    }
    pub fn set_allow_hazards(&mut self, on: bool) {
        self.send(ClientMessage::LobbySetAllowHazards { on });
    }
    pub fn disabled_mods(&self) -> &[ModKey] {
        &self.disabled_mods
    }

    pub fn mod_disabled(&self, kind: ModKind, id: &str) -> bool {
        mod_disabled(&self.disabled_mods, kind, id)
    }

    pub fn mod_limit_reached(&self) -> bool {
        self.disabled_mods.len() >= MAX_DISABLED_MODS
    }

    /// Keep the host's confirmed switches until the next lobby state arrives.
    pub fn set_mod(&mut self, kind: ModKind, id: &str, enabled: bool) {
        if self.am_i_leader() && !self.busy && (enabled || !self.mod_limit_reached()) {
            self.send(ClientMessage::LobbySetMod { kind, id: id.into(), enabled });
        }
    }

    pub fn set_maps(&mut self, maps: &[String]) {
        self.propose(maps, None, self.selected_rules().to_vec());
    }
    /// (the port's own) The maps with the leader's weather pick of each.
    pub fn set_maps_with(&mut self, maps: &[String], weathers: &[mvs_protocol::weather::Weather]) {
        self.propose(maps, Some(weathers), self.selected_rules().to_vec());
    }
    /// (the port's own) The leader's name of the game ('' clears it).
    pub fn set_name(&mut self, name: &str) {
        self.send(ClientMessage::LobbySetName { name: name.to_owned() });
    }
    pub fn shown_physics(&self) -> mvs_mutators::Physics {
        self.pending_physics.as_ref().map_or(self.rules.options.physics, |p| p.wanted)
    }
    pub fn set_option(&mut self, key: OptionKey, value: OptionValue) {
        if let OptionValue::Physics(p) = value {
            let players = u8::try_from(self.rules.player_count()).expect("at most eight players");
            if self.session.is_none()
                || !self.am_i_leader()
                || !p.valid()
                || p == self.shown_physics()
                || (5 + players..=12).any(|scope| p.has_scope(scope))
            {
                return;
            }
            let pending = self.pending_physics.get_or_insert(PendingPhysics { wanted: p, remaining: 0, slots: None });
            pending.wanted = p;
            pending.remaining += 1;
            if p.has_player_overrides() && pending.slots.is_none() {
                pending.slots = Some(self.rules.match_ids());
            }
        }
        let key = key.wire_name();
        let value = match value {
            OptionValue::Bool(b) => OptionWire::Bool(b),
            OptionValue::Set(m) => OptionWire::Number(m.0),
            OptionValue::Wheel(o) => OptionWire::Wheel(o),
            OptionValue::Dodge(o) => OptionWire::Dodge(o),
            OptionValue::Physics(o) => OptionWire::Physics(o),
            OptionValue::Count(n) => OptionWire::Number(u32::from(n)),
        };
        let slots = match value {
            OptionWire::Physics(p) if p.has_player_overrides() => self.rules.match_ids(),
            _ => Vec::new(),
        };
        self.send(ClientMessage::LobbySetOption { key: key.to_string(), value, slots });
    }
    pub fn add_bot(&mut self, team: usize, character: &str, skin: &str, difficulty: i32) {
        self.send(ClientMessage::LobbyAddBot {
            team: u32::try_from(team).unwrap_or(0),
            character: character.to_string(),
            skin: skin.to_string(),
            difficulty,
        });
    }
    pub fn kick_player(&mut self, id: &str) {
        self.send(ClientMessage::LobbyKickPlayer { id: id.to_string() });
    }
    pub fn join_team(&mut self, _account_id: &str, team: usize) {
        self.send(ClientMessage::LobbyJoinTeam { team: u32::try_from(team).unwrap_or(0) });
    }
    /// JoinSpectators: the host core moves the sender to the spectators (a refused move leaves the lobby as it was).
    pub fn join_spectators(&mut self, _account_id: &str) {
        self.send(ClientMessage::LobbyJoinSpectators);
    }
    /// JoinPlayers: the host core puts the sender, a spectator, on the team a joiner would take.
    pub fn join_players(&mut self, _account_id: &str) {
        self.send(ClientMessage::LobbyJoinPlayers);
    }
    pub fn update_settings_for_bot(&mut self, id: &str, character: &str, difficulty: i32, skin: &str) {
        self.send(ClientMessage::LobbyUpdateSettingsForBot {
            id: id.to_string(),
            character: character.to_string(),
            difficulty,
            skin: skin.to_string(),
        });
    }
    pub fn promote_new_leader(&mut self, id: &str) {
        self.send(ClientMessage::LobbyPromoteNewLeader { id: id.to_string() });
    }
    /// (the port's own) the keeper lets an invited id in while the lobby's invitedOnly option is on.
    /// `spectator`: the invited id joins as a spectator (the host core keeps it in `spectator_invites`).
    pub fn invite(&mut self, id: &str, spectator: bool) {
        self.send(ClientMessage::LobbyInvite { id: id.to_string(), spectator });
        if self.session.is_some() {
            self.out.push(OnlineCmd::Invite { to: id.to_string() });
        }
    }
    /// With a proposal the host needs the entire selection to apply the checks in order. With only stock
    /// maps the leader sends the maps that fit the match, as the host has no map data.
    pub fn start_match(&mut self, maps: Vec<String>) {
        let shape = Some(self.rules.match_shape());
        self.send(ClientMessage::LobbyStartMatch { maps: Some(maps), shape });
    }
    pub fn set_ready(&mut self, on: bool) {
        self.send(ClientMessage::LobbySetReady { on, revision: self.rules.revision });
    }
    /// (the port's own) Winner Stays On: the host core takes the sender out of the line (`on`) or back in.
    pub fn sit_out(&mut self, on: bool) {
        self.send(ClientMessage::LobbySitOut { on });
    }
    /// The session ends with it: the host's leaving ends it for every member.
    pub fn leave(&mut self) {
        self.gone = true;
        self.send(ClientMessage::LobbyLeave);
        if self.session.is_some() || self.opening {
            self.out.push(OnlineCmd::Close);
        }
        self.close();
    }

    pub fn options(&self) -> &LobbyOptions {
        &self.rules.options
    }
}

/// The input's character limit of the lobby chat (protocol chat CHAT_LIMIT).
pub const CHAT_INPUT_LIMIT: usize = CHAT_LIMIT;

/// What a lobby note says (worded from the code).
pub fn lobby_error_text(why: LobbyErrorWhy, name: Option<&str>) -> String {
    let name = name.unwrap_or_default();
    match why {
        LobbyErrorWhy::QueuedSelf => custom_text::LOBBY_QUEUED_SELF.to_string(),
        LobbyErrorWhy::NoLobby => custom_text::LOBBY_NO_LOBBY.to_string(),
        LobbyErrorWhy::Fighters => custom_text::FIGHTER_JOIN_ERROR.to_string(),
        LobbyErrorWhy::LobbyFull => custom_text::LOBBY_FULL.to_string(),
        LobbyErrorWhy::CompatMissing => custom_text::COMPAT_MISSING.to_string(),
        LobbyErrorWhy::CompatDiffers => custom_text::COMPAT_DIFFERS.to_string(),
        LobbyErrorWhy::CompatMineOlder => custom_text::COMPAT_MINE_OLDER.replace("{name}", name),
        LobbyErrorWhy::CompatTheirsOlder => custom_text::COMPAT_THEIRS_OLDER.replace("{name}", name),
    }
}

/// The words of a note the lobby shows as an error (OnCustomGameError's text).
pub fn note_text(n: &LobbyNote) -> String {
    match n {
        LobbyNote::StageLimit => custom_text::STAGE_LIMIT.into(),
        LobbyNote::InvalidContent => custom_text::MATCH_CONTENT_CHANGED.into(),
        LobbyNote::FighterFiles(why) => custom_text::fighter_problem(why),
        LobbyNote::InvitedOnlyRefused => custom_text::INVITED_ONLY_REFUSED.to_string(),
        LobbyNote::Lobby { why, name } => lobby_error_text(*why, name.as_deref()),
        LobbyNote::Closed(why) => closed_text(why),
    }
}

/// A session's end worded for the lobby page.
fn closed_text(why: &ClosedWhy) -> String {
    crate::menu::online_text::closed_why_text(why)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lobby() -> NetLobby {
        let mut n = NetLobby::new("me", None, "", "Me");
        n.session = Some(Taken { me: "me".into(), ..Taken::default() });
        n
    }

    fn sent(n: &mut NetLobby) -> Vec<ClientMessage> {
        n.take_cmds().into_iter().filter_map(|c| if let OnlineCmd::Send(m) = c { Some(*m) } else { None }).collect()
    }

    #[test]
    fn a_local_error_names_the_problem_without_asking_for_another_roster() {
        let mut n = lobby();
        let problem = custom_text::fighter_missing("mod.demo.one");
        let view = OnlineView { events: vec![OnlineEvent::FighterFiles(problem.clone())], ..OnlineView::default() };
        n.feed(&view);
        let note = LobbyNote::FighterFiles(problem);
        assert!(note_text(&note).contains("mod.demo.one"));
        assert_eq!(n.take_events(), [LobbyEvent::Error(note)]);
    }

    #[test]
    fn the_switch_and_the_invites_reach_the_wire_with_the_spectator_flag() {
        let mut n = lobby();
        n.join_spectators("me");
        n.join_players("me");
        n.invite("a", true);
        n.invite("b", false);
        assert_eq!(
            sent(&mut n),
            vec![
                ClientMessage::LobbyJoinSpectators,
                ClientMessage::LobbyJoinPlayers,
                ClientMessage::LobbyInvite { id: "a".into(), spectator: true },
                ClientMessage::LobbyInvite { id: "b".into(), spectator: false },
            ]
        );
    }

    #[test]
    fn a_slow_echo_preserves_the_next_physics_edit() {
        let mut n = lobby();
        n.rules.leader_id = "me".into();
        let a = mvs_mutators::Physics { gravity: 50, ..Default::default() };
        let b = mvs_mutators::Physics { size: 125, ..a };
        let mut data = n.rules.data();
        for p in [a, b, a, a] {
            n.set_option(OptionKey::Physics, OptionValue::Physics(p));
        }
        assert_eq!(sent(&mut n).len(), 3);
        for p in [a, b, a] {
            data.revision += 1;
            data.options.physics = p;
            n.state("L", "options", &data, None, 0.);
            assert_eq!(n.shown_physics(), a);
        }
        assert!(n.pending_physics.is_none());
        // Only the final snapshot arrives for two changes which cancel each other.
        for p in [b, a] {
            n.set_option(OptionKey::Physics, OptionValue::Physics(p));
        }
        data.revision += 2;
        n.state("L", "options", &data, None, 1.);
        assert!(n.pending_physics.is_none());
        n.set_option(OptionKey::Physics, OptionValue::Physics(b));
        data.leader_id = "guest".into();
        n.state("L", "teams", &data, None, 2.);
        assert_eq!(n.shown_physics(), a);
        n.close();
        n.rules.leader_id = "me".into();
        n.set_option(OptionKey::Physics, OptionValue::Physics(b));
        assert!(n.pending_physics.is_none());
    }

    #[test]
    fn only_a_changed_slot_order_invalidates_pending_player_edits() {
        let mut n = lobby();
        n.rules.leader_id = "me".into();
        n.rules.teams[0].push(human("me"));
        let base = mvs_mutators::Physics::default();
        let scoped = base.with_scope(5, 0, mvs_mutators::Physics { gravity: 50, ..base });
        n.set_option(OptionKey::Physics, OptionValue::Physics(scoped));
        let mut data = n.rules.data();
        data.teams[0][0].icon = "icon".into();
        n.state("L", "teams", &data, None, 0.);
        assert_eq!(n.shown_physics(), scoped);
        data.teams[1].push(human("guest"));
        n.state("L", "joined", &data, None, 1.);
        assert!(n.pending_physics.is_none());
    }

    fn human(id: &str) -> LobbyPlayer {
        LobbyPlayer {
            account_id: id.into(),
            username: id.to_uppercase(),
            is_bot: false,
            character: String::new(),
            skin: String::new(),
            difficulty: 0,
            icon: String::new(),
            sits_out: false,
        }
    }

    #[test]
    fn stage_availability_follows_the_seats_without_editing_the_selection_or_rules() {
        use mvs_protocol::agreement::{Agreement, Check, MAX_STAGES, Reply, RuleRef};
        use mvs_protocol::weather::{SkyPick, TimePick, Weather};
        let mut n = lobby();
        n.rules.leader_id = "me".into();
        n.rules.teams = vec![vec![human("me")], vec![human("guest")]];
        n.rules.spectators = vec![human("watcher")];
        n.rules.ready = vec!["me".into(), "guest".into()];
        let bridge = mvs_stage::package::included();
        let maps = vec![bridge.map.clone(), "map_base".to_string()];
        let weather = Weather::new(TimePick::Day, SkyPick::Snow);
        n.set_maps_with(&maps, &[Weather::DEFAULT, weather]);
        let ClientMessage::LobbyPropose(proposal) = sent(&mut n).pop().unwrap() else { panic!() };
        assert_eq!(proposal.stages[0].revision.as_ref(), Some(&bridge.digest));
        n.rules.set_maps_with(&maps, &[Weather::DEFAULT, weather]);
        let mut a = Agreement {
            selected_rules: None,
            generation: 1,
            proposal,
            players: n.rules.ready.clone(),
            teams: vec![0, 1],
            shape: n.rules.match_shape(),
        };
        n.proposed(&a);
        let rule = RuleRef { id: "meteor".into(), revision: "a".repeat(64), settings: vec![2] };
        a.proposal.rules.push(rule.clone());
        n.proposed(&a);
        let mut reply =
            Reply { generation: 1, stages: vec![Check::Available; 2], rules: vec![Check::Available], mode: false };
        assert!(!n.can_start_match(), "Ready does not approve any files");
        n.checked("me", &reply);
        n.checked("guest", &reply);
        assert!(n.can_start_match(), "the watcher has not replied");
        a.generation = 2;
        n.proposed(&a);
        n.checked("me", &reply);
        assert!(!n.can_start_match(), "stale reply");
        reply.generation = 2;
        n.checked("me", &reply);
        let mut guest = reply.clone();
        guest.stages[0] = Check::Checking;
        n.checked("guest", &guest);
        assert!(!n.can_start_match(), "the host must wait for the full check");
        guest.stages[0] = Check::Different("b".repeat(64));
        n.checked("guest", &guest);
        assert!(n.can_start_match(), "one stage remains");
        assert!(n.stage_problem(&maps[0]).unwrap().contains("GUEST"));
        assert_eq!(n.proposed_stage(&maps[1]).unwrap().weather, weather);
        assert_eq!(n.rules.enabled_maps, maps);
        assert!(sent(&mut n).is_empty(), "a skipped stage is not a lobby edit");

        let mut profile = n.rules.data();
        profile.proposal = true;
        profile.teams[1][0].username = "GUEST2".into();
        profile.teams[1][0].icon = "icon".into();
        n.state("L", "teams", &profile, None, 0.0);
        assert!(n.can_start_match(), "the host keeps the same replies after a profile update");
        assert!(n.stage_problem(&maps[0]).unwrap().contains("GUEST2"));

        guest.stages[1] = Check::Unsupported;
        n.checked("guest", &guest);
        assert!(!n.can_start_match());
        assert_eq!(n.content_blocker().as_deref(), Some(custom_text::NO_SHARED));
        guest.stages[1] = Check::Available;
        guest.rules[0] = Check::Missing;
        n.checked("guest", &guest);
        assert_eq!(n.content_blocker().as_deref(), Some(custom_text::STAGES_PENDING));
        assert!(n.chat.is_empty(), "a skipped rule needs no warning");
        assert_eq!(n.rule_active(&rule.id), None);
        a.generation += 1;
        a.selected_rules = Some(std::mem::take(&mut a.proposal.rules));
        n.proposed(&a);
        let mut active = Reply { generation: a.generation, stages: reply.stages.clone(), ..Default::default() };
        n.checked("me", &active);
        active.stages[0] = Check::Different("b".repeat(64));
        n.checked("guest", &active);
        assert!(n.can_start_match(), "the missing rule is skipped for this pair");
        assert_eq!(n.rule_active(&rule.id), Some(false));
        assert_eq!(n.selected_rules(), std::slice::from_ref(&rule));
        assert!(sent(&mut n).is_empty(), "a skipped rule is not a lobby edit");
        n.set_maps_with(&maps, &[Weather::DEFAULT; 2]);
        let ClientMessage::LobbyPropose(p) = sent(&mut n).pop().unwrap() else { panic!() };
        assert_eq!(p.rules, std::slice::from_ref(&rule), "stage edits keep the original settings");
        a.proposal.stages = p.stages;
        n.proposed(&a);
        assert!(n.can_start_match(), "the weather echo carries the effective rules only");

        // The guest moves to the spectator seats. The host can run the full rotation again
        // once the new pair has answered, even if the guest still cannot play the rule.
        n.checked("watcher", &active);
        let mut next = n.rules.data();
        next.proposal = true;
        std::mem::swap(&mut next.teams[1][0], &mut next.spectators[0]);
        next.ready[1] = "watcher".into();
        n.state("L", "teams", &next, None, 1.0);
        assert!(!n.can_start_match(), "the old spectator check cannot clear the new pair");
        a.players.clone_from(&n.rules.ready);
        a.proposal.rules = a.selected_rules.take().unwrap();
        a.generation += 1;
        n.proposed(&a);
        reply.generation = a.generation;
        guest.generation = a.generation;
        n.checked("me", &reply);
        n.checked("guest", &guest);
        assert!(!n.can_start_match());
        n.checked("watcher", &reply);
        assert!(n.can_start_match());
        assert!(n.stage_problem(&maps[0]).is_none());
        assert_eq!(n.rule_active(&rule.id), Some(true));
        assert_eq!(n.selected_rules(), std::slice::from_ref(&rule));
        n.start_match(n.rules.enabled_maps.clone());
        assert!(
            matches!(sent(&mut n).as_slice(), [ClientMessage::LobbyStartMatch { maps: Some(m), .. }] if m == &maps)
        );

        n.set_maps(&vec!["map_x".into(); MAX_STAGES + 1]);
        assert!(sent(&mut n).is_empty());
        assert!(n.take_events().contains(&LobbyEvent::Error(LobbyNote::StageLimit)));

        next.busy = true;
        next.teams[0].push(human("late"));
        n.state("L", "joined", &next, None, 2.0);
        assert_eq!(n.rule_active(&rule.id), Some(true), "joining a running set cannot change its rules");
    }

    #[test]
    fn only_the_leader_can_switch_a_shared_stage_off_and_back_on_between_matches() {
        use mvs_protocol::agreement::{Agreement, Check, Reply};
        let mut n = lobby();
        let kind = ModKind::Stage;
        let map = mvs_stage::package::included().map.clone();
        n.set_mod(kind, &map, false);
        assert!(sent(&mut n).is_empty(), "a guest cannot change the room");
        n.rules.leader_id = "me".into();
        n.rules.teams = vec![vec![human("me")], vec![human("guest")]];
        n.rules.ready = vec!["me".into(), "guest".into()];
        n.set_maps(std::slice::from_ref(&map));
        let ClientMessage::LobbyPropose(proposal) = sent(&mut n).pop().unwrap() else { panic!() };
        n.rules.set_maps(std::slice::from_ref(&map));
        let mut state = n.rules.data();
        state.proposal = true;
        let mut a = Agreement {
            generation: 1,
            proposal,
            selected_rules: None,
            players: state.ready.clone(),
            teams: vec![0, 1],
            shape: n.rules.match_shape(),
        };
        let check = |n: &mut NetLobby, a: &Agreement| {
            n.proposed(a);
            let reply = Reply { generation: a.generation, stages: vec![Check::Available], ..Default::default() };
            n.checked("me", &reply);
            n.checked("guest", &reply);
        };
        check(&mut n, &a);
        assert!(n.can_start_match());
        for enabled in [false, true] {
            let was_off = n.mod_disabled(kind, &map);
            n.set_mod(kind, &map, enabled);
            assert_eq!(sent(&mut n), [ClientMessage::LobbySetMod { kind, id: map.clone(), enabled }]);
            assert_eq!(n.mod_disabled(kind, &map), was_off, "wait for the host's echo");
            if enabled {
                state.disabled_mods.clear();
            } else {
                state.disabled_mods.push(ModKey { kind, id: map.clone() });
                state
                    .disabled_mods
                    .extend((1..MAX_DISABLED_MODS).map(|i| ModKey { kind, id: format!("map_stage_{i}") }));
            }
            n.state("L", "mods", &state, None, 1.0);
            if !enabled {
                assert!(n.mod_limit_reached());
                n.set_mod(ModKind::Rule, "another", false);
                assert!(sent(&mut n).is_empty(), "at the limit, only enabling is allowed");
            }
            assert_eq!(n.content_blocker().as_deref(), Some(custom_text::STAGES_PENDING));
            assert_eq!(n.stage_problem(&map).as_deref(), (!enabled).then_some(custom_text::MOD_DISABLED));
            a.generation += 1;
            check(&mut n, &a);
            assert_eq!(n.can_start_match(), enabled);
            assert_eq!(n.content_blocker().as_deref(), (!enabled).then_some(custom_text::NO_SHARED));
            assert_eq!(n.rules.enabled_maps, std::slice::from_ref(&map));
        }
        state.busy = true;
        n.state("L", "teams", &state, None, 2.0);
        n.set_mod(kind, &map, false);
        assert!(sent(&mut n).is_empty(), "the leader cannot change a running match");
    }

    #[test]
    fn a_spectator_leader_waits_during_play_and_rechecks_standard_maps_between_pairs() {
        let mut n = lobby();
        let mut data = n.rules.data();
        data.teams = vec![vec![human("a")], vec![human("b")]];
        data.ready = vec!["a".into(), "b".into()];
        data.spectators = vec![human("me")];
        data.leader_id = "me".into();
        data.options.rotation = true;
        data.busy = true;
        n.state("L", "started", &data, None, 0.0);
        assert!(n.busy && !n.can_start_match());
        data.busy = false;
        data.stop = Some(Default::default());
        n.state("L", "rotation", &data, None, 1.0);
        assert!(!n.busy);
        n.set_maps(&["map_stock".into()]);
        let ClientMessage::LobbyPropose(p) = sent(&mut n).pop().unwrap() else { panic!() };
        assert_eq!(p.stages[0].map, "map_stock");
        assert_eq!(p.stages[0].revision, None);
        assert_eq!(n.content_blocker().as_deref(), Some(custom_text::STAGES_PENDING));
    }

    #[test]
    fn a_promoted_spectator_keeps_the_weather_of_missing_or_different_stages() {
        use mvs_protocol::agreement::{Agreement, Proposal, StageRef};
        use mvs_protocol::weather::{SkyPick, TimePick, Weather};
        let mut n = lobby();
        n.rules.teams = vec![vec![human("a")], vec![human("b")]];
        n.rules.spectators = vec![human("me")];
        n.rules.leader_id = "me".into();
        let bridge = mvs_stage::package::included();
        let maps = vec![bridge.map.clone(), "map_stage_missing".into(), "map_base".into()];
        let kept = Weather::new(TimePick::Night, SkyPick::Clear);
        let rain = Weather::new(TimePick::Day, SkyPick::Rain);
        n.rules.set_maps_with(&maps, &[kept; 3]);
        let stages = maps
            .iter()
            .map(|map| StageRef {
                map: map.clone(),
                weather: kept,
                revision: (map != "map_base").then(|| "b".repeat(64)),
                ..Default::default()
            })
            .collect();
        let mut a = Agreement {
            selected_rules: None,
            generation: 1,
            proposal: Proposal { stages, rules: vec![] },
            players: vec!["a".into(), "b".into()],
            teams: vec![0, 1],
            shape: n.rules.match_shape(),
        };
        n.proposed(&a);
        assert_eq!(n.fixed_weather(&maps[0]), Some(kept));
        assert_eq!(n.fixed_weather(&maps[1]), Some(kept));
        assert_eq!(n.fixed_weather(&maps[2]), None);
        n.set_maps_with(&maps, &[rain; 3]);
        let ClientMessage::LobbyPropose(p) = sent(&mut n).pop().unwrap() else { panic!() };
        assert_eq!(&p.stages[..2], &a.proposal.stages[..2]);
        assert_eq!(p.stages[2].weather, rain);
        a.generation += 1;
        a.proposal.stages[0].revision = Some(bridge.digest.clone());
        n.proposed(&a);
        assert_eq!(n.fixed_weather(&maps[0]), None);
        n.set_maps_with(&maps, &[rain; 3]);
        let ClientMessage::LobbyPropose(p) = sent(&mut n).pop().unwrap() else { panic!() };
        assert_eq!(p.stages[0].weather, rain);
    }

    /// The notes the log gained when the lobby holds `players` and `spectators` at `t`.
    fn noted_at(n: &mut NetLobby, t: f64, players: &[&str], spectators: &[&str]) -> Vec<(String, ChatKind)> {
        n.rules.teams = vec![players.iter().map(|p| human(p)).collect(), Vec::new()];
        n.rules.spectators = spectators.iter().map(|p| human(p)).collect();
        let before = n.chat.len();
        n.note_members(t);
        n.chat[before..].iter().map(|l| (l.from.clone(), l.to)).collect()
    }

    #[test]
    fn a_player_who_goes_to_the_spectators_has_not_left() {
        let mut n = lobby();
        assert_eq!(noted_at(&mut n, 0.0, &["me"], &[]), []);
        assert_eq!(noted_at(&mut n, 100.0, &["me", "a"], &[]), [("a".into(), ChatKind::Joined)]);
        assert_eq!(noted_at(&mut n, 200.0, &["me"], &["a"]), [("a".into(), ChatKind::Spectating)]);
        assert_eq!(noted_at(&mut n, 300.0, &["me", "a"], &[]), [], "one a while");
        assert_eq!(noted_at(&mut n, 400.0, &["me"], &["a"]), []);
        assert_eq!(noted_at(&mut n, 11_000.0, &["me", "a"], &[]), [("a".into(), ChatKind::Playing)]);
        assert_eq!(noted_at(&mut n, 12_000.0, &["me"], &[]), [("a".into(), ChatKind::Left)]);
    }

    #[test]
    fn winner_stays_on_moves_its_line_without_notes() {
        let mut n = lobby();
        n.rules.options.rotation = true;
        noted_at(&mut n, 0.0, &["me", "a"], &["b"]);
        assert_eq!(noted_at(&mut n, 20_000.0, &["me", "b"], &["a"]), []);
        assert_eq!(noted_at(&mut n, 40_000.0, &["me", "b"], &[]), [("a".into(), ChatKind::Left)]);
    }
}
