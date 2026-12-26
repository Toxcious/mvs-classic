//! Project the two relay roles through the public package loader. Only the
//! second shot's Begin action changes, to exercise synchronous destruction.
use super::super::REFLECTED;
use crate::{
    Event, MatchSetup, World,
    actors::{ActorRef, ProjectileExt, ProjectileId},
    combat::reflect::{reflect_projectile, reflect_tick},
    fighter::moves::V2,
    input::NO_INPUT,
    package::{Definition, companion_guest, companion_source, lab_world, script},
    setup::MatchPlayer,
    state::hash_of,
    world::spawning::{comp_spawn_projectile, projectile_end},
};
use serde_json::json;

fn world() -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    if store.kind(mvs_data::KIND).unwrap().has(mvs_data::path::BUFF_DEFAULTS) {
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    }
    let (source, samples) = companion_source(&data.chars["tomandjerry"]).unwrap();
    let mut source: serde_json::Value = serde_json::from_slice(&source).unwrap();
    let events = source["decisions"]["events"].as_array_mut().unwrap();
    let begin = events.iter_mut().find(|e| e["role"] == 5 && e["kind"] == 1).unwrap();
    begin["choices"] = json!([[{"do":"destroy"}]]);
    let cfg = serde_json::from_value(json!({"abi":1,"words":2,"reset":"stock"})).unwrap();
    let key = "mod.test.relay";
    let def = Definition::new(key, Default::default())
        .unwrap()
        .with_simulation(&serde_json::to_vec(&source).unwrap(), &samples)
        .unwrap()
        .with_script(cfg, &companion_guest())
        .unwrap();
    let players =
        [0, 1].map(|team| MatchPlayer { character: Some(key.into()), team: Some(team), ..Default::default() }).into();
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
    for _ in 0..120 {
        w.step(&[NO_INPUT; 2]);
    }
    w.events.clear();
    w
}

fn spawn(w: &mut World, key: &'static str) -> ProjectileId {
    let owner = w.players[0];
    let cls = w.lit(key);
    comp_spawn_projectile(w, owner, cls, 0., 500., [Some(0.), Some(1.), Some(0.)], 500., 500., None).unwrap()
}

#[test]
#[ignore = "needs MVS_STORE"]
fn returning_relay_pauses_on_both_team_changes() {
    let mut w = world();
    let id = spawn(&mut w, "@shot:4#mod.test.relay");
    let shot = ActorRef::Projectile(id);
    for owner in [w.players[1], w.players[0]] {
        assert!(reflect_projectile(&mut w, owner, shot, V2 { x: 1., y: 0. }, None));
        let p = w.actors.projectiles.get(id).unwrap();
        assert_eq!(p.owner, Some(owner));
        let ProjectileExt::ScriptedShot(s) = &p.ext else { unreachable!() };
        assert_eq!(s.entity.words[REFLECTED], 1);
        assert_eq!(p.reflect.as_ref().unwrap().pause, 1);
        for _ in 0..32 {
            reflect_tick(&mut w, shot);
        }
        assert_eq!(w.actors.projectiles.get(id).unwrap().reflect.as_ref().unwrap().pause, 0);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn destroying_during_begin_pulses_once_and_never_starts_the_loop() {
    let mut w = world();
    let before = w.clone();
    let run = |w: &mut World| {
        w.events.clear();
        let id = spawn(w, "@shot:5#mod.test.relay");
        projectile_end(w, id);
        let p = w.actors.projectiles.get(id).unwrap();
        let ProjectileExt::ScriptedShot(s) = &p.ext else { unreachable!() };
        assert!(p.dead && s.entity.ended && s.blasted);
        assert!(s.relay.is_none());
        assert!(!script::inspect(w, w.players[0]).unwrap().disabled);
        assert!(!w.events.iter().any(|e| matches!(e, Event::SoundStart { .. })));
        let feedback = &super::super::decisions::relay(w, ActorRef::Projectile(id)).unwrap().feedback;
        let impact = feedback.impact.as_deref().unwrap();
        assert_eq!(
            w.events.iter().filter(|e| matches!(e, Event::Sound { ev, .. } if w.names.str(*ev) == impact)).count(),
            1
        );
        hash_of(w)
    };
    let after = run(&mut w);
    w.clone_from(&before);
    assert_eq!(run(&mut w), after);
}
