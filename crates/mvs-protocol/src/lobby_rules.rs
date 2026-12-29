//! The custom lobby's rules: its settings, their bounds and defaults, the team and slot
//! rules a lobby keeps, shared by the menus and the host core.
//!
//! Unverified: the native rules (slot counts, what a team style change does to the players) are not decoded; the
//! ones here are the port's. The start blockers are the build's (getStartMatchBlockers).
//!
//! `LobbyData` is the lobby as it travels from the host core to its members (lobby.state).
//!
//! The spectators (the build's TeamIndex 4, the custom lobby's spectator block) are humans beside the two teams: no
//! slot of the match, ready as a player is (NotAllPlayersReady counts every team's humans, team 4's too: exe
//! 1410c5c20), at most `MAX_SPECTATORS`.
//! Unverified: the moves between a team and the spectators (WBP_CustomGame JoinSpectators / JoinPlayers) call the
//! backend, whose rules are not in the build: here a spectator is never a bot, a full team or a full spectator block
//! refuses the move, the leader may be a spectator, and a move keeps the mover's ready.

use serde::{Deserialize, Serialize};

use crate::names::{Profanity, clean_lobby_name};
use crate::setup::{FREE_FOR_ALL, ONE_VS_ONE, TWO_VS_TWO, TeamStyle, WheelWire};
use crate::weather::Weather;

/// The lobby's style, its Game Mode drop: on the wire its number (`teamStyle`, `lobby.setTeamStyle`, a listing's
/// `style`). The match it starts has the ETeamStyle `match_setup` derives from its teams.
/// Deviation: the build's lobby offers ETeamStyle's 1 vs 1, Teams (2 vs 2) and Free For All; the port's offers
/// Versus (two to four teams of up to 4, any split of up to 8 with a player on each team) and Free For All (4 to 8
/// players).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub enum LobbyStyle {
    #[default]
    Versus = 0,
    FreeForAll = 1,
}

impl LobbyStyle {
    pub const ALL: [LobbyStyle; 2] = [LobbyStyle::Versus, LobbyStyle::FreeForAll];

    /// The Game Mode drop's item id.
    pub fn id(self) -> &'static str {
        match self {
            LobbyStyle::Versus => "versus",
            LobbyStyle::FreeForAll => "ffa",
        }
    }

    pub fn from_id(id: &str) -> Option<LobbyStyle> {
        LobbyStyle::ALL.into_iter().find(|s| s.id() == id)
    }

    /// Players a team takes; Free For All: the lobby's total.
    /// Deviation: the port's own big matches; the build's lobby takes 2 a team and a Free For All of 4.
    pub fn cap(self) -> usize {
        match self {
            LobbyStyle::Versus => MAX_LOBBY_PLAYERS / 2,
            LobbyStyle::FreeForAll => MAX_LOBBY_PLAYERS,
        }
    }
}

/// (the port's own) Players a team of a Versus lobby of `teams` teams takes: the lobby's 8 shared evenly (4 a team
/// of two, 2 a team of three or four).
pub fn versus_cap(teams: usize) -> usize {
    MAX_LOBBY_PLAYERS / teams.clamp(2, MAX_TEAMS)
}

/// The most players a lobby holds, bots included: the sim's `MAX_PLAYERS` and the wire's `MAX_SLOTS`.
pub const MAX_LOBBY_PLAYERS: usize = crate::match_wire::MAX_SLOTS;
/// The fewest players of a Free For All.
/// Deviation: the build's lobby takes exactly 4; the port's custom games start from 3.
pub const FFA_MIN_PLAYERS: usize = 3;
/// The lobby's default in seconds, also used when a change of rules makes the clock mandatory.
const DEFAULT_MATCH_DURATION: u32 = 420;
/// The most players of a match the build has (a lobby of more is a big match: only the maps that hold it).
pub const BUILD_MAX_PLAYERS: usize = 4;
/// (the port's own) The team counts a Versus lobby offers (its Teams row): the build's two, or three or four.
pub const TEAM_COUNTS: [u8; 3] = [2, 3, 4];
/// The most teams of a Versus lobby.
pub const MAX_TEAMS: usize = 4;
/// (the port's own) The fewest members in a Winner Stays On rotation (its two seats and the line): fewer ends it.
pub const ROTATION_MIN: usize = 3;
/// (the port's own) The lobby's stop between two games of a Winner Stays On rotation, ms: it names the next pair.
pub const ROTATION_STOP_MS: f64 = 10_000.0;

impl TryFrom<u8> for LobbyStyle {
    type Error = String;

    fn try_from(n: u8) -> Result<LobbyStyle, String> {
        match n {
            0 => Ok(LobbyStyle::Versus),
            1 => Ok(LobbyStyle::FreeForAll),
            _ => Err(format!("no lobby style {n}")),
        }
    }
}

impl From<LobbyStyle> for u8 {
    fn from(s: LobbyStyle) -> u8 {
        s as u8
    }
}

/// EBotDifficulty of a lobby's bot: Very Easy, the lowest.
pub const BOT_DIFFICULTY_MIN: i32 = 2;
/// (the port's own) The lobby's difficulty of the Expert bot, after EBotDifficulty's Hard (5), the highest a lobby's
/// bot takes: its match level is difficulty - 2, the Expert level (4). A host core older than it clamps it to Hard.
pub const BOT_DIFFICULTY_EXPERT: i32 = 6;

/// A lobby row (LobbyPlayer).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LobbyPlayer {
    pub account_id: String,
    pub username: String,
    pub is_bot: bool,
    /// Bots: the character (a roster key) in place of the build's CharacterData asset path; '' none.
    pub character: String,
    /// Bots: the skin's SkinData asset name, '' the default.
    pub skin: String,
    /// EBotDifficulty (2 very easy .. 5 hard, 6 the port's own Expert); 0 for a human.
    pub difficulty: i32,
    /// A human's ProfileIconPath as its ProfileIconData asset name, '' none (absent on the wire: a bot, or none).
    /// Every empty icon is left out, which a reader (`icon ?? ''`) takes the same.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// (the port's own) A spectator of a Winner Stays On rotation who stepped out of its line: it only watches, and
    /// the line skips it (absent: in the line).
    #[serde(default, skip_serializing_if = "is_false")]
    pub sits_out: bool,
}

/// The lobby's own settings beyond the build's (LOBBY_OPTIONS), by key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OptionKey {
    /// Listed in the custom game browser; private lobbies are joined by their code alone.
    Public,
    /// An experimental rule: each player has the ring-out count as lives, the last team standing wins.
    Stocks,
    /// Only the players a member invited may join.
    InvitedOnly,
    /// An experimental rule: the match's mutators, a set of `LOBBY_MUTATORS` (`MutatorSet`), each run at once.
    Mutators,
    /// The Chaos Wheel (`wheel_rule`): a mutator of `mvs_mutators::ALL` rolled for every fighter every so often, as
    /// the lobby's `WheelOptions` set it.
    Wheel,
    /// (the port's own) The KO cam: the match-winning ring-out shown again, slowed, before the results.
    KoCam,
    /// (the port's own) The play of the match: the match's best combo shown again before the results.
    PlayOfMatch,
    /// (the port's own) An experimental rule: a neutral dodge parries a hit early in it (`MatchSetupWire::parry`).
    Parry,
    /// (the port's own) The dodge meter's rules (`DodgeOptions`, `MatchSetupWire::dodge`).
    Dodge,
    /// (the port's own) A Versus lobby's team count, one of `TEAM_COUNTS` (`OptionValue::Count`).
    Teams,
    /// (the port's own) Winner Stays On: a 1 vs 1 of two humans whose loser goes to the back of a line of the
    /// lobby's spectators (`LobbyRules::rotate`).
    Rotation,
    /// (the port's own) An experimental rule: a fighter's attacks hit its teammates (`MatchSetupWire::friendly_fire`).
    FriendlyFire,
    /// (the port's own) Slow and zoom in on a hit that looks set to win a custom match.
    KoZoom,
    /// Custom match settings, including team and player overrides.
    Physics,
}

impl OptionKey {
    pub const ALL: [OptionKey; 14] = [
        OptionKey::Public,
        OptionKey::Stocks,
        OptionKey::InvitedOnly,
        OptionKey::Mutators,
        OptionKey::Wheel,
        OptionKey::KoCam,
        OptionKey::PlayOfMatch,
        OptionKey::Parry,
        OptionKey::Dodge,
        OptionKey::Teams,
        OptionKey::Rotation,
        OptionKey::FriendlyFire,
        OptionKey::KoZoom,
        OptionKey::Physics,
    ];

    /// The key's name in a `lobbySetOption` message: the one place it is spelled, for the client that sends it
    /// and the host that reads it.
    pub const fn wire_name(self) -> &'static str {
        match self {
            OptionKey::Public => "public",
            OptionKey::Stocks => "stocks",
            OptionKey::InvitedOnly => "invitedOnly",
            OptionKey::Mutators => "mutators",
            OptionKey::Wheel => "wheel",
            OptionKey::KoCam => "koCam",
            OptionKey::PlayOfMatch => "playOfMatch",
            OptionKey::Parry => "parry",
            OptionKey::Dodge => "dodge",
            OptionKey::Teams => "teams",
            OptionKey::Rotation => "rotation",
            OptionKey::FriendlyFire => "friendlyFire",
            OptionKey::KoZoom => "koZoom",
            OptionKey::Physics => "physics",
        }
    }

    /// The key a message names (`None`: no such setting).
    pub fn of_wire_name(name: &str) -> Option<OptionKey> {
        OptionKey::ALL.into_iter().find(|k| k.wire_name() == name)
    }
}

#[cfg(test)]
mod option_key_tests {
    use super::OptionKey;

    /// A key added to the enum and its `wire_name` but not to `ALL` would be sent and never read.
    #[test]
    fn every_key_is_listed_once_and_read_back_by_its_name() {
        for (i, key) in OptionKey::ALL.into_iter().enumerate() {
            assert_eq!(OptionKey::of_wire_name(key.wire_name()), Some(key));
            assert!(!OptionKey::ALL[..i].contains(&key), "{key:?} is listed twice");
            // (the match has no wildcard arm: a new key does not compile until it is given its place here)
            let place = match key {
                OptionKey::Public => 0,
                OptionKey::Stocks => 1,
                OptionKey::InvitedOnly => 2,
                OptionKey::Mutators => 3,
                OptionKey::Wheel => 4,
                OptionKey::KoCam => 5,
                OptionKey::PlayOfMatch => 6,
                OptionKey::Parry => 7,
                OptionKey::Dodge => 8,
                OptionKey::Teams => 9,
                OptionKey::Rotation => 10,
                OptionKey::FriendlyFire => 11,
                OptionKey::KoZoom => 12,
                OptionKey::Physics => 13,
            };
            assert_eq!(place, i, "ALL lists the keys in the enum's order");
        }
        assert_eq!(OptionKey::of_wire_name("noSuchSetting"), None);
    }
}

/// One setting's value: a bool row's true or false, a set row's set, the Chaos Wheel's choices, a count (the
/// team count).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionValue {
    Bool(bool),
    Set(MutatorSet),
    Wheel(WheelOptions),
    Dodge(DodgeOptions),
    Count(u8),
    Physics(mvs_mutators::Physics),
}

/// The Chaos Wheel's window lengths the lobby offers, seconds.
pub const WHEEL_SECONDS_CHOICES: [u32; 6] = [10, 15, 20, 30, 45, 60];
/// The Chaos Wheel's warnings the lobby offers, seconds ahead of a change.
pub const WHEEL_WARN_CHOICES: [u32; 2] = [3, 5];

/// (the port's own) The dodge counts a full meter holds that the lobby offers; 0 is no limit (a dodge spends
/// none of the meter).
pub const DODGE_COUNT_CHOICES: [u8; 7] = [4, 6, 8, BETA_DODGES, 16, 24, 0];
/// The beta's count: its meter (MAX_EVADE_COUNT 100) less EVADE_METER_COST 8.3 a dodge.
pub const BETA_DODGES: u8 = 12;
/// The meter's refill over time: 0 none, 1 slow, 2 the beta's, 3 fast, 4 very fast.
pub const DODGE_RECHARGE_CHOICES: u8 = 5;
/// The beta's refill.
pub const BETA_RECHARGE: u8 = 2;

/// (the port's own) The dodge meter's rules a lobby holds (the Experimental page's Defense rows); on the wire an
/// object, left off at the beta's. Its choices count only while `on` (the Dodge Meter row's Custom); off, the
/// lobby keeps them for the next time it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DodgeOptions {
    /// The custom rules in play (Custom), or the beta's (Beta).
    #[serde(default)]
    pub on: bool,
    /// The dodges a full meter holds, one of `DODGE_COUNT_CHOICES`.
    pub count: u8,
    /// The refill over time, below `DODGE_RECHARGE_CHOICES`.
    pub recharge: u8,
    /// Half a dodge back for each hit dealt and each hit taken (the 2024 relaunch's MeterRegeneratedOnDealtHit and
    /// OnReceivedHit, 0.5 of its meter's 6).
    pub on_hits: bool,
    /// Every dodge with the full invulnerability, where the beta's shrinks as the meter empties.
    pub steady: bool,
}

impl Default for DodgeOptions {
    fn default() -> DodgeOptions {
        DodgeOptions { on: false, count: BETA_DODGES, recharge: BETA_RECHARGE, on_hits: false, steady: false }
    }
}

impl DodgeOptions {
    /// The beta's rules (left off the wire).
    pub fn is_default(&self) -> bool {
        *self == DodgeOptions::default()
    }

    /// The rules a match plays: these while on, else the beta's.
    pub fn in_play(self) -> DodgeOptions {
        if self.on { self } else { DodgeOptions::default() }
    }

    /// Choices a member may send: a listed count and refill.
    pub fn valid(self) -> bool {
        DODGE_COUNT_CHOICES.contains(&self.count) && self.recharge < DODGE_RECHARGE_CHOICES
    }
}

/// The Chaos Wheel's choices a lobby holds (the CHAOS WHEEL screen); on the wire an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WheelOptions {
    pub on: bool,
    /// A window's length, one of `WHEEL_SECONDS_CHOICES`.
    pub seconds: u32,
    /// How far ahead of a change the next one is spun, one of `WHEEL_WARN_CHOICES`.
    pub warn: u32,
    /// `mvs_mutators::ChaosRate` by its place in `ChaosRate::ALL`.
    pub chaos: u8,
    /// Two at once late in the match.
    pub two: bool,
    /// The pool's left-out entries: bit n is `mvs_mutators::ALL[n]`, so a mutator added later is in.
    pub off: u64,
}

impl Default for WheelOptions {
    fn default() -> WheelOptions {
        WheelOptions { on: false, seconds: WHEEL_SECONDS, warn: WHEEL_WARN, chaos: 2, two: false, off: 0 }
    }
}

impl WheelOptions {
    /// The default choices (left off the wire, as the option was before it had choices).
    pub fn is_default(&self) -> bool {
        *self == WheelOptions::default()
    }

    /// The rate of Chaos mutators.
    pub fn rate(self) -> mvs_mutators::ChaosRate {
        mvs_mutators::ChaosRate::ALL[usize::from(self.chaos.min(3))]
    }

    /// Whether `mvs_mutators::ALL[i]` is in the pool.
    pub fn has(self, i: usize) -> bool {
        i < mvs_mutators::ALL.len() && self.off & (1 << i) == 0
    }

    /// The options with `mvs_mutators::ALL[i]` in (`on`) or out.
    #[must_use]
    pub fn with(self, i: usize, on: bool) -> WheelOptions {
        if i >= mvs_mutators::ALL.len() {
            return self;
        }
        let off = if on { self.off & !(1 << i) } else { self.off | (1 << i) };
        WheelOptions { off, ..self }
    }

    /// The pool's keys, in `mvs_mutators::ALL`'s order.
    pub fn pool(self) -> Vec<String> {
        mvs_mutators::ALL.iter().enumerate().filter(|&(i, _)| self.has(i)).map(|(_, m)| m.key.to_owned()).collect()
    }

    /// Choices a member may send: a listed window and warning, a rate, and a pool of at least one listed mutator.
    pub fn valid(self) -> bool {
        let all = if mvs_mutators::ALL.len() >= 64 { u64::MAX } else { (1u64 << mvs_mutators::ALL.len()) - 1 };
        WHEEL_SECONDS_CHOICES.contains(&self.seconds)
            && WHEEL_WARN_CHOICES.contains(&self.warn)
            && self.chaos <= 3
            && self.off & !all == 0
            && self.off & all != all
    }
}

/// The count of `LOBBY_MUTATORS`' entries, the empty one at 0 with them.
pub const MUTATOR_CHOICES: usize = 30;

/// A set of `LOBBY_MUTATORS`, by index: bit n is entry n (bit 0, the empty entry, never set). On the wire, the
/// number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MutatorSet(pub u32);

impl MutatorSet {
    /// Every listed mutator's bit.
    pub const ALL: u32 = ((1 << MUTATOR_CHOICES) - 1) & !1;

    /// The set of these bits, None when one is not a listed mutator's.
    pub fn of(bits: u32) -> Option<MutatorSet> {
        (bits & !Self::ALL == 0).then_some(MutatorSet(bits))
    }

    pub fn has(self, n: usize) -> bool {
        n < MUTATOR_CHOICES && self.0 & (1 << n) != 0
    }

    /// The set with entry `n` in (`on`) or out; a value past the list is ignored.
    #[must_use]
    pub fn with(self, n: usize, on: bool) -> MutatorSet {
        if n == 0 || n >= MUTATOR_CHOICES {
            return self;
        }
        MutatorSet(if on { self.0 | (1 << n) } else { self.0 & !(1 << n) })
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    /// The indexes in the set, in the list's order.
    pub fn indexes(self) -> impl Iterator<Item = usize> {
        (1..MUTATOR_CHOICES).filter(move |&n| self.has(n))
    }

    /// The MutatorData_Map keys of the set, in the list's order: the match's mutators.
    pub fn names(self) -> Vec<String> {
        self.indexes().map(|n| LOBBY_MUTATORS[n].to_string()).collect()
    }
}

/// The lobby settings' values (LobbyOptions). A new lobby starts with every option at its initial value; a lobby
/// kept across its matches keeps them. (the port's own) A new lobby starts with the KO cam on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LobbyOptions {
    pub public: bool,
    pub stocks: bool,
    pub invited_only: bool,
    pub mutators: MutatorSet,
    #[serde(default, skip_serializing_if = "WheelOptions::is_default")]
    pub wheel: WheelOptions,
    /// (the port's own) Left off the wire when off, as an older core's lobby has it (so a lobby's text without it
    /// reads off, whatever a new lobby starts with).
    #[serde(default, skip_serializing_if = "is_false")]
    pub ko_cam: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub play_of_match: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub parry: bool,
    #[serde(default, skip_serializing_if = "DodgeOptions::is_default")]
    pub dodge: DodgeOptions,
    #[serde(default, skip_serializing_if = "mvs_mutators::Physics::is_default")]
    pub physics: mvs_mutators::Physics,
    /// (the port's own) A Versus lobby's team count, one of `TEAM_COUNTS` (left off the wire at 2). The lobby has as
    /// many team lists (`LobbyRules::teams`), whatever its style.
    #[serde(default = "two_teams", skip_serializing_if = "is_two_teams")]
    pub teams: u8,
    /// (the port's own) Winner Stays On (`LobbyRules::rotate`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub rotation: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub friendly_fire: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub ko_zoom: bool,
}

fn two_teams() -> u8 {
    2
}

#[allow(clippy::trivially_copy_pass_by_ref)] // (serde's skip_serializing_if takes a reference)
fn is_two_teams(n: &u8) -> bool {
    *n == 2
}

impl Default for LobbyOptions {
    fn default() -> LobbyOptions {
        LobbyOptions {
            public: false,
            stocks: false,
            invited_only: false,
            mutators: MutatorSet::default(),
            wheel: WheelOptions::default(),
            ko_cam: true,
            play_of_match: false,
            parry: false,
            dodge: DodgeOptions::default(),
            physics: mvs_mutators::Physics::default(),
            teams: 2,
            rotation: false,
            friendly_fire: false,
            ko_zoom: false,
        }
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)] // (serde's skip_serializing_if takes a reference)
fn is_false(b: &bool) -> bool {
    !*b
}

impl LobbyOptions {
    /// Compare only rules that affect play. Editing access or highlights, or preparing
    /// the settings of an inactive rule, leaves the guests' ready choices alone.
    pub fn gameplay(self) -> Self {
        Self {
            public: false,
            invited_only: false,
            ko_cam: false,
            ko_zoom: false,
            play_of_match: false,
            dodge: self.dodge.in_play(),
            wheel: if self.wheel.on { self.wheel } else { WheelOptions::default() },
            ..self
        }
    }

    /// The match's highlights as these options ask for them (None: neither).
    pub fn highlights(&self) -> Option<crate::online::Highlights> {
        (self.ko_cam || self.play_of_match)
            .then_some(crate::online::Highlights { ko_cam: self.ko_cam, play: self.play_of_match })
    }
}

impl LobbyOptions {
    pub fn get(&self, key: OptionKey) -> OptionValue {
        match key {
            OptionKey::Public => OptionValue::Bool(self.public),
            OptionKey::Stocks => OptionValue::Bool(self.stocks),
            OptionKey::InvitedOnly => OptionValue::Bool(self.invited_only),
            OptionKey::Mutators => OptionValue::Set(self.mutators),
            OptionKey::Wheel => OptionValue::Wheel(self.wheel),
            OptionKey::KoCam => OptionValue::Bool(self.ko_cam),
            OptionKey::PlayOfMatch => OptionValue::Bool(self.play_of_match),
            OptionKey::Parry => OptionValue::Bool(self.parry),
            OptionKey::Dodge => OptionValue::Dodge(self.dodge),
            OptionKey::Physics => OptionValue::Physics(self.physics),
            OptionKey::Teams => OptionValue::Count(self.teams),
            OptionKey::Rotation => OptionValue::Bool(self.rotation),
            OptionKey::FriendlyFire => OptionValue::Bool(self.friendly_fire),
            OptionKey::KoZoom => OptionValue::Bool(self.ko_zoom),
        }
    }

    /// `set` as the lobby takes a member's request (optionValue): a bool row takes a bool, the mutators a set of
    /// listed ones, the wheel valid choices (`WheelOptions::valid`), the team count one of `TEAM_COUNTS`; anything
    /// else is refused (false). The value alone: what the lobby's players allow is `LobbyRules::set_option`'s.
    pub fn set(&mut self, key: OptionKey, value: OptionValue) -> bool {
        match (key, value) {
            (OptionKey::Public, OptionValue::Bool(b)) => self.public = b,
            (OptionKey::Stocks, OptionValue::Bool(b)) => self.stocks = b,
            (OptionKey::InvitedOnly, OptionValue::Bool(b)) => self.invited_only = b,
            (OptionKey::KoCam, OptionValue::Bool(b)) => self.ko_cam = b,
            (OptionKey::PlayOfMatch, OptionValue::Bool(b)) => self.play_of_match = b,
            (OptionKey::Parry, OptionValue::Bool(b)) => self.parry = b,
            (OptionKey::Rotation, OptionValue::Bool(b)) => self.rotation = b,
            (OptionKey::FriendlyFire, OptionValue::Bool(b)) => self.friendly_fire = b,
            (OptionKey::KoZoom, OptionValue::Bool(b)) => self.ko_zoom = b,
            (OptionKey::Teams, OptionValue::Count(n)) if TEAM_COUNTS.contains(&n) => self.teams = n,
            (OptionKey::Mutators, OptionValue::Set(m)) if MutatorSet::of(m.0).is_some() => self.mutators = m,
            (OptionKey::Wheel, OptionValue::Wheel(o)) if o.valid() => self.wheel = o,
            (OptionKey::Dodge, OptionValue::Dodge(o)) if o.valid() => self.dodge = o,
            (OptionKey::Physics, OptionValue::Physics(p)) if p.valid() => self.physics = p,
            _ => return false,
        }
        true
    }
}

/// The mutators the lobby's mutators option offers, by index (`MutatorSet`'s bits): MutatorData_Map keys, the ones
/// the port runs. '' at 0: none.
pub const LOBBY_MUTATORS: [&str; MUTATOR_CHOICES] = [
    "",
    "Mutator_RandomMutatorSelector",
    "Mutator_BigHeadAbilityBoost",
    "Mutator_GrowWithDamage",
    "Mutator_Giant",
    "Mutator_Miniature",
    "Mutator_LowGravity",
    "Mutator_InstantKill",
    "Mutator_GreyHealth",
    "Mutator_Boost_UnlimitedJumps",
    "Mutator_Boost_CooldownReductionLarge",
    "Mutator_Boost_AttacksBreakArmor",
    "Mutator_Boost_AdditionalAirSpecial",
    "Mutator_Boost_WeakenOnHit",
    "Mutator_Boost_ChargeFreeze",
    "Mutator_Boost_IceGauntlets",
    "Mutator_RandomItemSpawns",
    "Mutator_ShrinkBlastBoxLastPoint",
    // the port's own (`mvs_sim::world::own_rules`)
    "Chaos_MoonJump",
    "Chaos_Featherweight",
    "Chaos_Heavyweight",
    "Chaos_Vampire",
    "Chaos_DodgeFrenzy",
    "Chaos_LavaFloor",
    "Chaos_Ghosts",
    "Chaos_IceRink",
    "Chaos_Wind",
    "Chaos_Magnet",
    "Chaos_Flood",
    "Chaos_StormFlood",
];

/// The Chaos Wheel's window by default, seconds: the match plays one plain, then each has one mutator.
pub const WHEEL_SECONDS: u32 = 20;
/// How many seconds ahead of a change the Chaos Wheel's next mutator is drawn by default (the card names it).
pub const WHEEL_WARN: u32 = 3;

/// The Chaos Wheel rule a lobby starts its match with, None with the wheel off.
pub fn wheel_rule(o: WheelOptions) -> Option<WheelWire> {
    let rate = o.rate();
    o.on.then(|| WheelWire {
        pool: o.pool(),
        seconds: o.seconds,
        warn: o.warn,
        chaos: (rate != mvs_mutators::ChaosRate::Normal).then(|| rate.key().to_owned()),
        two: o.two,
    })
}

/// The blocker texts of the build (exe strings CustomGameLobbyError_*), in the order of the native table.
pub const BLOCKER_NOT_ENOUGH: &str = "Not enough players for selected game mode";
pub const BLOCKER_TOO_MANY: &str = "Too many players for selected game mode";
pub const BLOCKER_UNBALANCED: &str = "Teams are unbalanced";
pub const BLOCKER_NO_MAPS: &str = "No maps are selected";
pub const BLOCKER_NOT_READY: &str = "Not all players are ready";
/// TooManySpectators: more than [`MAX_SPECTATORS`].
pub const BLOCKER_TOO_MANY_SPECTATORS: &str = "Too many spectators";
/// The build's spectator limit (TooManySpectators, more than 4: exe 1410c5c20).
pub const MAX_SPECTATORS: usize = 4;

/// A bot's name in the lobby and the match, after its character.
/// Deviation: the build's is the backend's, not in its files; the lobby's row shows the CharacterData's DisplayName.
pub fn bot_name(character: &str) -> String {
    let tail = character.rsplit(['/', '.']).next().unwrap_or("");
    // ^C\d+_?
    let digits_at =
        tail.strip_prefix('C').map_or(0, |r| r.len() - r.trim_start_matches(|c: char| c.is_ascii_digit()).len());
    let name = if digits_at > 0 {
        let r = &tail[1 + digits_at..];
        r.strip_prefix('_').unwrap_or(r)
    } else {
        tail
    };
    let mut cs = name.chars();
    match cs.next() {
        Some(c) => c.to_uppercase().chain(cs).collect(),
        None => "Bot".to_string(),
    }
}

/// A human's lobby row.
fn human_row(account_id: &str, username: &str, icon: &str) -> LobbyPlayer {
    LobbyPlayer {
        account_id: account_id.to_string(),
        username: username.to_string(),
        is_bot: false,
        character: String::new(),
        skin: String::new(),
        difficulty: 0,
        icon: icon.to_string(),
        sits_out: false,
    }
}

/// A player of the set-up the lobby starts (MatchSetupWire's player: a bot's difficulty, an optional character,
/// no perks yet).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupPlayer {
    pub bot: bool,
    /// EBotDifficulty - 2 (level 0..3, 4 Expert) of a bot; 0 of a human.
    pub difficulty: i32,
    pub character: Option<String>,
    /// The match's team: the lobby's column in Versus (of two, the larger column's 0), the player index in Free For
    /// All.
    pub team: u32,
}

impl SetupPlayer {
    /// The team the wire names: None where it is the slot's own (slot % the match's team count, which a lobby of the
    /// build's sizes always gives), so those set-ups stay as they were; always named in a match of `teams` (3 or 4).
    pub fn wire_team(&self, slot: usize, team_style: u8, players: usize, teams: Option<u32>) -> Option<u32> {
        if teams.is_some() {
            return Some(self.team);
        }
        let own = u32::try_from(slot).unwrap_or(u32::MAX) % crate::setup::team_count(team_style, players);
        (self.team != own).then_some(self.team)
    }
}

/// The rules of a started lobby's match (MatchSetupWire.rules).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetupRules {
    pub knockouts_to_win: u32,
    pub duration: u32,
    pub stocks: bool,
}

/// The lobby's match set-up (MatchSetupWire as `matchSetup` makes it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbySetup {
    /// The match's ETeamStyle.
    pub team_style: TeamStyle,
    pub players: Vec<SetupPlayer>,
    pub rules: SetupRules,
    pub flow: bool,
    pub allow_hazards: bool,
    /// The ticked mutators (MatchSetupWire mutators).
    pub mutators: Vec<String>,
    /// The Chaos Wheel rule (MatchSetupWire wheel), when the option is on.
    pub wheel: Option<WheelWire>,
    /// The Parry rule (MatchSetupWire parry).
    pub parry: bool,
    /// The team count where it is not the style's (MatchSetupWire teams).
    pub teams: Option<u32>,
    /// The Friendly Fire rule (MatchSetupWire friendly_fire).
    pub friendly_fire: bool,
    /// The live final-hit zoom, separate from the KO Cam replay.
    pub ko_zoom: bool,
    /// The dodge rules (MatchSetupWire dodge).
    pub dodge: DodgeOptions,
    pub physics: mvs_mutators::Physics,
}

/// What a map has to hold for the match a lobby starts now (`LobbyRules::match_shape`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchShape {
    /// The match's ETeamStyle (`ONE_VS_ONE`, `TWO_VS_TWO`, `FREE_FOR_ALL`).
    pub team_style: TeamStyle,
    /// More players than a match of the build has (`LobbyRules::is_big`).
    pub big: bool,
}

/// The started match config with the account of each player index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartedMatch {
    pub setup: LobbySetup,
    pub usernames: Vec<String>,
    pub ids: Vec<String>,
}

/// The lobby's state and its rules (LobbyRules).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbyRules {
    /// Identifies the gameplay settings that a guest saw before choosing Ready.
    pub revision: u64,
    pub team_style: LobbyStyle,
    pub match_duration: u32,
    pub num_ringouts_for_win: u32,
    /// Unverified: the lobby's initial hazards value is native and not decoded.
    pub allow_hazards: bool,
    /// MapData names.
    /// Deviation: the lobby's first maps are the backend's; here the one custom-rotation map the port has a stage
    /// for (Sky Arena: CustomDuos and CustomFreeForAll).
    pub enabled_maps: Vec<String>,
    /// (the port's own) The leader's weather pick of each enabled map, by its index there: always as long as
    /// `enabled_maps`.
    pub map_weathers: Vec<Weather>,
    pub leader_id: String,
    /// (the port's own) The leader's name of the game, shown as the lobby's title and in the custom games list;
    /// '' (none): the lobby shows what it does without one. Set through `set_name`.
    pub name: String,
    /// The team lists, `options.teams` of them (2 to `MAX_TEAMS`). Free For All plays them as one.
    pub teams: Vec<Vec<LobbyPlayer>>,
    /// The lobby's spectators (the build's TeamIndex 4; the port's `SPECTATOR_TEAM`), humans only, at most
    /// [`MAX_SPECTATORS`]. (the port's own) With Winner Stays On, the rotation's line, in its order.
    pub spectators: Vec<LobbyPlayer>,
    /// The ready humans (CachedReadyPlayers).
    /// Deviation: the port's own READY button; the build's lobby (WBP_CustomGame) has no ready button and no call
    /// that sets ready; its ReadyUsers are the backend's. The leader is ready while their lobby screen is up (a
    /// local lobby's one human is its leader); anyone else by `set_ready`. A match start empties it.
    pub ready: Vec<String>,
    pub options: LobbyOptions,
    /// (the port's own) Winner Stays On's stop between two games (the host core's; None in any other lobby).
    pub stop: Option<RotationStop>,
    bots: u32,
}

/// (the port's own) A Winner Stays On rotation's stop between two games (`LobbyRules::stop`): the next pair, and
/// what is left of the stop.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RotationStop {
    /// The next pair's account ids, the seats' in team order (one while a seat waits for the line).
    pub pair: Vec<String>,
    /// Ms left of the stop as the lobby's state went out; 0: over, the next game waits for the pair's lobby
    /// screens.
    pub ms: u32,
}

impl Default for LobbyRules {
    fn default() -> LobbyRules {
        LobbyRules {
            team_style: LobbyStyle::Versus,
            match_duration: DEFAULT_MATCH_DURATION,
            num_ringouts_for_win: 4,
            allow_hazards: true,
            enabled_maps: vec!["map_m011_largenoplat".to_string()],
            map_weathers: vec![Weather::DEFAULT],
            leader_id: String::new(),
            name: String::new(),
            teams: vec![Vec::new(), Vec::new()],
            spectators: Vec::new(),
            revision: 0,
            ready: Vec::new(),
            options: LobbyOptions::default(),
            stop: None,
            bots: 0,
        }
    }
}

/// The lobby as it travels from the host core to its members (LobbyData).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LobbyData {
    #[serde(default)]
    pub revision: u64,
    /// The host has a stage or rule proposal. A new screen waits for its agreement
    /// before sending saved weather, even when every selected stage is standard.
    #[serde(default, skip_serializing_if = "is_false")]
    pub proposal: bool,
    /// A set is in progress. Members still on the lobby screen wait for a compatible match.
    #[serde(default, skip_serializing_if = "is_false")]
    pub busy: bool,
    /// Per-room exceptions to the shared mod list. A new room starts with none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_mods: Vec<crate::fighters::ModKey>,
    pub team_style: LobbyStyle,
    pub match_duration: u32,
    pub num_ringouts_for_win: u32,
    pub allow_hazards: bool,
    pub enabled_maps: Vec<String>,
    /// (the port's own) The weather pick of each enabled map, by its index; absent (an older core's lobby) or short:
    /// Default for the rest. Not sent while every pick is Default.
    #[serde(default, skip_serializing_if = "all_default")]
    pub map_weathers: Vec<Weather>,
    pub leader_id: String,
    /// (the port's own) The game's name; absent (none, or an older core's lobby): ''.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub teams: Vec<Vec<LobbyPlayer>>,
    /// The spectators, in the order they came (none: absent).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectators: Vec<LobbyPlayer>,
    pub ready: Vec<String>,
    pub options: LobbyOptions,
    /// (the port's own) Winner Stays On's stop (none: absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<RotationStop>,
}

fn all_default(w: &[Weather]) -> bool {
    w.iter().all(Weather::is_default)
}

impl LobbyRules {
    pub fn new() -> LobbyRules {
        LobbyRules::default()
    }

    /// The lobby as it travels (data).
    pub fn data(&self) -> LobbyData {
        LobbyData {
            proposal: false,
            busy: false,
            disabled_mods: Vec::new(),
            team_style: self.team_style,
            match_duration: self.match_duration,
            num_ringouts_for_win: self.num_ringouts_for_win,
            allow_hazards: self.allow_hazards,
            enabled_maps: self.enabled_maps.clone(),
            map_weathers: self.map_weathers.clone(),
            leader_id: self.leader_id.clone(),
            name: self.name.clone(),
            teams: self.teams.clone(),
            spectators: self.spectators.clone(),
            revision: self.revision,
            ready: self.ready.clone(),
            options: self.options,
            stop: self.stop.clone(),
        }
    }

    /// The lobby as the host core sent it (load), keeping a score-only match timed.
    pub fn load(&mut self, d: &LobbyData) {
        self.team_style = d.team_style;
        self.match_duration = d.match_duration;
        self.num_ringouts_for_win = d.num_ringouts_for_win;
        self.allow_hazards = d.allow_hazards;
        self.enabled_maps = d.enabled_maps.clone();
        self.map_weathers = d.map_weathers.clone();
        self.map_weathers.resize(self.enabled_maps.len(), Weather::DEFAULT);
        self.leader_id = d.leader_id.clone();
        self.name = d.name.clone();
        self.teams.clone_from(&d.teams);
        self.teams.resize(usize::from(d.options.teams).clamp(2, MAX_TEAMS), Vec::new());
        self.spectators = d.spectators.clone();
        self.revision = d.revision;
        self.ready = d.ready.clone();
        self.options = d.options;
        self.match_duration = self.playable_duration();
        self.stop.clone_from(&d.stop);
    }

    /// (the port's own) The game's name as asked: cleaned as a name is ([`clean_lobby_name`]); '' clears it. A name
    /// the bad-words list refuses is not taken: the host core says so by leaving the lobby as it was.
    pub fn set_name(&mut self, name: &str, refused: &Profanity) {
        let n = clean_lobby_name(name);
        if !refused.refuses(&n) {
            self.name = n;
        }
    }

    /// Every team's players in order.
    pub fn players(&self) -> Vec<&LobbyPlayer> {
        self.teams.iter().flatten().collect()
    }

    pub fn player_count(&self) -> usize {
        self.teams.iter().map(Vec::len).sum()
    }

    /// The lobby's team lists (`options.teams`).
    pub fn team_count(&self) -> usize {
        self.teams.len()
    }

    /// The smallest team (the first of a tie).
    fn smallest_team(&self, room: impl Fn(usize, &[LobbyPlayer]) -> bool) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (t, team) in self.teams.iter().enumerate() {
            if room(t, team) && best.is_none_or(|b| team.len() < self.teams[b].len()) {
                best = Some(t);
            }
        }
        best
    }

    /// A member's row: a player's or a spectator's.
    pub fn find(&self, account_id: &str) -> Option<&LobbyPlayer> {
        self.teams.iter().flatten().chain(&self.spectators).find(|p| p.account_id == account_id)
    }

    pub fn find_mut(&mut self, account_id: &str) -> Option<&mut LobbyPlayer> {
        self.teams.iter_mut().flatten().chain(&mut self.spectators).find(|p| p.account_id == account_id)
    }

    /// A player's row (a team's; never a spectator's).
    pub fn find_player(&self, account_id: &str) -> Option<&LobbyPlayer> {
        self.teams.iter().flatten().find(|p| p.account_id == account_id)
    }

    pub fn is_spectator(&self, account_id: &str) -> bool {
        self.spectators.iter().any(|p| p.account_id == account_id)
    }

    /// Room for one more spectator.
    pub fn has_spectator_room(&self) -> bool {
        self.spectators.len() < MAX_SPECTATORS
    }

    /// Players a team takes; ffa: the lobby's total. (the port's own) Three or four teams share the lobby's 8
    /// evenly: 2 a team.
    pub fn cap(&self) -> usize {
        match self.team_style {
            LobbyStyle::Versus => versus_cap(self.team_count()),
            LobbyStyle::FreeForAll => self.team_style.cap(),
        }
    }

    /// The places left: 8 in all (Versus: 4 a team of two, 2 a team of three or four).
    pub fn get_available_player_slot_count(&self) -> usize {
        let total = match self.team_style {
            LobbyStyle::Versus => (self.cap() * self.team_count()).min(MAX_LOBBY_PLAYERS),
            LobbyStyle::FreeForAll => self.cap(),
        };
        total.saturating_sub(self.player_count())
    }

    /// GetAvailableTeamIndex: the smallest team (the first of a tie); None when the lobby is full.
    pub fn get_available_team_index(&self) -> Option<usize> {
        if self.get_available_player_slot_count() == 0 {
            return None;
        }
        self.smallest_team(|_, _| true)
    }

    /// The places a listing shows (taken, all, humans among the taken): the players and their places; (the port's
    /// own) with Winner Stays On the rotation's, its two seats and its line, which is all a joiner can take (a place
    /// in the line).
    /// Deviation: the build's listing counts the players; the port's rotation lists the line as places.
    pub fn listed_places(&self) -> (usize, usize, usize) {
        let players = self.players();
        let humans = players.iter().filter(|p| !p.is_bot).count();
        if self.options.rotation {
            let line = self.spectators.len();
            return (players.len() + line, players.len() + MAX_SPECTATORS, humans + line);
        }
        (players.len(), players.len() + self.get_available_player_slot_count(), humans)
    }

    /// (the port's own) A lobby that a newcomer may join: a free place, or with Winner Stays On a place in its line
    /// (a joiner waits there).
    pub fn has_room_for_joiner(&self) -> bool {
        if self.options.rotation { self.has_spectator_room() } else { self.get_available_player_slot_count() > 0 }
    }

    /// Free For All without stocks has no ring-out target. Only time up can end it.
    pub fn requires_time_limit(&self) -> bool {
        self.team_style == LobbyStyle::FreeForAll && !self.options.stocks
    }

    /// Keep a finite pick when an untimed request arrives after a change of rules.
    pub fn set_match_duration(&mut self, seconds: u32) {
        if seconds != 0 || !self.requires_time_limit() {
            self.match_duration = seconds;
        }
    }

    fn playable_duration(&self) -> u32 {
        if self.match_duration == 0 && self.requires_time_limit() {
            DEFAULT_MATCH_DURATION
        } else {
            self.match_duration
        }
    }

    /// The style; (the port's own) refused while Winner Stays On is on (its 1 vs 1 is a Versus).
    pub fn set_team_style(&mut self, style: LobbyStyle) {
        if style == self.team_style || self.options.rotation {
            return;
        }
        let prior = self.prior_players();
        self.team_style = style;
        self.match_duration = self.playable_duration();
        if style == LobbyStyle::Versus {
            self.rebalance();
        }
        self.keep_player_rules(&prior);
    }

    /// A team over its size hands players to the other teams while one has room (the smallest first), its last bots
    /// first; the bots left over go. A human with no place stays (the lobby then has too many players to start). The
    /// size: of two teams the build's 2 a team, or half the lobby (rounded up) past four players, so the sides come
    /// out even; (the port's own) of three or four, the lobby's share a team (rounded up).
    fn rebalance(&mut self) {
        let n = self.team_count();
        let share = self.player_count().div_ceil(n);
        let cap = if n == 2 { share.clamp(BUILD_MAX_PLAYERS / 2, self.cap()) } else { share.clamp(1, self.cap()) };
        for t in 0..n {
            let mut team = std::mem::take(&mut self.teams[t]);
            while team.len() > cap {
                let at = team.iter().rposition(|p| p.is_bot);
                let other = self.smallest_team(|o, team| o != t && team.len() < cap);
                if at.is_none() && other.is_none() {
                    break;
                }
                let p = team.remove(at.unwrap_or(team.len() - 1));
                if let Some(o) = other {
                    self.teams[o].push(p);
                }
            }
            self.teams[t] = team;
        }
    }

    /// (the port's own) The Teams row: `n` team lists, one of `TEAM_COUNTS`. More: empty teams after the others, and
    /// a team over the new size hands players on (`rebalance`). Fewer: each member of a team that goes joins the
    /// smallest team left with room, in order (Versus: a team takes `cap`), else a human the spectators while they have room (else it stays on the smallest team, which then has too
    /// many to start) and a bot goes. False, nothing changed: not a listed count, or Winner Stays On is on.
    /// Deviation: the build's custom lobby has two teams; the port's Versus takes up to four.
    pub fn set_team_count(&mut self, n: u8) -> bool {
        if !TEAM_COUNTS.contains(&n) || self.options.rotation {
            return false;
        }
        let prior = self.prior_players();
        let n = usize::from(n);
        self.options.teams = u8::try_from(n).expect("a listed count");
        if n >= self.team_count() {
            self.teams.resize(n, Vec::new());
            // (a team of three or four takes fewer than a team of two: the teams over their size hand on)
            if self.team_style == LobbyStyle::Versus {
                self.rebalance();
            }
            self.keep_player_rules(&prior);
            return true;
        }
        let gone: Vec<LobbyPlayer> = self.teams.split_off(n).into_iter().flatten().collect();
        let versus = self.team_style == LobbyStyle::Versus;
        let cap = self.cap();
        for p in gone {
            if let Some(t) = self.smallest_team(|_, t| !versus || t.len() < cap) {
                self.teams[t].push(p);
            } else if !p.is_bot && self.has_spectator_room() {
                self.spectators.push(p);
            } else if !p.is_bot {
                let t = self.smallest_team(|_, _| true).expect("two teams at least");
                self.teams[t].push(p);
            }
        }
        self.keep_player_rules(&prior);
        true
    }

    /// A bot joins team `team`: nothing when the lobby is full, or in Versus when that team is; (the port's own)
    /// nothing while Winner Stays On is on (its seats are humans').
    pub fn add_bot(&mut self, team: usize, character: &str, skin: &str, difficulty: i32) {
        if self.get_available_player_slot_count() == 0
            || team >= self.team_count()
            || self.options.rotation
            || (self.team_style == LobbyStyle::Versus && self.teams[team].len() >= self.cap())
        {
            return;
        }
        let prior = self.prior_players();
        self.bots += 1;
        self.teams[team].push(LobbyPlayer {
            account_id: format!("bot-{}", self.bots),
            username: bot_name(character),
            is_bot: true,
            character: character.to_string(),
            skin: skin.to_string(),
            difficulty,
            icon: String::new(),
            sits_out: false,
        });
        self.keep_player_rules(&prior);
    }

    /// A human joins: false when the lobby is full. `icon`: their profile icon's asset name ('' none). A member
    /// already in it (a player or a spectator) stays where they are. (the port's own) With Winner Stays On a joiner
    /// goes to the back of the line (the spectators), false when that is full.
    pub fn add_player(&mut self, account_id: &str, username: &str, icon: &str) -> bool {
        if self.find(account_id).is_some() {
            return true;
        }
        if self.options.rotation {
            return self.add_spectator(account_id, username, icon);
        }
        let Some(team) = self.get_available_team_index() else { return false };
        let prior = self.prior_players();
        self.teams[team].push(human_row(account_id, username, icon));
        if self.leader_id.is_empty() {
            self.leader_id = account_id.to_string();
        }
        self.keep_player_rules(&prior);
        true
    }

    /// A human joins as a spectator (an invite as a spectator): false when the spectators are full. A member already
    /// in the lobby stays where they are.
    pub fn add_spectator(&mut self, account_id: &str, username: &str, icon: &str) -> bool {
        if self.find(account_id).is_some() {
            return true;
        }
        if !self.has_spectator_room() {
            return false;
        }
        self.spectators.push(human_row(account_id, username, icon));
        if self.leader_id.is_empty() {
            self.leader_id = account_id.to_string();
        }
        true
    }

    /// JoinSpectators: a human player becomes a spectator. False, nothing moved: not a human player, or the
    /// spectators are full.
    pub fn join_spectators(&mut self, account_id: &str) -> bool {
        if !self.has_spectator_room() {
            return false;
        }
        let Some((t, at)) =
            self.teams.iter().enumerate().find_map(|(t, team)| {
                team.iter().position(|p| p.account_id == account_id && !p.is_bot).map(|at| (t, at))
            })
        else {
            return false;
        };
        let prior = self.prior_players();
        let p = self.teams[t].remove(at);
        self.spectators.push(p);
        self.keep_player_rules(&prior);
        true
    }

    /// JoinPlayers: a spectator takes a player's place, on the team a joiner would (GetAvailableTeamIndex). False,
    /// nothing moved: not a spectator, or no team has room, or (the port's own) Winner Stays On is on (its line
    /// takes the seats).
    pub fn join_players(&mut self, account_id: &str) -> bool {
        if self.options.rotation {
            return false;
        }
        let Some(at) = self.spectators.iter().position(|p| p.account_id == account_id) else { return false };
        let Some(team) = self.get_available_team_index() else { return false };
        if self.team_style == LobbyStyle::Versus && self.teams[team].len() >= self.cap() {
            return false;
        }
        let prior = self.prior_players();
        let p = self.spectators.remove(at);
        self.teams[team].push(p);
        self.keep_player_rules(&prior);
        true
    }

    /// A human's profile icon changed: true when the row changed.
    pub fn set_icon(&mut self, account_id: &str, icon: &str) -> bool {
        match self.find_mut(account_id) {
            Some(p) if !p.is_bot && p.icon != icon => {
                p.icon = icon.to_string();
                true
            }
            _ => false,
        }
    }

    /// Kick and leave, a player or a spectator. When the leader goes the first human player left leads, else the
    /// first spectator.
    pub fn remove_player(&mut self, account_id: &str) -> Option<LobbyPlayer> {
        let prior = self.prior_players();
        let mut gone = None;
        for team in &mut self.teams {
            if let Some(at) = team.iter().position(|p| p.account_id == account_id) {
                gone = Some(team.remove(at));
            }
        }
        if let Some(at) = self.spectators.iter().position(|p| p.account_id == account_id) {
            gone = Some(self.spectators.remove(at));
        }
        self.ready.retain(|id| id != account_id);
        if account_id == self.leader_id {
            let next = self.players().into_iter().find(|p| !p.is_bot).or_else(|| self.spectators.first());
            self.leader_id = next.map(|p| p.account_id.clone()).unwrap_or_default();
        }
        self.keep_player_rules(&prior);
        gone
    }

    /// JoinTeam: a player goes to team `team` (in Versus while it has room). (the port's own) Nothing while Winner
    /// Stays On is on.
    pub fn join_team(&mut self, account_id: &str, team: usize) {
        if team >= self.team_count() || self.options.rotation {
            return;
        }
        let from = self
            .teams
            .iter()
            .enumerate()
            .find_map(|(t, x)| x.iter().position(|p| p.account_id == account_id).map(|at| (t, at)));
        let Some((from, at)) = from.filter(|&(t, _)| t != team) else { return };
        let prior = self.prior_players();
        if self.team_style == LobbyStyle::FreeForAll || self.teams[team].len() < self.cap() {
            let p = self.teams[from].remove(at);
            self.teams[team].push(p);
        }
        self.keep_player_rules(&prior);
    }

    pub fn update_settings_for_bot(&mut self, account_id: &str, character: &str, difficulty: i32, skin: &str) {
        if let Some(p) = self.find_mut(account_id)
            && p.is_bot
        {
            p.username = bot_name(character);
            p.character = character.to_string();
            p.difficulty = difficulty;
            p.skin = skin.to_string();
        }
    }

    /// (the port's own) A human member who is not the leader (a player or a spectator) presses READY or takes it
    /// back.
    pub fn set_ready(&mut self, account_id: &str, on: bool) {
        match self.find(account_id) {
            Some(p) if !p.is_bot && account_id != self.leader_id => {}
            _ => return,
        }
        self.ready.retain(|id| id != account_id);
        if on {
            self.ready.push(account_id.to_string());
        }
    }

    /// After a host rule edit the leader's lobby screen still counts as ready.
    pub fn reset_guest_ready(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        // Keep Winner Stays On and its pair, but require a manual start with fresh votes.
        self.stop = None;
        self.ready.retain(|id| id == &self.leader_id);
    }

    /// SetMaps. These rules hold no map data: a team style change leaves the maps as they are here, and the leader's
    /// game sends the maps the new style's rotation holds (`mvs-ui` custom_game `keep_fitting_maps`).
    /// Unverified: what the backend does to the maps at a style change is not in the build.
    pub fn set_maps(&mut self, maps: &[String]) {
        self.set_maps_with(maps, &[]);
    }

    /// (the port's own) SetMaps with the leader's weather pick of each map, by its index in `maps` (the rule is
    /// `LobbySetMaps`'s doc: a map past the end of `weathers` keeps the pick it had). A map named twice keeps its
    /// first.
    pub fn set_maps_with(&mut self, maps: &[String], weathers: &[Weather]) {
        let mut out: Vec<String> = Vec::new();
        let mut picks: Vec<Weather> = Vec::new();
        for (i, m) in maps.iter().enumerate() {
            if !out.contains(m) {
                out.push(m.clone());
                picks.push(weathers.get(i).copied().unwrap_or_else(|| self.weather_of(m)));
            }
        }
        self.enabled_maps = out;
        self.map_weathers = picks;
    }

    /// (the port's own) The leader's weather pick of an enabled map (Default for one that is not).
    pub fn weather_of(&self, map: &str) -> Weather {
        let at = self.enabled_maps.iter().position(|m| m == map);
        at.and_then(|i| self.map_weathers.get(i)).copied().unwrap_or_default()
    }

    pub fn promote_new_leader(&mut self, account_id: &str) -> bool {
        match self.find(account_id) {
            Some(p) if !p.is_bot && account_id != self.leader_id => {
                self.leader_id = account_id.to_string();
                true
            }
            _ => false,
        }
    }

    /// A setting, as `LobbyOptions::set` takes its value. (the port's own) The team count also makes the team lists
    /// (`set_team_count`); Winner Stays On turns on only where it can run (`can_rotate`), and off it lets the line go.
    pub fn set_option(&mut self, key: OptionKey, value: OptionValue) -> bool {
        match (key, value) {
            (OptionKey::Teams, OptionValue::Count(n)) => self.set_team_count(n),
            (OptionKey::Physics, OptionValue::Physics(p)) if p.has_player_overrides() => {
                let slots = u8::try_from(self.player_count()).expect("at most eight players");
                !(5 + slots..=12).any(|scope| p.has_scope(scope)) && self.options.set(key, value)
            }
            (OptionKey::Stocks, OptionValue::Bool(_)) => {
                let set = self.options.set(key, value);
                self.match_duration = self.playable_duration();
                set
            }
            (OptionKey::Rotation, OptionValue::Bool(true)) => self.can_rotate() && self.options.set(key, value),
            (OptionKey::Rotation, OptionValue::Bool(false)) => {
                self.end_rotation();
                true
            }
            _ => self.options.set(key, value),
        }
    }

    // ---------- (the port's own) Winner Stays On ----------
    // Two humans fight a 1 vs 1 in the lobby's two seats (each team's one player); the rest of the rotation waits in
    // the spectators, in order: its line. A spectator who `sits_out` only watches and is skipped. After a game the
    // loser goes to the back of the line and the first in it takes the seat (`rotate`). The rule turns on only for a
    // Versus of two teams with a human alone on each and at least `ROTATION_MIN` in the rotation; while it is on the
    // lobby takes no bot, no other style or team count, no team switch, and a joiner waits in the line. It ends by
    // itself (`keep_rotation`) when the rotation falls under `ROTATION_MIN`.

    /// The members in the rotation: the seated humans and the line (the spectators who do not sit out).
    pub fn in_rotation(&self) -> usize {
        let seated = self.players().iter().filter(|p| !p.is_bot).count();
        seated + self.spectators.iter().filter(|p| !p.sits_out).count()
    }

    /// The rotation's shape holds (a seat may wait for the line): a Versus of two teams, no bot, no more than one on
    /// a team, `ROTATION_MIN` in the rotation.
    pub fn rotation_holds(&self) -> bool {
        self.team_style == LobbyStyle::Versus
            && self.team_count() == 2
            && self.teams.iter().all(|t| t.len() <= 1 && t.iter().all(|p| !p.is_bot))
            && self.in_rotation() >= ROTATION_MIN
    }

    /// Winner Stays On may turn on: its shape holds and both seats are taken (a 1 vs 1 of two humans).
    pub fn can_rotate(&self) -> bool {
        self.rotation_holds() && self.teams.iter().all(|t| t.len() == 1)
    }

    /// The rule off: no stop, nobody sits out.
    pub fn end_rotation(&mut self) {
        self.options.rotation = false;
        self.stop = None;
        for p in &mut self.spectators {
            p.sits_out = false;
        }
    }

    /// The rule ends when its shape no longer holds: true when it ended now.
    pub fn keep_rotation(&mut self) -> bool {
        if !self.options.rotation || self.rotation_holds() {
            return false;
        }
        self.end_rotation();
        true
    }

    /// An empty seat takes the first of the line (it keeps its ready): true when one moved.
    pub fn fill_seats(&mut self) -> bool {
        let mut moved = false;
        if !self.options.rotation {
            return moved;
        }
        let prior = self.prior_players();
        for t in 0..self.team_count().min(2) {
            if !self.teams[t].is_empty() {
                continue;
            }
            let Some(at) = self.spectators.iter().position(|p| !p.sits_out) else { break };
            let p = self.spectators.remove(at);
            self.teams[t].push(p);
            moved = true;
        }
        self.keep_player_rules(&prior);
        moved
    }

    /// The seated pair's ids, in team order (one while a seat waits, none outside the rule).
    pub fn seats(&self) -> Vec<String> {
        if !self.options.rotation {
            return Vec::new();
        }
        self.teams.iter().take(2).filter_map(|t| t.first()).map(|p| p.account_id.clone()).collect()
    }

    /// After a game: each of `losers` still seated gives its seat to the first of the line and goes to the line's
    /// back (a loser with nobody in the line to take over stays); then an empty seat (a leaver's) takes the next.
    pub fn rotate(&mut self, losers: &[String]) {
        if !self.options.rotation {
            return;
        }
        let prior = self.prior_players();
        for id in losers {
            let seat = self.teams.iter().take(2).position(|t| t.iter().any(|p| &p.account_id == id));
            let next = self.spectators.iter().position(|p| !p.sits_out);
            let (Some(t), Some(next)) = (seat, next) else { continue };
            let p = self.spectators.remove(next);
            let loser = std::mem::replace(&mut self.teams[t], vec![p]);
            self.spectators.extend(loser);
        }
        self.keep_player_rules(&prior);
        self.fill_seats();
    }

    /// A member steps out of the line (`on`: it only watches) or back in. A seated player who steps out goes to the
    /// back of the line, sitting out (its seat is the next one's). False, nothing changed: the rule is off, the member
    /// is not in the lobby, or no spectator place is free for a seated one.
    pub fn sit_out(&mut self, account_id: &str, on: bool) -> bool {
        if !self.options.rotation {
            return false;
        }
        if let Some(p) = self.spectators.iter_mut().find(|p| p.account_id == account_id) {
            p.sits_out = on;
            return true;
        }
        if !on || !self.has_spectator_room() {
            return false;
        }
        let Some(t) = self.teams.iter().position(|t| t.iter().any(|p| p.account_id == account_id)) else {
            return false;
        };
        let at = self.teams[t].iter().position(|p| p.account_id == account_id).expect("found above");
        let prior = self.prior_players();
        let mut p = self.teams[t].remove(at);
        p.sits_out = true;
        self.spectators.push(p);
        self.keep_player_rules(&prior);
        true
    }

    /// The native blocker list (exe 1410c5c20, behind CanStartMatch 1410b5063, GetStartMatchBlockers 1410c654e and
    /// StartMatch 1410e3d82), in its order:
    ///   InvalidTeams        fewer than 2 teams (never here)
    ///   NotEnoughPlayers    players (bots count: 1410c4bb0) < the style's number, which is 2 for 1v1 and 4 for
    ///                       every other style (@1410c5ebd..5ed8)
    ///   TooManyPlayers      players > the same number (@1410c5fa5..5fb1)
    ///   UnbalancedTeams     not Free For All, and the teams differ in size (@1410c5dd0..6074)
    ///   TooManySpectators   more than MAX_SPECTATORS team-4 members, whether or not the player checks ran
    ///   NoMapsSelected      no enabled map (@1410c61c3)
    ///   NotAllPlayersReady  a team's human member is not ready (the build: the ready count differs from the count
    ///                       of every team's members that are not bots, @1410c6290..6369, the spectators' team 4
    ///                       among them)
    ///   YouAreNotTheLeader  (the widget asks for the leader only)
    ///
    /// Deviation: a spectator is not waited for (the port's own): only the humans in a team have to be
    /// ready, and a lobby with no player in a team still fails the player counts. The build waits for team 4 too.
    /// Deviation: Versus (the port's own style) takes any split of up to its share a team (`cap`): NotEnoughPlayers while a team is
    /// empty, TooManyPlayers for a team over 4, no UnbalancedTeams. Free For All's NotEnoughPlayers is under
    /// `FFA_MIN_PLAYERS` (3; the build's is under 4) and it takes up to 8 (the port's own big matches; the build's
    /// TooManyPlayers is over 4).
    pub fn get_start_match_blockers(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        let n = self.player_count();
        match self.team_style {
            LobbyStyle::Versus => {
                if self.teams.iter().any(Vec::is_empty) {
                    out.push(BLOCKER_NOT_ENOUGH);
                }
                if self.teams.iter().any(|t| t.len() > self.cap()) {
                    out.push(BLOCKER_TOO_MANY);
                }
            }
            LobbyStyle::FreeForAll => {
                if n < FFA_MIN_PLAYERS {
                    out.push(BLOCKER_NOT_ENOUGH);
                }
                if n > self.cap() {
                    out.push(BLOCKER_TOO_MANY);
                }
            }
        }
        if self.spectators.len() > MAX_SPECTATORS {
            out.push(BLOCKER_TOO_MANY_SPECTATORS);
        }
        if self.enabled_maps.is_empty() {
            out.push(BLOCKER_NO_MAPS);
        }
        if self.players().iter().any(|p| !p.is_bot && !self.ready.contains(&p.account_id)) {
            out.push(BLOCKER_NOT_READY);
        }
        out
    }

    pub fn can_start_match(&self) -> bool {
        self.get_start_match_blockers().is_empty()
    }

    /// (the port's own) More players than a match of the build has: a big match, played only on the maps whose stage
    /// has a start for each of them.
    pub fn is_big(&self) -> bool {
        self.player_count() > BUILD_MAX_PLAYERS
    }

    /// The match the lobby starts now (`match_setup`'s team style, `is_big`).
    pub fn match_shape(&self) -> MatchShape {
        let team_style = match self.team_style {
            LobbyStyle::FreeForAll => FREE_FOR_ALL,
            LobbyStyle::Versus if self.team_count() == 2 && self.teams.iter().all(|t| t.len() == 1) => ONE_VS_ONE,
            LobbyStyle::Versus => TWO_VS_TWO,
        };
        MatchShape { team_style, big: self.is_big() }
    }

    /// (the port's own) Whether a start that says it judged its maps for the shape `sent` (`lobby.startMatch`'s
    /// `shape`) may go ahead: the shape is the one the lobby starts now (a bot added or a player joining after the
    /// leader's game judged the maps changes it, a 1 vs 1 into a 1 vs 2). None (an older game): not checked.
    pub fn start_shape_holds(&self, sent: Option<MatchShape>) -> bool {
        sent.is_none_or(|s| s == self.match_shape())
    }

    /// The enabled maps the started match draws from: the ones `plays` says hold the match the lobby starts now
    /// (`match_shape`: the map's rotation holds its team style; a big match's stage has a start for each player).
    /// The game's own data decides it: the host core has none, so the leader's game sends this list with its start.
    /// Empty: the match cannot start.
    pub fn match_maps(&self, plays: &dyn Fn(&str, MatchShape) -> bool) -> Vec<String> {
        let shape = self.match_shape();
        self.enabled_maps.iter().filter(|m| plays(m, shape)).cloned().collect()
    }

    /// In either direction, translate a lobby column to a match team or the reverse.
    pub fn match_team(&self, team: u8) -> u8 {
        if team < 2
            && self.team_style == LobbyStyle::Versus
            && self.team_count() == 2
            && self.teams[1].len() > self.teams[0].len()
        {
            1 - team
        } else {
            team
        }
    }

    /// Seated players in setup order paired with their match team.
    pub fn match_order(&self) -> Vec<(&LobbyPlayer, u32)> {
        let ffa = self.team_style == LobbyStyle::FreeForAll;
        let mut order: Vec<(&LobbyPlayer, u32)> = Vec::new();
        let sizes = [self.teams[0].len(), self.teams[1].len()];
        let many = !ffa && self.team_count() > 2;
        if ffa {
            order.extend(self.players().into_iter().zip(0..));
        } else if many {
            let most = self.teams.iter().map(Vec::len).max().unwrap_or(0);
            for k in 0..most {
                for (team, t) in self.teams.iter().zip(0u32..) {
                    if let Some(p) = team.get(k) {
                        order.push((p, t));
                    }
                }
            }
        } else {
            let first = usize::from(self.match_team(0));
            for k in 0..sizes[0].max(sizes[1]) {
                for (t, team) in [(first, 0), (1 - first, 1)] {
                    if let Some(p) = self.teams[t].get(k) {
                        order.push((p, team));
                    }
                }
            }
        }
        order
    }

    /// The slot order observed when the leader edited a player override.
    pub fn match_ids(&self) -> Vec<String> {
        self.match_order().into_iter().map(|(p, _)| p.account_id.clone()).collect()
    }

    fn prior_players(&self) -> Vec<String> {
        if self.options.physics.has_player_overrides() { self.match_ids() } else { Vec::new() }
    }

    /// Keep a player's own settings through team swaps and seat changes. A spectator or a
    /// new player taking a vacated slot starts with only the room and team settings.
    fn keep_player_rules(&mut self, prior: &[String]) {
        if prior.is_empty() {
            return;
        }
        let mut old_slots = [None; MAX_LOBBY_PLAYERS];
        for (old, (p, _)) in old_slots.iter_mut().zip(self.match_order()) {
            *old = prior.iter().position(|id| id == &p.account_id);
        }
        self.options.physics.reorder_players(old_slots);
    }

    /// The active match config of the started match, with the account of each player index. The team index of a
    /// player is PlayerIndex % team count (AssignPlayerAndTeamIndex), so the two teams' players alternate, the larger
    /// team's first (a tie: the lobby's first team); Free For All keeps the lobby order. (the port's own) Each
    /// player's team is the lobby's column (`SetupPlayer::team`): sides uneven by more than one (3v1, 4v2) keep
    /// their columns, where the alternation alone would not. Versus's match is a 1v1 for
    /// one against one and a 2v2 for every other split, the build's rule for teams of uneven size
    /// (TrainGameMode.GetTeamStyleFromTrainingConfiguration: a team of 2 or more is 2v2).
    /// Deviation: when the lobby's second team is the larger (1v2), its players are the match's team 0 and the
    /// lobby's first team the match's team 1: the lobby's columns swap team index in the match.
    /// Unverified: the native order of the player indexes is not decoded. FreeForAll has no ring-out count
    /// ("Highest Score Wins"). A bot's EBotDifficulty 2..5 is level 0..3, the port's own BOT_DIFFICULTY_EXPERT (6)
    /// level 4. AllowHazards goes into the set-up (MatchSetup.allowHazards: the stage's create hook reads it). A bot
    /// takes its lobby character; its skin goes to the pre-match screen with its row and from that screen's lock
    /// into the match (MatchPlayer.skin).
    /// (the port's own) A Versus of three or four teams is a 2v2 of `teams` that many (`LobbySetup::teams`): the
    /// columns' players in turn (the first of each column, then the second of each), each column's team its index.
    pub fn match_setup(&self) -> StartedMatch {
        let ffa = self.team_style == LobbyStyle::FreeForAll;
        let stocks = self.options.stocks;
        let order = self.match_order();
        let team_style = self.match_shape().team_style;
        let many = !ffa && self.team_count() > 2;
        let mut physics = self.options.physics;
        if self.match_team(0) == 1 {
            physics.swap_teams();
        }
        let character = |p: &LobbyPlayer| if p.character.is_empty() { None } else { Some(p.character.clone()) };
        StartedMatch {
            setup: LobbySetup {
                team_style,
                players: order
                    .iter()
                    .map(|&(p, team)| SetupPlayer {
                        bot: p.is_bot,
                        difficulty: if p.is_bot { p.difficulty - 2 } else { 0 },
                        character: character(p),
                        team,
                    })
                    .collect(),
                rules: SetupRules {
                    knockouts_to_win: if stocks || !ffa { self.num_ringouts_for_win } else { 0 },
                    duration: self.playable_duration(),
                    stocks,
                },
                flow: true,
                allow_hazards: self.allow_hazards,
                mutators: self.options.mutators.names(),
                wheel: wheel_rule(self.options.wheel),
                parry: self.options.parry,
                teams: many.then(|| u32::try_from(self.team_count()).expect("a listed count")),
                friendly_fire: self.options.friendly_fire,
                ko_zoom: self.options.ko_zoom,
                dodge: self.options.dodge.in_play(),
                physics,
            },
            usernames: order.iter().map(|(p, _)| p.username.clone()).collect(),
            ids: order.iter().map(|(p, _)| p.account_id.clone()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_name_travels_only_when_set_and_is_refused_by_the_word_list() {
        use crate::names::{BAD_WORDS, Profanity};
        let list = Profanity::new(&BAD_WORDS);
        let mut r = LobbyRules::new();
        assert!(!serde_json::to_string(&r.data()).unwrap().contains("\"name\""), "unset: the older lobby's text");
        r.set_name("  Night Brawl ", &list);
        let text = serde_json::to_string(&r.data()).unwrap();
        assert!(text.contains(r#""name":"Night Brawl""#));
        let mut other = LobbyRules::new();
        other.load(&serde_json::from_str(&text).unwrap());
        assert_eq!(other.name, "Night Brawl");
        r.set_name("fuck you", &list);
        assert_eq!(r.name, "Night Brawl", "a refused name leaves the name as it was");
        r.set_name("  ", &list);
        assert_eq!(r.name, "", "an empty name clears it");
    }
    use crate::weather::{SkyPick, TimePick};

    /// A pick of a sky alone, of a time alone.
    fn sky(s: SkyPick) -> Weather {
        Weather::new(TimePick::Default, s)
    }
    fn time(t: TimePick) -> Weather {
        Weather::new(t, SkyPick::Default)
    }

    fn lobby() -> LobbyRules {
        let mut r = LobbyRules::new();
        r.add_player("local", "Me", "");
        r.ready = vec!["local".into()];
        r
    }

    #[test]
    fn bot_names_follow_the_character() {
        assert_eq!(bot_name("shaggy"), "Shaggy");
        assert_eq!(bot_name("C017_IronGiant"), "IronGiant");
        assert_eq!(bot_name("/Game/Characters/C003_Batman.C003_Batman"), "Batman");
        assert_eq!(bot_name("C12"), "Bot");
        assert_eq!(bot_name(""), "Bot");
    }

    #[test]
    fn a_new_lobby_is_a_versus_with_one_human() {
        let r = lobby();
        assert_eq!(r.team_style, LobbyStyle::Versus);
        assert_eq!(r.leader_id, "local");
        assert_eq!(r.get_available_player_slot_count(), 7);
        // an empty team blocks
        assert_eq!(r.get_start_match_blockers(), vec![BLOCKER_NOT_ENOUGH]);
    }

    #[test]
    fn the_style_travels_as_its_number() {
        let mut r = lobby();
        assert_eq!(serde_json::to_value(r.data()).unwrap()["teamStyle"], serde_json::json!(0));
        r.set_team_style(LobbyStyle::FreeForAll);
        assert_eq!(serde_json::to_value(r.data()).unwrap()["teamStyle"], serde_json::json!(1));
        assert!(serde_json::from_value::<LobbyStyle>(serde_json::json!(2)).is_err());
        assert_eq!(LobbyStyle::from_id("versus"), Some(LobbyStyle::Versus));
        assert_eq!(LobbyStyle::from_id("ffa"), Some(LobbyStyle::FreeForAll));
        assert_eq!(LobbyStyle::from_id("1v1"), None);
    }

    /// A Versus lobby of `a` players on its first team and `b` on its second (the human first), each a bot but it.
    fn versus(a: usize, b: usize) -> LobbyRules {
        let mut r = lobby();
        for _ in 1..a {
            r.add_bot(0, "shaggy", "", 3);
        }
        for _ in 0..b {
            r.add_bot(1, "finn", "", 3);
        }
        assert_eq!((r.teams[0].len(), r.teams[1].len()), (a, b));
        r
    }

    #[test]
    fn every_versus_split_starts_with_the_larger_team_on_even_slots() {
        // (split, the match's style, the order of the player indexes)
        let cases: [((usize, usize), u8, &[&str]); 4] = [
            ((1, 1), ONE_VS_ONE, &["local", "bot-1"]),
            ((2, 1), TWO_VS_TWO, &["local", "bot-2", "bot-1"]),
            ((1, 2), TWO_VS_TWO, &["bot-1", "local", "bot-2"]),
            ((2, 2), TWO_VS_TWO, &["local", "bot-2", "bot-1", "bot-3"]),
        ];
        for ((a, b), style, ids) in cases {
            let r = versus(a, b);
            assert!(r.can_start_match(), "{a}v{b}: {:?}", r.get_start_match_blockers());
            let m = r.match_setup();
            assert_eq!(m.setup.team_style, style, "{a}v{b}");
            assert_eq!(m.ids, ids, "{a}v{b}");
            // the larger team (the first on a tie) is the match's team 0: its players on the even slots
            let larger = usize::from(b > a);
            for (slot, id) in m.ids.iter().enumerate() {
                let lobby_team = usize::from(r.teams[1].iter().any(|p| &p.account_id == id));
                assert_eq!(slot % 2 == 0, lobby_team == larger, "{a}v{b} slot {slot}");
            }
        }
    }

    #[test]
    fn an_empty_versus_team_blocks_and_a_full_lobby_takes_no_more() {
        let mut r = versus(2, 0);
        assert_eq!(r.get_start_match_blockers(), vec![BLOCKER_NOT_ENOUGH]);
        r.join_team("local", 1);
        assert!(r.can_start_match(), "1v1 after a switch");
        let mut r = versus(4, 4);
        assert!(r.can_start_match(), "4v4: {:?}", r.get_start_match_blockers());
        assert_eq!(r.get_available_player_slot_count(), 0);
        r.add_bot(0, "batman", "", 3);
        assert_eq!(r.player_count(), 8);
        assert!(!r.add_player("ninth", "Ninth", ""), "a ninth join is refused");
        // a full team takes nobody from the other
        r.join_team("local", 1);
        assert_eq!(r.teams[0][0].account_id, "local");
    }

    #[test]
    fn only_score_based_free_for_all_requires_a_time_limit() {
        let mut r = versus(2, 1);
        r.set_match_duration(0);
        assert_eq!(r.match_setup().setup.rules.duration, 0);
        r.set_team_style(LobbyStyle::FreeForAll);
        assert_eq!(r.data().match_duration, 420);
        assert_eq!(r.match_setup().setup.rules, SetupRules { knockouts_to_win: 0, duration: 420, stocks: false });

        r.set_match_duration(150);
        r.set_match_duration(0);
        assert_eq!(r.match_duration, 150);
        assert!(r.set_option(OptionKey::Stocks, OptionValue::Bool(true)));
        assert_eq!(r.match_duration, 150);
        r.set_match_duration(0);
        assert_eq!(r.match_setup().setup.rules, SetupRules { knockouts_to_win: 4, duration: 0, stocks: true });
        assert!(r.set_option(OptionKey::Stocks, OptionValue::Bool(false)));
        assert_eq!(r.match_duration, 420);

        // A stale lobby snapshot must not produce an endless match.
        r.match_duration = 0;
        assert_eq!(r.match_setup().setup.rules.duration, 420);
        let mut loaded = LobbyRules::new();
        loaded.load(&r.data());
        assert_eq!(loaded.match_duration, 420);
        loaded.set_team_style(LobbyStyle::Versus);
        loaded.set_match_duration(0);
        assert_eq!(loaded.match_duration, 0);
    }

    #[test]
    fn ffa_starts_from_three() {
        let mut r = versus(2, 0);
        r.set_team_style(LobbyStyle::FreeForAll);
        assert_eq!(r.get_start_match_blockers(), vec![BLOCKER_NOT_ENOUGH]);
        r.add_bot(0, "finn", "", 3);
        assert!(r.can_start_match(), "3: {:?}", r.get_start_match_blockers());
        assert_eq!(r.match_setup().setup.team_style, FREE_FOR_ALL);
        r.add_bot(0, "batman", "", 3);
        assert!(r.can_start_match());
        let m = r.match_setup();
        assert_eq!(m.setup.team_style, FREE_FOR_ALL);
        // the lobby's order
        assert_eq!(m.ids, vec!["local", "bot-1", "bot-2", "bot-3"]);
    }

    #[test]
    fn a_full_balanced_lobby_starts_and_alternates_its_teams() {
        let mut r = lobby();
        r.add_bot(0, "shaggy", "", 3);
        r.add_bot(1, "batman", "", 5);
        r.add_bot(1, "finn", "", BOT_DIFFICULTY_EXPERT);
        assert!(r.can_start_match());
        let m = r.match_setup();
        assert_eq!(m.ids, vec!["local", "bot-2", "bot-1", "bot-3"]);
        assert_eq!(m.usernames, vec!["Me", "Batman", "Shaggy", "Finn"]);
        assert_eq!(m.setup.players[1].difficulty, 3);
        assert_eq!(m.setup.players[3].difficulty, 4, "Expert's level");
        assert_eq!(m.setup.rules, SetupRules { knockouts_to_win: 4, duration: 420, stocks: false });
    }

    #[test]
    fn a_style_change_hands_the_extra_players_over() {
        let mut r = lobby();
        r.add_bot(0, "shaggy", "", 3);
        r.add_bot(1, "batman", "", 3);
        r.set_team_style(LobbyStyle::FreeForAll);
        for _ in 0..3 {
            r.add_bot(0, "finn", "", 3);
        }
        r.join_team("bot-2", 0);
        assert_eq!(r.teams[0].len(), 6);
        r.set_team_style(LobbyStyle::Versus);
        // six: the sides even out at three, the first team's last bots going over
        assert_eq!(r.player_count(), 6);
        assert_eq!(r.teams[0].len(), 3);
        assert_eq!(
            r.teams[1].iter().map(|p| p.account_id.as_str()).collect::<Vec<_>>(),
            vec!["bot-2", "bot-5", "bot-4"]
        );
        // four: two a team, as the build's lobby
        let mut r = lobby();
        r.add_bot(0, "shaggy", "", 3);
        r.add_bot(1, "batman", "", 3);
        r.set_team_style(LobbyStyle::FreeForAll);
        r.add_bot(0, "finn", "", 3);
        r.join_team("bot-2", 0);
        assert_eq!(r.teams[0].len(), 4);
        r.set_team_style(LobbyStyle::Versus);
        assert_eq!(r.teams[0].len(), 2);
        assert_eq!(r.teams[1].iter().map(|p| p.account_id.as_str()).collect::<Vec<_>>(), vec!["bot-2", "bot-3"]);
    }

    #[test]
    fn a_versus_team_takes_four_and_a_fifth_is_refused() {
        let mut r = versus(4, 1);
        assert!(r.can_start_match(), "4v1: {:?}", r.get_start_match_blockers());
        r.add_bot(0, "batman", "", 3);
        assert_eq!(r.teams[0].len(), 4, "a fifth bot on a full team");
        r.add_player("b", "B", "");
        assert_eq!(r.teams[1].len(), 2, "a human joins the smaller team");
        r.join_team("b", 0);
        assert_eq!(r.teams[0].len(), 4, "a fifth by a team switch");
        // a fifth by way of Free For All: the change back hands a bot over
        r.set_team_style(LobbyStyle::FreeForAll);
        r.join_team("b", 0);
        assert_eq!(r.teams[0].len(), 5);
        r.set_team_style(LobbyStyle::Versus);
        assert_eq!((r.teams[0].len(), r.teams[1].len()), (3, 3), "the switch to Versus evens the sides");
        // 3v3 and 4v3: the teams alternate, the larger first, as a 2v2's
        for (a, b) in [(3, 3), (4, 3), (4, 4)] {
            let r = versus(a, b);
            let m = r.match_setup();
            assert_eq!(m.setup.team_style, TWO_VS_TWO);
            assert_eq!(m.ids.len(), a + b);
            for (slot, id) in m.ids.iter().enumerate() {
                let lobby_team = usize::from(r.teams[1].iter().any(|p| &p.account_id == id));
                assert_eq!(slot % 2, lobby_team, "{a}v{b} slot {slot}");
            }
            assert!(r.is_big());
            assert_columns(&r);
        }
    }

    /// The started match's teams are the lobby's columns: the larger column is team 0 (a tie: the first), every
    /// player of a column on its team; Free For All a team per player.
    fn assert_columns(r: &LobbyRules) {
        let m = r.match_setup();
        let first = usize::from(r.teams[1].len() > r.teams[0].len());
        for (slot, id) in m.ids.iter().enumerate() {
            let team = m.setup.players[slot].team;
            if r.team_style == LobbyStyle::FreeForAll {
                assert_eq!(team, u32::try_from(slot).unwrap(), "{id}");
                continue;
            }
            let column = usize::from(r.teams[1].iter().any(|p| &p.account_id == id));
            assert_eq!(team, u32::from(column != first), "{id}: column {column}");
        }
        let n = m.setup.players.len();
        let own = |slot: usize| u32::try_from(slot).unwrap() % crate::setup::team_count(m.setup.team_style, n);
        // (the wire names a team only where it is not the slot's own)
        for (slot, p) in m.setup.players.iter().enumerate() {
            assert_eq!(p.wire_team(slot, m.setup.team_style, n, None), (p.team != own(slot)).then_some(p.team));
        }
    }

    #[test]
    fn a_match_plays_the_lobbys_columns() {
        // 3v1 by a team switch: the alternation alone would play it 2v2
        let mut r = versus(2, 1);
        r.add_player("b", "B", "");
        assert_eq!((r.teams[0].len(), r.teams[1].len()), (2, 2));
        r.join_team("b", 0);
        assert_eq!((r.teams[0].len(), r.teams[1].len()), (3, 1));
        assert_columns(&r);
        let m = r.match_setup();
        assert_eq!(m.setup.players.iter().map(|p| p.team).collect::<Vec<_>>(), [0, 1, 0, 0]);
        assert_eq!(m.setup.players[3].wire_team(3, m.setup.team_style, 4, None), Some(0), "slot 3 would be team 1");
        // 4v2
        let r = versus(4, 2);
        assert_columns(&r);
        assert_eq!(r.match_setup().setup.players.iter().filter(|p| p.team == 0).count(), 4);
        // 1v2: the larger column is team 0
        assert_columns(&versus(1, 2));
        // a four-player Free For All to Versus: a 2v2 again
        let mut r = lobby();
        r.set_team_style(LobbyStyle::FreeForAll);
        for _ in 0..3 {
            r.add_bot(0, "shaggy", "", 3);
        }
        assert_columns(&r);
        r.set_team_style(LobbyStyle::Versus);
        assert_eq!((r.teams[0].len(), r.teams[1].len()), (2, 2));
        assert_columns(&r);
        // seven (the leader and six bots) in Free For All to Versus: 4v3
        let mut r = lobby();
        r.set_team_style(LobbyStyle::FreeForAll);
        for _ in 0..6 {
            r.add_bot(0, "shaggy", "", 3);
        }
        assert_eq!(r.teams[0].len(), 7);
        assert_columns(&r);
        r.set_team_style(LobbyStyle::Versus);
        assert_eq!((r.teams[0].len(), r.teams[1].len()), (4, 3));
        assert_eq!(r.player_count(), 7, "no bot goes");
        assert_columns(&r);
    }

    #[test]
    fn a_free_for_all_takes_eight() {
        let mut r = lobby();
        r.set_team_style(LobbyStyle::FreeForAll);
        for _ in 0..8 {
            r.add_bot(0, "finn", "", 3);
        }
        assert_eq!(r.player_count(), 8);
        assert!(!r.add_player("ninth", "Ninth", ""), "a ninth join is refused");
        assert!(r.can_start_match(), "{:?}", r.get_start_match_blockers());
        let m = r.match_setup();
        assert_eq!(m.setup.team_style, FREE_FOR_ALL);
        assert_eq!(m.ids.len(), 8);
        assert_eq!(crate::setup::team_count(m.setup.team_style, m.ids.len()), 8);
        assert_eq!(crate::setup::team_count(FREE_FOR_ALL, 4), 4);
        assert_eq!(crate::setup::team_count(TWO_VS_TWO, 8), 2);
    }

    #[test]
    fn a_big_match_draws_only_the_maps_that_hold_it() {
        let mut r = versus(2, 2);
        r.set_maps(&["small".into(), "large".into()]);
        let holds = |m: &str, s: MatchShape| !s.big || (m == "large" && s.team_style == TWO_VS_TWO);
        assert_eq!(r.match_maps(&holds), vec!["small", "large"], "four players: every map");
        r.add_bot(1, "finn", "", 3);
        assert_eq!(r.match_maps(&holds), vec!["large"]);
        r.set_team_style(LobbyStyle::FreeForAll);
        assert!(r.match_maps(&holds).is_empty());
    }

    #[test]
    fn the_match_shape_is_the_match_setups() {
        let mut r = versus(1, 1);
        assert_eq!(r.match_shape(), MatchShape { team_style: ONE_VS_ONE, big: false });
        assert_eq!(r.match_setup().setup.team_style, ONE_VS_ONE);
        r.add_bot(1, "finn", "", 3);
        assert_eq!(r.match_shape().team_style, TWO_VS_TWO);
        r.set_team_style(LobbyStyle::FreeForAll);
        assert_eq!(r.match_shape().team_style, FREE_FOR_ALL);
        assert_eq!(r.match_setup().setup.team_style, FREE_FOR_ALL);
    }

    #[test]
    fn custom_physics_round_trips_and_rejects_an_invalid_replacement() {
        use crate::{messages::OptionWire, setup::MatchSetupWire};
        use mvs_mutators::Physics;
        let mut r = lobby();
        let wire = |physics| serde_json::to_value(MatchSetupWire { physics, ..Default::default() }).unwrap();
        assert!(wire(r.match_setup().setup.physics).get("physics").is_none());
        let p = Physics { gravity: 50, jump: 125, instant_cooldowns: true, respawn_delay: 2, ..Physics::default() };
        let p = p.with_scope(5, 0, Physics { size: 150, ..p });
        // The first field of a packed scope is gravity. Code 15 would exceed 200%.
        let invalid = serde_json::json!({"overrides":[[0,[15,0,0,0,0,0,0,0,0,0,0]]]});
        assert!(serde_json::from_value::<Physics>(invalid).is_err());
        let request = OptionWire::Physics(p);
        let value = serde_json::to_value(request).unwrap();
        assert_eq!(serde_json::from_value::<OptionWire>(value.clone()).unwrap(), request);
        assert!(r.set_option(OptionKey::Physics, OptionValue::Physics(p)));
        let bad = Physics { size: 0, ..p };
        assert!(!r.set_option(OptionKey::Physics, OptionValue::Physics(bad)));
        assert_eq!(r.options.get(OptionKey::Physics), OptionValue::Physics(p));
        assert_eq!(wire(r.match_setup().setup.physics)["physics"], value);
    }

    #[test]
    fn player_overrides_follow_the_seated_player_and_team_overrides_follow_the_column() {
        use mvs_mutators::Physics;
        let mut r = versus(1, 1);
        let p = Physics::default();
        let p = p.with_scope(1, 0, Physics { gravity: 50, ..p });
        let p = p.with_scope(5, 0, Physics { size: 150, ..p.scoped(5, 0) });
        assert!(r.set_option(OptionKey::Physics, OptionValue::Physics(p)));
        r.add_bot(1, "finn", "", 3);
        let m = r.match_setup();
        assert_eq!(m.ids[1], "local");
        assert_eq!(m.setup.physics.resolved(1, 1).gravity, 50);
        assert_eq!(m.setup.physics.resolved(1, 1).size, 150);
        assert_eq!(m.setup.physics.resolved(0, 0).gravity, 100);
        assert_eq!(m.setup.physics.resolved(0, 0).size, 100);
        r.set_team_style(LobbyStyle::FreeForAll);
        assert_eq!(r.match_ids()[0], "local");
        assert_eq!(r.options.physics.resolved(255, 0).size, 150);
        r.join_team("local", 1);
        assert_eq!(r.match_ids()[2], "local");
        assert_eq!(r.options.physics.resolved(255, 2).size, 150);
        assert!(r.join_spectators("local"));
        assert!(!r.options.physics.has_player_overrides());
    }

    #[test]
    fn the_dodge_options_reach_the_set_up_and_leave_the_beta_off_the_wire() {
        let mut r = lobby();
        let wire = |d: DodgeOptions| {
            let w = crate::setup::MatchSetupWire { dodge: d, ..Default::default() };
            serde_json::to_value(&w).expect("the set-up writes")
        };
        assert!(wire(r.match_setup().setup.dodge).get("dodge").is_none(), "the beta's rules are left off");
        // (the choices made while the switch is off play the beta's, and are kept)
        let off = DodgeOptions { count: 6, recharge: 0, on_hits: true, steady: true, on: false };
        assert!(r.set_option(OptionKey::Dodge, OptionValue::Dodge(off)));
        assert_eq!(r.match_setup().setup.dodge, DodgeOptions::default());
        assert_eq!(r.options.dodge, off);
        let d = DodgeOptions { on: true, ..off };
        assert!(r.set_option(OptionKey::Dodge, OptionValue::Dodge(d)));
        assert_eq!(r.match_setup().setup.dodge, d);
        assert_eq!(
            wire(d)["dodge"],
            serde_json::json!({ "on": true, "count": 6, "recharge": 0, "onHits": true, "steady": true })
        );
        // refused: an unlisted count, a refill past the list, a value of another kind
        assert!(!r.set_option(OptionKey::Dodge, OptionValue::Dodge(DodgeOptions { count: 7, ..d })));
        assert!(!r.set_option(OptionKey::Dodge, OptionValue::Dodge(DodgeOptions { recharge: 5, ..d })));
        assert!(!r.set_option(OptionKey::Dodge, OptionValue::Bool(true)));
        assert_eq!(r.match_setup().setup.dodge, d);
    }

    #[test]
    fn the_wheel_options_make_the_set_ups_rule() {
        let mut r = lobby();
        assert_eq!(r.match_setup().setup.wheel, None);
        assert!(!r.set_option(OptionKey::Wheel, OptionValue::Bool(true)));
        let on = WheelOptions { on: true, ..WheelOptions::default() };
        assert!(r.set_option(OptionKey::Wheel, OptionValue::Wheel(on)));
        let w = r.match_setup().setup.wheel.expect("the rule");
        assert_eq!(
            (w.pool.len(), w.seconds, w.warn, w.chaos.as_deref(), w.two),
            (mvs_mutators::ALL.len(), 20, 3, None, false)
        );
        // the choices: a window, a warning, a rate, two at once and a pool without its first
        let o = WheelOptions { seconds: 45, warn: 5, chaos: 0, two: true, ..on.with(0, false) };
        assert!(r.set_option(OptionKey::Wheel, OptionValue::Wheel(o)));
        let w = r.match_setup().setup.wheel.expect("the rule");
        assert_eq!(
            (w.pool.len(), w.seconds, w.warn, w.chaos.as_deref(), w.two),
            (mvs_mutators::ALL.len() - 1, 45, 5, Some("off"), true)
        );
        assert!(!w.pool.contains(&mvs_mutators::ALL[0].key.to_owned()));
        // refused: an unlisted window, an empty pool
        assert!(!r.set_option(OptionKey::Wheel, OptionValue::Wheel(WheelOptions { seconds: 7, ..on })));
        let none = (0..mvs_mutators::ALL.len()).fold(on, |o, i| o.with(i, false));
        assert!(!r.set_option(OptionKey::Wheel, OptionValue::Wheel(none)));
        // the lobby's state carries the options to its members
        let mut other = LobbyRules::new();
        other.load(&r.data());
        assert_eq!(other.options.wheel, o);
    }

    #[test]
    fn ffa_has_no_ringout_count_unless_stocks() {
        let mut r = lobby();
        r.set_team_style(LobbyStyle::FreeForAll);
        assert_eq!(r.match_setup().setup.rules.knockouts_to_win, 0);
        assert!(r.set_option(OptionKey::Stocks, OptionValue::Bool(true)));
        assert_eq!(r.match_setup().setup.rules.knockouts_to_win, 4);
        assert!(!r.set_option(OptionKey::Mutators, OptionValue::Set(MutatorSet(1))));
        assert!(!r.set_option(OptionKey::Mutators, OptionValue::Set(MutatorSet(1 << MUTATOR_CHOICES))));
        assert!(!r.set_option(OptionKey::Public, OptionValue::Set(MutatorSet(2))));
    }

    #[test]
    fn the_mutators_run_together_in_the_lists_order() {
        let mut r = lobby();
        assert!(r.match_setup().setup.mutators.is_empty());
        let m = MutatorSet::default().with(6, true).with(4, true).with(0, true).with(99, true);
        assert_eq!(m, MutatorSet((1 << 4) | (1 << 6)), "no bit for the empty entry or one past the list");
        assert!(r.set_option(OptionKey::Mutators, OptionValue::Set(m)));
        assert_eq!(r.match_setup().setup.mutators, vec!["Mutator_Giant", "Mutator_LowGravity"]);
        assert!(r.set_option(OptionKey::Mutators, OptionValue::Set(MutatorSet(MutatorSet::ALL))));
        assert_eq!(r.match_setup().setup.mutators.len(), MUTATOR_CHOICES - 1);
        assert_eq!(serde_json::to_value(r.options).unwrap()["mutators"], serde_json::json!(MutatorSet::ALL));
    }

    #[test]
    fn leaving_moves_the_lead_and_the_ready_list() {
        let mut r = lobby();
        r.add_player("b", "B", "");
        r.set_ready("b", true);
        assert_eq!(r.ready, vec!["local", "b"]);
        r.remove_player("local");
        assert_eq!(r.leader_id, "b");
        assert_eq!(r.ready, vec!["b"]);
        assert!(!r.promote_new_leader("local"));
    }

    /// A lobby of the leader and `n` more humans, each ready.
    fn humans(n: usize) -> LobbyRules {
        let mut r = lobby();
        for i in 0..n {
            let id = format!("h{i}");
            assert!(r.add_player(&id, &id, ""));
            r.set_ready(&id, true);
        }
        r
    }

    #[test]
    fn a_human_moves_between_a_team_and_the_spectators() {
        let mut r = humans(2);
        r.add_bot(1, "finn", "", 3);
        assert!(r.join_spectators("h0"));
        assert!(r.is_spectator("h0"));
        assert!(r.find_player("h0").is_none());
        assert_eq!(r.find("h0").map(|p| p.username.as_str()), Some("h0"));
        assert!(r.ready.contains(&"h0".to_string()), "a move keeps the ready");
        assert!(!r.join_spectators("h0"), "already one");
        assert!(!r.join_spectators("bot-1"), "a bot is never a spectator");
        // a spectator is not waited for
        r.set_ready("h0", false);
        assert!(r.can_start_match(), "{:?}", r.get_start_match_blockers());
        r.set_ready("h0", true);
        assert_eq!(r.match_setup().ids.len(), 3, "a spectator has no slot");
        // back to the players: the smaller team
        assert!(r.join_players("h0"));
        assert!(!r.is_spectator("h0"));
        assert_eq!(r.player_count(), 4);
        assert!(!r.join_players("h0"), "not a spectator");
        assert!(r.can_start_match(), "back as a player, still ready");
    }

    #[test]
    fn an_unready_spectator_does_not_block_the_start() {
        let mut r = humans(3);
        r.add_bot(1, "finn", "", 3);
        assert!(r.add_spectator("s", "S", ""));
        assert!(!r.ready.contains(&"s".to_string()));
        assert!(r.can_start_match(), "{:?}", r.get_start_match_blockers());
    }

    #[test]
    fn an_unready_player_still_blocks_the_start() {
        let mut r = humans(3);
        r.add_bot(1, "finn", "", 3);
        assert!(r.add_spectator("s", "S", ""));
        r.set_ready("h1", false);
        assert_eq!(r.get_start_match_blockers(), vec![BLOCKER_NOT_READY]);
    }

    #[test]
    fn a_lobby_with_no_players_cannot_start() {
        let mut r = versus(1, 0);
        assert!(r.add_spectator("s", "S", ""));
        r.set_ready("s", true);
        assert!(r.join_spectators("local"));
        assert!(r.players().is_empty());
        assert!(!r.can_start_match());
    }

    #[test]
    fn a_full_team_and_a_full_block_refuse_the_move() {
        // 4v4 full: a spectator stays one
        let mut r = versus(4, 4);
        assert!(r.add_spectator("s", "S", ""));
        assert!(!r.join_players("s"));
        assert!(r.is_spectator("s"));
        // four spectators: a fifth is refused, by a join or by a move
        let mut r = humans(5);
        for i in 0..4 {
            assert!(r.join_spectators(&format!("h{i}")));
        }
        assert!(!r.has_spectator_room());
        assert!(!r.join_spectators("h4"));
        assert!(!r.add_spectator("late", "Late", ""));
        assert!(r.add_spectator("h0", "h0", ""), "a member stays where they are");
        assert_eq!(r.spectators.len(), MAX_SPECTATORS);
    }

    #[test]
    fn too_many_spectators_blocks_in_the_builds_order() {
        let mut r = versus(1, 0);
        // (more than the joins allow: a lobby loaded so)
        for i in 0..=MAX_SPECTATORS {
            let id = format!("s{i}");
            r.spectators.push(human_row(&id, "S", ""));
            r.ready.push(id);
        }
        r.set_maps(&[]);
        assert_eq!(
            r.get_start_match_blockers(),
            vec![BLOCKER_NOT_ENOUGH, BLOCKER_TOO_MANY_SPECTATORS, BLOCKER_NO_MAPS],
            "after the team checks, before the maps"
        );
        r.spectators.pop();
        assert!(!r.get_start_match_blockers().contains(&BLOCKER_TOO_MANY_SPECTATORS));
    }

    #[test]
    fn a_spectator_is_kicked_promoted_and_travels() {
        let mut r = humans(1);
        assert!(r.add_spectator("s", "S", "icon_a"));
        assert!(r.set_icon("s", "icon_b"));
        assert!(r.promote_new_leader("s"));
        assert_eq!(r.leader_id, "s");
        let mut back = LobbyRules::new();
        back.load(&r.data());
        assert_eq!(back.spectators, r.spectators);
        assert_eq!(serde_json::to_value(r.data()).unwrap()["spectators"][0]["accountId"], "s");
        // the spectator leader leaves: the first human player leads
        assert_eq!(r.remove_player("s").map(|p| p.account_id), Some("s".into()));
        assert!(r.spectators.is_empty());
        assert_eq!(r.leader_id, "local");
        // none: absent on the wire
        assert!(serde_json::to_value(r.data()).unwrap().get("spectators").is_none());
        // the last player leaves a spectator: it leads
        let mut r = LobbyRules::new();
        r.add_player("a", "A", "");
        r.add_spectator("s", "S", "");
        r.remove_player("a");
        assert_eq!(r.leader_id, "s");
    }

    #[test]
    fn maps_are_kept_once_each() {
        let mut r = lobby();
        r.set_maps(&["a".into(), "b".into(), "a".into()]);
        assert_eq!(r.enabled_maps, vec!["a", "b"]);
        r.set_maps(&[]);
        assert!(r.get_start_match_blockers().contains(&BLOCKER_NO_MAPS));
    }

    #[test]
    fn the_weathers_stay_in_step_with_the_maps() {
        let mut r = lobby();
        assert_eq!(r.map_weathers, vec![Weather::DEFAULT], "the first map's");
        r.set_maps_with(
            &["a".into(), "b".into(), "a".into()],
            &[sky(SkyPick::Rain), sky(SkyPick::Snow), time(TimePick::Night)],
        );
        assert_eq!(
            (r.enabled_maps.clone(), r.map_weathers.clone()),
            (vec!["a".into(), "b".into()], vec![sky(SkyPick::Rain), sky(SkyPick::Snow)])
        );
        // (a map that stays keeps its pick, a new one is Default)
        r.set_maps(&["c".into(), "b".into()]);
        assert_eq!(r.map_weathers, vec![Weather::DEFAULT, sky(SkyPick::Snow)]);
        assert_eq!((r.weather_of("b"), r.weather_of("a")), (sky(SkyPick::Snow), Weather::DEFAULT));
        // (a short list: the rest keep theirs)
        r.set_maps_with(&["b".into(), "c".into()], &[Weather::new(TimePick::Random, SkyPick::Random)]);
        assert_eq!(r.map_weathers, vec![Weather::new(TimePick::Random, SkyPick::Random), Weather::DEFAULT]);
        let mut d = r.data();
        let mut back = LobbyRules::new();
        back.load(&d);
        assert_eq!(back.weather_of("b"), Weather::new(TimePick::Random, SkyPick::Random));
        // (a short list on the wire: Default for the rest)
        d.map_weathers.clear();
        back.load(&d);
        assert_eq!(back.map_weathers, vec![Weather::DEFAULT, Weather::DEFAULT]);
    }

    #[test]
    fn a_short_list_keeps_the_picks_of_the_maps_past_its_end() {
        let mut r = lobby();
        r.set_maps_with(&["a".into(), "b".into()], &[sky(SkyPick::Rain), sky(SkyPick::Snow)]);
        r.set_maps_with(&["a".into(), "b".into(), "c".into()], &[time(TimePick::Night)]);
        assert_eq!(r.map_weathers, vec![time(TimePick::Night), sky(SkyPick::Snow), Weather::DEFAULT]);
    }

    #[test]
    fn an_unknown_weather_name_reads_as_default_in_a_lobby() {
        let mut v = serde_json::to_value(LobbyRules::new().data()).unwrap();
        v["enabledMaps"] = serde_json::json!(["a", "b"]);
        v["mapWeathers"] = serde_json::json!([{"time": "night", "sky": "fog"}, {"sky": "snow"}]);
        let d: LobbyData = serde_json::from_value(v).unwrap();
        assert_eq!(d.map_weathers, vec![time(TimePick::Night), sky(SkyPick::Snow)]);
    }

    #[test]
    fn a_start_judged_for_another_shape_does_not_hold() {
        let r = lobby();
        assert!(r.start_shape_holds(None), "an older game sends none");
        assert!(r.start_shape_holds(Some(r.match_shape())));
        let other = MatchShape { team_style: FREE_FOR_ALL, big: true };
        assert_ne!(other, r.match_shape());
        assert!(!r.start_shape_holds(Some(other)));
    }

    #[test]
    fn a_lobby_without_weathers_reads() {
        let mut v = serde_json::to_value(LobbyRules::new().data()).unwrap();
        assert!(v.get("mapWeathers").is_none(), "every pick Default: not sent");
        v["enabledMaps"] = serde_json::json!(["a", "b"]);
        let d: LobbyData = serde_json::from_value(v).unwrap();
        let mut r = LobbyRules::new();
        r.load(&d);
        assert_eq!(r.map_weathers, vec![Weather::DEFAULT, Weather::DEFAULT]);
        r.set_maps_with(&["a".into()], &[time(TimePick::Sunset)]);
        let v = serde_json::to_value(r.data()).unwrap();
        assert_eq!(v["mapWeathers"], serde_json::json!([{"time": "sunset", "sky": "default"}]));
    }

    fn ids(t: &[LobbyPlayer]) -> Vec<&str> {
        t.iter().map(|p| p.account_id.as_str()).collect()
    }

    #[test]
    fn three_or_four_teams_play_a_2v2_of_that_many_teams_each_named() {
        let mut r = lobby();
        assert!(r.set_option(OptionKey::Teams, OptionValue::Count(3)));
        assert_eq!((r.team_count(), r.options.teams), (3, 3));
        r.add_bot(1, "finn", "", 3);
        assert_eq!(r.get_start_match_blockers(), vec![BLOCKER_NOT_ENOUGH], "an empty team blocks");
        r.add_bot(2, "batman", "", 3);
        r.add_bot(2, "shaggy", "", 3);
        assert!(r.can_start_match(), "{:?}", r.get_start_match_blockers());
        assert_eq!(r.match_shape(), MatchShape { team_style: TWO_VS_TWO, big: false });
        let m = r.match_setup();
        assert_eq!((m.setup.team_style, m.setup.teams), (TWO_VS_TWO, Some(3)));
        // the columns in turn, each its own team, every team named on the wire
        assert_eq!(m.ids, ["local", "bot-1", "bot-2", "bot-3"]);
        assert_eq!(m.setup.players.iter().map(|p| p.team).collect::<Vec<_>>(), [0, 1, 2, 2]);
        for (slot, p) in m.setup.players.iter().enumerate() {
            assert_eq!(p.wire_team(slot, m.setup.team_style, 4, m.setup.teams), Some(p.team));
        }
        // four teams of two: a big match of eight
        let mut r = lobby();
        assert!(r.set_option(OptionKey::Teams, OptionValue::Count(4)));
        for t in [0, 1, 1, 2, 2, 3, 3] {
            r.add_bot(t, "finn", "", 3);
        }
        assert_eq!(r.player_count(), 8);
        assert!(!r.add_player("ninth", "Ninth", ""), "eight in all");
        assert!(r.can_start_match(), "{:?}", r.get_start_match_blockers());
        assert_eq!(r.match_shape(), MatchShape { team_style: TWO_VS_TWO, big: true });
        let m = r.match_setup();
        assert_eq!(m.setup.teams, Some(4));
        assert_eq!(m.setup.players.iter().map(|p| p.team).collect::<Vec<_>>(), [0, 1, 2, 3, 0, 1, 2, 3]);
        // two teams stay as they were: no count on the wire
        assert_eq!(versus(2, 1).match_setup().setup.teams, None);
    }

    #[test]
    fn a_team_of_three_takes_two_and_a_joiner_the_smallest_team() {
        let mut r = lobby();
        assert!(r.set_option(OptionKey::Teams, OptionValue::Count(3)));
        for _ in 0..4 {
            r.add_bot(0, "finn", "", 3);
        }
        assert_eq!(r.teams[0].len(), 2, "a third on a full team is refused");
        assert!(r.add_player("b", "B", ""));
        assert!(r.add_player("c", "C", ""));
        assert!(r.add_player("d", "D", ""));
        assert_eq!([r.teams[1].len(), r.teams[2].len()], [2, 1], "the smallest team, the first of a tie");
        // a switch to any team with room
        r.join_team("d", 1);
        assert_eq!(ids(&r.teams[1]), ["b", "d"], "a full first team takes nobody");
        r.join_team("d", 0);
        assert_eq!(r.teams[0].len(), 2);
        r.join_team("b", 9);
        assert_eq!(ids(&r.teams[1]), ["b", "d"], "a team past the count");
    }

    #[test]
    fn fewer_teams_hand_their_players_to_the_teams_left() {
        let mut r = lobby();
        assert!(r.set_option(OptionKey::Teams, OptionValue::Count(4)));
        for t in [1, 2, 2, 3, 3, 0, 1] {
            r.add_bot(t, "finn", "", 3);
        }
        assert_eq!(r.teams.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2, 2]);
        assert!(r.set_option(OptionKey::Teams, OptionValue::Count(3)));
        // three teams take 2 each: the fourth team's two bots have no place and go
        assert_eq!(r.teams.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
        assert_eq!(ids(&r.teams[0]), ["local", "bot-6"]);
        // two teams take 4 each: the third team's two join them, the first of a tie first
        assert!(r.set_option(OptionKey::Teams, OptionValue::Count(2)));
        assert_eq!(r.teams.iter().map(Vec::len).collect::<Vec<_>>(), [3, 3]);
        assert_eq!(r.player_count(), 6, "nobody goes");
        r.add_bot(0, "finn", "", 3);
        r.add_bot(1, "finn", "", 3);
        assert_eq!(r.teams.iter().map(Vec::len).collect::<Vec<_>>(), [4, 4]);
        // more: the teams of 4 hand their last bots to the new teams, 2 a team
        assert!(r.set_option(OptionKey::Teams, OptionValue::Count(4)));
        assert_eq!(r.teams.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2, 2]);
        assert_eq!(r.player_count(), 8, "nobody goes");
        // refused: a count off the list, a value of another kind
        for v in [OptionValue::Count(1), OptionValue::Count(5), OptionValue::Bool(true)] {
            assert!(!r.set_option(OptionKey::Teams, v), "{v:?}");
        }
        assert_eq!((r.team_count(), r.options.teams), (4, 4));
    }

    #[test]
    fn a_team_count_travels_and_is_left_off_at_two() {
        let mut r = lobby();
        assert!(serde_json::to_value(r.data()).unwrap()["options"].get("teams").is_none());
        assert!(r.set_option(OptionKey::Teams, OptionValue::Count(3)));
        r.add_bot(2, "finn", "", 3);
        let text = serde_json::to_string(&r.data()).unwrap();
        assert!(text.contains(r#""teams":3"#));
        let mut back = LobbyRules::new();
        back.load(&serde_json::from_str(&text).unwrap());
        assert_eq!((back.team_count(), ids(&back.teams[2])), (3, vec!["bot-1"]));
        // a Free For All and back: the share of three teams
        let mut r = lobby();
        assert!(r.set_option(OptionKey::Teams, OptionValue::Count(3)));
        r.set_team_style(LobbyStyle::FreeForAll);
        for _ in 0..5 {
            r.add_bot(0, "finn", "", 3);
        }
        assert_eq!(r.teams[0].len(), 6);
        r.set_team_style(LobbyStyle::Versus);
        assert_eq!(r.teams.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
    }

    #[test]
    fn ko_zoom_is_opt_in_and_independent_of_the_ko_cam() {
        let mut r = lobby();
        assert!(!r.match_setup().setup.ko_zoom);
        assert!(!serde_json::to_string(&r.data()).unwrap().contains("koZoom"));
        assert!(r.set_option(OptionKey::KoCam, OptionValue::Bool(false)));
        assert!(r.set_option(OptionKey::KoZoom, OptionValue::Bool(true)));
        assert!(r.match_setup().setup.ko_zoom);
        assert!(r.options.highlights().is_none());
        assert!(serde_json::to_string(&r.data()).unwrap().contains(r#""koZoom":true"#));
        assert!(r.set_option(OptionKey::KoZoom, OptionValue::Bool(false)));
        assert!(!r.match_setup().setup.ko_zoom);
    }

    #[test]
    fn friendly_fire_reaches_the_set_up() {
        let mut r = lobby();
        assert!(!r.match_setup().setup.friendly_fire);
        assert!(r.set_option(OptionKey::FriendlyFire, OptionValue::Bool(true)));
        assert!(r.match_setup().setup.friendly_fire);
        assert!(serde_json::to_string(&r.data()).unwrap().contains(r#""friendlyFire":true"#));
    }

    /// A 1 vs 1 of the leader and h0, and `line` spectators s0.., every one ready.
    fn rotation(line: usize) -> LobbyRules {
        let mut r = humans(1);
        for i in 0..line {
            let id = format!("s{i}");
            assert!(r.add_spectator(&id, &id, ""));
        }
        r
    }

    #[test]
    fn winner_stays_on_turns_on_for_a_1v1_of_humans_with_a_line() {
        let on = OptionValue::Bool(true);
        assert!(!rotation(0).set_option(OptionKey::Rotation, on), "two: no line");
        let mut r = rotation(1);
        r.add_bot(1, "finn", "", 3);
        assert!(!r.set_option(OptionKey::Rotation, on), "a 1v2");
        let mut r = versus(1, 1);
        r.add_spectator("s", "S", "");
        r.add_spectator("t", "T", "");
        assert!(!r.set_option(OptionKey::Rotation, on), "a bot in a seat");
        let mut r = rotation(1);
        assert!(r.set_option(OptionKey::Teams, OptionValue::Count(3)));
        assert!(!r.set_option(OptionKey::Rotation, on), "three teams");
        let mut r = rotation(1);
        r.set_team_style(LobbyStyle::FreeForAll);
        assert!(!r.set_option(OptionKey::Rotation, on), "a Free For All");
        let mut r = rotation(1);
        assert!(r.set_option(OptionKey::Rotation, on));
        // while it is on: no bot, no style, no team count, no switch; a joiner waits in the line
        r.add_bot(1, "finn", "", 3);
        r.set_team_style(LobbyStyle::FreeForAll);
        assert!(!r.set_option(OptionKey::Teams, OptionValue::Count(3)));
        r.join_team("h0", 0);
        assert!(!r.join_players("s0"));
        assert_eq!((r.player_count(), r.team_style, r.team_count()), (2, LobbyStyle::Versus, 2));
        assert!(r.add_player("late", "Late", ""));
        assert_eq!(ids(&r.spectators), ["s0", "late"]);
        assert!(r.has_room_for_joiner());
    }

    #[test]
    fn the_loser_goes_to_the_back_of_the_line() {
        let mut r = rotation(2);
        assert!(r.set_option(OptionKey::Rotation, OptionValue::Bool(true)));
        assert_eq!(r.seats(), ["local", "h0"]);
        r.rotate(&["h0".into()]);
        assert_eq!((r.seats(), ids(&r.spectators)), (vec!["local".into(), "s0".into()], vec!["s1", "h0"]));
        // a draw: both stay
        r.rotate(&[]);
        assert_eq!(r.seats(), ["local", "s0"]);
        // one who sits out is skipped, and back in waits for its turn
        assert!(r.sit_out("s1", true));
        r.rotate(&["local".into()]);
        assert_eq!((r.seats(), ids(&r.spectators)), (vec!["h0".into(), "s0".into()], vec!["s1", "local"]));
        assert!(r.sit_out("s1", false));
        // a seated one who steps out gives the seat to the line
        assert!(r.sit_out("s0", true));
        assert_eq!(ids(&r.spectators), ["s1", "local", "s0"]);
        assert!(r.fill_seats());
        assert_eq!(r.seats(), ["h0", "s1"]);
        // the line travels
        let mut back = LobbyRules::new();
        back.load(&serde_json::from_str(&serde_json::to_string(&r.data()).unwrap()).unwrap());
        assert!(back.spectators.iter().any(|p| p.account_id == "s0" && p.sits_out));
    }

    #[test]
    fn under_three_in_the_rotation_ends_it() {
        let mut r = rotation(1);
        assert!(r.set_option(OptionKey::Rotation, OptionValue::Bool(true)));
        assert!(!r.keep_rotation());
        assert!(r.sit_out("s0", true));
        assert!(r.keep_rotation(), "two left in it");
        assert!(!r.options.rotation);
        assert!(r.spectators.iter().all(|p| !p.sits_out), "off, nobody sits out");
        // a leaver: the seat waits for the line, which is empty
        let mut r = rotation(1);
        assert!(r.set_option(OptionKey::Rotation, OptionValue::Bool(true)));
        r.remove_player("h0");
        r.fill_seats();
        assert_eq!(r.seats(), ["local", "s0"]);
        assert!(r.keep_rotation());
        // off by the leader: a plain lobby again
        let mut r = rotation(2);
        assert!(r.set_option(OptionKey::Rotation, OptionValue::Bool(true)));
        assert!(r.sit_out("s1", true));
        assert!(r.set_option(OptionKey::Rotation, OptionValue::Bool(false)));
        assert!(!r.sit_out("s0", true), "no rule, no line");
        assert!(r.spectators.iter().all(|p| !p.sits_out));
    }
}
