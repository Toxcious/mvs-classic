//! The host core's JSON messages: every message is `{ t: <name>, ...body }`, one enum variant
//! per name. The core writes `ServerMessage`, the game writes `ClientMessage`; each side reads what it receives from
//! `serde_json::Value` field by field, as a JavaScript handler reads it, so these enums are for writing. A match's
//! binary packets are `match_wire`'s.
//!
//! The wire carries a code instead of the words a player reads (a lobby error, the compatibility note);
//! each game words it in its own UI.

use serde::{Deserialize, Serialize};

use crate::agreement::{Agreement, MatchContent, Proposal, Reply};
use crate::fighters::{FighterRow, LobbyMods, ModKind, ModRow};
use crate::loadout::NetLoadout;
use crate::lobby_rules::{LobbyData, LobbyPlayer, LobbyStyle};
use crate::match_server::{ServerMs, SignedNews, TicketMatch};
use crate::names::{clean_lobby_name, clean_name};
use crate::online::{MatchStartMsg, PlayerCosmetics, PmBegin, PmPick, QueueFoundMsg, QueueMode, QueueParty};
use crate::profile::{MatchRecord, MatchReportPlayer, ProfileWire, TrackerCounts};
use crate::setup::MatchSetupWire;

/// A lobby setting's value as `lobby.setOption` carries it: a bool row's true or false, a set row's bits, the
/// Chaos Wheel's choices.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OptionWire {
    Bool(bool),
    Number(u32),
    Wheel(crate::lobby_rules::WheelOptions),
    Dodge(crate::lobby_rules::DodgeOptions),
    Physics(mvs_mutators::Physics),
}

/// What a game sends the host core.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ClientMessage {
    /// Comes online under this name, or takes a new one; `proto` the game's PROTOCOL (another is refused), `app` its
    /// release version. Who the player is comes from the link, never from the message. The net service adds, never
    /// the game's own menus: `epic` this game's Epic product user id while Epic is signed in, `rtt` its smallest round
    /// trip to the relay (ms), `direct` the player's Direct connections setting (a match's path, `crate::path`).
    /// (the port's own) `rematch`: the game takes a custom lobby match's rematch vote (`MatchStartMsg::vote`);
    /// absent, an older game's (its lobby matches end with none).
    /// `servers`: every match server the player allows that answered, the relay itself among them when it is allowed,
    /// with the round trip to each (`crate::match_server`); absent, an older game's: the relay alone.
    #[serde(rename = "hello")]
    Hello {
        proto: u32,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        app: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        epic: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rtt: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        direct: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rematch: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        servers: Option<Vec<ServerMs>>,
    },
    /// The hello's `servers` and `epic` again, when either changed after it ('': signed out there).
    #[serde(rename = "srv.list")]
    SrvList {
        servers: Vec<ServerMs>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        epic: Option<String>,
    },
    /// The game has its seat on the match server of a srv.open.
    #[serde(rename = "srv.ready")]
    SrvReady { ticket: String },
    /// The match server of a srv.open cannot be reached or refused: the core takes the next way.
    #[serde(rename = "srv.failed")]
    SrvFailed { ticket: String, why: String },
    /// The game has lost the match server of the match it plays.
    #[serde(rename = "srv.lost")]
    SrvLost { ticket: String },
    /// The match server's news of a slot, passed on as it signed them.
    #[serde(rename = "srv.news")]
    SrvNews { news: SignedNews },
    #[serde(rename = "profile.icon")]
    ProfileIcon { icon: String },
    #[serde(rename = "ping")]
    Ping { n: u32 },
    #[serde(rename = "lobby.enter")]
    LobbyEnter {
        compat: String,
        #[serde(default, deserialize_with = "crate::fighters::read_rows", skip_serializing_if = "Vec::is_empty")]
        fighters: Vec<FighterRow>,
        #[serde(default, deserialize_with = "crate::fighters::read_mods", skip_serializing_if = "LobbyMods::is_empty")]
        mods: LobbyMods,
    },
    #[serde(rename = "lobby.join")]
    LobbyJoin {
        lobby: String,
        compat: String,
        #[serde(default, deserialize_with = "crate::fighters::read_rows", skip_serializing_if = "Vec::is_empty")]
        fighters: Vec<FighterRow>,
        #[serde(default, deserialize_with = "crate::fighters::read_mods", skip_serializing_if = "LobbyMods::is_empty")]
        mods: LobbyMods,
    },
    #[serde(rename = "lobby.leave")]
    LobbyLeave,
    #[serde(rename = "lobby.joinTeam")]
    LobbyJoinTeam { team: u32 },
    /// JoinSpectators: the sender leaves its team for the spectators.
    #[serde(rename = "lobby.joinSpectators")]
    LobbyJoinSpectators,
    /// JoinPlayers: the sender, a spectator, takes a player's place.
    #[serde(rename = "lobby.joinPlayers")]
    LobbyJoinPlayers,
    #[serde(rename = "lobby.setReady")]
    LobbySetReady { on: bool, revision: u64 },
    /// (the port's own) The Winner Stays On rule: the sender steps out of the line (`on`, it only watches) or back in.
    #[serde(rename = "lobby.sitOut")]
    LobbySitOut { on: bool },
    #[serde(rename = "lobby.setTeamStyle")]
    LobbySetTeamStyle { style: LobbyStyle },
    #[serde(rename = "lobby.setMatchDuration")]
    LobbySetMatchDuration { sec: u32 },
    #[serde(rename = "lobby.setNumRingoutsForWin")]
    LobbySetNumRingoutsForWin { n: u32 },
    #[serde(rename = "lobby.setAllowHazards")]
    LobbySetAllowHazards { on: bool },
    /// Admit or exclude a mod in this room only. The leader never changes installed files.
    #[serde(rename = "lobby.setMod")]
    LobbySetMod { kind: ModKind, id: String, enabled: bool },
    #[serde(rename = "lobby.propose")]
    LobbyPropose(Proposal),
    #[serde(rename = "lobby.check")]
    LobbyCheck(Reply),
    #[serde(rename = "lobby.setMaps")]
    /// (the port's own) `weathers`: the leader's weather pick of each map, by its index in `maps`
    /// (`LobbyRules::set_maps_with`). A map with no entry (`weathers` absent, or shorter than `maps`) keeps the pick
    /// it had (Default for a map not enabled before); an entry that does not read is Default. The host core and
    /// `set_maps_with` both follow this.
    LobbySetMaps {
        maps: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weathers: Option<Vec<crate::weather::Weather>>,
    },
    /// (the port's own) The leader's name of the game ('' clears it): shown as the lobby's title and in the custom
    /// games list. An older host core does not know the message and drops it.
    #[serde(rename = "lobby.setName")]
    LobbySetName { name: String },
    /// One of the lobby's own settings (`lobby_rules::OptionKey`, by its key): the leader's.
    #[serde(rename = "lobby.setOption")]
    LobbySetOption {
        key: String,
        value: OptionWire,
        /// Match order for edits containing individual overrides. Reject a stale edit after a seat change.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        slots: Vec<String>,
    },
    #[serde(rename = "lobby.addBot")]
    LobbyAddBot { team: u32, character: String, skin: String, difficulty: i32 },
    #[serde(rename = "lobby.updateSettingsForBot")]
    LobbyUpdateSettingsForBot { id: String, character: String, difficulty: i32, skin: String },
    #[serde(rename = "lobby.kickPlayer")]
    LobbyKickPlayer { id: String },
    #[serde(rename = "lobby.promoteNewLeader")]
    LobbyPromoteNewLeader { id: String },
    /// `maps`: the enabled maps the match may draw from, the leader's game's `LobbyRules::match_maps` (the maps'
    /// rotations and a big match's stages are known to the games only); absent (an older game): every enabled map.
    /// `shape`: the match shape those maps were judged for (`LobbyRules::match_shape` in the leader's copy of the
    /// lobby); the core refuses the start when the lobby's shape now differs (`LobbyRules::start_shape_holds`), absent
    /// (an older game): not checked. Not a protocol bump: an older core ignores the field.
    #[serde(rename = "lobby.startMatch")]
    LobbyStartMatch {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        maps: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shape: Option<crate::lobby_rules::MatchShape>,
    },
    /// `draw`: a random whole number in [0, 2^32) the game draws for each join; the core combines every human's into
    /// the found match's draws. `party`: the sender queues with its party. `rtt`: the game's smallest round trip to the relay (ms),
    /// one of those the relay's queue core pairs by (`crate::pairing`); None: not known.
    #[serde(rename = "queue.join")]
    QueueJoin {
        modes: Vec<QueueMode>,
        character: String,
        skin: String,
        compat: String,
        #[serde(default, deserialize_with = "crate::fighters::read_rows", skip_serializing_if = "Vec::is_empty")]
        fighters: Vec<FighterRow>,
        #[serde(default, deserialize_with = "crate::queue_rules::read_stages", skip_serializing_if = "Vec::is_empty")]
        stages: Vec<crate::queue_rules::QueueStage>,
        /// Counts of the base pools, in QUEUE_MODES order. Omitted without external stages.
        #[serde(default, skip_serializing_if = "crate::queue_rules::no_stock")]
        stock: [u16; 4],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        loadout: Option<NetLoadout>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        backup: Option<Box<crate::online::QueueBackup>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        draw: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        party: Option<QueueParty>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rtt: Option<u32>,
    },
    /// The sender invited this id to the lobby: a lobby whose invitedOnly option is on lets in only the ids its
    /// members invited. `spectator` (InvitePlayerToCurrentCustomGameLobby's IsSpectator): the id's join lands in the
    /// spectators.
    #[serde(rename = "lobby.invite")]
    LobbyInvite {
        id: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        spectator: bool,
    },
    #[serde(rename = "queue.cancel")]
    QueueCancel,
    #[serde(rename = "pm.preview")]
    PmPreview {
        character: String,
        skin: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        loadout: Option<NetLoadout>,
    },
    #[serde(rename = "pm.lock")]
    PmLock {
        character: String,
        skin: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        loadout: Option<NetLoadout>,
    },
    #[serde(rename = "pm.perks")]
    PmPerks { perks: Vec<String> },
    /// (the port's own message) The sender's four perk slots ('' an empty one) while it picks, before its pm.perks:
    /// at the perk page's entry and at each pick or clear (HandlePerkSelected / HandlePerksSelected, UI_PreMatch
    /// PM@116010-117183). The core passes it on to the sender's human team-mates alone (the ally preview,
    /// OnPreviewPerksToAlly). A core that does not know it ignores it.
    #[serde(rename = "pm.perkPreview")]
    PmPerkPreview { perks: Vec<String> },
    #[serde(rename = "pm.leave")]
    PmLeave,
    #[serde(rename = "match.loaded")]
    MatchLoaded,
    #[serde(rename = "match.desync")]
    MatchDesync {
        tick: u32,
        slot: u32,
        mine: u32,
        theirs: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        config: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        statics: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        build: Option<String>,
    },
    /// `players`: every slot's numbers as the sender's sim saw them, for the match record; `map` the MapData name it
    /// played on.
    #[serde(rename = "match.result")]
    MatchResult {
        team: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        players: Option<Vec<MatchReportPlayer>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        map: Option<String>,
    },
    /// Another player's profile: `id` a player of this session.
    #[serde(rename = "profile.get")]
    ProfileGet { id: String },
    /// The answer to profile.ask: this player's own profile (None: none to give) for the asker `to`.
    #[serde(rename = "profile.tell")]
    ProfileTell { to: String, profile: Option<ProfileWire> },
    /// The sender's rematch vote in a queue set or (the port's own) after a lobby match whose start had `vote`, the
    /// first one only.
    #[serde(rename = "match.vote")]
    MatchVote { yes: bool },
    #[serde(rename = "match.leave")]
    MatchLeave,
    /// A chat message: in a going match `all` says all chat (else the sender's team), in the custom lobby's screen
    /// it goes to the lobby.
    #[serde(rename = "chat")]
    Chat { text: String, all: bool },
    /// A toast at the podium for `to`, a human of the sender's last match.record.
    #[serde(rename = "toast")]
    Toast { to: String },
    /// A path's measure (`crate::path`): the sender's round trip to the relay (ms) and to each other human of the
    /// path.peers.
    #[serde(rename = "path.report")]
    PathReport {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        relay: Option<u32>,
        peers: Vec<PathLink>,
    },
    /// The news of a slot of the match this game's app referees (from the referee's game alone).
    #[serde(rename = "ref.news")]
    RefNews { r#match: u32, slot: u32, news: RefNewsWire },
    /// A game of a match a player's app referees has had no ruled packet for `match_wire::RESUME_MS`: the referee is
    /// lost.
    #[serde(rename = "ref.lost")]
    RefLost { r#match: u32 },
}

/// One link of a path.report: the other human's slot, the smallest round trip measured to it (ms; None: the link did
/// not stand), and whether the link went through Epic's relays (None: not known).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathLink {
    pub slot: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtt: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relayed: Option<bool>,
}

/// A slot's news in ref.news (`referee::SlotNews`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RefNewsWire {
    Away,
    Back,
    Gone,
}

/// A human of a path's match: its slot and its Epic product user id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathPeer {
    pub slot: u32,
    pub epic: String,
}

/// Who a chat message went to (`ServerMessage::Chat`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatTo {
    Team,
    All,
    Lobby,
}

/// Why the host core closed a player's link, or ended its session: what its link's last word (a guest's FRAME_BYE)
/// carries (a code: the words a player reads are the UI's), and the core's log line (`log_name`). Each code's doc
/// quotes its text.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum HostWhy {
    /// 'host left': the hosting player's link is gone, or (a custom session) they left its lobby.
    HostLeft,
    /// 'kicked': the lobby's leader kicked the player (the owner closes the link).
    Kicked,
    /// 'replaced': a second link of the same player id took this one's place.
    Replaced,
    /// 'protocol': a hello of another PROTOCOL.
    Protocol,
    /// 'not invited': a lobby.join while the lobby's invitedOnly option is on, by nobody invited.
    NotInvited,
    /// 'message too big': a message over MAX_MESSAGE bytes (a profile.tell over its own cap).
    MessageTooBig,
    /// 'too many messages': past the link's message budget.
    TooManyMessages,
    /// 'link error': the link's send failed.
    LinkError,
    /// 'ended': a link that came after the session's end.
    Ended,
    /// The session's owner ended it (Core::end): its own text.
    Owner { text: String },
}

impl HostWhy {
    /// The code's name in the core's log lines only (`dropped <name> <why>`, `session over: <why>`), the log's
    /// words; never shown to a player.
    pub fn log_name(&self) -> &str {
        match self {
            HostWhy::HostLeft => "host left",
            HostWhy::Kicked => "kicked",
            HostWhy::Replaced => "replaced",
            HostWhy::Protocol => "protocol",
            HostWhy::NotInvited => "not invited",
            HostWhy::MessageTooBig => "message too big",
            HostWhy::TooManyMessages => "too many messages",
            HostWhy::LinkError => "link error",
            HostWhy::Ended => "ended",
            HostWhy::Owner { text } => text,
        }
    }
}

/// Why a match ended for a peer (match.left). Rematch: the set's next game took the leaver out of this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeftWhy {
    #[serde(rename = "left")]
    Left,
    #[serde(rename = "disconnected")]
    Disconnected,
    #[serde(rename = "load timeout")]
    LoadTimeout,
    #[serde(rename = "too long")]
    TooLong,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "local match")]
    LocalMatch,
    #[serde(rename = "rematch")]
    Rematch,
}

/// Why the core refused a hello (refused): another PROTOCOL.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusedWhy {
    Protocol,
}

/// Why a lobby did not let a player in (lobby.refused): its invitedOnly option is on and nobody in it invited them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LobbyRefusedWhy {
    #[serde(rename = "invitedOnly")]
    InvitedOnly,
}

/// What a lobby request ran into (lobby.error), worded by the game. The compatibility codes come with the other
/// player's `name`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LobbyErrorWhy {
    /// The sender is in the queue or a found match and asks for a lobby.
    QueuedSelf,
    /// No lobby to join: none yet, a queue session's, or one the joiner was kicked from.
    NoLobby,
    LobbyFull,
    /// The join carried no usable compatibility id.
    CompatMissing,
    /// The two games were made from different builds, game code or importers, with no release order to go by.
    CompatDiffers,
    /// The receiver's game is the older release: it updates.
    CompatMineOlder,
    /// The other player's game is the older release: they update.
    CompatTheirsOlder,
    /// The enabled fighters are invalid or differ from the lobby's.
    Fighters,
}

/// Why a queue.state is off. The values are the codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QueueWhy {
    /// A queue.join without a usable compatibility id.
    Compat,
    /// The enabled fighters are invalid or differ from this player's pending search.
    Fighters,
    /// The party's join is not one (its list, or a mode it cannot play).
    Party,
    /// The party's members did not all join within PARTY_WAIT_MS.
    PartyLate,
    /// The ticket's players share no way of playing a match: no match server all of them have on, and not all on Epic
    /// (`crate::pairing`). Said only to a game whose hello named its servers; an older one is told Party.
    NoServer,
    /// A player of the found match left it before its pre-match began (`name` the leaver's).
    Left,
    Error,
    Cancel,
}

/// Why a pre-match ended (pm.end): a player left it (`name`), or a step of its record failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PmEndWhy {
    Left,
    Error,
}

/// A pre-match's every pick at its reveal (pm.all).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PmAll {
    pub picks: Vec<Option<PmPick>>,
    pub map: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<MatchContent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map_pick: Option<u32>,
    pub cosmetics: Vec<Option<PlayerCosmetics>>,
}

/// What the host core sends a game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ServerMessage {
    /// The first message on every connection: the host's PROTOCOL and its name.
    #[serde(rename = "server")]
    Server { proto: u32, name: String },
    /// The connection is closed: a hello of another PROTOCOL (`server` the host's own).
    #[serde(rename = "refused")]
    Refused { why: RefusedWhy, server: u32 },
    #[serde(rename = "welcome")]
    Welcome { id: String, name: String },
    #[serde(rename = "name.taken")]
    NameTaken { name: String },
    #[serde(rename = "name.refused")]
    NameRefused { name: String },
    #[serde(rename = "replaced")]
    Replaced,
    /// The ping's `n` as it came.
    #[serde(rename = "pong")]
    Pong { n: serde_json::Value },
    /// A host's own line to its players: the hosting player's text, not the game's words (no core sends one).
    #[serde(rename = "notice")]
    Notice { text: String },
    #[serde(rename = "lobby.state")]
    LobbyState {
        id: String,
        ev: String,
        data: LobbyData,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        who: Option<LobbyPlayer>,
    },
    #[serde(rename = "lobby.agreement")]
    LobbyAgreement(Agreement),
    #[serde(rename = "lobby.checked")]
    LobbyChecked { id: String, reply: Reply },
    #[serde(rename = "lobby.kicked")]
    LobbyKicked,
    /// The lobby did not let this player in; the connection closes after it.
    #[serde(rename = "lobby.refused")]
    LobbyRefused { why: LobbyRefusedWhy },
    /// `name`: the other player's, with a compatibility code.
    #[serde(rename = "lobby.error")]
    LobbyError {
        why: LobbyErrorWhy,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// A member's display inventory. The game checks actual selections separately.
    #[serde(rename = "lobby.mods")]
    LobbyMods { id: String, fighters: Vec<ModRow>, mods: LobbyMods },
    #[serde(rename = "lobby.startFailed")]
    LobbyStartFailed,
    #[serde(rename = "queue.state")]
    QueueState {
        on: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<QueueWhy>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    #[serde(rename = "queue.found")]
    QueueFound(QueueFoundMsg),
    #[serde(rename = "pm.begin")]
    PmBegin(PmBegin),
    #[serde(rename = "pm.preview")]
    PmPreview { character: String, skin: String, slot: u32 },
    #[serde(rename = "pm.locked")]
    PmLocked {
        character: String,
        skin: String,
        slot: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cosmetics: Option<PlayerCosmetics>,
    },
    #[serde(rename = "pm.all")]
    PmAll(PmAll),
    #[serde(rename = "pm.ready")]
    PmReady { slot: u32 },
    /// (the port's own message) A team-mate's perk slots while it picks (pm.perkPreview as the core checked them),
    /// to the sender's human team-mates only. A game that does not know it drops it whole.
    #[serde(rename = "pm.perkPreview")]
    PmPerkPreview { slot: u32, perks: Vec<String> },
    #[serde(rename = "pm.end")]
    PmEnd { why: PmEndWhy, name: String },
    #[serde(rename = "match.start")]
    MatchStart(MatchStartMsg<MatchSetupWire>),
    /// The match starts `in` ms from now; `peers` each slot's player id ('' or past its end: a bot); `referee` the id
    /// of the player whose app referees the match: every human's game sends its packets there. `secret`, on a match
    /// server's match: what starts it there (`crate::match_server`), to its players alone.
    #[serde(rename = "match.go")]
    MatchGo {
        #[serde(rename = "in")]
        in_ms: u32,
        peers: Vec<String>,
        referee: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        secret: Option<String>,
    },
    /// A peer left (`slot`, -1: the match is ended for all); `tick` is 0 (the referee's streams say where the
    /// leaver's inputs end).
    #[serde(rename = "match.left")]
    MatchLeft { slot: i32, why: LeftWhy, tick: u32 },
    #[serde(rename = "match.desync")]
    MatchDesync { slot: u32 },
    /// A human of the match is away (`away`: its link dropped) or back.
    #[serde(rename = "match.away")]
    MatchAway { slot: u32, away: bool },
    /// A rematch vote of a queue set or of a lobby match's end, a human's or a bot's, to all.
    #[serde(rename = "match.votes")]
    MatchVotes { slot: u32, yes: bool },
    /// A queue set's game decided: `wins` by team, `game` the games played; `rematch` true on every slot's yes. A
    /// lobby match's vote ends with one too (its `wins` the lobby's matches since its start, never deciding).
    #[serde(rename = "match.set")]
    MatchSet { rematch: bool, wins: Vec<u32>, game: u32 },
    /// The answer to profile.get: None for an id not in the session, or no answer in time.
    #[serde(rename = "profile")]
    Profile { id: String, profile: Option<ProfileWire> },
    /// Another player of the session (`from`) asks for this player's profile: answered with profile.tell.
    #[serde(rename = "profile.ask")]
    ProfileAsk { from: String },
    /// A finished match's record, to each of its humans: `game` the set's game (1 for a custom match), `totals`
    /// whether the receiver's lifetime counts take it, `trackers` the receiver's stat-tracker gain, `left` the
    /// receiver left before its end.
    #[serde(rename = "match.record")]
    MatchRecord {
        record: MatchRecord,
        game: u32,
        totals: bool,
        trackers: Option<TrackerCounts>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        left: Option<bool>,
    },
    /// Another player's chat message (`from` the sender's id); the sender gets none back.
    #[serde(rename = "chat")]
    Chat { from: String, to: ChatTo, text: String },
    /// Another player toasted this one at the podium.
    #[serde(rename = "toast")]
    Toast { from: String, name: String },
    /// A path's measure starts (`crate::path`), with pm.begin or queue.found: the other humans to ping over Epic;
    /// `direct` a custom lobby whose humans all have Direct connections on. To a spectator of a match that a human's
    /// app referees, just before its match.go: the referee alone, never `direct`, and its pm.path at once after it
    /// (nothing is measured). `wait`: how long the core waits for the reports (ms); None from a core that does not say
    /// (`path::PATH_WAIT_UNSAID_MS`), and to a spectator.
    #[serde(rename = "path.peers")]
    PathPeers {
        peers: Vec<PathPeer>,
        direct: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wait: Option<u32>,
    },
    /// The path chosen, to every human: `referee` its slot (-1: the relay), `ms` by slot the round trip to the
    /// referee (0 the referee's own, None a bot or not known), `far` by slot past `path::FAR_ONE_WAY_MS` on every way.
    /// A spectator's (after its path.peers): `ms` and `far` empty. `server`: the match server that referees it, when it
    /// is not the relay itself (`referee` -1). Sent again when a way failed and another was taken.
    #[serde(rename = "pm.path")]
    PmPath {
        referee: i32,
        ms: Vec<Option<u32>>,
        far: Vec<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        server: Option<String>,
    },
    /// The match is on the match server with this id: take a seat there (`crate::match_server`), a spectator's with
    /// `watcher`, and say srv.ready or srv.failed.
    #[serde(rename = "srv.open")]
    SrvOpen {
        server: String,
        r#match: TicketMatch,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        watcher: bool,
    },
    /// The core has done with a srv.open's match: it is over, or another way was taken.
    #[serde(rename = "srv.end")]
    SrvEnd { ticket: String },
    /// To the game whose app referees the match: it goes `in` ms from now, with these humans, in a match of `slots`
    /// slots (its bots' among them: the length of its input headers, `crate::match_wire::input_header`, which the
    /// humans alone do not tell).
    #[serde(rename = "ref.go")]
    RefGo {
        r#match: u32,
        #[serde(rename = "in")]
        in_ms: u32,
        humans: Vec<PathPeer>,
        slots: u32,
        /// The match's spectators: `slot` the watcher index, `epic` its product user id.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        watchers: Vec<PathPeer>,
        /// (the port's own) A spectator can join the match under way (a lobby's): the referee keeps its streams
        /// whole (`crate::referee::Referee::keep_streams`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        watchable: bool,
    },
    /// To the referee's game: a human left the match.
    #[serde(rename = "ref.left")]
    RefLeft { r#match: u32, slot: u32 },
    /// (the port's own) To the referee's game: a spectator joined the match under way, `watcher.slot` its watcher index
    /// (one at that index before it is replaced): it is sent the streams from their start.
    #[serde(rename = "ref.watch")]
    RefWatch { r#match: u32, watcher: PathPeer },
    /// To the referee's game: the match is over.
    #[serde(rename = "ref.end")]
    RefEnd { r#match: u32 },
}

impl ClientMessage {
    /// The message as its JSON text.
    pub fn text(&self) -> String {
        serde_json::to_string(self).expect("a client message is always JSON")
    }
}

impl ServerMessage {
    /// The message as its JSON text.
    pub fn text(&self) -> String {
        serde_json::to_string(self).expect("a server message is always JSON")
    }

    /// Every player name the message carries, through [`clean_name`]: a host core is
    /// another player's process (the queue's host a stranger), so a game shows no name as the host wrote it.
    pub fn clean_names(&mut self) {
        fn clean(s: &mut String) {
            *s = clean_name(s);
        }
        fn record(r: &mut MatchRecord) {
            r.players.iter_mut().for_each(|p| clean(&mut p.name));
        }
        match self {
            ServerMessage::Server { name, .. }
            | ServerMessage::Welcome { name, .. }
            | ServerMessage::NameTaken { name }
            | ServerMessage::NameRefused { name }
            | ServerMessage::PmEnd { name, .. }
            | ServerMessage::Toast { name, .. } => clean(name),
            ServerMessage::LobbyError { name, .. } | ServerMessage::QueueState { name, .. } => {
                name.iter_mut().for_each(clean);
            }
            ServerMessage::LobbyState { data, who, .. } => {
                data.name = clean_lobby_name(&data.name);
                let rows = data.teams.iter_mut().flatten().chain(data.spectators.iter_mut()).chain(who.iter_mut());
                rows.for_each(|p| clean(&mut p.username));
            }
            ServerMessage::QueueFound(f) => f.players.iter_mut().for_each(|p| clean(&mut p.name)),
            ServerMessage::PmBegin(b) => {
                b.players.iter_mut().for_each(|p| clean(&mut p.name));
            }
            ServerMessage::LobbyMods { fighters, mods, .. } => mods.check_report(fighters),
            ServerMessage::MatchStart(s) => {
                s.usernames.iter_mut().for_each(clean);
                s.setup.spectators.iter_mut().for_each(|p| clean(&mut p.username));
            }
            ServerMessage::MatchRecord { record: r, .. } => record(r),
            ServerMessage::Profile { profile: Some(p), .. } => {
                clean(&mut p.name);
                p.matches.iter_mut().for_each(record);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// pm.perkPreview both ways, and a type the enum does not know fails to read (the game drops it whole, as a
    /// game of an older release drops pm.perkPreview).
    #[test]
    fn a_perk_preview_and_an_unknown_type() {
        let up = ClientMessage::PmPerkPreview { perks: vec!["Perk_A".into(), String::new()] };
        let t = up.text();
        assert_eq!(t, r#"{"t":"pm.perkPreview","perks":["Perk_A",""]}"#);
        assert_eq!(serde_json::from_str::<ClientMessage>(&t).unwrap(), up);
        let down = ServerMessage::PmPerkPreview { slot: 2, perks: vec!["Perk_A".into()] };
        let t = down.text();
        assert_eq!(t, r#"{"t":"pm.perkPreview","slot":2,"perks":["Perk_A"]}"#);
        assert_eq!(serde_json::from_str::<ServerMessage>(&t).unwrap(), down);
        assert!(serde_json::from_str::<ServerMessage>(r#"{"t":"pm.somethingNew","slot":1}"#).is_err());
    }

    #[test]
    fn a_full_room_physics_edit_fits_the_normal_host_message_limit() {
        use mvs_mutators::Physics;
        let mut p = Physics::default();
        for scope in 1..=12 {
            let team = 0;
            let v = if scope <= 4 { 150 } else { 200 };
            p = p.with_scope(scope, team, Physics { gravity: v, size: v, speed: v, ..p.scoped(scope, team) });
            assert!(p.has_scope(scope));
        }
        let edit = ClientMessage::LobbySetOption {
            key: "physics".into(),
            value: OptionWire::Physics(p),
            slots: (0..8).map(|i| format!("{i:064}")).collect(),
        };
        let text = edit.text();
        assert!(text.len() <= 4096, "{} bytes", text.len());
        assert_eq!(serde_json::from_str::<ClientMessage>(&text).unwrap(), edit);
    }

    #[test]
    fn names_and_bodies() {
        assert_eq!(ClientMessage::LobbyLeave.text(), r#"{"t":"lobby.leave"}"#);
        assert_eq!(
            ClientMessage::LobbySetOption { key: "mutator".into(), value: OptionWire::Number(3), slots: vec![] }.text(),
            r#"{"t":"lobby.setOption","key":"mutator","value":3}"#
        );
        assert_eq!(
            ClientMessage::LobbySetName { name: "Brawl".into() }.text(),
            r#"{"t":"lobby.setName","name":"Brawl"}"#
        );
        assert_eq!(
            ServerMessage::MatchLeft { slot: -1, why: LeftWhy::LoadTimeout, tick: 0 }.text(),
            r#"{"t":"match.left","slot":-1,"why":"load timeout","tick":0}"#
        );
        assert_eq!(
            ServerMessage::QueueState { on: false, why: Some(QueueWhy::PartyLate), name: None }.text(),
            r#"{"t":"queue.state","on":false,"why":"partyLate"}"#
        );
        assert_eq!(
            ServerMessage::LobbyError { why: LobbyErrorWhy::CompatMineOlder, name: Some("Ann".into()) }.text(),
            r#"{"t":"lobby.error","why":"compat_mine_older","name":"Ann"}"#
        );
        assert_eq!(
            ServerMessage::MatchGo { in_ms: 3000, peers: vec!["a".into()], referee: "a".into(), secret: None }.text(),
            r#"{"t":"match.go","in":3000,"peers":["a"],"referee":"a"}"#
        );
        let back: ServerMessage = serde_json::from_str(r#"{"t":"profile","id":"x","profile":null}"#).unwrap();
        assert_eq!(back, ServerMessage::Profile { id: "x".into(), profile: None });
    }

    #[test]
    fn custom_fighter_messages() {
        let row = |page: &str| FighterRow {
            id: "mod.ann.fox".into(),
            name: "Fox".into(),
            version: 2,
            page: page.into(),
            play: "a".repeat(64),
        };
        let vanilla =
            ClientMessage::LobbyEnter { compat: "a".into(), fighters: Vec::new(), mods: LobbyMods::default() };
        assert_eq!(vanilla.text(), r#"{"t":"lobby.enter","compat":"a"}"#);
        assert_eq!(serde_json::from_str::<ClientMessage>(&vanilla.text()).unwrap(), vanilla);
        assert_eq!(
            ServerMessage::LobbyError { why: LobbyErrorWhy::Fighters, name: None }.text(),
            r#"{"t":"lobby.error","why":"fighters"}"#
        );
        assert_eq!(
            ServerMessage::QueueState { on: false, why: Some(QueueWhy::Fighters), name: None }.text(),
            r#"{"t":"queue.state","on":false,"why":"fighters"}"#
        );
        let play = "a".repeat(64);
        let up = ClientMessage::LobbyEnter { compat: "a".into(), fighters: vec![row("")], mods: LobbyMods::default() };
        let json = format!(r#"{{"id":"mod.ann.fox","name":"Fox","version":2,"play":"{play}"}}"#);
        assert_eq!(up.text(), format!(r#"{{"t":"lobby.enter","compat":"a","fighters":[{json}]}}"#));
        assert_eq!(serde_json::from_str::<ClientMessage>(&up.text()).unwrap(), up);
        let mut down = ServerMessage::LobbyMods {
            id: "a".into(),
            fighters: vec![ModRow::new("mod.ann.fox", "Fox", &play)],
            mods: LobbyMods::default(),
        };
        assert_eq!(serde_json::from_str::<ServerMessage>(&down.text()).unwrap(), down);
        let ServerMessage::LobbyMods { fighters, .. } = &mut down else { unreachable!() };
        fighters[0].name.push('\n');
        down.clean_names();
        assert!(matches!(down, ServerMessage::LobbyMods {fighters, ..} if fighters.is_empty()));
    }

    #[test]
    fn a_path_s_messages() {
        let hello = ClientMessage::Hello {
            proto: 26,
            name: "A".into(),
            icon: None,
            app: "1".into(),
            epic: Some("e1".into()),
            rtt: Some(80),
            direct: Some(false),
            rematch: None,
            servers: None,
        };
        assert_eq!(
            hello.text(),
            r#"{"t":"hello","proto":26,"name":"A","app":"1","epic":"e1","rtt":80,"direct":false}"#
        );
        let old: ClientMessage = serde_json::from_str(r#"{"t":"hello","proto":26,"name":"A","app":"1"}"#).unwrap();
        assert!(matches!(
            old,
            ClientMessage::Hello { epic: None, rtt: None, direct: None, rematch: None, servers: None, .. }
        ));
        let report = ClientMessage::PathReport {
            relay: Some(90),
            peers: vec![
                PathLink { slot: 1, rtt: Some(30), relayed: Some(true) },
                PathLink { slot: 2, rtt: None, relayed: None },
            ],
        };
        let t = report.text();
        assert_eq!(t, r#"{"t":"path.report","relay":90,"peers":[{"slot":1,"rtt":30,"relayed":true},{"slot":2}]}"#);
        assert_eq!(serde_json::from_str::<ClientMessage>(&t).unwrap(), report);
        assert_eq!(
            ClientMessage::RefNews { r#match: 3, slot: 1, news: RefNewsWire::Gone }.text(),
            r#"{"t":"ref.news","match":3,"slot":1,"news":"gone"}"#
        );
        assert_eq!(ClientMessage::RefLost { r#match: 3 }.text(), r#"{"t":"ref.lost","match":3}"#);
        let peers = vec![PathPeer { slot: 0, epic: "e0".into() }];
        assert_eq!(
            ServerMessage::PathPeers { peers: peers.clone(), direct: true, wait: Some(10000) }.text(),
            r#"{"t":"path.peers","peers":[{"slot":0,"epic":"e0"}],"direct":true,"wait":10000}"#
        );
        let unsaid = ServerMessage::PathPeers { peers: peers.clone(), direct: true, wait: None };
        assert_eq!(unsaid.text(), r#"{"t":"path.peers","peers":[{"slot":0,"epic":"e0"}],"direct":true}"#);
        assert_eq!(serde_json::from_str::<ServerMessage>(&unsaid.text()).unwrap(), unsaid);
        let path = ServerMessage::PmPath { referee: -1, ms: vec![Some(0), None], far: vec![false, true], server: None };
        assert_eq!(path.text(), r#"{"t":"pm.path","referee":-1,"ms":[0,null],"far":[false,true]}"#);
        let go = ServerMessage::RefGo {
            r#match: 2,
            in_ms: 250,
            humans: peers,
            slots: 6,
            watchers: Vec::new(),
            watchable: false,
        };
        let t = go.text();
        assert_eq!(t, r#"{"t":"ref.go","match":2,"in":250,"humans":[{"slot":0,"epic":"e0"}],"slots":6}"#);
        assert_eq!(serde_json::from_str::<ServerMessage>(&t).unwrap(), go);
        let watched = ServerMessage::RefGo {
            r#match: 2,
            in_ms: 250,
            humans: vec![],
            slots: 6,
            watchers: vec![],
            watchable: true,
        };
        assert_eq!(watched.text(), r#"{"t":"ref.go","match":2,"in":250,"humans":[],"slots":6,"watchable":true}"#);
        assert_eq!(ClientMessage::LobbyJoinSpectators.text(), r#"{"t":"lobby.joinSpectators"}"#);
        assert_eq!(ClientMessage::LobbyJoinPlayers.text(), r#"{"t":"lobby.joinPlayers"}"#);
        assert_eq!(
            ClientMessage::LobbyInvite { id: "a".into(), spectator: false }.text(),
            r#"{"t":"lobby.invite","id":"a"}"#
        );
        assert_eq!(
            ClientMessage::LobbyInvite { id: "a".into(), spectator: true }.text(),
            r#"{"t":"lobby.invite","id":"a","spectator":true}"#
        );
        assert_eq!(ServerMessage::RefLeft { r#match: 2, slot: 1 }.text(), r#"{"t":"ref.left","match":2,"slot":1}"#);
        assert_eq!(ServerMessage::RefEnd { r#match: 2 }.text(), r#"{"t":"ref.end","match":2}"#);
        let watch = ServerMessage::RefWatch { r#match: 2, watcher: PathPeer { slot: 1, epic: "e3".into() } };
        let t = watch.text();
        assert_eq!(t, r#"{"t":"ref.watch","match":2,"watcher":{"slot":1,"epic":"e3"}}"#);
        assert_eq!(serde_json::from_str::<ServerMessage>(&t).unwrap(), watch);
    }

    #[test]
    fn received_names_are_cleaned() {
        let mut m = ServerMessage::MatchStart(MatchStartMsg {
            seed: 1,
            setup: MatchSetupWire::default(),
            slot: 0,
            usernames: vec!["  A\u{202e}B  ".into(), "C\u{7}\tD".into()],
            map: String::new(),
            content: None,
            map_pick: None,
            local: None,
            match_id: None,
            perks: None,
            weather: None,
            watcher: None,
            highlights: None,
            vote: false,
        });
        m.clean_names();
        let ServerMessage::MatchStart(s) = m else { panic!("match.start") };
        assert_eq!(s.usernames, ["AB", "C D"]);
        let mut t =
            ServerMessage::Toast { from: "x".into(), name: "a\u{200b}\u{200b}bcdefghijklmnopqrstuvwxyz".into() };
        t.clean_names();
        assert_eq!(t, ServerMessage::Toast { from: "x".into(), name: "abcdefghijklmnopqrst".into() });
    }
}
