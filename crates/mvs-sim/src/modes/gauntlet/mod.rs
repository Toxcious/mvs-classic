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
//! The run (`director`): [`WAVES`] waves, each a countdown, then enemies until its quota is rung out (its event on,
//! `events`); the "Wave clear" beat (a heal of [`CLEAR_HEAL`], the clear's gold, half again with no hit taken); a
//! draft per banked pick (`draft`), then one per chest taken (`chest`); the shop after waves 5, 10 and 15 (`shop`);
//! the countdown to the next wave. One life: the player's ring-out ends the run (Fell), unless Second Wind is held
//! (bought in the shop): then the player comes back at its start at 0 damage and the run goes on. The last wave's
//! clear wins it. An enemy's ring-out gives XP ([`XP_RING_OUT`] times its tier's, `score::tier_mult`, and
//! [`XP_JUGGLE`] more after a juggle of [`JUGGLE_AT`] hits or more) and gold ([`GOLD_RING_OUT`] times its tier's);
//! each level ([`xp_next`]) banks a pick. The score is `score`'s; the cards' effects are `apply`'s.
//!
//! The G2 shapes (`docs/gauntlet-plan.md` "G2 shapes"): the flow's files (this one, `director`, `shop`, `chest`,
//! `score`, `events`) and the cards' (`catalogue`, `classes`, `apply`, `draft`, `kinds`, `relics`) meet at the seams
//! named there; `seams` is the cards' per-fighter answers to `world::own_rules`.
//!
//! A choice is applied at once inside [`choose`], between two ticks: live play calls it while the World is held
//! (after the step of tick t - 1, before the step of tick t) and records it at tick t, and a replay applies the
//! choice of tick t before that tick's step, at the same place in the World's history. A choice's draws (a reroll's,
//! the next draft's) come from the World's rng there, the same on both.

pub mod apply;
pub mod catalogue;
pub mod chest;
pub mod classes;
pub mod director;
pub mod draft;
pub mod events;
pub mod kinds;
pub mod relics;
pub mod score;
pub mod seams;
pub mod shop;

use crate::Real;
use crate::State;
use crate::fighter::FighterId;
use crate::modes::crowd;
use crate::setup::{MatchMode, MatchPlayer, MatchSetup};
use crate::world::World;
use crate::world::pawns::ModeHooks;

pub use crate::modes::waves::draw_cast;
pub use apply::lifesteal;
pub use catalogue::{CardId, Rarity, Tag};
pub use chest::Chest;
pub use relics::RelicId;
pub use seams::Seams;
pub use shop::{Shop, ShopSlot, ShopSlotView, ShopView, Stock};

/// The stage a run plays on (Sky Arena, no platforms).
pub const STAGE: &str = "m011_largenoplat";

/// The waves of a run: the last one's clear wins it.
pub const WAVES: i32 = 20;

/// The ticks a bot seat's open draft waits before the sim picks for it (a draw among the cards, `bot_pick`): the
/// traces and the tuning runs. A player's seat has no timeout: its draft holds the World ([`holds`]) until the
/// player's choice. Two seconds: a bot's run shows each draft as long as a quick player's pick.
// Unverified: set by eye.
pub const DRAFT_WAIT: i32 = 120;

// Unverified: the heal, XP and gold below are set by eye.
/// The damage off the player at a wave's clear.
pub const CLEAR_HEAL: Real = 20.0;
/// The XP of an enemy's ring-out, and the more of one after a juggle of [`JUGGLE_AT`] hits or more.
pub const XP_RING_OUT: i32 = 1;
pub const XP_JUGGLE: i32 = 1;
pub const JUGGLE_AT: i32 = 3;
/// The gold of an enemy's ring-out (times its tier's, `score::tier_mult`) and of a wave's clear.
pub const GOLD_RING_OUT: i32 = 2;
pub const GOLD_CLEAR: i32 = 10;
/// A no-hit wave's clear gives this much gold more, in 100 of the clear's.
pub const NO_HIT_GOLD: i32 = 50;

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

/// An elite's combat mutator (from wave 3): its buff and the Nemesis eyes, three times the gold.
#[derive(State, Copy, PartialEq, Eq, Debug)]
pub enum Elite {
    HeavyHitters,
    ShieldsUp,
    IceCharge,
    FreezeTouch,
    Giant,
    AbilityFrenzy,
    DoubleDamage,
}

impl Elite {
    pub const ALL: [Elite; 7] = [
        Elite::HeavyHitters,
        Elite::ShieldsUp,
        Elite::IceCharge,
        Elite::FreezeTouch,
        Elite::Giant,
        Elite::AbilityFrenzy,
        Elite::DoubleDamage,
    ];

    /// The elite's stable word key (the HUD's elite names).
    pub fn key(self) -> &'static str {
        match self {
            Elite::HeavyHitters => "heavy_hitters",
            Elite::ShieldsUp => "shields_up",
            Elite::IceCharge => "ice_charge",
            Elite::FreezeTouch => "freeze_touch",
            Elite::Giant => "giant",
            Elite::AbilityFrenzy => "ability_frenzy",
            Elite::DoubleDamage => "double_damage",
        }
    }
}

/// An enemy's tier: what its ring-out is worth (XP, gold, score) and how it is shown.
#[derive(State, Copy, PartialEq, Eq, Debug, Default)]
pub enum EnemyTier {
    #[default]
    Plain,
    Elite(Elite),
    /// A wave's boss (waves 5, 10, 15 and 20), rung out only from `director::BOSS_FLOOR` damage.
    Boss,
}

impl EnemyTier {
    /// The tier's stable word key (an elite's is its mutator's, [`Elite::key`]).
    pub fn key(self) -> &'static str {
        match self {
            EnemyTier::Plain => "plain",
            EnemyTier::Elite(e) => e.key(),
            EnemyTier::Boss => "boss",
        }
    }
}

/// A themed wave (by chance): a single-character horde, a Miniature swarm, a Giant pair.
#[derive(State, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    Horde,
    Swarm,
    GiantPair,
}

impl Theme {
    /// The theme's stable word key (the UI's wave title).
    pub fn key(self) -> &'static str {
        match self {
            Theme::Horde => "horde",
            Theme::Swarm => "swarm",
            Theme::GiantPair => "giant_pair",
        }
    }
}

/// The run's end stats (the end page's, the records').
#[derive(State, Debug, Default)]
pub struct RunStats {
    /// The enemies rung out.
    pub ring_outs: i32,
    /// The longest juggle the player landed (`Attackers::juggle_count` at a ring-out).
    pub best_combo: i32,
    /// The damage the player dealt.
    pub damage_dealt: Real,
    /// The waves cleared without a hit taken.
    pub no_hit_waves: i32,
    /// The elites and bosses rung out.
    pub elites: i32,
    pub bosses: i32,
}

/// An open draft: its three cards (a place empty where the eligible cards ran out), the tick it opened at, and its
/// rarity floor (a chest's, a shop's; None for a level's draft).
#[derive(State, Debug, Default)]
pub struct Draft {
    pub cards: [Option<CardId>; 3],
    pub opened: i32,
    pub floor: Option<Rarity>,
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
    /// The hundredths of a gold earned past `gold` (`apply::pay`: Bounty Hunter's share of a small sum).
    pub gold_part: i32,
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
    /// The tick the phase on began at.
    pub phase_at: i32,
    /// The cards banished, out of the run's draws for good.
    pub banished: Vec<CardId>,
    /// The enemies this wave has spawned.
    pub spawned: i32,
    /// The enemies in the match and not rung out, in spawn order.
    pub enemies: Vec<FighterId>,
    /// The enemies rung out since the last latent pass, which despawns them.
    pub out: Vec<FighterId>,
    /// The despawned enemies whose arena slots a spawn may take, with the tick each left at, oldest first.
    pub gone: Vec<(FighterId, i32)>,
    /// The first tick the next spawn may come at.
    pub next_spawn: i32,
    /// The places the enemies arrive at (`crowd::points`, sim plane).
    pub points: Vec<(Real, Real)>,
    // ---- G2 (`docs/gauntlet-plan.md` "G2 shapes": each field's writer and readers)
    /// The enemies of a tier other than Plain (an elite, a boss), by fighter; an enemy not listed is Plain
    /// (`director::tier_of`).
    pub tiers: Vec<(FighterId, EnemyTier)>,
    /// The chests on the stage, untouched.
    pub drops: Vec<Chest>,
    /// The chests taken, each a draft of a rarity floor in the next intermission.
    pub chests: i32,
    /// The relics held, in grant order.
    pub relics: Vec<RelicId>,
    /// The shop open, or None.
    pub shop: Option<Shop>,
    /// The rerolls bought in shops (a reroll's price rises with them).
    pub rerolls_bought: i32,
    /// Second Wind held (the one extra life, unspent) and spent.
    pub second_wind: bool,
    pub second_wind_used: bool,
    /// The player took a hit this wave (no no-hit bonus).
    pub hit: bool,
    /// The end stats so far.
    pub stats: RunStats,
    /// The tick the event came on, and the tick its window ends (None while its wave is on; `events`).
    pub event_at: i32,
    pub event_end: Option<i32>,
    /// This wave's theme, or None; a horde's character, its place in the cast.
    pub theme: Option<Theme>,
    pub horde: i32,
    /// The tick of a boss wave's next add.
    pub adds_at: i32,
    /// The hundredths of an XP earned past `xp` (`apply::scholar`).
    pub xp_part: i32,
    /// The tick of the run's item spawner's next drop (`relics::spawn_pass`).
    pub items_next: i32,
    /// The cards' per-fighter seams on the player (`seams`).
    pub seams: Seams,
}

/// An evolution a card is a part of: the evolution and its other part ("Evolves with ...").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Evolves {
    pub evolution: CardId,
    pub with: CardId,
}

/// A card as a draft shows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct CardView {
    pub id: CardId,
    /// The level a pick gives (the build's level of the card plus one, 1 for a new card).
    pub level: u8,
    /// The card's highest level.
    pub max_level: u8,
    pub rarity: Rarity,
    pub cursed: bool,
    pub evolution: bool,
    /// Its synergy tags.
    pub tags: &'static [Tag],
    /// The evolutions it is a part of (at most two), in the catalogue's order.
    pub evolves_with: [Option<Evolves>; 2],
    /// An evolution's two parts.
    pub parts: Option<(CardId, CardId)>,
}

/// The open draft as the UI shows it.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct DraftView {
    /// The three places (one empty where the eligible cards ran out).
    pub cards: [Option<CardView>; 3],
    pub rerolls: u32,
    pub banishes: u32,
    /// What a skip gives.
    pub skip_gold: u32,
    /// The draft's rarity floor (a chest's, a shop's), None for a level's draft.
    pub floor: Option<Rarity>,
}

/// An enemy as the HUD shows it (an elite's name in its tier's colour, a boss's bar).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct EnemyView {
    pub fighter: FighterId,
    pub tier: EnemyTier,
}

/// The run's end stats as the end page shows them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct EndStats {
    pub ring_outs: u32,
    pub best_combo: u32,
    /// The damage dealt, in whole points.
    pub damage_dealt: u32,
    pub no_hit_waves: u32,
    pub elites: u32,
    pub bosses: u32,
}

/// What the app and the HUD read of a run each frame ([`status`]).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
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
    /// The score as shown and recorded (`score::total`).
    pub score: u32,
    // ---- G2
    /// The open shop, or None.
    pub shop: Option<ShopView>,
    /// The chests taken, their drafts still to come.
    pub chests: u32,
    /// The chests on the stage.
    pub drops: u32,
    /// The relics held, in grant order (`relics::key` names each).
    pub relics: Vec<RelicId>,
    /// The enemies of a tier other than Plain (elites, bosses), in the run's order.
    pub enemies: Vec<EnemyView>,
    /// This wave's theme's key ([`Theme::key`]), or None.
    pub theme: Option<&'static str>,
    /// Second Wind held, unspent.
    pub second_wind: bool,
    /// No hit taken this wave yet.
    pub no_hit: bool,
    pub stats: EndStats,
}

pub(crate) fn run(w: &World) -> &GauntletRun {
    w.gauntlet.as_deref().expect("the Gauntlet run")
}

pub(crate) fn run_mut(w: &mut World) -> &mut GauntletRun {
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
/// `ModeHooks`, the player's pawn (`crowd::spawn_player`), and the first wave's countdown.
pub fn start(w: &mut World) {
    let points = crowd::points(w);
    let at = crowd::player_start(w, &points);
    let r = GauntletRun {
        wave: 1,
        rerolls: REROLLS,
        banishes: BANISHES,
        phase: Phase::Countdown,
        points,
        ..GauntletRun::default()
    };
    w.gauntlet = Some(Box::new(r));
    director::ready_wave(w);
    w.mode = Some(ModeHooks { round_end, latent: Some(latent) });
    let f = crowd::spawn_player(w, at);
    run_mut(w).player = Some(f);
}

/// A run started at wave `wave` (from 1) in place of the first: its countdown begun now, with `level` levels and
/// `gold` gold banked as a run would have them by then (the picks of those levels not given).
/// For the trace matches and the tests that reach a late wave in a short run (a trace's spec `gauntletFrom`); the
/// game never calls it. A World past its first latent pass, or with no run, is left as it is.
pub fn start_at(w: &mut World, wave: i32, level: i32, gold: i32) {
    let Some(r) = w.gauntlet.as_deref_mut().filter(|r| !r.begun) else { return };
    r.wave = wave.clamp(1, WAVES);
    r.level = level.max(0);
    r.picks = 0;
    r.gold = gold.max(0);
    director::ready_wave(w);
}

/// The World's `ModeHooks::round_end`, for every loser that leaves the blast box: the player's ring-out ends the run
/// (or spends Second Wind); an enemy's counts toward the wave's quota (in a Fight, not a boss wave's add) and leaves
/// the match in the next latent pass. The loser is hidden behind the blast's death effects, as a Waves run's. A
/// fighter rung out twice (its inner and outer blast box both left) is counted once.
pub fn round_end(w: &mut World, f: FighterId) {
    let r = run(w);
    let counted = if r.player == Some(f) {
        matches!(r.phase, Phase::Won | Phase::Fell) || r.out.contains(&f)
    } else {
        !r.enemies.contains(&f)
    };
    if counted {
        return;
    }
    crate::world::blast::blast_box_death_fx(w, f);
    // (as a match's OnPlayerRingoutImpl: the characters' and the perks' handlers, with the loser still in)
    crate::world::blast::player_knocked_out(w, f);
    w.fighter_mut(f).vis.invisible = true;
    let tick = w.flow.tick;
    if run(w).player == Some(f) {
        let r = run_mut(w);
        if r.second_wind {
            // (the next latent pass brings the player back: `second_wind`)
            r.second_wind = false;
            r.second_wind_used = true;
            r.out.push(f);
        } else {
            r.phase = Phase::Fell;
            r.end_tick = tick;
        }
        return;
    }
    let juggle = run(w).player.map_or(0, |p| {
        let a = &w.fighter(p).attackers;
        if a.last_knocked_back == crate::real(w.fighter(f).id) { a.juggle_count } else { 0 }
    });
    let juggled = juggle >= JUGGLE_AT;
    let tier = director::tier_of(run(w), f);
    let at = (w.fighter(f).body.x, w.fighter(f).body.y);
    let r = run_mut(w);
    let add = director::is_add(r, f);
    let Some(i) = r.enemies.iter().position(|&e| e == f) else { return };
    r.enemies.remove(i);
    r.out.push(f);
    if r.phase != Phase::Fight {
        return;
    }
    if !add {
        r.rung_out += 1;
    }
    let mult = score::tier_mult(tier);
    let xp = XP_RING_OUT * mult + if juggled { XP_JUGGLE } else { 0 };
    let xp = apply::scholar(r, xp);
    gain_xp(r, xp);
    apply::pay(r, GOLD_RING_OUT * mult);
    score::ring_out(r, tier, juggle);
    apply::on_ring_out(w, f, tier);
    chest::on_ring_out(w, tier, at);
    let r = run_mut(w);
    let (snack, player, cleared) = (apply::snack(r), r.player, r.rung_out >= r.quota);
    if let Some(p) = player
        && snack > 0.0
    {
        crate::combat::buffs::apply_healing(w, p, snack);
    }
    if cleared {
        wave_clear(w);
    }
}

/// `xp` more, each level reached banking a pick.
fn gain_xp(r: &mut GauntletRun, xp: i32) {
    r.xp += xp;
    while r.xp >= xp_next(r.level) {
        r.xp -= xp_next(r.level);
        r.level += 1;
        r.picks += 1;
    }
}

/// The wave's quota met: the enemies still in (a boss wave's adds) leave, the clear's heal and gold (half again
/// with no hit taken), its points, then the "Wave clear" beat, or the run won at its last wave.
fn wave_clear(w: &mut World) {
    let tick = w.flow.tick;
    for f in std::mem::take(&mut run_mut(w).enemies) {
        crate::world::blast::blast_box_death_fx(w, f);
        w.fighter_mut(f).vis.invisible = true;
        run_mut(w).out.push(f);
    }
    if let Some(p) = run(w).player {
        let heal = CLEAR_HEAL * apply::heal_mult(run(w));
        crate::combat::buffs::apply_healing(w, p, heal);
    }
    events::end(w);
    apply::on_clear(w);
    let r = run_mut(w);
    apply::pay(r, clear_gold(r.hit));
    score::wave_clear(r);
    chest::bank_all(r);
    r.phase_at = tick;
    if r.wave >= WAVES {
        r.phase = Phase::Won;
        r.end_tick = tick;
        score::victory(r, tick);
    } else {
        r.phase = Phase::Clear;
    }
}

/// A clear's gold: [`GOLD_CLEAR`], [`NO_HIT_GOLD`] in 100 more where no hit was taken.
pub fn clear_gold(hit: bool) -> i32 {
    if hit { GOLD_CLEAR } else { GOLD_CLEAR * (100 + NO_HIT_GOLD) / 100 }
}

/// The intermission after the clear's beat, a draft or the shop: the next draft where a pick is banked, then one per
/// chest taken (at the chest's floor), then the shop after a wave of `shop::SHOP_AFTER`, else the next wave's
/// countdown.
fn next_beat(w: &mut World) {
    let r = run(w);
    if r.picks > 0 {
        open_draft(w, None);
    } else if r.chests > 0 {
        open_draft(w, Some(chest::FLOOR));
    } else if shop::after(r.wave) && r.shop.is_none() {
        shop::open(w);
    } else {
        countdown(w);
    }
}

/// The next wave's countdown from now (its quota, counts and theme: `director::ready_wave`).
fn countdown(w: &mut World) {
    let tick = w.flow.tick;
    let r = run_mut(w);
    r.draft = None;
    r.shop = None;
    r.wave += 1;
    r.phase = Phase::Countdown;
    r.phase_at = tick;
    director::ready_wave(w);
}

/// A draft of three cards drawn now, of rarity `floor` or above where given (`draft::draw_floor`).
fn open_draft(w: &mut World, floor: Option<Rarity>) {
    let tick = w.flow.tick;
    let cards = draft::draw_floor(w, floor);
    let r = run_mut(w);
    r.draft = Some(Draft { cards, opened: tick, floor });
    r.phase = Phase::Draft;
    r.phase_at = tick;
}

/// Second Wind spent: the player back at its start (as the build's respawn moves a pawn and resets it: no hit, 0
/// damage, spawn invulnerability, its perks and cards kept), shown again, in the blast box again.
// Unverified: the respawn's place (the player's start) and that the mode pawn's reset needs nothing of a match's
// RespawnCharacter but the move, the reset and the blast box's overlaps.
fn second_wind(w: &mut World, f: FighterId) {
    let points = run(w).points.clone();
    let (x, y) = crowd::player_start(w, &points);
    let facing = if x > 0.0 { -1.0 } else { 1.0 };
    crate::fighter::match_side::spawn(w, f, x, y, facing);
    crate::fighter::match_side::reset_for_respawn(w, f);
    let b = crate::world::blast::blast_overlaps(w, f);
    let fr = w.fighter_mut(f);
    fr.life.blast_in = b;
    if b & 1 != 0 {
        fr.life.blast_listed = false;
    }
    fr.vis.invisible = false;
    fr.vis.on_camera = true;
}

/// The World's `ModeHooks::latent`: the director (`director`), the run's beats, the event's close (`events::pass`),
/// and the pick of a bot seat's draft or shop left open for [`DRAFT_WAIT`] ticks (a player's holds the World,
/// [`holds`], and is never picked for).
pub fn latent(w: &mut World) {
    if !run(w).begun {
        run_mut(w).begun = true;
        if let Some(f) = run(w).player {
            crowd::possess_player_bot(w, f);
        }
    }
    let tick = w.flow.tick;
    for f in std::mem::take(&mut run_mut(w).out) {
        if run(w).player == Some(f) {
            second_wind(w, f);
            continue;
        }
        crowd::despawn(w, f);
        let r = run_mut(w);
        r.tiers.retain(|(e, _)| *e != f);
        r.gone.push((f, tick));
    }
    events::pass(w);
    let r = run(w);
    let since = tick - r.phase_at;
    let opened = match r.phase {
        Phase::Draft => r.draft.as_ref().map_or(tick, |d| d.opened),
        Phase::Shop => r.shop.as_ref().map_or(tick, |s| s.opened),
        _ => tick,
    };
    let waited = tick - opened;
    match r.phase {
        Phase::Fight => {
            director::spawn_pass(w);
            chest::touch_pass(w);
            relics::spawn_pass(w);
        }
        Phase::Clear if since >= director::CLEAR_TICKS => next_beat(w),
        Phase::Draft if !holds(w) && waited >= DRAFT_WAIT => bot_pick(w),
        Phase::Shop if !holds(w) && waited >= DRAFT_WAIT => shop::bot_shop(w),
        Phase::Countdown if since >= director::COUNTDOWN_TICKS => {
            let r = run_mut(w);
            r.phase = Phase::Fight;
            r.phase_at = tick;
            r.next_spawn = tick;
            r.hit = false;
            if let Some(e) = events::draw(w) {
                events::begin(w, e);
            }
            apply::wave_start(w);
            director::spawn_pass(w);
        }
        _ => {}
    }
}

/// The sim's pick of the open draft: a draw among its cards, a skip where it holds none.
fn bot_pick(w: &mut World) {
    let Some(d) = run(w).draft.as_ref() else { return };
    let places: Vec<u8> = (0u8..3).filter(|&i| d.cards[usize::from(i)].is_some()).collect();
    let c = if places.is_empty() { Choice::Skip } else { Choice::Pick(places[crowd::pick(w, places.len())]) };
    choose(w, c);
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

/// The player's choice `c` in the open draft or shop, applied at once, between two ticks (the module's doc); false
/// (and nothing done) where none is open or the choice does not apply (an empty place or one out of range, no reroll
/// or banish left, a shop's choice with no shop open, a draft's in the shop).
pub fn choose(w: &mut World, c: Choice) -> bool {
    let Some(r) = w.gauntlet.as_deref() else { return false };
    if r.phase == Phase::Shop {
        return match c {
            Choice::Buy(i) => shop::buy(w, i),
            Choice::Continue => shop::leave(w),
            _ => false,
        };
    }
    let Some(d) = r.draft.as_ref().filter(|_| r.phase == Phase::Draft) else { return false };
    let card = |i: u8| d.cards.get(usize::from(i)).copied().flatten();
    match c {
        Choice::Pick(i) => {
            let Some(id) = card(i) else { return false };
            take(w, id);
            spend_draft(w);
            next_beat(w);
        }
        Choice::Skip => {
            apply::pay(run_mut(w), SKIP_GOLD);
            spend_draft(w);
            next_beat(w);
        }
        Choice::Reroll => {
            if r.rerolls <= 0 {
                return false;
            }
            run_mut(w).rerolls -= 1;
            redraw(w);
        }
        Choice::Banish(i) => {
            let Some(id) = card(i).filter(|_| r.banishes > 0) else { return false };
            let r = run_mut(w);
            r.banishes -= 1;
            r.banished.push(id);
            redraw(w);
        }
        Choice::Buy(_) | Choice::Continue => return false,
    }
    true
}

/// The open draft taken or skipped: a chest's (a draft with a floor) spends a chest, a level's a pick.
fn spend_draft(w: &mut World) {
    let r = run_mut(w);
    if r.draft.as_ref().is_some_and(|d| d.floor.is_some()) {
        r.chests -= 1;
    } else {
        r.picks -= 1;
    }
}

/// The open draft's cards drawn again, its floor kept (its opening tick kept: a bot's wait does not start over).
fn redraw(w: &mut World) {
    let floor = run(w).draft.as_ref().and_then(|d| d.floor);
    let cards = draft::draw_floor(w, floor);
    if let Some(d) = run_mut(w).draft.as_mut() {
        d.cards = cards;
    }
}

/// Card `id` taken: its level one up in the build (a new card at level 1), then its effect on the player.
fn take(w: &mut World, id: CardId) {
    let r = run_mut(w);
    match r.build.iter_mut().find(|(b, _)| *b == id) {
        Some((_, l)) => *l += 1,
        None => r.build.push((id, 1)),
    }
    if let Some(p) = r.player {
        apply::on_take(w, p, id);
    }
}

/// A card of the open draft or shop as the UI shows it.
fn card_view(r: &GauntletRun, id: CardId) -> CardView {
    let row = catalogue::card_of(id).unwrap_or_else(|| panic!("gauntlet: no card {}", id.0));
    let held = r.build.iter().find(|(b, _)| *b == id).map_or(0, |&(_, l)| l);
    let mut evolves = catalogue::CARDS.iter().filter_map(|c| {
        let (a, b) = c.parts?;
        (apply::in_pool(c.id) && (a == id || b == id))
            .then_some(Evolves { evolution: c.id, with: if a == id { b } else { a } })
    });
    CardView {
        id,
        level: held.saturating_add(1),
        max_level: row.max_level,
        rarity: row.rarity,
        cursed: row.rarity == Rarity::Cursed,
        evolution: row.rarity == Rarity::Evolution,
        tags: row.tags,
        evolves_with: [evolves.next(), evolves.next()],
        parts: row.parts,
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
        floor: d.floor,
    });
    let s = &r.stats;
    let stats = EndStats {
        ring_outs: count(s.ring_outs),
        best_combo: count(s.best_combo),
        damage_dealt: count(crate::math::to_int32(s.damage_dealt)),
        no_hit_waves: count(s.no_hit_waves),
        elites: count(s.elites),
        bosses: count(s.bosses),
    };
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
        score: count(score::total(r)),
        shop: shop::view(r),
        chests: count(r.chests),
        drops: u32::try_from(r.drops.len()).unwrap_or(u32::MAX),
        relics: r.relics.clone(),
        enemies: r.tiers.iter().map(|&(fighter, tier)| EnemyView { fighter, tier }).collect(),
        theme: r.theme.map(Theme::key),
        second_wind: r.second_wind,
        no_hit: !r.hit,
        stats,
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
#[cfg(test)]
mod tests_cards;
