//! The port's own Gauntlet mode (`docs/gauntlet-plan.md`): a run of waves on Sky Arena where, between waves, the
//! player picks one of three cards that layer stats, rules and effects over the moves its fighter has. Not in the
//! build: no line here ports a Blueprint. (Superman's ally ice gauntlet buff is `combat/gauntlet.rs`, unrelated.)
//!
//! The run's state is [`GauntletRun`] on `World::gauntlet`, set at the World's construction (`start`, set-up mode
//! Gauntlet). It is a crowd mode (`modes::crowd`): the player is a mode pawn of set-up player 0 on team 0, the
//! enemies mode pawns on team 1. Every draw comes from the World's rng and every choice enters as a mode input
//! between two ticks ([`choose`]: live play calls it while the World is held, a replay at its recorded tick), so a
//! run is the same on a replay of its inputs and its choices.
//!
//! What the app and the UI read: [`status`] each frame, [`holds`] (the app steps no tick while it is true), and the
//! catalogue's ids, keys and tags ([`catalogue`]). What they send: a [`Choice`] through [`choose`], recorded as its
//! two bytes ([`Choice::to_bytes`]).
//!
//! Today the run holds the player alone: the waves, the quotas, the enemies, the draft's draws and the cards'
//! effects are still to come.

pub mod catalogue;

use crate::State;
use crate::fighter::FighterId;
use crate::modes::crowd;
use crate::setup::{MatchMode, MatchPlayer, MatchSetup};
use crate::world::World;
use crate::world::pawns::ModeHooks;

pub use crate::modes::waves::draw_cast;
pub use catalogue::{CardId, Rarity, Tag};

/// The stage a run plays on (Sky Arena, no platforms).
pub const STAGE: &str = "m011_largenoplat";

/// The waves of a full run.
pub const WAVES: i32 = 20;

/// The ticks an open draft or shop waits on a bot's seat before the sim picks for it (a player's seat holds the
/// World instead, [`holds`]).
// Unverified: a first value, the sim track's to set.
pub const DRAFT_WAIT: i32 = 120;

/// The gold a skipped draft gives.
pub const SKIP_GOLD: i32 = 10;

/// The first rerolls and banishes of a run.
pub const REROLLS: i32 = 2;
pub const BANISHES: i32 = 1;

/// A choice the player makes in an open draft or shop: a mode input between two ticks ([`choose`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Choice {
    /// Take the draft's card in this place (0-2).
    Pick(u8),
    /// Draw the draft's cards again (a reroll spent).
    Reroll,
    /// Take the draft's card in this place (0-2) out of the run's draws for good, and draw again (a banish spent).
    Banish(u8),
    /// Take no card of the draft, for [`SKIP_GOLD`].
    Skip,
    /// Buy the shop's slot (0-4).
    Buy(u8),
    /// Leave the shop.
    Continue,
}

impl Choice {
    /// The choice's two bytes in a replay: a tag, then its place (0 for a choice with none). Stable: a recorded run
    /// reads its choices back with [`Choice::of_bytes`].
    pub fn to_bytes(self) -> [u8; 2] {
        match self {
            Choice::Pick(i) => [0, i],
            Choice::Reroll => [1, 0],
            Choice::Banish(i) => [2, i],
            Choice::Skip => [3, 0],
            Choice::Buy(i) => [4, i],
            Choice::Continue => [5, 0],
        }
    }

    /// [`Choice::to_bytes`]'s inverse; None for bytes no choice writes.
    pub fn of_bytes(b: [u8; 2]) -> Option<Choice> {
        Some(match b {
            [0, i] => Choice::Pick(i),
            [1, 0] => Choice::Reroll,
            [2, i] => Choice::Banish(i),
            [3, 0] => Choice::Skip,
            [4, i] => Choice::Buy(i),
            [5, 0] => Choice::Continue,
            _ => return None,
        })
    }
}

/// Where a run stands.
#[derive(State, Copy, PartialEq, Eq, Debug, Default)]
pub enum Phase {
    /// A wave is on.
    #[default]
    Fight,
    /// The wave's quota is met: the "Wave clear" beat.
    Clear,
    /// A draft is open (one per banked pick).
    Draft,
    /// The shop is open (after waves 5, 10 and 15).
    Shop,
    /// The countdown to the next wave.
    Countdown,
    /// The last wave is cleared: the run is won.
    Won,
    /// The player was rung out: the run is over.
    Fell,
}

/// A wave's event (from wave 4, one per wave by chance): one of the port's own rules (`world::own_rules`) on for the
/// wave.
#[derive(State, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    ItemRain,
    BombRain,
    ProjectileParty,
    BlackHole,
    IceRink,
    Wind,
    RisingLava,
    LowGravity,
    Featherweight,
    Ghosts,
    Flood,
}

impl Event {
    /// The event's stable word key (the UI's names, the event card).
    pub fn key(self) -> &'static str {
        match self {
            Event::ItemRain => "item_rain",
            Event::BombRain => "bomb_rain",
            Event::ProjectileParty => "projectile_party",
            Event::BlackHole => "black_hole",
            Event::IceRink => "ice_rink",
            Event::Wind => "wind",
            Event::RisingLava => "rising_lava",
            Event::LowGravity => "low_gravity",
            Event::Featherweight => "featherweight",
            Event::Ghosts => "ghosts",
            Event::Flood => "flood",
        }
    }
}

/// An open draft: its three cards (a place empty where the eligible cards ran out) and the tick it opened at.
#[derive(State, Debug, Default)]
pub struct Draft {
    pub cards: [Option<CardId>; 3],
    pub opened: i32,
}

/// The run: the director's state, the economy, the draft and the build.
#[derive(State, Debug, Default)]
pub struct GauntletRun {
    /// The player's pawn.
    pub player: Option<FighterId>,
    /// The first latent pass has run: the bot controllers can be made (the World holds the trees by then).
    pub begun: bool,
    pub phase: Phase,
    /// The wave on, from 1.
    pub wave: i32,
    /// The ring-outs that clear this wave.
    pub quota: i32,
    /// The enemies rung out this wave.
    pub rung_out: i32,
    /// The picks banked for the next intermission's drafts.
    pub picks: i32,
    pub level: i32,
    /// The XP toward the next level.
    pub xp: i32,
    pub gold: i32,
    /// The rerolls and banishes left.
    pub rerolls: i32,
    pub banishes: i32,
    /// The draft open, or None.
    pub draft: Option<Draft>,
    /// The cards taken, in pick order, with their level.
    pub build: Vec<(CardId, u8)>,
    /// This wave's event, or None.
    pub event: Option<Event>,
    pub score: i32,
    /// The World's tick at the run's end (Won or Fell).
    pub end_tick: i32,
}

/// A card as a draft shows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CardView {
    pub id: CardId,
    /// The level a pick gives (the build's level of the card plus one, 1 for a new card).
    pub level: u8,
    pub rarity: Rarity,
    pub cursed: bool,
    pub evolution: bool,
}

/// The open draft as the UI shows it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DraftView {
    /// The three places (one empty where the eligible cards ran out).
    pub cards: [Option<CardView>; 3],
    pub rerolls: u32,
    pub banishes: u32,
    /// What a skip gives.
    pub skip_gold: u32,
}

/// What the app and the HUD read of a run each frame ([`status`]).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct GauntletStatus {
    /// The wave on, from 1.
    pub wave: u32,
    /// The waves of the run.
    pub waves: u32,
    /// The ring-outs that clear this wave.
    pub quota: u32,
    /// The enemies rung out this wave.
    pub rung_out: u32,
    pub phase: Phase,
    /// The picks banked for the intermission's drafts.
    pub picks: u32,
    pub level: u32,
    pub xp: u32,
    /// The XP the next level takes.
    pub xp_next: u32,
    pub gold: u32,
    /// The open draft, or None.
    pub draft: Option<DraftView>,
    /// The cards taken, in pick order, with their level.
    pub build: Vec<(CardId, u8)>,
    /// This wave's event's key ([`Event::key`]), or None.
    pub event: Option<&'static str>,
    /// Ticks since the run's clock started (the match start), held at the run's end.
    pub ticks: u32,
    pub score: u32,
}

fn run(w: &World) -> &GauntletRun {
    w.gauntlet.as_deref().expect("the Gauntlet run")
}

fn run_mut(w: &mut World) -> &mut GauntletRun {
    w.gauntlet.as_deref_mut().expect("the Gauntlet run")
}

fn count(n: i32) -> u32 {
    u32::try_from(n).unwrap_or(0)
}

/// The XP that level `level` takes to the next: 3 + 2 per level.
pub fn xp_next(level: i32) -> i32 {
    3 + 2 * level
}

/// The mode's begin play at the World's construction (`reset.rs`): the run on `World::gauntlet`, the World's
/// `ModeHooks`, the player's pawn (`crowd::spawn_player`).
pub fn start(w: &mut World) {
    let points = crowd::points(w);
    let at = crowd::player_start(w, &points);
    w.gauntlet =
        Some(Box::new(GauntletRun { wave: 1, rerolls: REROLLS, banishes: BANISHES, ..GauntletRun::default() }));
    w.mode = Some(ModeHooks { round_end, latent: Some(latent) });
    let f = crowd::spawn_player(w, at);
    run_mut(w).player = Some(f);
}

/// The World's `ModeHooks::round_end`, for every loser that leaves the blast box: the player's ring-out ends the run.
pub fn round_end(w: &mut World, f: FighterId) {
    let r = run(w);
    if r.player != Some(f) || r.phase == Phase::Fell {
        return;
    }
    crate::world::blast::blast_box_death_fx(w, f);
    crate::world::blast::player_knocked_out(w, f);
    w.fighter_mut(f).vis.invisible = true;
    let tick = w.flow.tick;
    let r = run_mut(w);
    r.phase = Phase::Fell;
    r.end_tick = tick;
}

/// The World's `ModeHooks::latent`: the director.
pub fn latent(w: &mut World) {
    if !run(w).begun {
        run_mut(w).begun = true;
        if let Some(f) = run(w).player {
            crowd::possess_player_bot(w, f);
        }
    }
}

/// Whether the World runs a Gauntlet run.
pub fn on(w: &World) -> bool {
    w.gauntlet.is_some()
}

/// Whether a draft or shop waits on the player: the app steps no tick while it is true and sends the player's
/// [`Choice`] through [`choose`]. A bot's seat never holds: the sim picks for it after [`DRAFT_WAIT`] ticks.
pub fn holds(w: &World) -> bool {
    let Some(r) = w.gauntlet.as_deref() else { return false };
    matches!(r.phase, Phase::Draft | Phase::Shop) && w.setup.players.first().is_some_and(|p| !p.bot)
}

/// The player's choice `c` in the open draft or shop, applied between two ticks; false (and nothing done) where
/// none is open or the choice does not apply (a place out of range, no reroll left).
pub fn choose(w: &mut World, c: Choice) -> bool {
    let Some(r) = w.gauntlet.as_deref() else { return false };
    if !matches!(r.phase, Phase::Draft | Phase::Shop) {
        return false;
    }
    crate::unported!("modes/gauntlet choose", c)
}

/// The card of the open draft's place as the UI shows it.
fn card_view(r: &GauntletRun, id: CardId) -> CardView {
    let row = catalogue::card_of(id).unwrap_or_else(|| panic!("gauntlet: no card {}", id.0));
    let held = r.build.iter().find(|(b, _)| *b == id).map_or(0, |&(_, l)| l);
    CardView {
        id,
        level: held.saturating_add(1),
        rarity: row.rarity,
        cursed: row.rarity == Rarity::Cursed,
        evolution: row.rarity == Rarity::Evolution,
    }
}

/// The run as the app and the HUD read it, or None in a World with no Gauntlet run.
pub fn status(w: &World) -> Option<GauntletStatus> {
    let r = w.gauntlet.as_deref()?;
    let over = matches!(r.phase, Phase::Won | Phase::Fell);
    let now = if over { r.end_tick } else { w.flow.tick };
    let draft = r.draft.as_ref().map(|d| DraftView {
        cards: d.cards.map(|c| c.map(|id| card_view(r, id))),
        rerolls: count(r.rerolls),
        banishes: count(r.banishes),
        skip_gold: count(SKIP_GOLD),
    });
    Some(GauntletStatus {
        wave: count(r.wave),
        waves: count(WAVES),
        quota: count(r.quota),
        rung_out: count(r.rung_out),
        phase: r.phase,
        picks: count(r.picks),
        level: count(r.level),
        xp: count(r.xp),
        xp_next: count(xp_next(r.level)),
        gold: count(r.gold),
        draft,
        build: r.build.clone(),
        event: r.event.map(Event::key),
        ticks: count(now),
        score: count(r.score),
    })
}

/// A run's set-up: `player` (the local player, its character, skin and input preferences) alone on team 0, hazards
/// on, no rules (the mode ends the run), and the enemies' `cast` (`draw_cast`). The run plays on [`STAGE`], which the
/// caller loads. The menus' start and the app's `--gauntlet` switch both build it here.
pub fn setup(player: MatchPlayer, cast: Vec<String>) -> MatchSetup {
    MatchSetup {
        players: vec![MatchPlayer { bot: false, team: Some(0), ..player }],
        allow_hazards: true,
        mode: Some(MatchMode::Gauntlet { cast }),
        ..MatchSetup::default()
    }
}

#[cfg(test)]
mod tests;
