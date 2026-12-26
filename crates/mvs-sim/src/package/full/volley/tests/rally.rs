//! Run both transfers through the same guest and reflection component.
use super::*;
use crate::{
    Event, MatchSetup,
    actors::actor_montage,
    combat::reflect::reflect_projectile,
    fighter::moves::V2,
    input::NO_INPUT,
    package::{Definition, companion_guest, companion_source, full::child::Child, lab_world},
    setup::MatchPlayer,
    world::spawning::comp_spawn_projectile,
};

const ID: &str = "mod.test.companion";

fn court() -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    if store.kind(mvs_data::KIND).unwrap().has(mvs_data::path::BUFF_DEFAULTS) {
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    }
    let (json, samples) = companion_source(&data.chars["tomandjerry"]).unwrap();
    let cfg = serde_json::from_value(serde_json::json!({"abi":1,"words":2,"reset":"stock"})).unwrap();
    let def = Definition::new(ID, Default::default())
        .unwrap()
        .with_simulation(&json, &samples)
        .unwrap()
        .with_script(cfg, &companion_guest())
        .unwrap();
    let players =
        [0, 1].map(|team| MatchPlayer { character: Some(ID.into()), team: Some(team), ..Default::default() }).into();
    let mut w = lab_world(data, 155, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
    for _ in 0..120 {
        w.step(&[NO_INPUT; 2]);
        w.events.clear();
    }
    for (f, x) in [(w.players[0], -600.), (w.players[1], 600.)] {
        let b = &mut w.fighter_mut(f).body;
        b.x = x;
        b.prev_x = x;
        b.facing_dir = if x < 0. { 1. } else { -1. };
    }
    w
}

fn launch(w: &mut World) -> (ActorId, ProjectileId) {
    let f = w.players[0];
    let y = w.fighter(f).body.y + 280.;
    Child::project("@body:10", 3500.).spawn(w, f, ActorRef::Fighter(f), None);
    let a = *w.fighter(f).items.spawned_actors.last().unwrap();
    let ActorRef::Actor(j) = a else { panic!("missing receiver") };
    let b = entities::body_mut(w, j).unwrap();
    (b.x, b.y, b.vx, b.vy) = (0., y, 0., 0.);
    let cls = w.names.get(&format!("@shot:2#{ID}")).unwrap();
    let dir = [Some(0.), Some(1.), Some(0.)];
    let id = comp_spawn_projectile(w, f, cls, -360., y + 32., dir, 4000., 4000., None).unwrap();
    assert_eq!(receiver(w, id), Some(j));
    assert!(shot(w, id).unwrap().home_on);
    assert_eq!(rally(w, id).unwrap().bounces, 0);
    (j, id)
}

fn transfer(w: &mut World, j: ActorId, id: ProjectileId, by: usize) -> u64 {
    let a = ActorRef::Actor(j);
    let p = ActorRef::Projectile(id);
    actor_montage::mesh_tick(w, a);
    assert!(entities::body(w, j).unwrap().racket);
    // Force exactly one new contact without also advancing the owner.
    let x = entities::body(w, j).unwrap().x;
    w.actors.projectiles.get_mut(id).unwrap().x = x;
    moved(w, id);
    let r = rally(w, id).unwrap();
    assert_eq!(r.overlaps, [a]);
    assert!(r.returning && !r.reflected);
    assert_eq!(r.bounces, 1);
    let s = shot(w, id).unwrap();
    assert!(!s.home_on);
    assert_eq!(s.home_target, Some(a));
    let ball = w.actors.projectiles.get(id).unwrap();
    assert!(!ball.hit_on && ball.vx < 0. && ball.vy > 0.);
    assert_eq!((ball.grav_scale, ball.bounce), (3., 0.6));
    let f = w.players[by];
    w.events.clear();
    assert!(reflect_projectile(w, f, p, V2 { x: 1., y: 0. }, None));
    let s = shot(w, id).unwrap();
    assert_eq!(s.home_target, None);
    assert_eq!(s.entity.creator, w.players[0]);
    let r = rally(w, id).unwrap();
    assert!(r.reflected);
    assert_eq!(r.bounces, 0);
    let ball = w.actors.projectiles.get(id).unwrap();
    assert_eq!(ball.owner, Some(f));
    assert_eq!(ball.reflect.as_ref().unwrap().pause != 0, by != 0);
    assert_eq!((ball.grav_scale, ball.bounce), (0., 1.));
    assert_eq!(ball.hit.damage, Some(7.));
    assert!(ball.hit_on);
    let cfg = decisions::volley(w, p).unwrap();
    let expected = [cfg.return_sound.as_deref().unwrap(), cfg.reflected_sound.as_deref().unwrap()];
    let actual: Vec<_> = w
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Sound { ev, .. } if expected.contains(&w.names.str(*ev)) => Some(w.names.str(*ev)),
            _ => None,
        })
        .collect();
    assert_eq!(actual, expected);
    for n in 1..=3 {
        decisions::emit(w, p, entities::BOUNCE, None);
        assert_eq!(rally(w, id).unwrap().bounces, n);
        assert_eq!(w.actors.projectiles.get(id).unwrap().ended, n == 3);
    }
    hash_of(w)
}

#[test]
#[ignore = "needs MVS_STORE"]
fn package_racket_window_and_self_or_enemy_reflection_replay() {
    let mut w = court();
    let (j, id) = launch(&mut w);
    let saved = w.clone();
    for by in [0, 1] {
        w.clone_from(&saved);
        let forward = transfer(&mut w, j, id, by);
        w.clone_from(&saved);
        assert_eq!(transfer(&mut w, j, id, by), forward);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn return_uses_owner_position_between_stocks() {
    let mut w = court();
    let (j, id) = launch(&mut w);
    let owner = w.players[0];
    let x = entities::body(&w, j).unwrap().x;
    let p = w.actors.projectiles.get_mut(id).unwrap();
    p.x = x;
    p.vx = -400.;
    let y = p.y;
    let f = w.fighter_mut(owner);
    f.life.dead = 60.;
    f.body.x = x + 1200.;
    let expected = crate::fighter::actor_y(&w, owner) - y + 2000.;
    moved(&mut w, id);
    let p = w.actors.projectiles.get(id).unwrap();
    assert!(p.vx > 0.);
    assert_eq!(p.vy, expected);
    assert!(!p.hit_on);
    assert!(!shot(&w, id).unwrap().home_on);
    assert_eq!(shot(&w, id).unwrap().home_target, Some(ActorRef::Actor(j)));
}
