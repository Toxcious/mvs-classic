//! (the port's own) A Gauntlet run's program side: its match from the command line, its HUD set-up and counter, its
//! record at the run's end, and the screens held over the World: the draft, the shop and the end page. While one is
//! up the match loop
//! steps no tick (as the pause menu does), reads the player's choice here and sends it through `gauntlet::choose`,
//! recorded as `TickEvent::Gauntlet` so a replay makes the same choice before the same tick's step.
//!
//! Deviation: the held World plays no pause mix (the pause menu posts the SFX buses muted and the voices paused): what
//! sounds goes on as it was, and the sim's sounds stop with its ticks. The build has no such mode.

use mvs_settings::stats::StatsFile;
use mvs_sim::World;
use mvs_sim::modes::gauntlet::{self, GauntletStatus, Phase};
use mvs_sim::setup::{MatchMode, MatchPlayer};
use mvs_ui::hud::gauntlet::{EnemyHud, GauntletHud};
use mvs_ui::hud::replay_bar::BarStyle;
use mvs_ui::hud::{HudPlayer, HudSetup, MODE_GAUNTLET};
use mvs_ui::menu::gauntlet::{Draft, End, EndAsk, EndView, Shop};
use mvs_ui::menu::input::MenuInput;

use crate::app::{MatchKind, MatchStart};

/// How long a run that ended goes on before the end text holds the World (ticks, 2 s): the last ring-out seen.
pub const END_BEAT: i32 = 120;

/// The tick rate of the run's clock (`GauntletStatus::ticks`).
const TICKS_PER_SECOND: f64 = 60.0;

/// A Gauntlet run as the command line starts it: the local player on `character` (None: the default one) with the
/// local loadout, ring-out and input preferences an offline match's player gets, on `gauntlet::STAGE` (or `stage`, a
/// dev's other), its cast drawn from `seed` over the whole roster. `bot`: (dev) a match bot of that level in the
/// player's seat, which the sim drives and which never holds the World (a run for the frame-cost bench).
pub fn gauntlet_match(
    character: Option<&str>,
    bot: Option<u8>,
    settings: &mvs_settings::Settings,
    roster: &[mvs_ui::bundle::RosterEntry],
    seed: i32,
    stage: &str,
) -> MatchStart {
    let keys: Vec<String> = mvs_protocol::roster::CHARACTERS.iter().map(|&k| k.to_owned()).collect();
    let cast = gauntlet::draw_cast(seed, &keys);
    let player = MatchPlayer { character: character.map(str::to_owned), ..MatchPlayer::default() };
    let mut setup = gauntlet::setup(player, cast);
    if let (Some(level), Some(p)) = (bot, setup.players.first_mut()) {
        p.bot = true;
        p.difficulty = Some(mvs_sim::Real::from(level));
    }
    let own_ring_out = mvs_ui::menu::lobby::loadout::local_ring_out(&settings.hydra);
    mvs_ui::menu::lobby::loadout::with_local_loadout(
        &mut setup,
        &settings.hydra,
        roster,
        &mut |_, _| own_ring_out.clone(),
        &mut |_, _| String::new(),
        &mut |_, _| Some(mvs_ui::menu::prefs::sim_input_prefs(&settings.input, 0)),
    );
    let mut start = MatchStart::new(setup, MatchKind::Gauntlet, seed);
    stage.clone_into(&mut start.stage);
    start.usernames = vec![settings.profile.name.clone()];
    start
}

/// The same player's next run: the player's set-up as it was (a bot's seat stays a bot's), a new cast drawn from
/// `seed`.
pub fn again(world: &World, seed: i32, stage: &str, usernames: &[String]) -> MatchStart {
    let keys: Vec<String> = mvs_protocol::roster::CHARACTERS.iter().map(|&k| k.to_owned()).collect();
    let player = world.setup.players.first().cloned().unwrap_or_default();
    let (bot, difficulty) = (player.bot, player.difficulty);
    let mut setup = gauntlet::setup(player, gauntlet::draw_cast(seed, &keys));
    if let Some(p) = setup.players.first_mut() {
        // (`gauntlet::setup` clears the flag: the seat is given back as the run had it)
        p.bot = bot;
        p.difficulty = difficulty;
    }
    let mut start = MatchStart::new(setup, MatchKind::Gauntlet, seed);
    stage.clone_into(&mut start.stage);
    start.usernames = usernames.to_vec();
    start
}

/// (dev) The run set one clear beat from its first draft: a pick banked and the wave's clear begun, so the draft
/// opens after `director::CLEAR_TICKS` (a human's run cannot reach one in a short check). A run it touched is no
/// replay of its set-up: its recording is spoiled by the caller.
pub fn dev_open_draft(w: &mut World) {
    let tick = w.flow.tick;
    if let Some(r) = w.gauntlet.as_deref_mut() {
        r.picks = 1;
        r.phase = gauntlet::Phase::Clear;
        r.phase_at = tick;
    }
}

/// (dev) The shop opened now with 120 gold in hand (`MVS_GAUNTLET_DRAFT=shop`), to look at it. A run it touched is no
/// replay of its set-up: its recording is spoiled by the caller.
pub fn dev_open_shop(w: &mut World) {
    if let Some(r) = w.gauntlet.as_deref_mut() {
        r.gold = r.gold.max(120);
    }
    gauntlet::shop::open(w);
}

/// (dev) `MVS_GAUNTLET_FROM=wave,level,gold`, read: where a run starts in place of wave 1 (`dev_start_at`); None
/// when unset or not three whole numbers.
pub fn dev_from() -> Option<(i32, i32, i32)> {
    let v = std::env::var("MVS_GAUNTLET_FROM").ok()?;
    let mut n = v.split(',').map(|p| p.trim().parse::<i32>().ok());
    Some((n.next()??, n.next()??, n.next()??))
}

/// (dev) The run started at `(wave, level, gold)` before its first tick (`gauntlet::start_at`, as the trace matches'
/// `gauntletFrom`). A run it touched is no replay of its set-up: its recording is spoiled by the caller.
pub fn dev_start_at(w: &mut World, (wave, level, gold): (i32, i32, i32)) {
    gauntlet::start_at(w, wave, level, gold);
}

/// Whether the World's set-up is a Gauntlet run's.
pub fn is_gauntlet(world: &World) -> bool {
    matches!(world.setup.mode, Some(MatchMode::Gauntlet { .. }))
}

/// The HUD set-up of a Gauntlet match: context `MODE_GAUNTLET`, the player on slot 0 and one bot player for
/// `ENEMY_SLOT`, the slot every enemy is bound to (as a Waves run's), no score.
pub fn hud_setup(world: &World, me: usize, usernames: &[String], ui: &mvs_settings::UiSettings) -> HudSetup {
    let mut s = crate::waves::hud_setup(world, me, usernames, ui);
    s.mode = MODE_GAUNTLET;
    debug_assert_eq!(s.players.len(), 2);
    s.players.truncate(2);
    s.players[1] = HudPlayer { team: 1, bot: true, username: String::new(), character: first_enemy(world) };
    s
}

fn first_enemy(world: &World) -> Option<String> {
    world.setup.mode.as_ref().and_then(|m| m.cast().first().cloned())
}

/// A fighter's name as the HUD lists it: its character's key, capitalised.
fn fighter_name(world: &World, f: mvs_sim::fighter::FighterId) -> String {
    let Some(fighter) = world.fighters.get(f) else { return String::new() };
    let key = world.names.str(fighter.ch);
    let mut c = key.chars();
    c.next().map(|h| h.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The HUD's view of a run's status: the counter, the XP bar, the build, the event and the tiers on the stage.
pub fn hud_of(s: &GauntletStatus, world: &World) -> GauntletHud {
    GauntletHud {
        build: s.build.clone(),
        relics: s.relics.clone(),
        event: s.event,
        theme: s.theme,
        enemies: s
            .enemies
            .iter()
            .map(|e| EnemyHud { tier: e.tier.key(), name: fighter_name(world, e.fighter) })
            .collect(),
        wave: s.wave,
        waves: s.waves,
        rung_out: s.rung_out,
        quota: s.quota,
        level: s.level,
        xp: s.xp,
        xp_next: s.xp_next,
        gold: s.gold,
        picks: s.picks,
        seconds: f64::from(s.ticks) / TICKS_PER_SECOND,
    }
}

/// What is held over the World.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// Nothing: the run goes on.
    None,
    /// An open draft waits on the player's pick.
    Draft,
    /// The shop waits on the player.
    Shop,
    /// The run is over and its beat has passed: the end text.
    End,
}

/// The screen a run's status calls for. `holds`: the sim's own (`gauntlet::holds`: a draft or shop open at a human's
/// seat); `tick`: the World's.
pub fn screen_of(s: &GauntletStatus, holds: bool, tick: i32) -> Screen {
    match s.phase {
        Phase::Draft if holds && s.draft.is_some() => Screen::Draft,
        Phase::Shop if holds => Screen::Shop,
        Phase::Won | Phase::Fell if tick.saturating_sub(i32::try_from(s.ticks).unwrap_or(i32::MAX)) >= END_BEAT => {
            Screen::End
        }
        _ => Screen::None,
    }
}

/// What a frame of the held screens asks of the match loop.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing more than the choices made (sent already).
    Stay,
    /// Back to the main menu.
    Back,
    /// Another run.
    Again,
    /// Back to the main menu, which opens the Gauntlet's fighter pick.
    Change,
}

/// What a run's end wrote to the player's record, for the end page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The run's score beat the fighter's best (and was saved).
    pub new_best: bool,
    /// The fighter's best score after the run.
    pub best_score: u32,
}

/// A run's end, written to the fighter's record: a run counted, the furthest wave, a clear and its fastest time, and
/// the score with its build when it beats the best. A save that fails keeps the record in memory
/// (`StatsFile::set_gauntlet`).
pub fn record(stats: &mut StatsFile, character: &str, s: &GauntletStatus) -> Outcome {
    let mut g = stats.gauntlet();
    let r = g.fighters.entry(character.to_owned()).or_default();
    r.runs = r.runs.saturating_add(1);
    r.best_wave = r.best_wave.max(s.wave);
    if s.phase == Phase::Won {
        r.clears = r.clears.saturating_add(1);
        r.fastest_clear_ticks = Some(r.fastest_clear_ticks.map_or(s.ticks, |t| t.min(s.ticks)));
    }
    let new_best = s.score > r.best_score;
    if new_best {
        r.best_score = s.score;
        r.best_build = s.build.iter().map(|&(id, level)| (id.0, level)).collect();
    }
    let out = Outcome { new_best, best_score: r.best_score };
    stats.set_gauntlet(g);
    out
}

/// The screens' input state, made with the match.
#[derive(Debug, Default)]
pub struct Host {
    draft: Draft,
    shop: Shop,
    end: End,
    /// The screen shown last frame: a new one starts with fresh input state.
    shown: Option<Screen>,
    /// What the run's record took at the end (None: not written yet).
    pub outcome: Option<Outcome>,
}

impl Host {
    /// The screen the World shows now.
    pub fn screen(world: &World) -> Screen {
        match gauntlet::status(world) {
            Some(s) => screen_of(&s, gauntlet::holds(world), world.flow.tick),
            None => Screen::None,
        }
    }

    /// A new screen starts with its input state fresh: a button held when it opened is no press.
    pub fn begin(&mut self, screen: Screen) {
        if self.shown != Some(screen) {
            self.shown = Some(screen);
            self.draft = Draft::default();
            self.shop = Shop::default();
            self.end = End::default();
        }
    }

    /// One frame of `screen`'s input on a canvas of `size`: the choices it makes, sent through `send` (which says
    /// whether the sim took it), and what the screen asks of the loop.
    pub fn frame(
        &mut self,
        screen: Screen,
        input: &[MenuInput],
        status: &GauntletStatus,
        size: [u32; 2],
        send: &mut dyn FnMut(gauntlet::Choice) -> bool,
    ) -> Step {
        self.begin(screen);
        match screen {
            Screen::Draft => {
                if let Some(view) = &status.draft {
                    for c in self.draft.frame(input, view, size) {
                        // (one choice a frame: the next draft's cards are the next frame's to see)
                        if send(c) {
                            break;
                        }
                    }
                }
                Step::Stay
            }
            Screen::Shop => {
                for c in self.shop.frame(input, status.shop.as_ref(), size) {
                    send(c);
                }
                Step::Stay
            }
            Screen::End => match self.end.frame(input, size) {
                Some(EndAsk::Back) => Step::Back,
                Some(EndAsk::Again) => Step::Again,
                Some(EndAsk::Change) => Step::Change,
                None => Step::Stay,
            },
            Screen::None => Step::Stay,
        }
    }

    /// Draws the screen `screen` over the held World.
    #[allow(clippy::too_many_arguments, reason = "the canvas, the view and the drawing parts")]
    pub fn draw(
        &self,
        screen: Screen,
        status: &GauntletStatus,
        size: [u32; 2],
        layer: i32,
        style: &BarStyle,
        fonts: &mut mvs_ui::text::Fonts,
        list: &mut mvs_ui::element::ElementList,
    ) {
        match screen {
            Screen::Draft => {
                if let Some(view) = &status.draft {
                    self.draft.draw(size, layer, view, status.picks, style, fonts, list);
                }
            }
            Screen::Shop => self.shop.draw(size, layer, status.shop.as_ref(), status.gold, style, fonts, list),
            Screen::End => {
                let o = self.outcome.unwrap_or_default();
                let v = EndView {
                    won: status.phase == Phase::Won,
                    wave: status.wave,
                    waves: status.waves,
                    score: status.score,
                    seconds: f64::from(status.ticks) / TICKS_PER_SECOND,
                    stats: status.stats,
                    build: status.build.clone(),
                    new_best: o.new_best,
                    best_score: o.best_score,
                };
                self.end.draw(size, layer, &v, style, fonts, list);
            }
            Screen::None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use mvs_sim::modes::gauntlet::catalogue::{CardId, Rarity};
    use mvs_sim::modes::gauntlet::{CardView, Choice, DraftView};

    use super::*;

    fn status(phase: Phase, draft: Option<DraftView>, ticks: u32) -> GauntletStatus {
        GauntletStatus {
            wave: 4,
            waves: 10,
            quota: 7,
            rung_out: 3,
            phase,
            picks: 2,
            level: 3,
            xp: 1,
            xp_next: 9,
            gold: 20,
            draft,
            build: Vec::new(),
            event: None,
            ticks,
            score: 480,
            ..Default::default()
        }
    }

    fn view() -> DraftView {
        let c = |id| Some(CardView { id: CardId(id), level: 1, rarity: Rarity::Common, ..Default::default() });
        DraftView { cards: [c(1), c(2), c(3)], rerolls: 1, banishes: 1, skip_gold: 10, floor: None }
    }

    fn key(key: &'static str) -> MenuInput {
        MenuInput::Key { key, down: true, repeat: false, player: 0 }
    }

    #[test]
    fn a_draft_holds_only_where_the_sim_holds_and_has_cards() {
        let open = status(Phase::Draft, Some(view()), 900);
        assert_eq!(screen_of(&open, true, 900), Screen::Draft);
        // (a bot's seat: the sim does not hold, so nothing is shown)
        assert_eq!(screen_of(&open, false, 900), Screen::None);
        assert_eq!(screen_of(&status(Phase::Draft, None, 900), true, 900), Screen::None);
        assert_eq!(screen_of(&status(Phase::Shop, None, 900), true, 900), Screen::Shop);
        for p in [Phase::Fight, Phase::Clear, Phase::Countdown] {
            assert_eq!(screen_of(&status(p, None, 900), true, 900), Screen::None);
        }
    }

    #[test]
    fn the_end_text_waits_out_its_beat() {
        // (the run's clock holds at the end: `ticks` is the end's tick, the World's goes on)
        let fell = status(Phase::Fell, None, 1000);
        assert_eq!(screen_of(&fell, false, 1000), Screen::None);
        assert_eq!(screen_of(&fell, false, 1000 + END_BEAT - 1), Screen::None);
        assert_eq!(screen_of(&fell, false, 1000 + END_BEAT), Screen::End);
        assert_eq!(screen_of(&status(Phase::Won, None, 1000), false, 1000 + END_BEAT), Screen::End);
    }

    #[test]
    fn a_pick_is_sent_once_a_frame_until_the_sim_takes_it() {
        let mut h = Host::default();
        let s = status(Phase::Draft, Some(view()), 900);
        let mut sent = Vec::new();
        // (the sim refuses the first: the next choice of the frame is tried)
        let mut take = |c| {
            sent.push(c);
            sent.len() > 1
        };
        let input = [key("Enter"), key("Right"), key("Enter"), key("Right"), key("Enter")];
        assert_eq!(h.frame(Screen::Draft, &input, &s, [1920, 1080], &mut take), Step::Stay);
        assert_eq!(sent, [Choice::Pick(0), Choice::Pick(1)]);
    }

    #[test]
    fn the_shop_continues_and_the_end_asks_back_or_again() {
        let mut h = Host::default();
        let s = status(Phase::Shop, None, 900);
        let mut sent = Vec::new();
        h.frame(Screen::Shop, &[key("Enter")], &s, [1920, 1080], &mut |c| {
            sent.push(c);
            true
        });
        assert_eq!(sent, [Choice::Continue]);
        let over = status(Phase::Fell, None, 900);
        let mut none = |_| true;
        assert_eq!(h.frame(Screen::End, &[key("Enter")], &over, [1920, 1080], &mut none), Step::Again);
        assert_eq!(h.frame(Screen::End, &[key("Right"), key("Enter")], &over, [1920, 1080], &mut none), Step::Change);
        let two = [key("Right"), key("Right"), key("Enter")];
        assert_eq!(h.frame(Screen::End, &two, &over, [1920, 1080], &mut none), Step::Back);
    }

    #[test]
    fn the_hud_counter_reads_the_status() {
        let s = status(Phase::Fight, None, 600);
        let h = GauntletHud {
            wave: s.wave,
            waves: s.waves,
            rung_out: s.rung_out,
            quota: s.quota,
            level: s.level,
            gold: s.gold,
            picks: s.picks,
            seconds: f64::from(s.ticks) / TICKS_PER_SECOND,
            ..GauntletHud::default()
        };
        assert_eq!((h.wave, h.waves, h.rung_out, h.quota, h.level, h.gold, h.picks), (4, 10, 3, 7, 3, 20, 2));
        assert!((h.seconds - 10.0).abs() < 1e-9);
    }
}
