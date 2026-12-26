//! Track component entry, including simultaneous entry of two capsules. The
//! shot reads the actor's current position after its move and at BeginPlay.
use super::{decisions, state_mut};
use crate::{
    Real, World,
    actors::{
        ActorRef, ProjectileId,
        actor_montage::montage_play,
        projectile::{ProjectileExt, hit_collision, hit_xy},
    },
    math::{max, min},
    package::full::entities,
};

pub(super) fn overlaps([x, y]: [Real; 2], sphere: Real, [cx, cy]: [Real; 2], [radius, height]: [Real; 2]) -> bool {
    let segment = max(height - radius, 0.);
    let closest = max(cy - segment, min(y, cy + segment));
    let (dx, dy, sum) = (x - cx, y - closest, sphere + radius);
    dx * dx + dy * dy <= sum * sum
}

pub(crate) fn moved(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &p.ext else { return };
    let Some(r) = &s.relay else { return };
    let Some(c) = decisions::relay(w, ActorRef::Projectile(id)).and_then(|cfg| cfg.contact.as_ref()) else { return };
    let Some(owner) = p.owner else { return };
    let team = w.fighter(owner).team.team;
    let (x, y) = hit_xy(w, p);
    let mut over = Vec::new();
    let mut entered = Vec::new();
    if hit_collision(p) {
        for (actor, wa) in w.actors.actors.iter() {
            if wa.dead {
                continue;
            }
            let Some(b) = entities::body(w, actor) else { continue };
            let Some(shapes) = c.bodies.get(&b.entity.role) else { continue };
            if w.char_data(b.entity.creator).key != w.char_data(s.entity.creator).key {
                continue;
            }
            for (i, &shape) in shapes.iter().enumerate() {
                if !overlaps([x, y], p.hit_radius, [b.x, b.y], shape) {
                    continue;
                }
                let key = [wa.seq, i32::try_from(i).expect("one or two capsules")];
                over.push(key);
                if !r.over.contains(&key) && w.fighter(wa.owner).team.team == team {
                    entered.push(ActorRef::Actor(actor));
                }
            }
        }
    }
    let [damage, base, scaling] = c.damage;
    let montage = c.montage.as_ref().and_then(|key| w.names.get(key));
    let Some(p) = w.actors.projectiles.get_mut(id) else { return };
    let Some(r) = state_mut(p) else { return };
    update_contacts(&mut r.over, &over);
    for body in entered {
        let Some(p) = w.actors.projectiles.get_mut(id).filter(|p| !p.dead) else { return };
        let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
        let Some(r) = s.relay.as_mut() else { return };
        let h = r.charged.get_or_insert_with(|| p.hit.clone());
        h.damage = Some(damage);
        h.base_knock_back = Some(base);
        h.knock_back_scaling = Some(scaling);
        if let Some(key) = montage {
            montage_play(w, body, key, 1., 0., true);
        }
    }
}

/// Stay in entry order even if the second capsule was touched first.
/// Only new contacts follow this move's actor and component order.
fn update_contacts(previous: &mut Vec<[i32; 2]>, current: &[[i32; 2]]) {
    previous.retain(|key| current.contains(key));
    for &key in current {
        if !previous.contains(&key) {
            previous.push(key);
        }
    }
}

#[test]
fn existing_contact_precedes_an_earlier_capsule_entering_later() {
    let (a, b, other) = ([22, 0], [22, 1], [23, 0]);
    let mut over = Vec::new();
    update_contacts(&mut over, &[b]);
    update_contacts(&mut over, &[a, b]);
    assert_eq!(over, [b, a]);
    update_contacts(&mut over, &[a, b, other]);
    assert_eq!(over, [b, a, other]);
    update_contacts(&mut over, &[a, other]);
    update_contacts(&mut over, &[a, b, other]);
    assert_eq!(over, [a, other, b]);
    update_contacts(&mut over, &[]);
    assert!(over.is_empty());
}
