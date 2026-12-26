//! The end-of-game data: what the match hands the results
//! screen, and the functions the end-of-game widgets compute from it (the stat sheets' rows and highlights, the
//! podium's order). The widgets themselves are `menu::widgets::end_of_game`, the screen `menu::screens::results`.

pub(crate) mod awards;

use mvs_sim::world::flow::PodiumEntry;

use crate::menu::arcade::ArcadeRun;

/// What the podium's records carry besides the PodiumData (the player's character, banner, skin,
/// id and bot), by player.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EogPlayer {
    /// The fighter's character (a roster key): the record's SelectedSkin stands behind it.
    pub character: String,
    /// The player's SkinData name (MatchPlayer.skin); "" the default.
    pub skin: String,
    /// The player's BannerData slug (MatchPlayer.banner: the podium banner's); None: none.
    pub banner: Option<String>,
    /// The player's online id ('' a bot, and every player of an offline match), the toast's target.
    pub id: String,
    /// A bot's slot.
    pub bot: bool,
    /// The name Local Play shows on the banner (localPlayUsername: the custom name, else the long player number);
    /// None: the username.
    pub local_name: Option<String>,
}

/// What decided a level 1v1 score when the clock expired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DuelTiebreak {
    LowerDamage,
    TeamOrder,
}

/// Counts from one match, in player order. Kept outside simulation and profile data.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerStats {
    pub hits: u32,
    pub taken: u32,
    pub biggest_hit: f64,
    pub combo: i32,
    pub juggle: i32,
    pub armored: u32,
    pub jumps: u32,
    pub air_jumps: u32,
}

/// EndOfGameData: the match's PodiumData with what the widgets read besides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EndOfGame {
    /// Stage key, elapsed seconds and the scoreboard in team index order.
    pub stage: String,
    pub seconds: u32,
    pub scores: Vec<String>,
    pub duel_tiebreak: Option<DuelTiebreak>,
    pub player_stats: Vec<PlayerStats>,
    /// The match config's team style (EGameMode as the widgets read it: 0 solo, 1 team, 2 free for all).
    pub team_style: u8,
    /// Online match with a nonempty admitted fighter set, regardless of the picks.
    pub modded: bool,
    /// BPI_GetIsLocalPlay.
    pub local_play: bool,
    /// The experimental stock rule (the sheets show KOs in every mode).
    pub stocks: bool,
    /// The local player's index in `players` (YourMatchData).
    pub me: usize,
    /// The local player watched the match (`me` past `players`: YourMatchData's TeamIndex 4): Spectator View, the
    /// records' colours the team index's.
    pub spectator: bool,
    /// `mvs_sim::world::flow::podium_data`, in MatchData order.
    pub players: Vec<PodiumEntry>,
    /// Each player's username (the record's User.Username), by player.
    pub names: Vec<String>,
    /// Each player's record besides the PodiumData, by player (empty: every player a default one).
    pub info: Vec<EogPlayer>,
    /// The arcade round the match was; None: no arcade run.
    pub arcade: Option<ArcadeRun>,
    /// (the port's own) The team count of a Versus match of more than two teams (3 or 4,
    /// `mvs_sim::setup::many_teams`); 0 or 2 otherwise.
    pub teams: u8,
    /// (the port's own) By team of such a match: the tick it went out, -1 still in at the end
    /// (`mvs_sim::world::flow::MatchState::teams_out`); empty otherwise.
    pub teams_out: Vec<i32>,
    /// (the port's own) The player turned the fighter cards off (`UiSettings::results_cards`): the podium shows.
    pub cards_off: bool,
}

/// A podium record: the PodiumData of one player with the name the widgets read from
/// its User and its record besides.
#[derive(Clone, Debug, PartialEq)]
pub struct PodiumPlayer {
    /// The player's place in MatchData.
    pub index: usize,
    pub entry: PodiumEntry,
    pub username: String,
    pub info: EogPlayer,
}

impl EndOfGame {
    /// A decided, non-Arcade duel. Free-for-all has its own score and placement labels.
    pub fn duel(&self) -> bool {
        self.team_style == 0
            && self.players.len() == 2
            && self.arcade.is_none()
            && self.players[0].is_winner != self.players[1].is_winner
    }

    pub fn result_cards(&self) -> bool {
        let n = self.players.len();
        if self.cards_off || self.arcade.is_some() || !(2..=8).contains(&n) {
            return false;
        }
        let winners = self.players.iter().filter(|p| p.is_winner).count();
        match self.team_style {
            0 => self.duel(),
            1 => {
                let Some(winner) = self.players.iter().find(|p| p.is_winner) else { return false };
                let mut teams = [false; 4];
                for p in &self.players {
                    if !(0..4).contains(&p.team_index) || (p.team_index == winner.team_index) != p.is_winner {
                        return false;
                    }
                    teams[p.team_index as usize] = true;
                }
                winners < n && teams.into_iter().filter(|&t| t).count() == usize::from(self.teams.max(2))
            }
            2 => winners == 1,
            _ => false,
        }
    }

    pub fn compact_cards(&self) -> bool {
        self.players.len() > 4
    }

    pub fn card_position(&self, order: &[usize], j: usize) -> [f64; 2] {
        if self.team_style == 1 && self.compact_cards() {
            return mvs_render::menuscene::podium::team_card_position(order.iter().map(|&i| self.banner_colour(i)), j);
        }
        mvs_render::menuscene::podium::card_position(
            self.players.len(),
            self.players.iter().filter(|p| p.is_winner).count(),
            self.team_style == 2,
            j,
        )
    }

    /// Player `i`'s podium record.
    pub fn player(&self, i: usize) -> PodiumPlayer {
        PodiumPlayer { index: i, entry: self.players[i], username: self.name(i).to_string(), info: self.info(i) }
    }

    /// IsYourTeam of record `i`: never a spectator's.
    pub fn your_team(&self, i: usize) -> bool {
        !self.spectator && self.players.get(self.me).is_some_and(|me| self.players[i].team_index == me.team_index)
    }

    /// (the port's own) The results cards mark record `i` as yours: the local player's; in Local Play the one human's,
    /// nobody's with more than one at the machine.
    pub fn marked(&self, i: usize) -> bool {
        if self.local_play {
            let mut humans = (0..self.players.len()).filter(|&j| !self.info(j).bot);
            return humans.next() == Some(i) && humans.next().is_none();
        }
        !self.spectator && i == self.me
    }

    /// (the port's own) A Versus match of more than two teams.
    pub fn many_teams(&self) -> bool {
        self.teams > 2
    }

    /// The ColorForIndex index of record `i`'s team colour: IsYourTeam ? 0 : 1, a spectator's `Color for Team`
    /// (the team index's palette).
    // Deviation: (the port's own) a match of more than two teams gives each team its lobby column's colour whoever
    // looks, as its HUD does (mvs-ui hud.rs `team_palette`): the team index's palette.
    pub fn team_colour(&self, i: usize) -> i32 {
        let t = u8::try_from(self.players[i].team_index).unwrap_or(u8::MAX);
        if self.spectator || self.many_teams() {
            i32::try_from(mvs_view::skins::team_index_palette(t)).unwrap_or(0)
        } else {
            i32::from(!self.your_team(i))
        }
    }

    /// Record `i`'s podium banner ColorType - 1 (`PodiumRecord.color`; Animate EOG Banner Entrance: ColorType =
    /// Spectator View ? TeamIndex + 1 : (Your Team ? 1 : 2)).
    // Deviation: (the port's own) a match of more than two teams takes the HUD's colour (`team_colour`): the team
    // index, as a spectator's.
    pub fn banner_colour(&self, i: usize) -> u8 {
        if self.spectator {
            u8::try_from(self.players[i].team_index).unwrap_or(0)
        } else if self.many_teams() {
            u8::try_from(self.team_colour(i)).unwrap_or(1)
        } else {
            u8::from(!self.your_team(i))
        }
    }

    /// Player `i`'s username.
    pub fn name(&self, i: usize) -> &str {
        self.names.get(i).map_or("", String::as_str)
    }

    /// Player `i`'s record besides the PodiumData.
    pub fn info(&self, i: usize) -> EogPlayer {
        self.info.get(i).cloned().unwrap_or_default()
    }
}

// The EX_TextConst keys of the Game target the stat sheets set (UI_EOG_StatSheet PopulateStats @589, @652, @1181).
pub const TEXT_SCORE: &str = "C8E6F4EF419208A09BA6B49517CC80FB";
pub const TEXT_KOS: &str = "CDAF30DF406FBD9BABE735A1DA7946A7";
pub const TEXT_DAMAGE: &str = "E2F856D74A29018E6BEF12B5865F95A0";

/// Conv_IntToText / Conv_Int64ToText(value, false, true, 1, 324): grouping on (en-US).
pub fn int_text(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// UI_EOG_StatSheet DetermineHighScores (KOs winner, damage winner): 1v1 against the other player and 2v2
/// against the teammate, a value that is not 0 and not lower wins; free for all needs a value above all three
/// others. Deviation (the port's Versus lobby's uneven sides and big matches): a Teams player with more than one
/// teammate (the side of three in a 3v1, or a big match's) is held against every one of them, and free for all of
/// more than four needs a value above every other player; the build's matches have four players at most and its
/// Teams sides two.
pub fn high_scores(eog: &EndOfGame, me: usize) -> (bool, bool) {
    let p = &eog.players[me];
    let others: Vec<&PodiumEntry> = eog.players.iter().enumerate().filter(|&(i, _)| i != me).map(|(_, o)| o).collect();
    match eog.team_style {
        0 | 1 => {
            // Deviation: a Teams player with no teammate (a custom Versus lobby's 2v1) is held against every
            // other player, the 1v1 rule's "not lower"; the build's Teams match always has a teammate.
            let compared: Vec<&PodiumEntry> = if eog.team_style == 0 {
                others.first().copied().into_iter().collect()
            } else {
                let mates: Vec<&PodiumEntry> =
                    others.iter().copied().filter(|o| o.team_index == p.team_index).collect();
                if mates.is_empty() { others.clone() } else { mates }
            };
            if compared.is_empty() {
                return (false, false);
            }
            (
                p.ring_outs != 0 && compared.iter().all(|o| p.ring_outs >= o.ring_outs),
                p.damage_dealt != 0.0 && compared.iter().all(|o| p.damage_dealt >= o.damage_dealt),
            )
        }
        2 if others.len() >= 3 => {
            let of = |x: &PodiumEntry| if eog.stocks { f64::from(x.ring_outs) } else { f64::from(x.score) };
            (others.iter().all(|o| of(p) > of(o)), others.iter().all(|o| p.damage_dealt > o.damage_dealt))
        }
        _ => (false, false),
    }
}

/// A row of a stat sheet (UI_EOG_StatInfoStruct).
#[derive(Clone, Debug, PartialEq)]
pub struct StatRow {
    /// The title's Game target key.
    pub title: &'static str,
    pub value: String,
    /// The highlight: PaletteForIndex(IsYourTeam ? 0 : 1)'s index when the row is the best, else None
    /// (transparent).
    pub highlight: Option<i32>,
}

/// UI_EOG_StatSheet PopulateStats' two rows of player `i`: KOs (Score in free for all without stocks) and Damage.
pub fn stat_rows(eog: &EndOfGame, i: usize) -> [StatRow; 2] {
    let p = &eog.players[i];
    let ffa = eog.team_style == 2 && !eog.stocks;
    let (kos, damage) = high_scores(eog, i);
    // PaletteForIndex(IsYourTeam ? 0 : SelectInt(TeamIndex, 1, SpectateColors)).base; SpectateColors is a spectator's
    // (the port's own) more than two teams: the team's colour as the sheet's name plate has it
    let colour = if eog.spectator || eog.many_teams() { eog.team_colour(i) } else { i32::from(!eog.your_team(i)) };
    // Round64 of DamageDealt: half away from zero (round half up, the same on the non-negative damage)
    #[allow(clippy::cast_possible_truncation)]
    let damage_value = p.damage_dealt.round() as i64;
    #[allow(clippy::cast_possible_truncation)]
    let first_value = if ffa { p.score as i64 } else { i64::from(p.ring_outs) };
    [
        StatRow {
            title: if ffa { TEXT_SCORE } else { TEXT_KOS },
            value: int_text(first_value),
            highlight: kos.then_some(colour),
        },
        StatRow { title: TEXT_DAMAGE, value: int_text(damage_value), highlight: damage.then_some(colour) },
    ]
}

/// The players in the podium's order (SortPodiumDataResults): the winners, then the others, each list with your
/// own record first and the rest in MatchData order.
// Deviation: (the port's own) in a match of more than two teams the others go by team (`team_rank`): the team out
// latest first (one still in at the end ahead of all), then by their lives left (the podium's Score, the most
// first: the time-up order), then by index, your own record first in its team. In free
// for all the others go by their place (`ffa_rank`: the most Score, then the most damage), your
// own record first among equals: the podium stands the best of them.
pub fn podium_order(eog: &EndOfGame) -> Vec<usize> {
    let mut out = Vec::with_capacity(eog.players.len());
    for winners in [true, false] {
        let list = (0..eog.players.len()).filter(|&i| eog.players[i].is_winner == winners);
        let (mine, rest): (Vec<usize>, Vec<usize>) = list.partition(|&i| i == eog.me);
        let mut list: Vec<usize> = mine.into_iter().chain(rest).collect();
        if eog.many_teams() && !winners {
            let team = |i: usize| eog.players[i].team_index;
            list.sort_by(|&a, &b| {
                team_rank(eog, team(b)).total_cmp_pair(&team_rank(eog, team(a))).then(team(a).cmp(&team(b)))
            });
        }
        if eog.team_style == 2 && !winners {
            list.sort_by(|&a, &b| ffa_rank(eog, b).total_cmp_pair(&ffa_rank(eog, a)));
        }
        out.extend(list);
    }
    out
}

/// (the port's own) The podium's places: more players than it has.
pub const PODIUM_PLACES: usize = 4;

/// (the port's own) What a free-for-all player is ranked by: the first stat of its sheet (Score, or KOs with stocks),
/// then its damage.
fn ffa_rank(eog: &EndOfGame, i: usize) -> (f64, f64) {
    let p = &eog.players[i];
    let first = if eog.stocks { f64::from(p.ring_outs) } else { f64::from(p.score) };
    (first, f64::from(p.damage_dealt))
}

/// (the port's own) What a losing team of a match of more than two teams is ranked by: when it went out (`teams_out`;
/// still in at the end above every tick), then its lives left (the podium's Score).
fn team_rank(eog: &EndOfGame, t: i32) -> (f64, f64) {
    let out = usize::try_from(t).ok().and_then(|t| eog.teams_out.get(t)).copied().unwrap_or(-1);
    let out = if out < 0 { f64::INFINITY } else { f64::from(out) };
    let lives = eog.players.iter().filter(|p| p.team_index == t).map(|p| f64::from(p.score)).fold(f64::MIN, f64::max);
    (out, lives)
}

/// A total order on a pair of floats, the first deciding.
trait PairOrd {
    fn total_cmp_pair(&self, o: &Self) -> std::cmp::Ordering;
}

impl PairOrd for (f64, f64) {
    fn total_cmp_pair(&self, o: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0).then(self.1.total_cmp(&o.1))
    }
}

/// (the port's own) The place of each record of `order` (`podium_order`), 1 the winners': a match of more than two
/// teams ranks the teams (the losing ones by `team_rank`, equal ranks sharing a place: teams out on one tick), free
/// for all its players (`ffa_rank`, equal ranks sharing a place); None in other matches, whose
/// others all share the losing side.
pub fn places(eog: &EndOfGame, order: &[usize]) -> Vec<Option<usize>> {
    let won = |i: usize| eog.players[i].is_winner;
    if eog.many_teams() {
        let mut teams: Vec<i32> = Vec::new();
        for &i in order.iter().filter(|&&i| !won(i)) {
            let t = eog.players[i].team_index;
            if !teams.contains(&t) {
                teams.push(t);
            }
        }
        return order
            .iter()
            .map(|&i| {
                if won(i) {
                    return Some(1);
                }
                let mine = team_rank(eog, eog.players[i].team_index);
                Some(2 + teams.iter().filter(|&&t| team_rank(eog, t).total_cmp_pair(&mine).is_gt()).count())
            })
            .collect();
    }
    if eog.team_style == 2 {
        return order
            .iter()
            .map(|&i| {
                if won(i) {
                    return Some(1);
                }
                let mine = ffa_rank(eog, i);
                let above = order.iter().filter(|&&o| !won(o) && ffa_rank(eog, o).total_cmp_pair(&mine).is_gt());
                Some(2 + above.count())
            })
            .collect();
    }
    vec![None; order.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(i: i32, team: i32, ring_outs: i32, damage: f64, winner: bool) -> PodiumEntry {
        PodiumEntry {
            player_index: i,
            team_index: team,
            ring_outs,
            damage_dealt: mvs_sim::math::narrow(damage),
            falls: 0,
            score: mvs_sim::math::narrow(f64::from(ring_outs)),
            is_winner: winner,
            assists: 0,
            off_platform_ring_outs: 0,
            assisted: 0,
            doubles: 0,
            dodges: 0,
        }
    }

    #[test]
    fn int_text_groups() {
        assert_eq!(int_text(0), "0");
        assert_eq!(int_text(999), "999");
        assert_eq!(int_text(1000), "1,000");
        assert_eq!(int_text(-1234567), "-1,234,567");
    }

    #[test]
    fn high_scores_one_v_one() {
        let eog = EndOfGame {
            players: vec![entry(0, 0, 2, 120.4, true), entry(1, 1, 2, 80.0, false)],
            ..EndOfGame::default()
        };
        assert_eq!(high_scores(&eog, 0), (true, true));
        assert_eq!(high_scores(&eog, 1), (true, false));
        let zero = EndOfGame { players: vec![entry(0, 0, 0, 0.0, false), entry(1, 1, 0, 0.0, false)], ..eog };
        assert_eq!(high_scores(&zero, 0), (false, false));
    }

    #[test]
    fn high_scores_two_v_one() {
        // Slots 0 and 2 are team 0, slot 1 is alone on team 1.
        let eog = EndOfGame {
            team_style: 1,
            players: vec![entry(0, 0, 1, 50.0, false), entry(1, 1, 3, 90.0, true), entry(2, 0, 2, 120.0, false)],
            ..EndOfGame::default()
        };
        // The pair against each other: slot 2 has the better damage and KOs.
        assert_eq!(high_scores(&eog, 0), (false, false));
        assert_eq!(high_scores(&eog, 2), (true, true));
        // The lone player against both: the most KOs, not the most damage.
        assert_eq!(high_scores(&eog, 1), (true, false));
    }

    #[test]
    fn high_scores_big_matches() {
        // 3v3: slot 0's teammates are 2 and 4; it must not be lower than either.
        let teams = EndOfGame {
            team_style: 1,
            players: vec![
                entry(0, 0, 2, 100.0, true),
                entry(1, 1, 5, 300.0, false),
                entry(2, 0, 1, 120.0, true),
                entry(3, 1, 0, 10.0, false),
                entry(4, 0, 2, 90.0, true),
                entry(5, 1, 0, 10.0, false),
            ],
            ..EndOfGame::default()
        };
        assert_eq!(high_scores(&teams, 0), (true, false));
        assert_eq!(high_scores(&teams, 2), (false, true));
        // free for all of eight: above all seven others.
        let mut players: Vec<PodiumEntry> = (0..8).map(|i| entry(i, i, 1, 50.0, false)).collect();
        players[5] = entry(5, 5, 3, 51.0, true);
        let ffa = EndOfGame { team_style: 2, players, ..EndOfGame::default() };
        assert_eq!(high_scores(&ffa, 5), (true, true));
        assert_eq!(high_scores(&ffa, 0), (false, false));
    }

    #[test]
    fn podium_order_winners_mine_first() {
        let eog = EndOfGame {
            team_style: 2,
            me: 2,
            players: vec![
                entry(0, 0, 0, 0.0, false),
                entry(1, 1, 0, 0.0, true),
                entry(2, 2, 0, 0.0, false),
                entry(3, 3, 0, 0.0, false),
            ],
            ..EndOfGame::default()
        };
        assert_eq!(podium_order(&eog), vec![1, 2, 0, 3]);
    }

    #[test]
    fn the_cards_mark_the_one_human_at_the_machine() {
        let info = |bots: [bool; 2]| bots.map(|bot| EogPlayer { bot, ..EogPlayer::default() }).to_vec();
        let players = vec![entry(0, 0, 2, 0.0, true), entry(1, 1, 0, 0.0, false)];
        let online = EndOfGame { me: 1, players, info: info([false, false]), ..EndOfGame::default() };
        let marks = |e: &EndOfGame| [e.marked(0), e.marked(1)];
        assert_eq!(marks(&online), [false, true]);
        let local = EndOfGame { me: 0, local_play: true, ..online.clone() };
        assert_eq!(marks(&local), [false, false], "two humans");
        assert_eq!(marks(&EndOfGame { info: info([true, false]), ..local }), [false, true], "the human's seat");
        assert_eq!(marks(&EndOfGame { spectator: true, me: 0, ..online }), [false, false]);
    }

    #[test]
    fn small_free_for_all_shares_places_and_uses_stocks() {
        let players = vec![
            entry(0, 0, 3, 200., true),
            entry(1, 1, 1, 50., false),
            entry(2, 2, 2, 70., false),
            entry(3, 3, 2, 70., false),
        ];
        let mut d = EndOfGame { team_style: 2, players, me: 0, ..EndOfGame::default() };
        d.players[1].score = 4.;
        assert!(d.result_cards());
        assert_eq!(podium_order(&d), [0, 1, 2, 3]);
        assert_eq!(places(&d, &podium_order(&d)), [Some(1), Some(2), Some(3), Some(3)]);
        d.stocks = true;
        assert_eq!(podium_order(&d), [0, 2, 3, 1]);
        assert_eq!(places(&d, &podium_order(&d)), [Some(1), Some(2), Some(2), Some(4)]);
    }

    /// (the port's own) Four teams of two: the winners first, then each losing team together by its lives left (the
    /// most first), then by index, your own record first in yours; the colours your team's and the opponent palettes
    /// in team order, the two-team rule's otherwise.
    #[test]
    fn more_teams_results_by_team() {
        let mut players: Vec<PodiumEntry> = (0..8).map(|i| entry(i, i % 4, 0, 0.0, i % 4 == 2)).collect();
        // team 3 had one life left at the clock's end, teams 0 and 1 none
        for i in [3, 7] {
            players[i].score = 1.0;
        }
        for i in [0, 1, 4, 5] {
            players[i].score = 0.0;
        }
        let eog = EndOfGame { team_style: 1, me: 4, teams: 4, players, ..EndOfGame::default() };
        assert!(eog.result_cards());
        let order = podium_order(&eog);
        assert_eq!(order, vec![2, 6, 3, 7, 4, 0, 1, 5]);
        assert_eq!(places(&eog, &order), [1, 1, 2, 2, 3, 3, 3, 3].map(Some));
        for j in (0..8).step_by(2) {
            let [x, y] = eog.card_position(&order, j);
            assert_eq!(y, 0.);
            assert_eq!(eog.card_position(&order, j + 1), [x, 420.]);
        }
        assert_eq!((0..4).map(|i| eog.team_colour(i)).collect::<Vec<_>>(), vec![0, 1, 2, 3]);
        let eog = EndOfGame { me: 1, ..eog };
        assert_eq!((0..4).map(|i| eog.team_colour(i)).collect::<Vec<_>>(), vec![0, 1, 2, 3]);
        let two = EndOfGame { teams: 2, ..eog };
        assert_eq!((0..4).map(|i| two.team_colour(i)).collect::<Vec<_>>(), vec![1, 0, 1, 1]);
    }

    /// A banner's ColorType - 1: your team 0 and the others 1; of more than two teams and a spectator's the team index.
    #[test]
    fn podium_banner_colours() {
        let players: Vec<PodiumEntry> = (0..8).map(|i| entry(i, i % 4, 0, 0.0, false)).collect();
        let four = EndOfGame { team_style: 1, me: 1, teams: 4, players, ..EndOfGame::default() };
        assert_eq!((0..4).map(|i| four.banner_colour(i)).collect::<Vec<_>>(), vec![0, 1, 2, 3]);
        let three = EndOfGame {
            players: four.players[..6].iter().map(|p| PodiumEntry { team_index: p.team_index % 3, ..*p }).collect(),
            teams: 3,
            ..four.clone()
        };
        assert_eq!((0..3).map(|i| three.banner_colour(i)).collect::<Vec<_>>(), vec![0, 1, 2]);
        let two = EndOfGame {
            players: four.players.iter().map(|p| PodiumEntry { team_index: p.team_index % 2, ..*p }).collect(),
            teams: 2,
            ..four.clone()
        };
        assert_eq!((0..2).map(|i| two.banner_colour(i)).collect::<Vec<_>>(), vec![1, 0]);
        let watch = EndOfGame { spectator: true, ..four };
        assert_eq!((0..4).map(|i| watch.banner_colour(i)).collect::<Vec<_>>(), vec![0, 1, 2, 3]);
    }
}
