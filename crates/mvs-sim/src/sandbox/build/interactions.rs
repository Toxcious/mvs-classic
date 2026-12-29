//! Offline Lab objects have no owner and rearm when an actor leaves.
//! Contact history travels with the world and its snapshots.
use super::{Block, Kind};
use crate::actors::{ActorRef, ProjectileId, projectile};
use crate::combat::{BuffClass, buffs::spawn_buff, elem, hit};
use crate::fighter::{self, FighterId, common::lit};
use crate::sandbox::{self, effects, physics, shots};
use crate::world::{spawn_spot::k2_teleport_to, spawning};
use crate::{Real, World, math};
use indexmap::IndexMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
struct Sensor {
    piece: Block,
    exit: Option<Block>,
    key: i32,
}

// One immutable list per edit. Skip ordinary walls and moving ships. Both ends of
// a pair share a key so arriving cannot send the actor straight back.
fn sensors(layout: &[Block], ids: &[i32]) -> Arc<[Sensor]> {
    let mut list = Vec::new();
    let mut pieces = ids.iter().copied().zip(layout.iter().copied());
    while let Some((key, piece)) = pieces.next() {
        if piece.kind.paired() {
            if let Some((_, other)) = pieces.next() {
                list.push(Sensor { piece, exit: Some(other), key });
                list.push(Sensor { piece: other, exit: Some(piece), key });
            }
        } else if !matches!(piece.kind, Kind::Block | Kind::Ship) {
            list.push(Sensor { piece, exit: None, key });
        }
    }
    list.into()
}

#[derive(Clone, Debug, Default)]
pub(super) struct Contacts {
    pub(super) activated: IndexMap<i32, i32>,
    sensors: Option<Arc<[Sensor]>>,
    last: IndexMap<(ActorRef, i32), u8>,
    now: IndexMap<(ActorRef, i32), u8>,
}

impl Contacts {
    // Keys are stable spec IDs, so inserting or removing a different piece does not rearm a sensor.
    pub(super) fn edited(&mut self, removed: &[i32]) {
        self.sensors = None;
        self.activated.retain(|id, _| removed.binary_search(id).is_err());
        self.last.retain(|(_, id), _| removed.binary_search(id).is_err());
    }

    fn trigger(&mut self, a: ActorRef, s: &Sensor) -> bool {
        let key = (a, s.key);
        if self.now.contains_key(&key) {
            // A single sweep may cross both ends in reverse placement order.
            return s.exit.is_some() && !self.last.contains_key(&key);
        }
        let wait = self.last.get(&key).copied().unwrap_or(0);
        // Velma's SlowIntoStunGrenade applies one stack per quarter second.
        let next = match (s.piece.kind, wait) {
            (Kind::Ice, 0) => 14,
            (Kind::Ice, n) => n - 1,
            _ => 1,
        };
        self.now.insert(key, next);
        wait == 0
    }
}

// Swept expanded footprint. A fast projectile can cross a whole shield in one tick.
struct Path {
    from: [Real; 2],
    to: [Real; 2],
    half: [Real; 2],
}

impl Path {
    fn entry(&self, b: Block) -> Option<Real> {
        let mut first = 0.;
        let mut last = 1.;
        for (i, center, size) in [(0, b.x, b.w), (1, b.y, b.h)] {
            let r = size * 0.5 + self.half[i];
            let start = self.from[i] - center;
            let d = self.to[i] - self.from[i];
            if d == 0. {
                if start.abs() > r {
                    return None;
                }
                continue;
            }
            let a = (-r - start) / d;
            let z = (r - start) / d;
            first = math::max(first, math::min(a, z));
            last = math::min(last, math::max(a, z));
            if first > last {
                return None;
            }
        }
        Some(first)
    }
}

// Resolve momentum in the entry frame first. A tunnel adds an outward kick,
// while a portal only turns the incoming velocity through the relative angle.
fn transfer(
    w: &World,
    entry: Block,
    exit: Block,
    velocity: [Real; 2],
    half: [Real; 2],
    kick: Real,
) -> ([Real; 2], [Real; 2]) {
    let mut local = entry.local_vector(velocity);
    let mut at = [exit.x, exit.y];
    if exit.kind == Kind::Tunnel {
        local[1] = math::max(kick, local[1].abs());
        let normal = exit.rotate_vector([0., 1.]);
        for i in 0..2 {
            at[i] += half[i] * normal[i];
        }
    }
    let speed = exit.rotate_vector(local);
    if exit.kind == Kind::Portal && exit.turns & 1 != 0 {
        // A flat portal can sit flush on a floor. Place the whole capsule
        // above that floor even when momentum points back into the floor.
        let below = |top: Real| top <= exit.y && top > exit.y - 2. * half[1];
        let down = speed[1] < 0.
            && !super::floor_y(w, exit.x, exit.y).is_some_and(below)
            && !crate::world::stage::runtime_floor_boxes(w).any(|s| {
                let g = s.ground();
                s.state.enabled && (g.left..=g.right).contains(&f64::from(exit.x)) && below(math::narrow(g.top))
            });
        at[1] += if down { -half[1] } else { half[1] };
    }
    (at, speed)
}

fn fighter_step<'a>(
    w: &mut World,
    f: FighterId,
    list: &'a [Sensor],
    contacts: &mut Contacts,
    crossed: &mut Vec<(Real, &'a Sensor)>,
) {
    let Some(fi) = w.fighters.get(f) else { return };
    let settings = sandbox::settings(w, f);
    if fi.life.dead != 0.
        || settings.frozen
        || settings.hold
        || fi.shapes.carried.is_some()
        || fi.moves.pull.is_some()
        || fi.buffs.grappled
    {
        return;
    }
    let body = &fi.body;
    let half = fighter::capsule_half(w, f);
    let y = fighter::actor_y(w, f);
    let path = Path {
        from: [body.prev_x, y + (body.prev_y - body.y)],
        to: [body.x, y],
        half: [fighter::cap_radius(w, f), half],
    };
    crossed.clear();
    for s in list {
        let b = s.piece;
        if matches!(b.kind, Kind::Accelerator | Kind::ShieldWall | Kind::ShieldPlatform) {
            continue;
        }
        if let Some(t) = path.entry(b) {
            crossed.push((t, s));
        }
    }
    // A portal ends the incoming path. Check clearance in travel order and carry the
    // velocity from any spring crossed before the entrance, even in the same step.
    crossed.sort_by(|a, b| a.0.total_cmp(&b.0));
    for &(_, s) in crossed.iter() {
        let b = s.piece;
        let body = &w.fighter(f).body;
        let velocity = [body.vx, body.vy];
        let [along, outward] = b.local_vector(velocity);
        if b.kind == Kind::BouncePad
            && (outward > 0. || b.local_vector([path.from[0] - b.x, path.from[1] - b.y])[1] < 0.)
        {
            continue;
        }
        if !contacts.trigger(ActorRef::Fighter(f), s) {
            continue;
        }
        if let Some(exit) = s.exit {
            let (at, speed) = transfer(w, b, exit, velocity, path.half, 1800.);
            if physics::redirect(w, f, Some(at), Some(speed)).is_ok() {
                break;
            }
            continue;
        }
        if fighter::invulnerable(w, f) {
            continue;
        }
        match b.kind {
            Kind::BouncePad => {
                let speed = if fighter::in_hitstun(w, f) { 4200. } else { 3500. };
                if physics::redirect(w, f, None, Some(b.rotate_vector([along, speed]))).is_ok() {
                    contacts.activated.insert(s.key, w.flow.tick);
                    fighter::moves::cancel_jump(w, f);
                    let ff = &mut w.fighter_mut(f).fast_fall;
                    ff.block_ff_time = Some(math::max(0.3, ff.block_ff_time.unwrap_or(0.)));
                    ff.ff_triggered = false;
                }
            }
            Kind::Trap => {
                contacts.activated.insert(s.key, w.flow.tick);
                hit::apply_direct_damage(w, f, 5., None);
                if !effects::active(w, f, "stun") {
                    spawn_buff(w, f, lit(w, effects::STUN), 1., Some(1), None, false, None);
                }
            }
            Kind::Jack => {
                let side = b.local_vector([path.to[0] - b.x, path.to[1] - b.y])[0];
                let dx = if side < 0. { -900. } else { 900. };
                if physics::launch(w, f, None, Some(b.rotate_vector([dx, 2600.]))).is_ok() {
                    contacts.activated.insert(s.key, w.flow.tick);
                    hit::apply_direct_damage(w, f, 6., None);
                }
            }
            Kind::Ice => {
                spawn_buff(w, f, lit(w, "Buff_Ice_C"), 0., Some(1), None, false, None);
            }
            Kind::Electric => {
                spawn_buff(w, f, lit(w, "Buff_Damage_Electric_C"), 3., Some(1), None, false, None);
            }
            _ => {}
        }
    }
}

fn projectile_step(w: &mut World, id: ProjectileId, list: &[Sensor], contacts: &mut Contacts) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    if p.dead
        || p.attached
        || p.no_collision
        || shots::frozen(w, id)
        || !projectile::movement_active(p)
        || !p.owner.or(p.lookup_fighter).is_some_and(|f| w.fighters.contains(f))
    {
        return;
    }
    let a = ActorRef::Projectile(id);
    let x = projectile::hurt_x(p);
    let y = projectile::hurt_y(p);
    let path = Path { from: [x + (p.prev_x - p.x), y + (p.prev_y - p.y)], to: [x, y], half: [p.hurt_radius; 2] };
    let mut first = None;
    let mut accelerator = None;
    for s in list {
        let b = s.piece;
        if !matches!(b.kind, Kind::Portal | Kind::Tunnel | Kind::Accelerator | Kind::ShieldWall | Kind::ShieldPlatform)
        {
            continue;
        }
        let Some(t) = path.entry(b) else { continue };
        if !contacts.trigger(a, s) {
            continue;
        }
        if b.kind == Kind::Accelerator {
            if !p.sped_up && accelerator.is_none_or(|time| t < time) {
                accelerator = Some(t);
            }
        } else if first.is_none_or(|(time, _)| t < time) {
            first = Some((t, s));
        }
    }
    if let Some(t) = accelerator
        && first.is_none_or(|(time, _)| t < time)
    {
        // Morty's own buff doubles velocity and max speed, expires on hit
        // and drives the projectile visual. Never compound it in portal loops.
        elem::slow_projectile(w, a, BuffClass::BuffSpeedUpProjectile);
    }
    let Some((_, s)) = first else { return };
    if let Some(exit) = s.exit {
        // Read velocity after a possible accelerator crossed on the same tick.
        let Some(p) = w.actors.projectiles.get(id) else { return };
        let ([x, y], speed) = transfer(w, s.piece, exit, [p.vx, p.vy], path.half, 1600.);
        if k2_teleport_to(w, a, x, y)
            && let Some(p) = w.actors.projectiles.get_mut(id)
        {
            [p.vx, p.vy] = speed;
            projectile::aim_down_tick(w, id);
        }
    } else if let Some(p) = w.actors.projectiles.get_mut(id) {
        shots::disarm(p);
        spawning::destroy_projectile(w, id, false);
    }
}

pub(super) fn step(w: &mut World) {
    let Some(s) = &mut w.sandbox else { return };
    let state = &mut s.build;
    let list = state.contacts.sensors.get_or_insert_with(|| sensors(&state.blocks, &state.ids));
    if list.is_empty() {
        return;
    }
    let list = list.clone();
    let mut contacts = std::mem::take(&mut state.contacts);
    let mut crossed = Vec::new();
    for f in sandbox::fighters(w) {
        fighter_step(w, f, &list, &mut contacts, &mut crossed);
    }
    // A projectile's end hooks can spawn children. Only visit this tick's actors.
    let ids: Vec<_> = w.actors.projectiles.iter().map(|(id, _)| id).collect();
    for id in ids {
        projectile_step(w, id, &list, &mut contacts);
    }
    contacts.last.clear();
    std::mem::swap(&mut contacts.last, &mut contacts.now);
    w.sandbox.as_mut().expect("active Lab").build.contacts = contacts;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::{Command, Spawn, SpawnKind};
    use crate::setup::{MatchPlayer, MatchSetup};

    fn piece(kind: Kind, x: Real) -> Block {
        let [w, h] = kind.size();
        Block { turns: 0, kind, x, y: 700., w, h }
    }

    #[test]
    fn fast_crossing_hits_the_correct_pair_and_misses_a_parallel_path() {
        let layout = [-900., -300., 300., 900.].map(|x| piece(Kind::Portal, x));
        let list = sensors(&layout, &[10, 11, 12, 13]);
        assert_eq!(list[2].exit, Some(layout[3]));
        assert_eq!(list[3].exit, Some(layout[2]));
        assert_ne!(list[0].key, list[2].key);
        let mut path = Path { from: [100., 700.], to: [600., 700.], half: [20.; 2] };
        assert!(path.entry(layout[2]).is_some());
        assert!(path.entry(layout[3]).is_none());
        path.from[1] = 900.;
        path.to[1] = 900.;
        assert!(path.entry(layout[2]).is_none());
    }

    #[test]
    fn build_objects_work_without_their_fighter_and_rearm_on_exit() {
        let path = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&path) else {
            eprintln!("no store at {}: skipped", path.display());
            return;
        };
        let index: Arc<mvs_data::Index> = mvs_data::shared(&store, mvs_data::path::INDEX).unwrap();
        let all: Vec<_> = index.characters.iter().map(String::as_str).collect();
        let data = mvs_data::GameData::load(&store, &all, "trainingroomsmall").unwrap();
        let p = MatchPlayer { character: Some("shaggy".into()), ..Default::default() };
        let setup = MatchSetup { players: vec![p.clone(), p], ..Default::default() };
        let mut base = World::new(data.into(), 7, &setup).unwrap();
        sandbox::enable(&mut base);
        let f = base.players[0];
        base.fighter_mut(f).invuln.invuln_count = 0;
        let y = base.stage.blast.top - 350.;
        let x = (base.stage.blast.left + base.stage.blast.right) * 0.5;
        let object = |kind, dx| Block { y, ..piece(kind, x + dx) };
        let place = |w: &mut World, kind: Kind| {
            let mut pieces = vec![object(kind, 0.)];
            if kind.paired() {
                pieces.push(object(kind, 650.));
            }
            sandbox::apply(w, &Command::Build(pieces)).unwrap();
        };
        let at = |w: &mut World, dx| physics::launch(w, f, Some([x + dx, y]), Some([250., 0.])).unwrap();
        for kind in [Kind::Portal, Kind::Tunnel, Kind::BouncePad, Kind::Jack, Kind::Trap, Kind::Ice, Kind::Electric] {
            let mut w = sandbox::fork(&base);
            place(&mut w, kind);
            at(&mut w, 0.);
            step(&mut w);
            match kind {
                Kind::Portal | Kind::Tunnel => {
                    let body = &w.fighter(f).body;
                    assert_eq!((body.x, body.vx), (x + 650., 250.));
                    assert_eq!(body.vy > 0., kind == Kind::Tunnel);
                    step(&mut w);
                    assert_eq!(w.fighter(f).body.x, x + 650., "no immediate return");
                    let mut layout = super::super::blocks(&w).to_vec();
                    layout.insert(0, object(Kind::Block, -1000.));
                    sandbox::apply(&mut w, &Command::Build(layout)).unwrap();
                    step(&mut w);
                    assert_eq!(w.fighter(f).body.x, x + 650., "changing indices keeps the exit occupied");
                    at(&mut w, -600.);
                    step(&mut w);
                    at(&mut w, 650.);
                    step(&mut w);
                    assert_eq!(w.fighter(f).body.x, x);
                }
                Kind::Trap => {
                    assert!(effects::active(&w, f, "stun"));
                    let triggered = super::super::triggered_at(&w, 0).unwrap();
                    let layout = vec![object(Kind::Block, -1000.), object(Kind::Trap, 0.)];
                    sandbox::apply(&mut w, &Command::Build(layout)).unwrap();
                    assert_eq!(super::super::triggered_at(&w, 1), Some(triggered));
                    step(&mut w);
                    assert_eq!(w.fighter(f).stats.damage, 5.);
                    at(&mut w, -600.);
                    step(&mut w);
                    at(&mut w, 0.);
                    step(&mut w);
                    assert_eq!(w.fighter(f).stats.damage, 10.);
                }
                Kind::BouncePad | Kind::Jack => assert!(w.fighter(f).body.vy > 0.),
                Kind::Electric => assert!(effects::active(&w, f, "shocked")),
                Kind::Ice => assert!(effects::active(&w, f, "ice")),
                _ => unreachable!(),
            }
        }
        for (kind, speed) in [(Kind::BouncePad, 3500.), (Kind::Jack, 2600.), (Kind::Tunnel, 1800.)] {
            let mut w = sandbox::fork(&base);
            let mut layout = vec![object(kind, 0.).turned()];
            if kind.paired() {
                layout.push(object(kind, 650.).turned());
            }
            sandbox::apply(&mut w, &Command::Build(layout)).unwrap();
            physics::launch(&mut w, f, Some([x, y]), Some([0.; 2])).unwrap();
            step(&mut w);
            assert_eq!(w.fighter(f).body.vx, speed, "{kind:?} launches right");
        }
        // A fast sweep hits the spring before the portal and never reaches the trap.
        // Placement order is the reverse, and the second hit exceeds the manual throw limit.
        for vx in [60_000., 125_000.] {
            let mut w = sandbox::fork(&base);
            let layout = vec![
                object(Kind::Trap, 250.),
                object(Kind::Portal, 0.),
                object(Kind::Portal, 650.),
                object(Kind::BouncePad, -400.),
            ];
            sandbox::apply(&mut w, &Command::Build(layout)).unwrap();
            at(&mut w, 250.);
            let body = &mut w.fighter_mut(f).body;
            body.prev_x = x - 750.;
            body.vx = vx;
            step(&mut w);
            assert_eq!(w.fighter(f).stats.damage, 0.);
            assert_eq!(w.fighter(f).body.x, x + 650.);
            assert_eq!(w.fighter(f).body.vx, vx);
            assert_eq!(w.fighter(f).body.vy, 3500.);
        }

        let mut floor = sandbox::fork(&base);
        let entry = object(Kind::Portal, 0.);
        let mut exit = object(Kind::Portal, 650.).turned();
        let top = math::narrow(floor.stage.ground.top);
        exit.y = top + exit.h * 0.5;
        sandbox::apply(&mut floor, &Command::Build(vec![entry, exit])).unwrap();
        at(&mut floor, 0.);
        step(&mut floor);
        assert!(fighter::actor_y(&floor, f) - fighter::capsule_half(&floor, f) >= top);
        assert_eq!(floor.fighter(f).body.vy, -250.);
        step(&mut floor);
        assert_eq!(floor.fighter(f).body.x, exit.x, "no immediate return from the floor");

        let mut w = base;
        place(&mut w, Kind::Accelerator);
        let request =
            Spawn { kind: SpawnKind::Projectile("Sandwich".into()), position: Some([x, y]), ..Spawn::default() };
        shots::spawn(&mut w, f, &request).unwrap();
        let id = w.actors.projectiles.nth(0).unwrap();
        let vx = w.actors.projectiles.get(id).unwrap().vx;
        assert!(vx.abs() > 0.);
        step(&mut w);
        assert_eq!(w.actors.projectiles.get(id).unwrap().vx, vx * 2.);
        let mut turned = sandbox::fork(&w);
        let pair = vec![object(Kind::Portal, 0.).turned(), object(Kind::Portal, 650.)];
        sandbox::apply(&mut turned, &Command::Build(pair)).unwrap();
        step(&mut turned);
        let shot = turned.actors.projectiles.get(id).unwrap();
        assert_eq!((shot.vx, shot.vy), (0., vx * 2.));
        assert_eq!((shot.prev_x, shot.prev_y), (shot.x, shot.y));

        place(&mut w, Kind::Portal);
        step(&mut w);
        assert_eq!(w.actors.projectiles.get(id).unwrap().x, x + 650.);
        let second = object(Kind::Accelerator, 650.);
        sandbox::apply(&mut w, &Command::Build(vec![second])).unwrap();
        step(&mut w);
        assert_eq!(w.actors.projectiles.get(id).unwrap().vx, vx * 2., "no compound speed");
        sandbox::apply(&mut w, &Command::Build(vec![object(Kind::ShieldWall, 650.)])).unwrap();
        step(&mut w);
        assert!(w.actors.projectiles.get(id).is_none_or(|p| p.dead));
    }
}
