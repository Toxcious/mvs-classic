//! Per-player counters for the results screen. Consume each offline step once, or only
//! confirmed ticks online. No predicted frames, highlight reruns or match state writes.
use mvs_sim::events::{MoveFxKind, Tiebreak};
use mvs_sim::setup::TeamStyle;
use mvs_sim::{Event, World};
use mvs_ui::results::PlayerStats;

#[derive(Default)]
pub(crate) struct Counters {
    players: Vec<(i32, i32)>,
    pub rows: Vec<PlayerStats>,
    chains: Vec<(i32, [i32; 8])>,
    done: bool,
    /// How the clock's end settled a level 1v1.
    pub tiebreak: Option<Tiebreak>,
}

impl Counters {
    pub fn new(w: &World) -> Option<Self> {
        if !matches!(
            (w.setup.team_style, w.players.len()),
            (TeamStyle::OneVsOne, 2) | (TeamStyle::TwoVsTwo | TeamStyle::FreeForAll, 2..=8)
        ) {
            return None;
        }
        let players = w
            .players
            .iter()
            .map(|&id| {
                let f = w.fighter(id);
                (f.id, f.team.team)
            })
            .collect();
        Some(Self::start(players))
    }

    fn start(players: Vec<(i32, i32)>) -> Self {
        let n = players.len();
        Self {
            players,
            rows: vec![PlayerStats::default(); n],
            chains: vec![(0, [0; 8]); n],
            done: false,
            tiebreak: None,
        }
    }

    fn index(&self, id: i32) -> Option<usize> {
        self.players.iter().position(|&(x, _)| x == id)
    }

    fn opponents(&self, from: i32, to: i32) -> Option<(usize, usize)> {
        let (a, b) = (self.index(from)?, self.index(to)?);
        (self.players[a].1 != self.players[b].1).then_some((a, b))
    }

    fn row(&mut self, id: i32) -> Option<&mut PlayerStats> {
        let i = self.index(id)?;
        Some(&mut self.rows[i])
    }

    pub fn note(&mut self, events: &[Event]) {
        if self.done {
            return;
        }
        for e in events {
            match *e {
                Event::TimeUp { tiebreak } => {
                    self.tiebreak = tiebreak;
                    self.done = true;
                    break;
                }
                Event::MatchEnd { .. } => {
                    self.done = true;
                    break;
                }
                Event::Hit { attacker, victim, damage, .. } if damage > 0. => {
                    if let Some((a, b)) = self.opponents(attacker, victim) {
                        self.rows[a].hits += 1;
                        self.rows[a].biggest_hit = self.rows[a].biggest_hit.max(f64::from(damage));
                        self.rows[b].taken += 1;
                    }
                }
                Event::ComboCounts { fighter, juggler, hitstun_count, juggle_count, .. } => {
                    if let Some((a, b)) = self.opponents(juggler, fighter) {
                        // Hitstun counts are shared by all attackers on this victim.
                        // Juggle counts already belong to the individual attacker.
                        let (last, counts) = &mut self.chains[b];
                        if hitstun_count <= *last {
                            counts.fill(0);
                        }
                        *last = hitstun_count;
                        if hitstun_count > 0 {
                            counts[a] += 1;
                        }
                        let n = if self.players.len() == 2 { hitstun_count } else { counts[a] };
                        self.rows[a].combo = self.rows[a].combo.max(n);
                        self.rows[a].juggle = self.rows[a].juggle.max(juggle_count);
                    }
                }
                Event::MoveFx { fighter, kind, .. } => {
                    if let Some(s) = self.row(fighter) {
                        match kind {
                            MoveFxKind::Jump => s.jumps += 1,
                            MoveFxKind::DoubleJump => s.air_jumps += 1,
                            _ => {}
                        }
                    }
                }
                Event::ArmorHit { fighter, .. } => {
                    if let Some(s) = self.row(fighter) {
                        s.armored += 1;
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_damage_between_duelists_counts_and_combos_keep_the_peak() {
        let mut c = Counters::start(vec![(7, 0), (2, 1)]);
        let hit = |attacker, victim, damage| Event::Hit {
            attacker,
            victim,
            damage,
            pain_damage: 0.,
            speed: 0.,
            hitpause: 0.,
            lockout: 0.,
            x: 0.,
            y: 0.,
            light: false,
        };
        let combo = |n| Event::ComboCounts {
            fighter: 7,
            juggler: 2,
            hitstun_count: n,
            juggle_count: n + 1,
            juggle_damage: 0.,
            hitstun_damage: 0.,
        };
        c.note(&[
            hit(7, 7, 20.),
            hit(7, 8, 25.),
            hit(-1, 2, 8.),
            hit(7, 2, 0.),
            hit(7, 2, 5.),
            hit(7, 2, 2.),
            combo(3),
            combo(1),
        ]);
        let mut team = Counters::start(vec![(7, 0), (2, 1), (3, 0), (4, 1)]);
        team.note(&[
            hit(7, 3, 7.),
            hit(2, 7, 5.),
            hit(4, 7, 3.),
            hit(2, 3, 8.),
            combo(1),
            Event::ComboCounts {
                fighter: 7,
                juggler: 4,
                hitstun_count: 2,
                juggle_count: 1,
                juggle_damage: 0.,
                hitstun_damage: 0.,
            },
            combo(3),
            combo(1),
        ]);
        assert_eq!(
            team.rows.iter().map(|r| (r.hits, r.taken, r.combo)).collect::<Vec<_>>(),
            [(0, 2, 0), (2, 0, 2), (0, 1, 0), (1, 0, 1)]
        );
        c.note(&[Event::TimeUp { tiebreak: Some(Tiebreak::LowerDamage) }, hit(2, 7, 9.)]);
        c.note(&[hit(2, 7, 4.), Event::TimeUp { tiebreak: None }]);
        assert_eq!(c.tiebreak, Some(Tiebreak::LowerDamage));
        assert_eq!(c.rows[0], PlayerStats { hits: 2, biggest_hit: 5., ..Default::default() });
        assert_eq!(c.rows[1], PlayerStats { taken: 2, combo: 3, juggle: 4, ..Default::default() });
    }
}
