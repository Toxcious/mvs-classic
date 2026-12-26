//! A shot can acquire one target after the first movement tick. The shared
//! ProjectileMovement component then steers per substep and owns reflection.
use crate::{
    Real, World,
    actors::{
        ActorRef, Projectile, ProjectileId,
        projectile::{class_def, class_p},
    },
    combat::elem::{clear_homing, set_homing},
    events::{Event, SoundKey},
    fighter::{FighterId, actor_y, common::peers, facing, match_side::post_vo},
    math::ue::size2d,
    name,
    registry::props::{flag, name_of, num, obj},
};

fn nearest<T>(mut range: Real, front: Option<Real>, offsets: impl Iterator<Item = (T, Real, Real)>) -> Option<T> {
    let mut best = None;
    for (id, dx, dy) in offsets {
        if front.is_some_and(|face| dx * face < 0.) {
            continue;
        }
        let d = size2d([dx, dy]);
        if d < range {
            range = d;
            best = Some(id);
        }
    }
    best
}

pub(super) fn search(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else {
        return;
    };
    if p.age != 1 {
        return;
    }
    let Some(movement) = class_def(w, p).and_then(|d| obj(&d.components, "ProjectileMovement")) else {
        return;
    };
    if !flag(movement, "bIsHomingProjectile") {
        return;
    }
    let props = class_p(w, p);
    let Some(o) = p.owner else {
        return;
    };
    let (Some(range), Some(mag)) = (num(props, "LocalMinDistance"), num(movement, "HomingAccelerationMagnitude"))
    else {
        return;
    };
    let limit = num(movement, "MaxSpeed");
    let (fx, fy, team) = (w.fighter(o).body.x, actor_y(w, o), w.fighter(o).team.team);
    let front = flag(props, "TargetFrontOnly").then(|| facing(w, o));
    let target = nearest(
        range,
        front,
        peers(w).iter().filter_map(|&f| {
            let b = w.fighter(f);
            (b.team.team != team && b.life.dead <= 0.).then(|| (f, b.body.x - fx, actor_y(w, f) - fy))
        }),
    );
    if let Some(f) = target {
        set_homing(w, ActorRef::Projectile(id), ActorRef::Fighter(f), mag);
    }
    if let Some(speed) = limit {
        w.actors.projectiles.get_mut(id).expect("live shot").max_speed = speed;
    }
}

fn key(p: &Projectile) -> SoundKey {
    SoundKey { tag: name!("proj"), n: p.seq }
}

pub(super) fn begin(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else {
        return;
    };
    let props = class_p(w, p);
    if let Some(ev) = name_of(w, props, "HomingLoop").or_else(|| name_of(w, props, "FlightLoop")) {
        w.events.push(Event::SoundStart { fighter: p.owner_id, ev, key: key(p) });
        let p = w.actors.projectiles.get_mut(id).expect("live shot");
        p.loop_tick = p.age;
    }
}

pub(super) fn stop(w: &mut World, id: ProjectileId, hit: bool) {
    let Some(p) = w.actors.projectiles.get(id) else {
        return;
    };
    // A hit and EndPlay may both run the same tick.
    if p.loop_tick < 0 {
        return;
    }
    let props = class_p(w, p);
    // A flight loop belongs to the actor through its final movement.
    // Only the homing loop can end on contact, ahead of EndPlay.
    if hit && props.contains_key("FlightLoop") {
        return;
    }
    let ev = name_of(w, props, if hit { "HomingStop" } else { "FlightStop" });
    w.events.push(Event::SoundStop { fighter: p.owner_id, key: key(p), fade: None, ev, curve: None, cut: false });
    w.actors.projectiles.get_mut(id).expect("live shot").loop_tick = -1;
}

pub(super) fn enemy(w: &mut World, id: ProjectileId, vic: FighterId) {
    if let Some(p) = w.actors.projectiles.get(id)
        && let Some(o) = p.owner
    {
        let settings = class_p(w, p);
        if let Some(alias) = name_of(w, settings, "HitVoice")
            && let Some(chance) = num(settings, "HitVoiceChance")
        {
            post_vo(w, o, alias, Some(vic), chance);
        } else if flag(settings, "HomingCallsAbility") {
            post_vo(w, o, name!("ability_generic"), Some(vic), 0.1);
        }
    }
    stop(w, id, true);
}

pub(super) fn ally(w: &mut World, id: ProjectileId, _vic: FighterId) {
    if w.actors.projectiles.get(id).is_some_and(|p| class_p(w, p).contains_key("LocalMinDistance")) {
        clear_homing(w, ActorRef::Projectile(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_uses_owner_facing_peer_order_and_strict_range() {
        let peers = [(1, -1., 0.), (2, 3., 4.), (3, 5., 0.)];
        assert_eq!(nearest(6., Some(1.), peers.into_iter()), Some(2));
        assert_eq!(nearest(5., Some(1.), peers.into_iter()), None);
        assert_eq!(nearest(6., Some(-1.), peers.into_iter()), Some(1));
        assert_eq!(nearest(6., None, peers.into_iter()), Some(1));
    }
}
