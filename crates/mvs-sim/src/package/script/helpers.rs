//! Owner-local helper slots. A reservation takes effect before control on
//! the next tick. Only generation-checked references cross that boundary.
use super::{Binding, Instance, Refusal, instance, state};
use crate::{
    State, World,
    actors::ProjectileId,
    consts::DELTA_SECONDS,
    fighter::{self, FighterId},
    package::{LIVE_ACTORS, actors},
    world::{pawns, stage},
};
use mvs_script::Helper;
use serde::Deserialize;

mod terrain;
pub(crate) use terrain::hold_rider;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::package) enum Template {
    Actor { actor: Box<actors::Spawn> },
    Platform { offset: [i16; 2], half_width: u16, frames: u16 },
    Solid { offset: [i16; 2], half_width: u16, half_height: u16, frames: u16 },
}

#[derive(Clone, Debug)]
pub(super) enum Definition {
    Actor(String),
    Platform { offset: [i16; 2], half_width: u16, half_height: Option<u16>, frames: u16 },
}

pub(in crate::package) fn install(
    d: &mut mvs_data::CharData,
    b: &mut Binding,
    templates: Vec<Template>,
) -> Result<(), String> {
    if templates.len() > LIVE_ACTORS {
        return Err("at most 32 helper templates".into());
    }
    for (i, t) in templates.into_iter().enumerate() {
        b.templates.push(match t {
            Template::Actor { actor } => {
                let key = format!("@actor.hit.@{}.helper.{i}", d.key);
                actor.helper(d, &key).map_err(|why| format!("helpers[{i}].actor.{why}"))?;
                Definition::Actor(key)
            }
            Template::Platform { offset, half_width, frames } => {
                if half_width == 0 || frames == 0 {
                    return Err(format!("helpers[{i}] needs positive half_width and frames"));
                }
                Definition::Platform { offset, half_width, half_height: None, frames }
            }
            Template::Solid { offset, half_width, half_height, frames } => {
                if half_width == 0 || half_height == 0 || frames == 0 {
                    return Err(format!("helpers[{i}] needs positive half_width, half_height and frames"));
                }
                Definition::Platform { offset, half_width, half_height: Some(half_height), frames }
            }
        });
    }
    Ok(())
}

#[derive(Debug, State, Default, Copy)]
pub(super) struct Slot {
    origin: Option<(i32, i32)>,
    // Only pending casts depend on another slot. A launched shot has its own life.
    proxy: Option<(i32, i32)>,
    // The last retirement survives the next reservation so the controller
    // can still identify it after the slot has been reused.
    release: i32,
    new_owner: Option<i32>,
    generation: i32,
    template: i32,
    age: i32,
    actor: Option<ProjectileId>,
    platform: Option<i32>,
    velocity: [f32; 2],
    active: bool,
}

fn slots(w: &World, f: FighterId) -> &[Slot] {
    instance(w, f).map_or(&[], |s| &s.helpers)
}

/// A stored source must still be the same actor under the same controller.
pub(super) fn live(w: &World, f: FighterId, slot: i32, generation: i32) -> bool {
    let Ok(index) = usize::try_from(slot) else {
        return false;
    };
    let Some(h) = slots(w, f).get(index) else { return false };
    if h.template == 0 || h.generation != generation {
        return false;
    }
    if let Some(id) = h.actor {
        return w.actors.projectiles.get(id).is_some_and(|p| !p.dead && p.owner == Some(f));
    }
    h.platform.is_some_and(|spec| stage::runtime_solid_at(w, spec).is_some())
}

// Resolve at both acceptance and service. A reflected drone can still exist
// at the original position, but no longer grants its creator a casting point.
fn proxy_pose(w: &World, f: FighterId, (slot, generation): (i32, i32)) -> Option<[f32; 3]> {
    let source = slots(w, f).get(usize::try_from(slot).ok()?)?;
    let p = w.actors.projectiles.get(source.actor?)?;
    (source.generation == generation && !p.dead && p.owner == Some(f)).then_some([p.x, p.y, p.facing])
}

pub(super) fn views(w: &World, s: &Instance) -> Vec<Helper> {
    s.helpers
        .iter()
        .map(|h| {
            let projectile = h.actor.and_then(|id| w.actors.projectiles.get(id));
            let (x, y) = projectile
                .map(|p| (p.x, p.y))
                .or_else(|| h.platform.and_then(|spec| stage::runtime_solid_at(w, spec)))
                .unwrap_or_default();
            let (action, cast) = h.origin.unwrap_or((-1, -1));
            Helper {
                phase: if h.template == 0 {
                    0
                } else if h.actor.is_none() && h.platform.is_none() {
                    1
                } else {
                    2
                },
                release: h.release,
                new_owner: h.new_owner.unwrap_or(-1),
                sequence: projectile.map_or(-1, |p| p.seq),
                action,
                cast,
                origin: None,
                proxy: None,
                generation: h.generation,
                template: h.template,
                age: h.age,
                x: crate::math::to_int32(x),
                y: crate::math::to_int32(y),
                order: None,
            }
        })
        .collect()
}

// Ordinary moves cannot take a reserved slot between request and service.
pub(in crate::package) fn reserved(w: &World, f: FighterId) -> usize {
    slots(w, f).iter().filter(|h| h.template != 0 && h.actor.is_none()).count()
}

pub(in crate::package) fn armed(w: &World, owner: Option<FighterId>, id: ProjectileId) -> bool {
    owner.and_then(|f| slots(w, f).iter().find(|h| h.actor == Some(id))).is_none_or(|h| h.active)
}

pub(super) fn validate(w: &World, f: FighterId, views: &[Helper]) -> Result<(), Refusal> {
    if views.is_empty() {
        return Ok(());
    }
    let s = instance(w, f).expect("script");
    let mut add = 0;
    let mut platforms = 0;
    for (i, h) in views.iter().enumerate() {
        let Some(order) = h.order else { continue };
        let slot = i32::try_from(i).expect("bounded slots");
        if order.generation != s.helpers[i].generation || (order.op <= 0 && !live(w, f, slot, order.generation)) {
            return Err(Refusal::Busy("stale helper handle"));
        }
        if (order.op > 0) != (h.template == 0) {
            return Err(Refusal::Busy("helper slot unavailable"));
        }
        if let Some(source) = h.proxy {
            if order.op <= 0 || proxy_pose(w, f, source).is_none() {
                return Err(Refusal::Busy("stale helper source"));
            }
            let source = usize::try_from(source.0).expect("live source");
            if views.get(source).and_then(|v| v.order).is_some_and(|o| o.op == -1) {
                return Err(Refusal::Busy("helper source dismissed"));
            }
        }
        if order.op > 0 {
            add += 1;
            match s.binding.templates.get(order.op.unsigned_abs() as usize - 1) {
                None => return Err(Refusal::Busy("unknown helper template")),
                Some(Definition::Platform { .. }) if h.proxy.is_some() => {
                    return Err(Refusal::Busy("remote cast needs an actor template"));
                }
                Some(Definition::Platform { .. }) => platforms += 1,
                _ => {}
            }
        }
    }
    if add > 0
        && add + reserved(w, f) + w.actors.projectiles.iter().filter(|(_, a)| a.owner == Some(f) && !a.dead).count()
            > LIVE_ACTORS
    {
        return Err(Refusal::Busy("helper limit"));
    }
    // Four owners colliding with 32 actor helpers each exceeded a full rollback frame.
    // Count reservations too. Solid-only templates have their own stage budget.
    if add > platforms {
        // The first reflection disconnects a controller, not the shot.
        // Count actual helper origins until death, even after slot reuse.
        let shots = w
            .actors
            .projectiles
            .iter()
            .filter(|(_, p)| {
                !p.dead && matches!(&p.ext, crate::actors::ProjectileExt::Authored(src) if src.generation >= 0)
            })
            .count();
        let pending = w
            .players
            .iter()
            .filter_map(|&id| instance(w, id))
            .map(|owner| {
                owner
                    .helpers
                    .iter()
                    .filter(|h| {
                        h.template > 0
                            && h.actor.is_none()
                            && matches!(
                                owner.binding.templates[h.template.unsigned_abs() as usize - 1],
                                Definition::Actor(_)
                            )
                    })
                    .count()
            })
            .sum::<usize>();
        if shots + pending + (add - platforms) > 64 {
            return Err(Refusal::Busy("match limit of 64 attacking helpers"));
        }
    }
    if platforms > 0 {
        for &id in &w.players {
            if let Some(other) = instance(w, id) {
                for h in &other.helpers {
                    if h.template != 0
                        && h.platform.is_none()
                        && matches!(
                            other.binding.templates[h.template.unsigned_abs() as usize - 1],
                            Definition::Platform { .. }
                        )
                    {
                        platforms += 1;
                    }
                }
            }
        }
        if platforms + terrain::count(w) > 32 {
            return Err(Refusal::Busy("stage platform limit"));
        }
    }
    Ok(())
}

// Values exposed by helper(slot, 6).
#[repr(i32)]
#[derive(Clone, Copy)]
enum Release {
    Dismissed = 1,
    Expired,
    Removed,
    Transferred,
    Stock,
    SpawnFailed,
    Disabled,
}

fn retire(w: &mut World, f: FighterId, i: usize, why: Release) {
    let old = slots(w, f)[i];
    let new_owner = old
        .actor
        .and_then(|id| w.actors.projectiles.get(id))
        .and_then(|p| p.owner)
        .filter(|&owner| owner != f)
        .map(|owner| w.fighter(owner).id);
    // Negative generation is reserved for ordinary projectile sources.
    state(w, f).helpers[i] = Slot {
        generation: old.generation.checked_add(1).unwrap_or(0),
        release: if new_owner.is_some() { Release::Transferred } else { why } as i32,
        new_owner,
        ..Slot::default()
    };
    super::marks::release(w, f, i32::try_from(i).expect("bounded slots"), old.generation);
    if let Some(id) = old.actor
        && w.actors.projectiles.get(id).is_some_and(|p| !p.dead && p.owner == Some(f))
    {
        crate::world::spawning::destroy_projectile(w, id, false);
    }
    if let Some(spec) = old.platform {
        stage::remove_runtime_solid(w, spec);
    }
}

fn clear_with(w: &mut World, f: FighterId, why: Release) {
    for i in 0..slots(w, f).len() {
        if slots(w, f)[i].template != 0 {
            retire(w, f, i, why)
        }
    }
}

pub(in crate::package) fn clear(w: &mut World, f: FighterId) {
    clear_with(w, f, Release::Stock);
}

pub(super) fn disable(w: &mut World, f: FighterId) {
    clear_with(w, f, Release::Disabled);
}

/// Link the reservation before any synchronous spawn callbacks.
pub(in crate::package) fn attach(w: &mut World, f: FighterId, i: usize, id: ProjectileId) {
    let h = &mut state(w, f).helpers[i];
    h.proxy = None;
    h.actor = Some(id);
}

/// Release on the first handoff. A second reflection in the same tick
/// cannot restore the original handle, even if it restores the owner.
pub(crate) fn transferred(w: &mut World, f: FighterId, id: ProjectileId) {
    if let Some(i) = slots(w, f).iter().position(|h| h.actor == Some(id)) {
        retire(w, f, i, Release::Transferred);
    }
}

pub(in crate::package) fn ended(w: &mut World, id: ProjectileId, expired: bool) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let Some(f) = p.owner else { return };
    let crate::actors::ProjectileExt::Authored(src) = &p.ext else { return };
    if src.generation >= 0
        && let Some(i) = slots(w, f).iter().position(|h| h.actor == Some(id))
    {
        retire(w, f, i, if expired { Release::Expired } else { Release::Removed });
    }
}

pub(super) fn commit(w: &mut World, f: FighterId, views: &[Helper]) {
    for (i, v) in views.iter().enumerate() {
        let Some(order) = v.order else { continue };
        // A move started by this same transaction can synchronously hit
        // or transfer a helper before the staged orders are applied.
        if slots(w, f)[i].generation != order.generation {
            continue;
        }
        if order.op == -1 {
            retire(w, f, i, Release::Dismissed);
            continue;
        }
        let h = &mut state(w, f).helpers[i];
        if order.op > 0 {
            h.template = order.op;
            h.origin = v.origin;
            h.proxy = v.proxy;
        }
        h.active = order.active;
        h.velocity = order.velocity;
        if let Some(id) = h.actor
            && let Some(p) = w.actors.projectiles.get_mut(id)
            && p.owner == Some(f)
        {
            [p.vx, p.vy] = order.velocity;
        }
    }
}

fn service(w: &mut World, f: FighterId, i: usize, mut h: Slot, d: &Definition) {
    match *d {
        Definition::Actor(ref key) => {
            let cls = w.names.get(key).expect("bound helper");
            let (action, cast) = h.origin.unwrap_or((-1, -1));
            let origin = crate::actors::projectile::Origin {
                creator: w.fighter(f).id,
                action,
                index: i32::try_from(i).expect("bounded slots"),
                cast,
                generation: h.generation,
            };
            let from = if let Some(source) = h.proxy {
                let Some(place) = proxy_pose(w, f, source) else {
                    retire(w, f, i, Release::SpawnFailed);
                    return;
                };
                Some(place)
            } else {
                None
            };
            if actors::launch(w, f, cls, Some((h.velocity, origin)), from).is_none() {
                retire(w, f, i, Release::SpawnFailed);
            }
            return;
        }
        Definition::Platform { offset: [x, y], half_width, half_height, .. } => {
            // Tutorial specs are nonnegative. The platform index itself
            // can move when another helper leaves.
            let spec = -1 - pawns::slot_of(w, f) * 32 - i32::try_from(i).expect("slot");
            let fi = w.fighter(f);
            let center = [0., -(fi.body.x + fi.body.facing_dir * f32::from(x)), fighter::actor_y(w, f) + f32::from(y)];
            let solid = stage::RuntimeSolidSpec {
                cls: "LabPlatform".into(),
                floor: half_height.is_some(),
                center,
                half_extent: [60., f32::from(half_width), f32::from(half_height.unwrap_or(8))],
                rot: None,
                component: fi.ch,
                flags: None,
            };
            if terrain::count(w) >= 32
                || (solid.floor && !terrain::fits(w, &solid))
                || !stage::add_runtime_solid(w, spec, &solid)
            {
                retire(w, f, i, Release::SpawnFailed);
                return;
            }
            h.platform = Some(spec);
        }
    }
    state(w, f).helpers[i] = h;
}

pub(crate) fn advance(w: &mut World) {
    let mut moving = Vec::new();
    for player in 0..w.players.len() {
        let f = w.players[player];
        let Some(s) = instance(w, f).filter(|s| !s.helpers.is_empty()) else { continue };
        let binding = s.binding.clone();
        for i in 0..LIVE_ACTORS {
            let h = slots(w, f)[i];
            if h.template == 0 {
                continue;
            }
            let d = &binding.templates[h.template.unsigned_abs() as usize - 1];
            if let Some(id) = h.actor {
                if w.actors.projectiles.get(id).is_none_or(|p| p.dead || p.owner != Some(f)) {
                    retire(w, f, i, Release::Removed);
                } else {
                    state(w, f).helpers[i].age += 1;
                }
            } else if let Some(spec) = h.platform {
                let Definition::Platform { frames, .. } = d else { unreachable!() };
                if h.age + 1 >= i32::from(*frames) {
                    retire(w, f, i, Release::Expired);
                    continue;
                }
                state(w, f).helpers[i].age += 1;
                moving.push((spec, h.velocity));
            } else {
                service(w, f, i, h, d);
            }
        }
    }
    if !moving.is_empty() {
        stage::runtime_solids_pass(w, |w| {
            for (spec, [vx, vy]) in moving {
                terrain::translate(w, spec, vx * DELTA_SECONDS, vy * DELTA_SECONDS);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn world() -> World {
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
        let def = crate::package::Definition::new("mod.test.orbit", Default::default())
            .unwrap()
            .with_script(
                serde_json::from_str(r#"{"abi":1,"words":8,"reset":"stock"}"#).unwrap(),
                include_bytes!("../../../../../examples/lab-fighters/orbit/fighter.wasm"),
            )
            .unwrap()
            .with_moves(
                &mvs_fighter_format::author::load(
                    &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../examples/lab-fighters/orbit/fighter.toml"),
                )
                .unwrap()
                .1,
            )
            .unwrap();
        let setup = crate::MatchSetup {
            players: vec![
                crate::setup::MatchPlayer { character: Some("mod.test.orbit".into()), ..Default::default() };
                2
            ],
            ..Default::default()
        };
        crate::package::lab_world(data, 7, &setup, &[def]).unwrap()
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn pending_platforms_share_the_mask_and_compact_riders() {
        use crate::fighter::PlatformRef;
        let mut w = world();
        let [a, b] = [w.players[0], w.players[1]];
        let room = 32 - w.stage.stage_platforms.len();
        assert!(room >= 2);
        let mut v = views(&w, instance(&w, a).unwrap());
        for h in &mut v[..room] {
            h.order = Some(mvs_script::Order { generation: h.generation, op: 3, velocity: [0.; 2], active: false });
        }
        assert!(validate(&w, a, &v).is_ok());
        commit(&mut w, a, &v);
        let mut other = views(&w, instance(&w, b).unwrap());
        other[0].order = v[0].order;
        assert!(matches!(validate(&w, b, &other), Err(Refusal::Busy("stage platform limit"))));
        advance(&mut w);
        assert_eq!(w.stage.stage_platforms.len(), 32);
        w.fighter_mut(b).platforms.base = Some(PlatformRef::Stage(31));
        w.fighter_mut(b).platforms.platforms.push(PlatformRef::Stage(31));
        w.fighter_mut(b).platforms.plat_ignored = i32::MIN;
        retire(&mut w, a, 0, Release::Dismissed);
        assert_eq!(w.fighter(b).platforms.base, Some(PlatformRef::Stage(30)));
        assert_eq!(w.fighter(b).platforms.platforms.last(), Some(&PlatformRef::Stage(30)));
        assert_eq!(w.fighter(b).platforms.plat_ignored, 1 << 30);
        assert!(validate(&w, b, &other).is_ok());
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn event_generation_follows_the_spawned_helper() {
        let mut w = world();
        let f = w.players[0];
        for generation in 0..2 {
            let mut v = views(&w, instance(&w, f).unwrap());
            v[4].order = Some(mvs_script::Order { generation, op: 1, velocity: [0.; 2], active: true });
            assert!(validate(&w, f, &v).is_ok());
            commit(&mut w, f, &v);
            advance(&mut w);
            let id = slots(&w, f)[4].actor.unwrap();
            let shot = w.actors.projectiles.get(id).unwrap();
            let e = super::super::event(
                &w,
                Some(f),
                w.players[1],
                Some(crate::actors::ActorRef::Projectile(id)),
                &shot.hit,
            );
            assert_eq!((e.kind, e.action, e.index, e.generation, e.projectile), (3, -1, 4, generation, shot.seq));
            retire(&mut w, f, 4, Release::Dismissed);
        }
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn reused_slot_refuses_old_generation() {
        let mut w = world();
        let f = w.players[0];
        let mut old = 0;
        for generation in 0..2 {
            let mut v = views(&w, instance(&w, f).unwrap());
            assert_eq!(v[0].generation, generation);
            v[0].order = Some(mvs_script::Order { generation, op: 3, velocity: [0.; 2], active: false });
            assert!(validate(&w, f, &v).is_ok());
            commit(&mut w, f, &v);
            advance(&mut w);
            if generation == 0 {
                old = v[0].generation;
                retire(&mut w, f, 0, Release::Dismissed);
            }
        }
        let mut v = views(&w, instance(&w, f).unwrap());
        v[0].order = Some(mvs_script::Order { generation: old, op: -1, velocity: [0.; 2], active: false });
        assert!(matches!(validate(&w, f, &v), Err(Refusal::Busy("stale helper handle"))));
    }

    fn reserve(w: &mut World, f: FighterId, template: i32) {
        let mut v = views(w, instance(w, f).unwrap());
        v[0].order =
            Some(mvs_script::Order { generation: v[0].generation, op: template, velocity: [120., 0.], active: false });
        assert!(validate(w, f, &v).is_ok());
        commit(w, f, &v);
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn two_reflections_do_not_restore_a_stale_controller() {
        use crate::{actors::ActorRef, combat::reflect, fighter::moves::V2, snapshot::SnapshotRing, state::hash_of};
        let mut w = world();
        let [a, b] = [w.players[0], w.players[1]];
        reserve(&mut w, a, 1);
        assert_eq!(views(&w, instance(&w, a).unwrap())[0].phase, 1);
        assert!(!live(&w, a, 0, 0));
        advance(&mut w);
        assert!(live(&w, a, 0, 0));
        let id = slots(&w, a)[0].actor.unwrap();
        let mut old = views(&w, instance(&w, a).unwrap());
        old[0].order = Some(mvs_script::Order { generation: 0, op: 0, velocity: [999., 0.], active: true });
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(0, &w);
        let mut hashes = Vec::new();
        for _ in 0..2 {
            assert!(ring.load(0, &mut w));
            let actor = ActorRef::Projectile(id);
            for (to, from) in [(b, a), (a, b)] {
                assert!(reflect::reflect_projectile(&mut w, to, actor, V2 { x: 1., y: 0. }, None));
                let p = w.actors.projectiles.get(id).unwrap();
                assert_eq!(p.owner, Some(to));
                let e = super::super::event(&w, p.owner, from, Some(actor), &p.hit);
                assert_eq!(
                    (e.creator, e.owner, e.kind, e.generation, e.projectile),
                    (w.fighter(a).id, w.fighter(to).id, 3, 0, old[0].sequence)
                );
                assert!(!live(&w, a, 0, 0));
            }
            assert!(matches!(validate(&w, a, &old), Err(Refusal::Busy("stale helper handle"))));
            let h = views(&w, instance(&w, a).unwrap())[0];
            assert_eq!((h.generation, h.phase, h.release, h.new_owner), (1, 0, 4, w.fighter(b).id));
            reserve(&mut w, a, 1);
            advance(&mut w);
            assert!(live(&w, a, 0, 1));
            assert_ne!(slots(&w, a)[0].actor, Some(id));
            // An end callback for the detached shot cannot retire its replacement.
            crate::world::spawning::destroy_projectile(&mut w, id, false);
            ended(&mut w, id, false);
            assert!(live(&w, a, 0, 1));
            hashes.push(hash_of(&w));
        }
        assert_eq!(hashes[0], hashes[1]);
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn lifecycle_releases_reservations_and_platforms_once() {
        let mut w = world();
        let f = w.players[0];
        let last = |w: &World| {
            let v = views(w, instance(w, f).unwrap())[0];
            (v.generation, v.release, v.phase)
        };
        reserve(&mut w, f, 1);
        clear(&mut w, f);
        clear(&mut w, f);
        advance(&mut w);
        assert_eq!(last(&w), (1, 5, 0));
        reserve(&mut w, f, 3);
        advance(&mut w);
        assert!(live(&w, f, 0, 1));
        assert_eq!(last(&w), (1, 5, 2));
        state(&mut w, f).helpers[0].age = 239;
        advance(&mut w);
        assert_eq!(last(&w), (2, 2, 0));
        assert!(!live(&w, f, 0, 1));
        reserve(&mut w, f, 1);
        advance(&mut w);
        let id = slots(&w, f)[0].actor.unwrap();
        crate::world::spawning::destroy_projectile(&mut w, id, false);
        assert!(!live(&w, f, 0, 2));
        crate::world::spawning::end_projectiles(&mut w);
        assert_eq!(last(&w), (3, 3, 0));
        reserve(&mut w, f, 1);
        disable(&mut w, f);
        assert_eq!(last(&w), (4, 7, 0));

        // A transfer can fill the owner's budget after reservation.
        reserve(&mut w, f, 1);
        let Definition::Actor(key) = &instance(&w, f).unwrap().binding.templates[0] else { unreachable!() };
        let cls = w.names.get(key).unwrap();
        for _ in 0..LIVE_ACTORS {
            let p = crate::actors::projectile::Projectile::new(
                cls,
                crate::actors::ProjectileClass::Authored,
                Some(f),
                w.fighter(f).id,
                0,
            );
            w.actors.projectiles.insert(p);
        }
        advance(&mut w);
        assert_eq!(last(&w), (5, 6, 0));
        assert_eq!(reserved(&w, f), 0);
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn pending_cast_checks_the_live_source_again_at_launch() {
        use crate::{actors::ActorRef, combat::reflect, fighter::moves::V2, snapshot::SnapshotRing, state::hash_of};
        let mut w = world();
        let [a, b] = [w.players[0], w.players[1]];
        reserve(&mut w, a, 1);
        advance(&mut w);
        let id = slots(&w, a)[0].actor.unwrap();
        let order = |op| mvs_script::Order { generation: 0, op, velocity: [0.; 2], active: false };
        let mut v = views(&w, instance(&w, a).unwrap());
        v[3].proxy = Some((0, 0));
        v[3].order = Some(order(3));
        assert!(validate(&w, a, &v).is_err(), "platform as remote attack");
        v[3].order = Some(order(1));
        v[0].order = Some(order(-1));
        assert!(validate(&w, a, &v).is_err(), "dismiss and cast in one transaction");
        v[0].order = None;
        assert!(validate(&w, a, &v).is_ok());
        commit(&mut w, a, &v);
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(0, &w);
        // Pose comes from the source at service, even if it turned and moved.
        let p = w.actors.projectiles.get_mut(id).unwrap();
        p.x = 322.;
        p.facing = -1.;
        advance(&mut w);
        let child = slots(&w, a)[3].actor.unwrap();
        let shot = w.actors.projectiles.get(child).unwrap();
        assert_eq!((shot.x, shot.facing), (258., -1.));
        retire(&mut w, a, 0, Release::Dismissed);
        assert!(live(&w, a, 3, 0));
        let mut hashes = Vec::new();
        for _ in 0..2 {
            assert!(ring.load(0, &mut w));
            assert!(reflect::reflect_projectile(&mut w, b, ActorRef::Projectile(id), V2 { x: 1., y: 0. }, None));
            // Service the replacement first. Its different generation still
            // prevents the pending shot from using it as a new launch point.
            reserve(&mut w, a, 1);
            advance(&mut w);
            assert!(live(&w, a, 0, 1));
            let h = views(&w, instance(&w, a).unwrap())[3];
            assert_eq!((h.generation, h.phase, h.release), (1, 0, 6));
            assert_eq!(reserved(&w, a), 0);
            hashes.push(hash_of(&w));
        }
        assert_eq!(hashes[0], hashes[1]);
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn transferred_shots_keep_their_match_budget_until_death() {
        use crate::{actors::ActorRef, combat::reflect, fighter::moves::V2};
        let mut w = world();
        let [a, b] = [w.players[0], w.players[1]];
        let order = |generation| mvs_script::Order { generation, op: 1, velocity: [120., 0.], active: false };
        for f in [a, b] {
            let mut v = views(&w, instance(&w, f).unwrap());
            for h in &mut v {
                h.order = Some(order(h.generation));
            }
            assert!(validate(&w, f, &v).is_ok());
            commit(&mut w, f, &v);
        }
        advance(&mut w);
        let id = slots(&w, a)[0].actor.unwrap();
        assert!(reflect::reflect_projectile(&mut w, b, ActorRef::Projectile(id), V2 { x: 1., y: 0. }, None));
        let mut v = views(&w, instance(&w, a).unwrap());
        v[0].order = Some(order(1));
        assert!(matches!(validate(&w, a, &v), Err(Refusal::Busy("match limit of 64 attacking helpers"))));
        let cls = w.actors.projectiles.get(id).unwrap().cls;
        crate::world::spawning::destroy_projectile(&mut w, id, false);
        // An ordinary projectile has no helper generation.
        let mut shot = crate::actors::projectile::Projectile::new(
            cls,
            crate::actors::ProjectileClass::Authored,
            Some(b),
            w.fighter(b).id,
            0,
        );
        shot.ext = crate::actors::ProjectileExt::Authored(crate::actors::projectile::Origin {
            generation: -1,
            ..Default::default()
        });
        w.actors.projectiles.insert(shot);
        assert!(validate(&w, a, &v).is_ok());
    }
}
