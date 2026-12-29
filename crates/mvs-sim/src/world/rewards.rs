//! Optional room rules. The match tick and the player's credited KOs already rewind with the World.
use super::{World, physics};
use crate::Real;
use crate::combat::buffs;
use crate::fighter::FighterId;

/// Grow by 10% of the starting size per KO, up to 50%. Recompute from the size manager's
/// unscaled value so temporary buffs and their expiry never compound earlier growth.
pub(super) fn growth(w: &World, f: FighterId, value: Real) -> Real {
    let count = w.fighter(f).stats.ring_outs;
    if count > 0 && physics::settings(w, f).grow_on_ko {
        value * (1.0 + crate::real(count.min(5)) * 0.1)
    } else {
        value
    }
}

/// Called once when the scorekeeper credits a KO, including in stock matches.
pub(super) fn ring_out(w: &mut World, killer: FighterId, loser: FighterId) {
    if killer == loser || w.sandbox.is_some() {
        return;
    }
    let rules = physics::settings(w, killer);
    if rules.grow_on_ko {
        let base = buffs::size_manager_scale(w, killer);
        buffs::set_size_scale_to(w, killer, base);
    }
    if rules.heal_on_ko != 0 && w.fighter(killer).life.dead == 0.0 {
        buffs::apply_healing(w, killer, Real::from(rules.heal_on_ko));
    }
}

/// One pulse per full match second. Dead fighters miss the pulse.
pub(super) fn tick(w: &mut World) {
    let elapsed = w.flow.tick - w.flow.match_start_tick;
    if !w.flow.match_started || w.flow.match_over || elapsed <= 0 || elapsed % 60 != 0 || w.sandbox.is_some() {
        return;
    }
    for i in 0..w.players.len() {
        let f = w.players[i];
        let fighter = w.fighter(f);
        if fighter.life.dead != 0.0 || fighter.stats.damage <= 0.0 {
            continue;
        }
        let amount = match physics::settings(w, f).regeneration {
            1 => 1.0,
            2 => 3.0,
            _ => continue,
        };
        buffs::apply_healing(w, f, amount);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::{MatchPlayer, MatchSetup, Rules};
    use crate::world::flow;
    use std::sync::Arc;

    #[test]
    fn credits_once_and_regenerates_only_during_play() {
        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: skipped", dir.display());
            return;
        };
        let data = Arc::new(mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").expect("data"));
        let player = MatchPlayer { character: Some("shaggy".into()), ..MatchPlayer::default() };
        let mut setup = MatchSetup {
            players: vec![player.clone(), player],
            rules: Some(Rules { knockouts_to_win: 10.0, duration: 420.0, stocks: false }),
            flow: true,
            ..MatchSetup::default()
        };
        setup.physics.heal_on_ko = 10;
        setup.physics.grow_on_ko = true;
        setup.physics.regeneration = 2;
        let mut w = World::new(data, 7, &setup).expect("bind");
        let (a, b) = (w.players[0], w.players[1]);
        w.fighter_mut(a).stats.damage = 15.0;
        w.flow.tick = 60;
        tick(&mut w);
        assert_eq!(w.fighter(a).stats.damage, 15.0);
        flow::start_match(&mut w);
        w.fighter_mut(b).attackers.most_recent_attacker = Some(a);
        flow::score_ring_out(&mut w, b);
        assert_eq!(w.fighter(a).stats.damage, 5.0);
        assert_eq!(w.fighter(a).body.size_scale, 1.1);
        assert_eq!(buffs::size_manager_scale(&w, a), 1.0);
        assert_eq!(w.fighter(b).body.size_scale, 1.0);
        w.fighter_mut(b).stats.damage = 15.0;
        w.fighter_mut(b).life.dead = 10.0;
        w.flow.tick += 59;
        tick(&mut w);
        assert_eq!(w.fighter(a).stats.damage, 5.0);
        w.flow.tick += 1;
        tick(&mut w);
        assert_eq!(w.fighter(a).stats.damage, 2.0);
        assert_eq!(w.fighter(b).stats.damage, 15.0);
        w.flow.tick += 60;
        tick(&mut w);
        assert_eq!(w.fighter(a).stats.damage, 0.0);
        w.fighter_mut(a).stats.ring_outs = 9;
        assert_eq!(growth(&w, a, 2.0), 3.0);
        crate::world::reset::reset(&mut w);
        assert_eq!(w.fighter(a).body.size_scale, 1.0);
    }
}
