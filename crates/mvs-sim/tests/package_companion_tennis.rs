//! Native reference for the two different tennis returns. Jerry sends the
//! ordinary ball back. A fighter's reflect component then powers up that
//! same projectile. The separately named Reflected child belongs to an
//! unused serve window (chars/tom_and_jerry/tennis.rs, tennis_window).
#![cfg(feature = "package-parity")]

use mvs_sim::{
    Event, MatchSetup, World,
    actors::{ActorId, ActorRef, Projectile, ProjectileExt, ProjectileId},
    chars::tom_and_jerry::{
        jerry::spawn_jerry,
        tennis::{TENNIS_BALL, TennisBall},
        tj,
    },
    combat::reflect::reflect_projectile,
    fighter::moves::V2,
    input::NO_INPUT,
    setup::MatchPlayer,
    snapshot::SnapshotRing,
    state::hash_of,
    world::spawning::{comp_spawn_projectile, destroy_projectile},
};
use std::sync::Arc;

fn native() -> World {
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).expect("developer store");
    let data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let players = [0, 1]
        .into_iter()
        .map(|team| MatchPlayer { character: Some("tomandjerry".into()), team: Some(team), ..Default::default() })
        .collect();
    let mut w = World::new(Arc::new(data), 155, &MatchSetup { players, ..Default::default() }).unwrap();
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

fn ball(w: &World, id: ProjectileId) -> (&Projectile, &TennisBall) {
    let p = w.actors.projectiles.get(id).expect("live tennis ball");
    assert!(!p.dead);
    let ProjectileExt::TennisBall(s) = &p.ext else { panic!("missing tennis state") };
    (p, s)
}

fn launch(w: &mut World) -> (ActorId, ProjectileId) {
    let tom = w.players[0];
    let y = w.fighter(tom).body.y + 280.;
    let jerry = spawn_jerry(w, tom, 0., y, 0., 0., false, 0.).unwrap();
    // Outside the 250-unit instant return. Only a later overlap can turn it.
    let cls = w.lit(TENNIS_BALL);
    let dir = [Some(0.), Some(1.), Some(0.)];
    let id = comp_spawn_projectile(w, tom, cls, -360., y + 32., dir, 4000., 4000., None).unwrap();
    let (p, s) = ball(w, id);
    assert!(p.vx > 0. && s.home_on && !s.is_reflected);
    assert_eq!(s.home_target, Some(ActorRef::Actor(jerry)));
    assert_eq!(s.bounce_number, 0);
    assert!(w.fighter(tom).items.spawned_actors.contains(&ActorRef::Projectile(id)));
    (jerry, id)
}

fn rally(w: &mut World, jerry: ActorId, id: ProjectileId, by: usize) -> Vec<u64> {
    let (tom, reflector) = (w.players[0], w.players[by]);
    let mut hashes = Vec::new();
    for _ in 0..16 {
        w.events.clear();
        w.step(&[NO_INPUT; 2]);
        hashes.push(hash_of(w));
        if ball(w, id).1.do_once_closed {
            break;
        }
    }
    let (p, s) = ball(w, id);
    let seq = p.seq;
    assert!(
        s.over_jerry.contains(&w.actors.actors.get(jerry).unwrap().seq),
        "no racket overlap after {} steps at ({}, {}), velocity ({}, {})",
        hashes.len(),
        p.x,
        p.y,
        p.vx,
        p.vy
    );
    assert_eq!(p.owner, Some(tom));
    assert_eq!(s.bounce_number, 1);
    assert!(s.do_once_closed && !s.home_on && !s.is_reflected && !s.particle_visible);
    assert!(!p.hit_on && p.vx < 0. && p.vy > 0.);
    assert_eq!((p.grav_scale, p.bounce), (3., 0.6));

    // Enter at the same component call as a racket hit. The component and
    // the ball's own reflection hooks decide ownership, pause and hit packet.
    w.events.clear();
    let target = ActorRef::Projectile(id);
    assert!(reflect_projectile(w, reflector, target, V2 { x: 1., y: 0. }, None));
    let (p, s) = ball(w, id);
    assert_eq!(p.seq, seq);
    assert_eq!(p.owner, Some(reflector));
    assert_eq!(s.instigating_tom, Some(tom));
    assert!(s.is_reflected && s.kill_on_hit && s.particle_visible && !s.home_on);
    assert_eq!(s.home_target, None);
    assert_eq!((s.bounce_number, s.max_bounce), (0, 2.));
    assert!(p.hit_on);
    assert_eq!((p.grav_scale, p.bounce), (0., 1.));
    assert_eq!((p.hit.damage, p.hit.base_knock_back, p.hit.knock_back_scaling), (Some(7.), Some(1800.), Some(20.)));
    assert_eq!(p.damage_disabled, Some(false));
    let state = p.reflect.as_ref().unwrap();
    assert!(state.unlisted && !w.fighter(tom).items.spawned_actors.contains(&target));
    assert_eq!(state.pause != 0, reflector != tom);
    let fx = w.events.iter().any(|e| {
        matches!(e, Event::ReflectFx { actor, item: false, owner }
            if *actor == seq && *owner == w.fighter(reflector).id)
    });
    assert_eq!(fx, reflector != tom);
    hashes.push(hash_of(w));

    // EndPlay must remove the original player's handle even after transfer.
    assert!(tj(w, tom).tennis_balls.contains(&id));
    assert!(!tj(w, w.players[1]).tennis_balls.contains(&id));
    destroy_projectile(w, id, false);
    // Destroy marks the actor dead. The frame's list pass invokes EndPlay.
    assert!(w.actors.projectiles.get(id).unwrap().dead);
    assert!(tj(w, tom).tennis_balls.contains(&id));
    hashes.push(hash_of(w));
    w.events.clear();
    w.step(&[NO_INPUT; 2]);
    assert!(w.actors.projectiles.get(id).is_none());
    assert!(!tj(w, tom).tennis_balls.contains(&id));
    assert!(!tj(w, w.players[1]).tennis_balls.contains(&id));
    hashes.push(hash_of(w));
    hashes
}

#[test]
#[ignore = "requires the developer store"]
fn native_return_then_self_or_enemy_reflection_survives_rewind() {
    let mut w = native();
    let (jerry, id) = launch(&mut w);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    for by in [0, 1] {
        assert!(ring.load(0, &mut w));
        let forward = rally(&mut w, jerry, id, by);
        assert!(ring.load(0, &mut w));
        assert_eq!(forward, rally(&mut w, jerry, id, by));
    }
}
