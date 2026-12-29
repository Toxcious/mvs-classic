//! Custom room rules for the arena. All clocks count match ticks, including on rollback.
use crate::Real;
use crate::fighter::{self, FighterId, moves::V2};
use crate::math;
use crate::state::{StateHash, StateHasher};
use crate::world::{Arena2d, World, own_rules};

/// A separate stream, seeded at the start without advancing the match stream.
/// Ordinary games contribute no new words to the desync hash.
#[derive(Clone, Debug, Default)]
pub(crate) struct Run {
    gravity_seed: Option<i32>,
    pub(super) overtime: bool,
}

impl StateHash for Run {
    fn hash_state(&self, h: &mut StateHasher) {
        if self.gravity_seed.is_some() || self.overtime {
            self.gravity_seed.hash_state(h);
            self.overtime.hash_state(h);
        }
    }
}

pub(super) fn start(w: &mut World) {
    w.flow.arena = Run { gravity_seed: w.setup.physics.random_gravity.then_some(w.rng.s), overtime: false };
}

/// Every ten seconds alternate between light and heavy gravity, drawing the strength anew.
pub(crate) fn gravity(w: &World, percent: u16) -> u16 {
    let Some(seed) = w.flow.arena.gravity_seed else { return percent };
    if !w.flow.match_started {
        return percent;
    }
    let window = (w.flow.tick - w.flow.match_start_tick) / 600;
    let mut random = crate::rng::Rng::new(seed.wrapping_add(window));
    let base = if (window ^ seed) & 1 == 0 { 50 } else { 125 };
    let factor = if random.next() < 0.5 { base } else { base + 25 };
    (percent * factor / 100).clamp(25, 200)
}

/// Scale the current box after any stage, wheel or end-of-match shrink. Keep the spawn
/// points and a small margin around them playable even with the smallest blast zone.
pub(crate) fn resize(stage: &mut Arena2d, percent: u16, elapsed: i32) {
    if percent == 100 && elapsed <= 0 {
        return;
    }
    let progress = crate::real(elapsed.clamp(0, 120 * 60)) / (120.0 * 60.0);
    let scale = Real::from(percent) * 0.01 * (1.0 - 0.4 * progress);
    let k = &mut stage.ko_box;
    for (range, axis) in [(&mut k.y, 1), (&mut k.z, 2)] {
        let center = k.center[axis];
        let half = (range[1] - range[0]) * 0.5 * scale;
        let mut lo = center - half;
        let mut hi = center + half;
        if scale < 1.0 {
            for point in stage.spawns.iter().chain(&stage.respawns) {
                let at = if axis == 1 { -point.x } else { point.y };
                lo = math::min(lo, math::max(range[0], at - 180.0));
                hi = math::max(hi, math::min(range[1], at + 180.0));
            }
        }
        *range = [lo, hi];
        k.center[axis] = (lo + hi) * 0.5;
    }
}

/// A tied lead at the buzzer gives the players up to 30 seconds to break the tie.
/// With no lead by then, use the usual timeout tiebreak. Scripted modes own their scoring.
pub(super) fn time_up(w: &mut World, elapsed: i32, duration: i32) -> bool {
    if !w.setup.physics.sudden_death || elapsed < duration || w.custom_rules.mode().is_some() {
        return elapsed == duration;
    }
    let mut highest = Real::NEG_INFINITY;
    let mut leader = None;
    let mut tied = false;
    for &f in &w.players {
        let team = w.fighter(f).team.team;
        let score = w.flow.team_knockouts[super::ti(team)];
        if score > highest {
            highest = score;
            leader = Some(team);
            tied = false;
        } else if score == highest && leader != Some(team) {
            tied = true;
        }
    }
    if !tied || elapsed - duration >= OVERTIME * 60 {
        return true;
    }
    if elapsed == duration {
        w.flow.arena.overtime = true;
        for i in 0..w.players.len() {
            let f = w.players[i];
            sudden_damage(w, f);
        }
    }
    false
}

pub(super) const OVERTIME: i32 = 30;

pub(super) fn sudden_damage(w: &mut World, f: FighterId) {
    let p = w.fighter_mut(f);
    if p.life.dead == 0.0 {
        p.stats.damage = math::max(p.stats.damage, 200.0);
    }
}

/// Knock nearby fighters away from the point of exit with a neutral level hit.
pub(crate) fn explode(w: &mut World, loser: FighterId) {
    if !w.setup.physics.explosive_ringouts || w.flow.match_over {
        return;
    }
    let origin = (w.fighter(loser).body.x, fighter::actor_y(w, loser));
    for i in 0..w.players.len() {
        let f = w.players[i];
        if f == loser || !own_rules::can_apply_effect(w, f) || fighter::invulnerable(w, f) {
            continue;
        }
        let x = w.fighter(f).body.x - origin.0;
        let y = fighter::actor_y(w, f) - origin.1;
        let distance = math::ue::size2d([x, y]);
        if distance > 1300.0 {
            continue;
        }
        let dir = if distance > 1.0 { V2 { x: x / distance, y: y / distance } } else { V2 { x: 0.0, y: 1.0 } };
        own_rules::rule_hit(
            w,
            f,
            crate::name!("BlastBoxExitKnockbackExplosion_C"),
            [12.0, 2000.0, 4.0],
            dir,
            crate::name!("sfx_shared_combat_charge_hit_large"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::{MatchPlayer, MatchSetup, Rules};
    use crate::world::{blast, flow};
    use std::sync::Arc;

    #[test]
    fn room_arena_rewinds_and_only_extends_tied_games() {
        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: skipped", dir.display());
            return;
        };
        let data = Arc::new(mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").expect("data"));
        let player = MatchPlayer { character: Some("shaggy".into()), ..MatchPlayer::default() };
        let mut setup = MatchSetup {
            players: vec![player.clone(), player],
            rules: Some(Rules { knockouts_to_win: 10.0, duration: 120.0, stocks: false }),
            ..MatchSetup::default()
        };
        setup.physics.blast_zone = 150;
        setup.physics.shrinking_arena = true;
        setup.physics.random_gravity = true;
        setup.physics.sudden_death = true;
        setup.physics.explosive_ringouts = true;
        let mut w = World::new(data, 7, &setup).expect("bind");
        let normal = w.stage.ko_box0.y;
        let wide = w.stage.ko_box.y;
        assert!(wide[0] < normal[0] && wide[1] > normal[1]);
        let original = w.rng.s;
        flow::start_match(&mut w);
        let g = gravity(&w, 100);
        w.flow.tick += 600;
        assert_ne!(gravity(&w, 100), g);
        assert_eq!(w.rng.s, original);
        w.flow.tick = w.flow.match_start_tick + 7200;
        blast::shrink_tick(&mut w);
        let narrow = w.stage.ko_box.y;
        assert!(narrow[0] > wide[0] && narrow[1] < wide[1]);
        blast::shrink_tick(&mut w);
        assert_eq!(w.stage.ko_box.y, narrow);
        let a = w.players[0];
        let b = w.players[1];
        let saved = w.clone();
        flow::match_tick(&mut w);
        assert!(!w.flow.match_over && w.flow.arena.overtime);
        assert_eq!(w.fighter(a).stats.damage, 200.0);
        assert!(w.round_time_remaining() >= 30.0);
        w.flow.tick += 1;
        w.flow.team_knockouts[0] = 1.0;
        flow::match_tick(&mut w);
        assert!(w.flow.match_over && w.flow.winning_team == 0);
        w.clone_from(&saved);
        w.flow.team_knockouts[1] = 1.0;
        flow::match_tick(&mut w);
        assert!(w.flow.match_over && !w.flow.arena.overtime && w.flow.winning_team == 1);
        w.clone_from(&saved);
        let x = w.fighter(a).body.x;
        w.fighter_mut(b).body.x = x + 1500.0;
        explode(&mut w, a);
        assert_eq!(w.fighter(b).stats.damage, 0.0);
        w.fighter_mut(b).body.x = x + 200.0;
        explode(&mut w, a);
        assert!(w.fighter(b).stats.damage > 0.0);
    }
}
