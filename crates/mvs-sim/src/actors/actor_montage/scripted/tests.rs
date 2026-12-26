//! A shot and a body share a montage name across packages. The shot has changed sides.
use super::super::{anim_of, mesh_actor, mesh_hooks, mesh_tick, montage_of, montage_play};
use crate::actors::{ActorRef, Projectile, ProjectileClass, ProjectileExt, WorldActorClass, WorldActorState};
use crate::package::full::entities::{ScriptedBody, ScriptedShot};
use crate::package::{Definition, lab_world};
use crate::setup::{MatchPlayer, MatchSetup};
use crate::world::spawning::new_world_actor;
use mvs_data::fighter::Montage;
use std::sync::Arc;

fn clip(name: &str, rate: f64) -> Montage {
    serde_json::from_value(serde_json::json!({
        "name":name, "length":1.0, "blendIn":0.0, "blendOut":0.0, "autoBlendOut":true,
        "blendOutTriggerTime":-1.0, "rateScale":rate,
        "sections":[{"name":"start","t":0.0}], "slots":[], "notifies":[]
    }))
    .unwrap()
}

#[test]
#[ignore = "requires the developer store"]
fn reflected_shot_and_body_keep_local_montages() {
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let ids = ["mod.test.first", "mod.test.second"];
    let defs = ids.map(|id| Definition::new(id, Default::default()).unwrap());
    let players = ids.into_iter().map(|id| MatchPlayer { character: Some(id.into()), ..Default::default() }).collect();
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &defs).unwrap();
    let data = Arc::make_mut(&mut w.data);
    for (id, rate) in ids.into_iter().zip([1.0, 2.0]) {
        let fighter = &mut Arc::make_mut(data.chars.get_mut(id).unwrap()).fighter;
        let table = fighter.actor_montages.get_or_insert_with(Default::default);
        table.insert("local".into(), clip("local", rate));
        if id == ids[1] {
            table.insert("peer".into(), clip("peer", rate));
        }
    }
    let [local, peer, shot_cls, body_cls] = ["local", "peer", "@shot:0#mod.test.first", "@body:0#mod.test.second"]
        .map(|s| Arc::make_mut(&mut w.names).intern(s));
    let (creator, other) = (w.players[0], w.players[1]);
    let mut shot = Projectile::new(shot_cls, ProjectileClass::ScriptedShot, Some(other), w.fighter(creator).id, 1);
    shot.ext = ProjectileExt::ScriptedShot(Box::new(ScriptedShot::new(creator, 0)));
    let shot = ActorRef::Projectile(w.actors.projectiles.insert(shot));
    let body = new_world_actor(
        &w,
        body_cls,
        WorldActorClass::ScriptedBody,
        other,
        false,
        WorldActorState::ScriptedBody(Box::new(ScriptedBody::new(other, 0))),
    );
    let body = ActorRef::Actor(w.actors.actors.insert(body));
    // The ordinary actor lookup cannot see either package, even through a peer.
    let ordinary = Projectile::new(
        crate::names::Name::NONE,
        ProjectileClass::SelfActivateMeeseeksRun,
        Some(creator),
        w.fighter(creator).id,
        2,
    );
    let ordinary = ActorRef::Projectile(w.actors.projectiles.insert(ordinary));
    assert!(montage_of(&w.data, &w, ordinary, "peer").is_none());
    assert!(montage_of(&w.data, &w, ordinary, "local").is_none());
    assert!(montage_of(&w.data, &w, shot, "peer").is_none());
    assert!(montage_of(&w.data, &w, body, "peer").is_some());
    assert_eq!(mesh_actor(&w, shot).unwrap().owner, creator);
    let prior = w.fighter(other).montages.play_seq;
    for a in [shot, body] {
        let hooks = mesh_hooks(&w, a).unwrap();
        assert!(hooks.notify_begin.is_some() && hooks.notify_end.is_some() && hooks.montage_event.is_some());
        assert!(montage_play(&mut w, a, local, 1., 0., true));
        mesh_tick(&mut w, a);
    }
    assert_eq!(w.fighter(other).montages.play_seq, prior + 1);
    assert!(!montage_play(&mut w, shot, peer, 1., 0., true));
    let playing = |a| anim_of(&w, a).unwrap().m.as_ref().unwrap();
    assert!(!playing(shot).ended);
    assert!(playing(shot).pos > 0.);
    assert_eq!(playing(body).pos, 2. * playing(shot).pos);
}
