//! Binding, generation checks and a rewind over a reflected package projectile.
use super::*;
use crate::{Arena, actors::Projectile, fighter::FighterId, names::Name, snapshot::SnapshotRing, state::hash_of};

#[test]
fn teammate_overlap_listening_requires_a_homing_search() {
    let mut props = mvs_data::Props::new();
    assert!(shots::hooks().hit_ally.is_none());
    assert!(contact_hooks(&props).is_none());
    props.insert("LocalMinDistance".into(), mvs_data::Value::Num(600.));
    let homing = contact_hooks(&props).unwrap();
    assert!(homing.hit_ally.is_some());
    assert!(homing.hit_enemy.is_some());
    assert!(contact_hooks(&mvs_data::Props::new()).is_none());
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn enemy_contact_rolls_only_the_shot_owners_voice_stream() {
    use crate::{
        MatchSetup,
        package::{Definition, lab_world, reference_source},
        setup::MatchPlayer,
    };
    const ID: &str = "mod.test.cue";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let (json, samples) = reference_source(&data.chars["shaggy"]);
    let mut source: serde_json::Value = serde_json::from_slice(&json).unwrap();
    source["decisions"] = serde_json::json!({});
    source["objects"]["bodies"]["@shot:0"] = serde_json::json!({
        "settings":{"HitBoxDamage":{"Damage":2},"HitBoxOn?":true,"EnableProjectileMovement":true,
            "FlightLoop":"pkg_flight","FlightStop":"pkg_ended",
            "SpawnSound":"pkg_start","EndSound":"pkg_end","BounceDelay":1,
            "BounceSound":"pkg_impact","BounceLayer":"pkg_layer",
            "HitVoice":"ability_ping","HitVoiceChance":0.1,"MaxLifetime":0.5,"NumberOfActorsAllowed":2},
        "components":{"Capsule":{"BodyInstance":{"CollisionProfileName":"ProjectileNavPlatform"}},
            "ProjectileMovement":{"ProjectileGravityScale":1},
            "HitBox":{"AttachParent":"Capsule","ComponentTags":["HitBox"],"SphereRadius":12}}
    });
    let def = Definition::new(ID, Default::default())
        .unwrap()
        .with_simulation(&serde_json::to_vec(&source).unwrap(), &samples)
        .unwrap();
    let players =
        [0, 1].map(|team| MatchPlayer { character: Some(ID.into()), team: Some(team), ..Default::default() }).to_vec();
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
    let (o, v) = (w.players[0], w.players[1]);
    let mut p =
        Projectile::new(w.lit("@shot:0#mod.test.cue"), ProjectileClass::ScriptedShot, Some(o), w.fighter(o).id, 0);
    p.ext = ProjectileExt::ScriptedShot(Box::new(ScriptedShot::new(o, 0)));
    let id = w.actors.projectiles.insert(p);
    let enemy = shots::hooks().hit_enemy.unwrap();
    w.fighter_mut(o).rng.s = 55433;
    let before = (w.rng.s, w.fighter(v).rng.s);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let hit = |w: &mut World| {
        use crate::events::Event;
        w.events.clear();
        shots::hooks().begin.unwrap()(w, id);
        assert!(matches!(w.events.first(),Some(Event::Sound{ev,..}) if *ev == w.lit("pkg_start")));
        assert!(w.events.iter().any(|e| matches!(e, Event::SoundStart{ev,..} if *ev == w.lit("pkg_flight"))));
        w.events.clear();
        for _ in 0..2 {
            shots::hooks().bounce_impact.unwrap()(w, id, 0., 1., 0., -5.);
            shots::hooks().step.unwrap()(w, id);
            assert!(w.events.is_empty());
        }
        w.actors.projectiles.get_mut(id).unwrap().y = 23.;
        shots::hooks().step.unwrap()(w, id);
        for (i, event) in ["pkg_impact", "pkg_layer"].iter().enumerate() {
            assert!(matches!(w.events[i], Event::Sound{ev,y:Some(23.),..} if ev == w.lit(event)));
        }
        enemy(w, id, v);
        assert!(!w.events.iter().any(|e| matches!(e, Event::SoundStop { .. })));
        shots::hooks().end.unwrap()(w, id);
        assert!(w.events.iter().any(|e| matches!(e, Event::Sound{ev,..} if *ev == w.lit("pkg_end"))));
        assert_eq!(
            w.events.iter().filter(|e| matches!(e,Event::SoundStop{ev:Some(n),..} if *n == w.lit("pkg_ended"))).count(),
            1
        );
        assert_eq!(w.fighter(o).rng.s, 1_831_621_246);
        assert_eq!((w.rng.s, w.fighter(v).rng.s), before);
        hash_of(w)
    };
    let after = hit(&mut w);
    assert!(ring.load(0, &mut w));
    assert_eq!(after, hit(&mut w));
}

#[test]
fn scoped_roles_share_hooks_but_keep_their_own_slots() {
    let r = Registry::build().unwrap();
    for (name, class) in [
        ("@body:0#mod.test.entity", ActorClass::World(WorldActorClass::ScriptedBody)),
        ("@body:31#mod.test.second", ActorClass::World(WorldActorClass::ScriptedBody)),
        ("@shot:0#mod.test.entity", ActorClass::Projectile(ProjectileClass::ScriptedShot)),
        ("@shot:31#mod.test.second", ActorClass::Projectile(ProjectileClass::ScriptedShot)),
    ] {
        let entry = r.actors.get(name).unwrap();
        assert_eq!(entry.class, class);
        assert!(entry.mesh.is_some());
        assert!(!entry.foreign_owner && !entry.ownerless);
    }
    assert!(r.actors.get("@body:53#mod.test.entity").is_none());
    assert!(r.actors.get("@shot:0").is_none());
}

#[test]
fn transferred_shot_keeps_creator_and_cannot_retarget_a_reused_slot() {
    let creator = FighterId::new(1, 0);
    let receiver = FighterId::new(2, 0);
    let mut list = Arena::default();
    let shot = || {
        let mut p = Projectile::new(Name::NONE, ProjectileClass::ScriptedShot, Some(creator), 1, 0);
        p.ext = ProjectileExt::ScriptedShot(Box::new(ScriptedShot::new(creator, 5)));
        p
    };
    let target = list.insert(shot());
    let id = list.insert(shot());
    let p = list.get_mut(id).unwrap();
    p.owner = Some(receiver);
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { unreachable!() };
    s.entity.refs[3] = Some(ActorRef::Projectile(target));
    s.entity.words[31] = 77;
    s.entity.conditions[7] = true;
    s.entity.anim.proxy = true;
    s.child = true;
    let mut ring = SnapshotRing::new(1, &list);
    ring.save(3, &list);
    let before = hash_of(&list);
    let ProjectileExt::ScriptedShot(s) = &mut list.get_mut(id).unwrap().ext else { unreachable!() };
    s.entity.words[31] = 0;
    assert_ne!(before, hash_of(&list));
    list.retain(|i, _| i != target);
    let next = list.insert(shot());
    assert_eq!(next.index, target.index);
    assert_ne!(next.generation, target.generation);
    assert!(list.get(target).is_none());
    assert!(ring.load(3, &mut list));
    assert_eq!(hash_of(&list), before);
    let p = list.get(id).unwrap();
    let ProjectileExt::ScriptedShot(s) = &p.ext else { unreachable!() };
    assert_eq!(p.owner, Some(receiver));
    assert_eq!(s.entity.creator, creator);
    assert!(s.entity.conditions[7] && s.entity.anim.proxy && s.child);
    assert_eq!(s.entity.words[31], 77);
    assert_eq!(s.entity.refs[3], Some(ActorRef::Projectile(target)));
    assert!(list.contains(target) && !list.contains(next));
}
