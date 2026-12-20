//! Personal highlights for the results cards. Only the match's final rows enter the choice.
use super::EndOfGame;
use Award::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Award {
    DoubleKo(i32),
    Flawless,
    HatTrick(i32),
    ComboMachine(i32),
    HeavyHitter(f64),
    IronDefense(u32),
    TeamPlayer(i32),
    MostDamage(f32),
    MostKos(i32),
    MostAssists(i32),
    MostHits(u32),
    LongestCombo(i32),
    LongestJuggle(i32),
    HardestHitter(f64),
    MostDodges(i32),
    Untouchable(u32),
    Offstage(i32),
    Assisted(i32),
    HelpingHand(i32),
    DamageDealer(f64),
    BestCombo(i32),
    BiggestHit(f64),
    Armored(u32),
    Dodged(i32),
}

fn candidates(d: &EndOfGame, i: usize) -> [Vec<Award>; 3] {
    let p = &d.players[i];
    let mut special = Vec::new();
    let mut leaders = Vec::new();
    let mut personal = Vec::new();
    let others = |j| j != i;
    let best = |value: fn(&mvs_sim::world::flow::PodiumEntry) -> f32| {
        value(p) > 0. && d.players.iter().enumerate().all(|(j, q)| !others(j) || value(p) > value(q))
    };
    if p.doubles > 0 {
        special.push(DoubleKo(p.doubles));
    }
    if p.is_winner && p.falls == 0 && d.players.iter().any(|q| q.falls > 0) {
        special.push(Flawless);
    }
    if p.ring_outs >= 3 {
        special.push(HatTrick(p.ring_outs));
    }
    if p.off_platform_ring_outs > 0 {
        special.push(Offstage(p.off_platform_ring_outs));
    }
    if d.team_style == 1 && d.players.iter().enumerate().any(|(j, q)| others(j) && q.team_index == p.team_index) {
        let team = d.players.iter().filter(|q| q.team_index == p.team_index);
        let kos = team.clone().map(|q| q.ring_outs).sum::<i32>();
        let damage = team.map(|q| f64::from(q.damage_dealt)).sum::<f64>();
        if kos >= 2 && p.assists > 0 && p.assists + p.ring_outs == kos {
            special.push(TeamPlayer(kos));
        }
        if p.assists >= 2 {
            special.push(HelpingHand(p.assists));
        }
        if damage > 0. {
            let share = 100. * f64::from(p.damage_dealt) / damage;
            if share >= 65. {
                special.push(DamageDealer(share));
            }
        }
        if best(|q| q.assists as f32) {
            leaders.push(MostAssists(p.assists));
        }
        if p.assisted > 0 {
            personal.push(Assisted(p.assisted));
        }
    }
    if best(|q| q.ring_outs as f32) {
        leaders.push(MostKos(p.ring_outs));
    }
    if best(|q| q.damage_dealt) {
        leaders.push(MostDamage(p.damage_dealt));
    }
    if d.player_stats.len() == d.players.len() {
        let s = d.player_stats[i];
        let ahead = |value: fn(&crate::results::PlayerStats) -> f64| {
            d.player_stats.iter().enumerate().all(|(j, q)| !others(j) || value(&s) > value(q))
        };
        if s.combo >= 10 {
            special.push(ComboMachine(s.combo));
        }
        if s.armored >= 5 {
            special.push(IronDefense(s.armored));
        }
        if s.biggest_hit >= 20. {
            special.push(HeavyHitter(s.biggest_hit));
        }
        if s.combo >= 2 && ahead(|q| f64::from(q.combo)) {
            leaders.push(LongestCombo(s.combo));
        }
        if s.juggle >= 2 && ahead(|q| f64::from(q.juggle)) {
            leaders.push(LongestJuggle(s.juggle));
        }
        if s.biggest_hit > 0. && ahead(|q| q.biggest_hit) {
            leaders.push(HardestHitter(s.biggest_hit));
        }
        if s.hits > 0 && ahead(|q| f64::from(q.hits)) {
            leaders.push(MostHits(s.hits));
        }
        if s.hits > 0 && ahead(|q| -f64::from(q.taken)) {
            leaders.push(Untouchable(s.taken));
        }
        if s.combo >= 2 {
            personal.push(BestCombo(s.combo));
        }
        if s.armored > 0 {
            personal.push(Armored(s.armored));
        }
        if s.biggest_hit > 0. {
            personal.push(BiggestHit(s.biggest_hit));
        }
    }
    if best(|q| q.dodges as f32) {
        leaders.push(MostDodges(p.dodges));
    }
    if p.dodges > 0 {
        personal.push(Dodged(p.dodges));
    }
    [special, leaders, personal]
}

/// Give the least flexible players first choice within a tier. Break ties in
/// match order, independent of the local player's banner order or spectator view.
pub(crate) fn select(d: &EndOfGame) -> Vec<Option<Award>> {
    let choices: Vec<_> = (0..d.players.len()).map(|i| candidates(d, i)).collect();
    let mut picks = vec![None; choices.len()];
    for tier in 0..3 {
        let mut order: Vec<_> =
            (0..choices.len()).filter(|&i| picks[i].is_none() && !choices[i][tier].is_empty()).collect();
        order.sort_by_key(|&i| choices[i][tier].len());
        for i in order {
            let list = &choices[i][tier];
            let fresh = list
                .iter()
                .find(|a| !picks.iter().flatten().any(|b| std::mem::discriminant(*a) == std::mem::discriminant(b)));
            picks[i] = Some(*fresh.unwrap_or(&list[0]));
        }
    }
    picks
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::results::PlayerStats;
    use mvs_sim::world::flow::PodiumEntry;

    pub(crate) fn game(count: usize) -> EndOfGame {
        let players = (0..count)
            .map(|i| PodiumEntry {
                player_index: i as i32,
                team_index: (i % 2) as i32,
                ring_outs: 0,
                damage_dealt: 0.,
                falls: 1,
                score: 0.,
                is_winner: i % 2 == 0,
                assists: 0,
                off_platform_ring_outs: 0,
                assisted: 0,
                doubles: 0,
                dodges: 0,
            })
            .collect();
        EndOfGame {
            players,
            team_style: u8::from(count > 2),
            player_stats: vec![PlayerStats::default(); count],
            ..Default::default()
        }
    }

    #[test]
    fn rare_awards_beat_dodges_and_survive_a_change_of_viewer() {
        let mut d = game(4);
        d.players[0].falls = 0;
        d.players[0].dodges = 14;
        d.players[1].doubles = 1;
        d.players[2].assists = 2;
        d.players[0].ring_outs = 2;
        d.player_stats[3].combo = 10;
        let expected = vec![Some(Flawless), Some(DoubleKo(1)), Some(TeamPlayer(2)), Some(ComboMachine(10))];
        assert_eq!(select(&d), expected);
        d.me = 3;
        assert_eq!(select(&d), expected);
        d.me = 4;
        d.spectator = true;
        assert_eq!(select(&d), expected);
    }

    #[test]
    fn ties_are_not_leaders_and_the_only_option_goes_first() {
        let mut d = game(2);
        for p in &mut d.players {
            p.dodges = 9;
            p.damage_dealt = 112.;
        }
        d.player_stats[0].combo = 4;
        d.player_stats[1].combo = 4;
        d.player_stats[0].armored = 2;
        assert_eq!(select(&d), [Some(Armored(2)), Some(BestCombo(4))]);
        d.player_stats.pop();
        assert_eq!(select(&d), [Some(Dodged(9)), Some(Dodged(9))]);
    }

    #[test]
    fn no_team_highlights_in_ffa_or_duels() {
        for n in [2, 3, 4] {
            let mut d = game(n);
            if n > 2 {
                d.team_style = 2;
            }
            d.players[0].assists = 3;
            d.players[0].assisted = 1;
            d.players[0].damage_dealt = 150.;
            assert_eq!(select(&d)[0], Some(MostDamage(150.)));
        }
        assert_eq!(select(&game(2)), [None, None]);
    }

    #[test]
    fn last_player_on_a_full_podium_can_earn_a_highlight() {
        let mut many = game(8);
        many.players[7].damage_dealt = 150.;
        assert_eq!(select(&many)[7], Some(DamageDealer(100.)));
    }

    #[test]
    fn thresholds_and_missing_stats() {
        let mut d = game(4);
        d.players[0].damage_dealt = 65.;
        d.players[2].damage_dealt = 35.;
        d.player_stats[1].biggest_hit = 20.;
        d.player_stats[2].armored = 5;
        d.player_stats[3].juggle = 7;
        assert_eq!(
            select(&d),
            [Some(DamageDealer(65.)), Some(HeavyHitter(20.)), Some(IronDefense(5)), Some(LongestJuggle(7))]
        );
        d.player_stats.clear();
        assert_eq!(select(&d), [Some(DamageDealer(65.)), None, None, None]);
    }
}
