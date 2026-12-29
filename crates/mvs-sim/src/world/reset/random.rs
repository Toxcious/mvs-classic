//! Random fighter on respawn draws from the bound native roster.
//! Keep the player slot (score, controller, team and stocks), but give the new character its own
//! arena id. A delayed projectile callback must still see its creator's character and hooks.

use super::{World, anim, fighter, new_pawn, pawns, spawning, starts};
use crate::Real;
use crate::fighter::{Fighter, FighterId, Hooks};
use crate::names::Name;
use crate::world::DEFAULT_CHARACTER;

fn selected(w: &World, i: usize) -> &str {
    w.setup.players[i].character.as_deref().unwrap_or(DEFAULT_CHARACTER)
}

/// The original slot supplying the active pawn's loadout, or None for a
/// character drawn outside the starting lineup.
pub fn cast_slot(w: &World, slot: usize) -> Option<usize> {
    if !w.setup.physics.random_fighter {
        return Some(slot);
    }
    let f = *w.players.get(slot)?;
    loadout(w, f)
}

/// A delayed callback can still address a previous pawn after a reroll.
pub(crate) fn loadout(w: &World, f: FighterId) -> Option<usize> {
    let slot = usize::try_from(w.fighter(f).id).ok()?;
    if slot >= w.setup.players.len() {
        return None;
    }
    let key = w.names.str(w.fighter(f).base_ch);
    if !w.setup.physics.random_fighter || selected(w, slot) == key {
        return Some(slot);
    }
    (0..w.setup.players.len()).find(|&i| {
        #[cfg(feature = "custom-fighters")]
        if w.fixed.variants.get(i).is_some_and(Option::is_some) {
            return false;
        }
        selected(w, i) == key
    })
}

fn draw(w: &mut World, f: FighterId) -> Option<(Name, Hooks)> {
    // Scripted characters stay on their original pawn. For native fighters,
    // map one uniform draw onto the roster with the current character omitted.
    // A package variant binds a native base but remains a custom character.
    #[cfg(feature = "custom-fighters")]
    if w.fixed.variants.get(usize::try_from(w.fighter(f).id).ok()?).is_some_and(Option::is_some) {
        return None;
    }
    let own = w.fighter(f).base_ch;
    let skip = w.fixed.respawn_cast.iter().position(|&(ch, _)| ch == own)?;
    let count = w.fixed.respawn_cast.len() - 1;
    let index = crate::modes::crowd::pick(w, count);
    Some(w.fixed.respawn_cast[index + usize::from(index >= skip)])
}

/// Called after spawn's old buff, grab and montage teardown, before the new life's reset.
pub(crate) fn reroll(w: &mut World, old: FighterId) -> FighterId {
    let Some((ch, hooks)) = draw(w, old) else { return old };
    spawning::destroy_all_spawned(w, old);
    let minions: Vec<_> =
        w.pawns.iter().flatten().copied().filter(|&m| w.fighter(m).life.minion_creator == Some(old)).collect();
    for m in minions {
        if w.pawns.as_ref().is_some_and(|ps| ps.contains(&m)) {
            pawns::destroy_minion(w, m);
        }
    }
    let prev = w.fighter(old);
    let id = prev.id;
    let slot = usize::try_from(id).expect("a player slot");
    let mut next = Fighter::new(id, ch, hooks, prev.rng.clone());
    next.controls.bot_controlled = prev.controls.bot_controlled;
    next.controls.prefs = prev.controls.prefs;
    next.clock = prev.clock.clone();
    next.team.team = prev.team.team;
    next.team.bot_controlled = prev.team.bot_controlled;
    next.platforms.platforms.clone_from(&prev.platforms.platforms);
    next.platforms.stage_platforms.clone_from(&prev.platforms.stage_platforms);
    let stats = prev.stats.clone();
    let killer = prev.attackers.most_recent_attacker;
    let retired = w.fighter_mut(old);
    retired.life.dead = Real::INFINITY;
    retired.vis.invisible = true;
    retired.vis.on_camera = false;
    next.events = std::mem::take(&mut retired.events);

    // Reuse only the same player's same character. This bounds rollback storage by the
    // number of players times the distinct cast, even with no ringout limit.
    let reuse = w.fighters.iter().find(|(_, p)| p.id == id && p.base_ch == ch).map(|(f, _)| f);
    let f = if let Some(f) = reuse {
        w.fighters.replace(f, next);
        f
    } else {
        w.fighters.insert(next)
    };
    w.players[slot] = f;
    if let Some(ps) = &mut w.pawns {
        ps[slot] = f;
    }
    // The remaining timer and blast passes were collected before the respawn.
    for p in w.scratch.ps.iter_mut().chain(&mut w.scratch.fs) {
        if *p == old {
            *p = f;
        }
    }
    fighter::set_up(w, f);
    let taunts = cast_slot(w, slot)
        .map(|cast| w.setup.players[cast].taunts.iter().filter_map(|s| w.names.get(s)).collect::<Vec<_>>());
    anim::set_taunt_slots(w, f, taunts.as_deref());
    let s = starts::with_spawn_offset(w, f, w.stage.respawns[slot]);
    new_pawn(w, f, s.x, s.y, s.facing);
    let tick = w.flow.tick;
    let fr = w.fighter_mut(f);
    fr.stats = stats;
    fr.attackers.most_recent_attacker = killer;
    fr.vis.invisible = false;
    fr.team.joined = tick;
    if fr.stats.ring_outs != 0 && super::super::physics::settings(w, f).grow_on_ko {
        crate::combat::buffs::set_size_scale(w, f, 1);
    }
    f
}
