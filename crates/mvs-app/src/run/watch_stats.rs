//! Live spectator totals come from the same fighter records and confirmed events as the results.

use mvs_sim::World;
use mvs_ui::hud::Hud;
use mvs_ui::spectator::stats::WatchPlayer;

use super::{MatchLoop, Ticks, match_stats::Counters};
use crate::online::Online;

impl MatchLoop {
    pub(super) fn update_watch_players(&self, players: &mut Vec<WatchPlayer>) {
        // A watcher advances on the confirmed line only, including when joining late. Read
        // the results hook's counters in place so repeated frames never count a hit twice.
        let online = match &self.ticks {
            Ticks::Online(o) if let Online::Net(net) = o.as_ref() => net.player_stats.as_ref().map(|s| s.borrow()),
            _ => None,
        };
        let counters = online.as_deref().or(self.player_stats.as_ref());
        update(players, &self.world, &self.usernames, self.ui.as_ref().map(|ui| &ui.hud), counters);
    }
}

fn update(players: &mut Vec<WatchPlayer>, w: &World, names: &[String], hud: Option<&Hud>, counters: Option<&Counters>) {
    players.resize_with(w.players.len(), WatchPlayer::default);
    for (slot, (player, &id)) in players.iter_mut().zip(&w.players).enumerate() {
        let fighter = w.fighter(id);
        player.slot = slot;
        player.team = u8::try_from(fighter.team.team).unwrap_or_default();
        player.bot = w.setup.players.get(slot).is_some_and(|p| p.bot);
        names.get(slot).map_or("", String::as_str).clone_into(&mut player.name);
        // A random respawn changes the loadout, while the name and score stay with the slot.
        #[cfg(feature = "custom-fighters")]
        let character = mvs_sim::package::roster_key(w, id);
        #[cfg(not(feature = "custom-fighters"))]
        let character = w.names.str(fighter.ch);
        character.clone_into(&mut player.character);
        let skin = mvs_sim::world::reset::cast_slot(w, slot)
            .and_then(|i| w.setup.players.get(i))
            .and_then(|p| p.skin.as_deref());
        skin.unwrap_or_default().clone_into(&mut player.skin);
        if let Some(brush) = hud.and_then(|h| h.player_portrait(slot)) {
            brush.clone_into(player.portrait.get_or_insert_default());
        } else {
            player.portrait = None;
        }
        player.color = hud.and_then(|h| h.player_color(slot)).unwrap_or([1.0; 4]);
        player.rect = hud.and_then(|h| h.slot_rect(slot));
        let totals = &fighter.stats;
        player.ringouts = u32::try_from(totals.ring_outs).unwrap_or_default();
        player.dodges = u32::try_from(totals.attacks_dodged).unwrap_or_default();
        // The results sheet rounds cumulative damage to the nearest whole point.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let damage = totals.damage_dealt.round() as u32;
        player.damage = damage;
        player.stats = counters.and_then(|s| s.rows.get(slot).copied());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_fighters_keep_their_own_names_and_attacker_totals() {
        let setup = crate::run::default_setup();
        let Some(mut h) = mvs_sim_trace::harness::fresh(&setup, 3) else {
            eprintln!("no dev store: skipped");
            return;
        };
        let w = &mut h.w;
        let (first, second) = (w.players[0], w.players[1]);
        let mut counters = Counters::new(w).unwrap();
        counters.rows[1].hits = 7;
        counters.rows[1].biggest_hit = 12.;
        counters.rows[1].combo = 3;
        w.fighter_mut(first).stats.kos = 1;
        let totals = &mut w.fighter_mut(second).stats;
        totals.ring_outs = 1;
        totals.damage = 15.;
        totals.damage_dealt = 31.7;
        totals.attacks_dodged = 2;
        let names = ["Anne".into(), "Bo".into()];
        let mut players = Vec::new();
        for _ in 0..2 {
            update(&mut players, w, &names, None, Some(&counters));
            assert_eq!(players[0].ringouts, 0);
            assert_eq!(players[0].name, names[0]);
            let p = &players[1];
            assert_eq!(p.slot, 1);
            assert_eq!(p.name, names[1]);
            assert_eq!((p.ringouts, p.damage, p.dodges), (1, 32, 2));
            assert_eq!(p.stats, Some(counters.rows[1]));
        }
        update(&mut players, w, &[], None, None);
        assert!(players.iter().all(|p| p.name.is_empty() && p.stats.is_none()));
    }
}
