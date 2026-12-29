//! The match's set-up as the sim reads it: `MatchSetupWire` with the local parts (`arcade`, `mode`), and the input
//! preferences. A set-up is the World's input, not its state: the World keeps it behind an `Arc`, outside the hash and
//! the snapshot.
//!
//! The wire form and its checks belong with the protocol; the types here are the sim's view of it.

use crate::Real;
use crate::names::Name;

/// `TeamStyle`: 0 1v1, 1 2v2, 2 free for all.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum TeamStyle {
    #[default]
    OneVsOne = 0,
    TwoVsTwo = 1,
    FreeForAll = 2,
}

/// `rules`: the custom game rules.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rules {
    pub knockouts_to_win: Real,
    pub duration: Real,
    /// `stocks?: true`.
    pub stocks: bool,
}

/// `MatchPlayerWire`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct MatchPlayer {
    pub bot: bool,
    pub difficulty: Option<Real>,
    /// A roster key; `None` the default character.
    pub character: Option<String>,
    pub team: Option<u8>,
    pub start: Option<u8>,
    pub starting_damage: Option<Real>,
    pub perks: Vec<String>,
    pub taunts: Vec<String>,
    pub ring_out: Option<String>,
    pub banner: Option<String>,
    pub skin: Option<String>,
    pub input: InputPrefs,
}

/// `InputPrefs` (`Struct_Preferences_Input`); `Default` is `DEFAULT_INPUT_PREFS`, the wire's absent fields.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InputPrefs {
    /// E_FastfallType: 0 Hold, 1 Tap.
    pub fastfall: u8,
    pub double_crouch_jump_down: bool,
    pub ignore_right_stick_diagonals: bool,
    pub swapped_ground: bool,
    pub swapped_air: bool,
    /// Frames: 0..30, or 10000 (no cap).
    pub input_buffer_cap: u16,
    pub input_buffer_hold: bool,
    pub attack_picks_up_items: bool,
}

impl Default for InputPrefs {
    fn default() -> Self {
        InputPrefs {
            fastfall: 0,
            double_crouch_jump_down: true,
            ignore_right_stick_diagonals: false,
            swapped_ground: false,
            swapped_air: false,
            input_buffer_cap: 10000,
            input_buffer_hold: false,
            attack_picks_up_items: true,
        }
    }
}

/// `ArcadeRound`: the run's difficulty (1..3) and the 1-based round.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ArcadeRound {
    pub difficulty: u8,
    pub stage: u8,
}

/// `MatchMode`: a match whose mode spawns its own pawns.
#[derive(Clone, PartialEq, Debug)]
pub enum MatchMode {
    /// `TutorialMode`: the TutorialActor class the level runs and the character keys it may spawn, in roster order.
    /// The `tutorials` (every TutorialActor class's data) are the match's data, not its set-up, here.
    Tutorial { actor: String, cast: Vec<String> },
    /// The port's own Waves mode (`modes/waves/`): the player, set-up player 0, against a stream of bots drawn from
    /// `cast` (`modes::waves::draw_cast`), which the match loads up front.
    Waves { variant: WavesVariant, cast: Vec<String> },
    /// The port's own Gauntlet mode (`modes/gauntlet/`): the player, set-up player 0, through a run of waves of bots
    /// drawn from `cast` (`modes::gauntlet::draw_cast`), which the match loads up front, picking cards between them.
    Gauntlet { cast: Vec<String> },
}

impl MatchMode {
    /// The character keys the mode may spawn past the set-up's players, loaded with them.
    pub fn cast(&self) -> &[String] {
        match self {
            MatchMode::Tutorial { cast, .. } | MatchMode::Waves { cast, .. } | MatchMode::Gauntlet { cast } => cast,
        }
    }
}

/// A Waves run's goal: the run ends at the player's ring-out either way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WavesVariant {
    /// 100 Ring-Outs: the run is cleared at the hundredth ring-out; its record is the time.
    RingOuts100,
    /// Endless: the record is the count of ring-outs.
    Endless,
}

/// The port's own Chaos Wheel rule (`world/wheel.rs`): the match plays `seconds` plain, then every `seconds` one
/// mutator of `pool` comes on for every fighter and the one before it ends.
#[derive(Clone, PartialEq, Debug)]
pub struct Wheel {
    /// The MutatorData_Map keys that may be rolled; the rule's indexes (`world::wheel::WheelStatus`) are into it.
    pub pool: Vec<String>,
    /// A window's length, in seconds.
    pub seconds: Real,
    /// How long ahead of a change the next mutator is drawn, so the HUD can name it, in seconds.
    pub warn: Real,
    /// How many of the pool's Chaos mutators a round of the draw's bag holds.
    pub chaos: mvs_mutators::ChaosRate,
    /// Two at once: late in the match (`world::wheel`'s `late`) each change brings two mutators.
    pub two: bool,
}

impl Wheel {
    /// A custom game's window.
    pub const SECONDS: Real = 20.0;
    /// A custom game's warning.
    pub const WARN: Real = 3.0;

    /// A custom game's rule over `pool`.
    pub fn of(pool: Vec<String>) -> Wheel {
        Wheel { pool, seconds: Wheel::SECONDS, warn: Wheel::WARN, chaos: mvs_mutators::ChaosRate::Normal, two: false }
    }
}

/// `MatchSetup`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct MatchSetup {
    pub team_style: TeamStyle,
    pub players: Vec<MatchPlayer>,
    pub rules: Option<Rules>,
    /// `flow`: the intro and the match start run (a custom game); false in the Lab.
    pub flow: bool,
    pub allow_hazards: bool,
    pub local_play: bool,
    pub mutators: Vec<String>,
    pub arcade: Option<ArcadeRound>,
    pub mode: Option<MatchMode>,
    /// The port's own Chaos Wheel rule, or None (off).
    pub wheel: Option<Wheel>,
    /// (the port's own) What a fighter deals spares the fighters of another team: its attacks, grabs, projectiles and
    /// what its moves spawn do nothing to them, while the stage's hazards and an item the stage dropped hit as ever
    /// (`combat::phases::spares`). No menu sets it: the seam a custom rule switches on.
    pub spare_opponents: bool,
    /// (the port's own) The experimental Parry rule, on all match (`combat::parry`): a custom game's or the Lab's
    /// Parry row.
    pub parry: bool,
    /// (the port's own) The match's team count where it is not the style's (`team_count`): 3 or 4 teams of a custom
    /// game, each player's team named. None: the style's.
    pub teams: Option<u8>,
    /// (the port's own) The experimental Friendly Fire rule: the build's PandaGameMode.FriendlyFire, which it never
    /// sets, on every fighter. A custom game's row.
    pub friendly_fire: bool,
    /// (the port's own) KO Zoom (`world::ko_zoom`): which predicted ring-out holds and zooms.
    pub ko_zoom: KoZoomRule,
    /// (the port's own) The dodge meter's rules (`world::own_rules` `dodge_cost` and its neighbours): a custom
    /// game's or the Lab's Defense rows; the beta's by default.
    pub dodge: DodgeRules,
    /// Host-selected custom match rules, fixed before the first step and shared by every rollback.
    pub physics: mvs_mutators::Physics,
}

/// (the port's own) Which predicted ring-out KO Zoom holds and zooms on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum KoZoomRule {
    #[default]
    Off,
    /// A custom game's Final KO: only the ring-out that would win the match.
    FinalKo,
    /// The Lab's, which has no match end: every predicted ring-out.
    EveryKo,
}

impl KoZoomRule {
    pub fn on(self) -> bool {
        self != Self::Off
    }
}

/// (the port's own) The dodge meter's rules of a custom game or the Lab (mvs_protocol `DodgeOptions`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DodgeRules {
    /// The dodges a full meter holds (the beta's 12: EVADE_METER_COST 8.3 of MAX_EVADE_COUNT 100); 0 is no limit.
    pub count: u8,
    /// The refill over time: 0 none, 1 slow, 2 the beta's, 3 fast, 4 very fast.
    pub recharge: u8,
    /// Half a dodge back to both fighters of each hit.
    pub on_hits: bool,
    /// A dodge that spends the meter has the whole invulnerability, not the beta's share that shrinks as it empties.
    pub steady: bool,
}

/// The beta's dodge count and refill.
pub const BETA_DODGES: u8 = 12;
pub const BETA_RECHARGE: u8 = 2;

impl Default for DodgeRules {
    fn default() -> DodgeRules {
        DodgeRules { count: BETA_DODGES, recharge: BETA_RECHARGE, on_hits: false, steady: false }
    }
}

/// `MATCH_START_TICKS`: BPI_SetMatchStarted, counted from the first game tick.
pub const MATCH_START_TICKS: u32 = 420;
/// `INTRO_SEQUENCE_TICKS`: the IntroSequence starts.
pub const INTRO_SEQUENCE_TICKS: u32 = 150;
/// `INTRO_END_TICKS`: SetCameraMovement(true), EndIntro.
pub const INTRO_END_TICKS: u32 = 330;
/// `INPUT_OPEN_TICKS`.
pub const INPUT_OPEN_TICKS: u32 = 369;
/// ParentGameMode.GetPlayerStart: the PlayerStart actor tag per team style.
pub const START_TAGS: [&str; 3] = ["1v1", "2v2", "FreeForAll"];

/// The most players a match holds: the port's own big matches (Versus up to 4v4, Free For All up to eight). The
/// beta's matches have four at most.
pub const MAX_PLAYERS: usize = 8;

/// `teamCount`: AssignPlayerAndTeamIndex_Immediate's PlayerIndex % (2, 2, 4 by team style).
// Deviation: Free For All of more than four players (the port's own big matches) has a team per player, so player 4
// is nobody's ally; the build's four teams would pair player 4 with player 0.
// Deviation: (the port's own) a custom game of the Versus style may name 3 or 4 teams (`MatchSetup::teams`); the
// build's two-team styles have two.
pub fn team_count(setup: &MatchSetup) -> u8 {
    if setup.team_style == TeamStyle::FreeForAll {
        // Deviation: Local Play also allows two or three fighters. Only give them score slots:
        // an empty team's zero damage would win a scoreless timeout in GetWinners.
        let min = if setup.local_play { 2 } else { 4 };
        u8::try_from(setup.players.len().clamp(min, MAX_PLAYERS)).expect("a player count")
    } else {
        setup.teams.map_or(2, |n| n.clamp(2, MAX_TEAMS))
    }
}

/// The most teams a Versus match of the port's own holds (`MatchSetup::teams`).
pub const MAX_TEAMS: u8 = 4;

/// (the port's own) A Versus match of more than two teams (`MatchSetup::teams`): scored by each team's pool of
/// shared lives (`world::flow` `pool_ring_out`), its fighters at the Free For All starts (`start_style`).
pub fn many_teams(setup: &MatchSetup) -> bool {
    setup.team_style != TeamStyle::FreeForAll && team_count(setup) > 2
}

/// (the port's own) Whether the match keeps a pool of shared lives per team: a match of more than two teams
/// (`many_teams`) with rules and without the stock rule, which gives each player lives of their own.
pub fn team_pools(setup: &MatchSetup) -> bool {
    many_teams(setup) && setup.rules.is_some_and(|r| !r.stocks)
}

/// The team style whose PlayerStarts the match takes (`START_TAGS`, `world::starts::sorted_index`): its own.
// Deviation: (the port's own) a match of more than two teams (`many_teams`) takes Free For All's, one start a player
// in player order: the stages' PlayerStarts carry the 1v1, 2v2, FreeForAll and CoopVsAI tags (Map_M010), none for
// three or four teams.
pub fn start_style(setup: &MatchSetup) -> TeamStyle {
    if many_teams(setup) { TeamStyle::FreeForAll } else { setup.team_style }
}

/// `playerTeam`.
pub fn player_team(setup: &MatchSetup, i: usize) -> u8 {
    let n = usize::from(team_count(setup));
    setup.players[i].team.unwrap_or_else(|| u8::try_from(i % n).expect("a team below the team count"))
}

/// How many teams the per-team tallies hold (`teamKnockouts`, `teamDamage`): the team count, or more where a
/// set-up gives a player a team past it (the Lab sends teams 0..3 in the 1v1 and 2v2 styles).
pub fn team_slots(setup: &MatchSetup) -> usize {
    let highest = (0..setup.players.len()).map(|i| usize::from(player_team(setup, i)) + 1).max().unwrap_or(0);
    usize::from(team_count(setup)).max(highest)
}

/// The player's preferences, the defaults for a bot. The wire's absent
/// fields are the defaults already (`MatchPlayer::input`).
/// Deviation: the build reads the local machine's preferences, some at the literal index 0 (BaseFighter
/// FastfallMethod, DoubleCrouchJumpDown, IgnoreRightStickDiagonals), so a second local player or a remote fighter can
/// run on another player's values; the port gives each fighter its own player's.
pub fn resolve_input_prefs(p: &MatchPlayer) -> InputPrefs {
    if p.bot { InputPrefs::default() } else { p.input }
}

/// FFAGameMode's random items (StartNewMatch @2755-3054): FreeForAll with rules has them; the Lab's style 2 (no
/// rules) has none. Mutator_RandomItemSpawns and Mutator_RandomMutatorSelector start the spawner too.
const ITEM_MUTATORS: [&str; 2] = ["Mutator_RandomItemSpawns", "Mutator_RandomMutatorSelector"];

/// `itemsOn`. The port's own Chaos Wheel whose pool may roll Random Items has the items too.
pub fn items_on(setup: &MatchSetup) -> bool {
    crate::world::flow::ffa_items_on(setup)
        || setup.mutators.iter().any(|m| ITEM_MUTATORS.contains(&m.as_str()))
        || setup.wheel.as_ref().is_some_and(|w| w.pool.iter().any(|m| WHEEL_ITEM_KEYS.contains(&m.as_str())))
}

/// The match reads the items part's classes (`GameData::items`): a match with items (`items_on`), or the port's own
/// Gauntlet run, whose Pie Tin card hands the player a pie with no spawner running.
pub fn items_data_on(setup: &MatchSetup) -> bool {
    items_on(setup) || matches!(setup.mode, Some(MatchMode::Gauntlet { .. }))
}

/// The wheel's pool entries that run the item area's spawner: Random Items, and the port's own Bomb Rain and
/// Projectile Party (`world::own_rules`).
const WHEEL_ITEM_KEYS: [&str; 3] = ["Mutator_RandomItemSpawns", "Chaos_BombRain", "Chaos_ProjectileParty"];

/// The match reads the mutators' data (`world::flow::mutator_data`): the set-up lists a mutator, or the port's own
/// Chaos Wheel may roll one.
pub fn reads_mutators(setup: &MatchSetup) -> bool {
    !setup.mutators.is_empty() || setup.wheel.is_some()
}

/// `KO_POINTS`: TryUpdateTeamScore's points for the attacker's team per ring-out (before KOPointMultiplier), by
/// team style.
pub const KO_POINTS: [Real; 3] = [1.0, 1.0, 2.0];
/// FFAGameMode CDO DoublePointsStartPercent.
pub const DOUBLE_POINTS_START: Real = 0.6;
/// FFAGameMode CDO BonusPointsMultiplier.
pub const BONUS_POINTS_MULTIPLIER: Real = 2.0;
/// FFAGameMode CDO ShrinkBlastBoxStartPercent (of the match duration).
pub const SHRINK_BLAST_BOX_START: Real = 0.75;
/// FFAGameMode CDO ShrinkBlastBoxTime (seconds).
pub const SHRINK_BLAST_BOX_TIME: Real = 30.0;
/// `blast_shrink_by` of FFAGameMode's shrink.
pub const FFA_SHRINK: Name = crate::name!("FFAGameMode");
/// Buff_FFABonusObjectiveTrackers CDO KnockOutsForSpree.
pub const BONUS_SPREE_KNOCKOUTS: i32 = 3;
/// Buff_FFABonusObjectiveTrackers CDO SpreePoints.
pub const BONUS_SPREE_POINTS: Real = 3.0;
/// Buff_FFABonusObjectiveTrackers CDO SurvivalTime (seconds).
pub const BONUS_SURVIVAL_TIME: Real = 60.0;
/// Buff_FFABonusObjectiveTrackers CDO SurvivalPoints.
pub const BONUS_SURVIVAL_POINTS: Real = 2.0;

/// `END_PHASES`: the end of a match from HandleWinLoss, in seconds after the step before: VictoryTimerActor
/// (RespawnDelay) -> GameEnd / MatchEnd, BroadcastPreTravel, Cleanup, the travel.
pub const END_PHASES: [(crate::events::EndPhase, Real); 4] = {
    use crate::events::EndPhase as P;
    [(P::GameEnd, 2.0), (P::PreTravel, 4.0), (P::Cleanup, 1.0), (P::Travel, 0.2)]
};

/// `Math.round(s * 60)`: a time in whole game ticks.
fn ticks(s: Real) -> i32 {
    crate::math::to_int32(crate::math::round(s * 60.0))
}

/// `endPhaseTicks`: game ticks from HandleWinLoss to `phase`.
pub fn end_phase_ticks(phase: crate::events::EndPhase) -> i32 {
    let mut at = 0;
    for (p, d) in END_PHASES {
        at += ticks(d);
        if p == phase {
            break;
        }
    }
    at
}

/// `matchInputOpen`: whether fighters take input (BaseFighter InputDisabledCounter == 0): closed by ReadyForIntro
/// (@161718), opened by EndIntro's HardEnableInput; nothing in GameEnd, MatchEndImpl, the game state's MatchEnded or
/// the controller's BPI_MatchEnded closes it again, until CleanupBeforeSwitchMaps (PandaGameMode @15).
/// `ticks_since_over`: game ticks since HandleWinLoss, negative while the match runs.
/// The gate holds the pawn only: the player controller keeps reading the device, which the opening tick's press
/// handlers read (`Controls::held_closed`).
/// Unverified: that nothing native (APlayerController / AFighter input) stops the controller's axis events during
/// the intro is not checked.
pub fn match_input_open(intro_ticks: i32, ticks_since_over: i32) -> bool {
    i64::from(intro_ticks) >= i64::from(INPUT_OPEN_TICKS)
        && ticks_since_over < end_phase_ticks(crate::events::EndPhase::Cleanup)
}

/// PandaGameMode Countdown's lead: the match duration - 10 s.
pub const END_WARNING_LEAD: Real = 10.0;
/// The game state's Match End Warning: the events of each step (PF_Post_Global_Event), a Delay(1.0) between them.
pub fn end_warning(step: usize) -> &'static [Name] {
    const FIRST: [Name; 2] = [crate::name!("ui_map_countdown_ten_seconds"), crate::name!("ui_map_countdown")];
    const NEXT: [Name; 1] = [crate::name!("ui_map_countdown")];
    const LAST: [Name; 1] = [crate::name!("ui_map_countdown_complete")];
    match step {
        0 => &FIRST,
        1..=9 => &NEXT,
        _ => &LAST,
    }
}
/// The number of Match End Warning steps.
pub const END_WARNING_STEPS: usize = 11;
/// PFGPlayerController MatchCompleteVODelay (class default).
pub const MATCH_COMPLETE_VO_DELAY: Real = 1.8;

/// `otherTeam`: the switch KillPlayerFighter and TryUpdateTeamScore use: {0: 1, 1: 0}, and an uninitialised 0 for
/// any other team (FreeForAll teams 2 and 3).
/// A match of more than two teams (`many_teams`) never reaches it: its ring-outs take from the pools.
pub fn other_team(team: i32) -> i32 {
    if team == 0 { 1 } else { 0 }
}

/// `perkList`: a perk list as the match takes it, each empty slot dropped.
pub fn perk_list(slots: &[String]) -> Vec<String> {
    slots.iter().filter(|p| !p.is_empty()).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_ffa_scores_only_the_fighters_in_the_match() {
        for n in 2..=MAX_PLAYERS {
            let mut setup = MatchSetup {
                local_play: true,
                team_style: TeamStyle::FreeForAll,
                players: vec![MatchPlayer::default(); n],
                ..MatchSetup::default()
            };
            assert_eq!(team_slots(&setup), n);
            setup.local_play = false;
            assert_eq!(team_slots(&setup), n.max(4));
        }
    }
}
