//! The room's optional physics rules. Read the immutable match setup at the same points as
//! Lab Tools, without creating any editor state or changing the fighter's stored base values.
use super::World;
use crate::Real;
use crate::combat::hit::KnockResult;
use crate::fighter::FighterId;
use crate::setup::{MatchSetup, TeamStyle, player_team};
use mvs_mutators::Physics;

pub(super) fn bind(setup: &MatchSetup) -> Vec<Physics> {
    if setup.physics.is_default() {
        return Vec::new();
    }
    (0..setup.players.len())
        .map(|i| {
            let team = if setup.team_style == TeamStyle::FreeForAll { u8::MAX } else { player_team(setup, i) };
            setup.physics.resolved(team, u8::try_from(i).unwrap_or(u8::MAX))
        })
        .collect()
}

#[inline]
pub(crate) fn settings(w: &World, f: FighterId) -> Physics {
    owned(w, Some(f))
}

/// A persistent hit keeps the original character for callbacks, but its player's
/// rules and score travel to the current pawn on each random respawn.
pub(crate) fn current_owner(w: &World, id: FighterId) -> FighterId {
    if w.setup.physics.random_fighter && w.fighters.contains(id) {
        super::flow::player_attacker(w, Some(id)).unwrap_or(id)
    } else {
        id
    }
}

/// A projectile can outlive its owner. Unowned actors use the room defaults.
#[inline]
pub(crate) fn owned(w: &World, owner: Option<FighterId>) -> Physics {
    if w.fixed.room.is_empty() {
        return w.setup.physics;
    }
    let mut p = owner
        .and_then(|id| {
            let id = current_owner(w, id);
            let i = usize::try_from(w.fighters.get(id)?.id).ok()?;
            w.fixed.room.get(i).filter(|_| w.players.get(i) == Some(&id))
        })
        .copied()
        .unwrap_or(w.setup.physics);
    if p.random_gravity {
        p.gravity = super::flow::arena::gravity(w, p.gravity);
    }
    p
}

pub(crate) fn scale(value: Real, percent: u16) -> Real {
    if percent == 100 { value } else { value * (Real::from(percent) / 100.0) }
}

pub(crate) fn movement(w: &World, f: FighterId) -> Real {
    if w.sandbox.is_some() { crate::sandbox::settings(w, f).speed } else { scale(1.0, settings(w, f).speed) }
}

pub(crate) fn size(w: &World, f: FighterId, value: Real) -> Real {
    if w.sandbox.is_some() {
        crate::sandbox::physics::size(w, f, value)
    } else {
        let value = super::rewards::growth(w, f, value);
        let size = settings(w, f).size;
        if size == 100 { value } else { crate::math::max(0.1, crate::math::min(scale(value, size), 10.0)) }
    }
}

pub(crate) fn damage(w: &World, att: Option<FighterId>, vic: FighterId, value: Real) -> Real {
    if w.sandbox.is_some() {
        crate::sandbox::combat::damage(w, att, vic, value)
    } else if att.is_some() {
        scale(value, owned(w, att).damage)
    } else {
        value
    }
}

/// Return the multiplier for the new hit alone. The solver can still add a previous launch.
pub(crate) fn launch(w: &World, att: Option<FighterId>, vic: FighterId, k: &mut KnockResult) -> Real {
    if w.sandbox.is_some() {
        crate::sandbox::combat::launch(w, att, vic, k)
    } else {
        crate::combat::hit::room_stun(w, vic, k);
        scale(1.0, owned(w, att).knockback)
    }
}

/// Scale the sweep and acceleration together, leaving the actor's lifetime on the match clock.
pub(crate) fn projectile_dt(w: &World, owner: Option<FighterId>) -> Real {
    if w.sandbox.is_some() { crate::sandbox::shots::dt(w) } else { scale(1.0, owned(w, owner).projectile_speed) / 60.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::MatchPlayer;

    #[test]
    fn player_overrides_inherit_teammate_rules_and_ignore_teams_in_ffa() {
        let p = Physics { damage: 125, ..Default::default() };
        let p = p.with_scope(1, u8::MAX, Physics { gravity: 50, jump: 125, ..p });
        let mine = p.scoped(5, 0);
        let p = p.with_scope(5, 0, Physics { gravity: 75, ..mine });
        let mut setup = MatchSetup { players: vec![MatchPlayer::default(); 4], physics: p, ..Default::default() };
        let slots = bind(&setup);
        assert_eq!(slots.iter().map(|p| p.gravity).collect::<Vec<_>>(), [75, 100, 50, 100]);
        assert_eq!(slots[0].jump, 125);
        assert!(slots.iter().all(|p| p.damage == 125));
        setup.team_style = TeamStyle::FreeForAll;
        let slots = bind(&setup);
        assert_eq!(slots[0].gravity, 75);
        assert_eq!(slots[0].jump, 100);
        assert_eq!(slots[2].gravity, 100);
    }
}
