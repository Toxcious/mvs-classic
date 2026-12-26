//! A ground hazard must be attached before its first tick, however it was spawned.
use super::*;
use crate::{
    MatchSetup,
    actors::ActorId,
    events::{Event, NotifyRef},
    input::NO_INPUT,
    package::{
        Definition, companion_guest, companion_source,
        full::{hazard, life, status, strike},
        lab_world,
    },
    setup::MatchPlayer,
    state::hash_of,
};

const ID: &str = "mod.test.companion";

fn setup(character: &str) -> MatchSetup {
    let players = [0, 1]
        .map(|team| MatchPlayer { character: Some(character.into()), team: Some(team), ..Default::default() })
        .into();
    MatchSetup { players, ..Default::default() }
}

fn mirror() -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    if store.kind(mvs_data::KIND).unwrap().has(mvs_data::path::BUFF_DEFAULTS) {
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    }
    let (json, samples) = companion_source(&data.chars["tomandjerry"]).unwrap();
    let mut source: serde_json::Value = serde_json::from_slice(&json).unwrap();
    let rules = &mut source["decisions"];
    rules["hazard"]["13"]["sounds"]["contact"] = "pkg_contact".into();
    rules["hazard"]["13"]["sounds"]["timeout"] = "pkg_expired".into();
    rules["strike"]["10"]["bounce_sound"] = "pkg_bounce".into();
    rules["life"]["10"]["reaction"]["sound"] = "pkg_hurt".into();
    rules["life"]["10"]["reaction"]["effect"] = serde_json::json!([format!("${ID}/hurt"), 1.0]);
    let json = serde_json::to_vec(&source).unwrap();
    let cfg = serde_json::from_value(serde_json::json!({"abi":1,"words":2,"reset":"stock"})).unwrap();
    let def = Definition::new(ID, Default::default())
        .unwrap()
        .with_simulation(&json, &samples)
        .unwrap()
        .with_script(cfg, &companion_guest())
        .unwrap();
    lab_world(data, 155, &setup(ID), &[def]).unwrap()
}

fn ready(w: &mut World) {
    for _ in 0..120 {
        w.step(&[NO_INPUT; 2]);
        w.events.clear();
    }
    // Both origins are 100 below the pawn. The native box has zero
    // vertical half-height, so its centre must sweep through the floor.
    let f = w.players[0];
    let lift = narrow(w.stage.ground.top) + 200. - actor_y(w, f);
    let b = &mut w.fighter_mut(f).body;
    b.x = 0.;
    b.prev_x = b.x;
    b.y += lift;
    b.prev_y = b.y;
    b.facing_dir = 1.;
}

fn notify_spawn(w: &mut World) -> ActorId {
    let f = w.players[0];
    let montage = "Tom_and_Jerry_MouseTrap_Montage";
    let index =
        w.char_data(f).fighter.montages[montage].notifies.iter().position(|n| n.cls == "AnimNotify_Spawner_C").unwrap();
    let n = NotifyRef { montage: w.lit(montage), index: u32::try_from(index).unwrap() };
    let begin = w.registry.notifies.get("AnimNotify_Spawner_C").unwrap().begin.unwrap();
    begin(w, f, n, i32::try_from(index).unwrap());
    spawning::serve_requests(w, f);
    let ActorRef::Actor(id) = *w.fighter(f).items.spawned_actors.last().unwrap() else { panic!() };
    id
}

#[test]
#[ignore = "needs MVS_STORE"]
fn child_and_notify_attach_the_same_hazard_before_the_first_tick() {
    let mut w = mirror();
    let mut native = World::new(w.data.clone(), 155, &setup("tomandjerry")).unwrap();
    ready(&mut native);
    ready(&mut w);
    let (f, other) = (w.players[0], w.players[1]);
    let child: Child = serde_json::from_value(serde_json::json!({"role":"@body:13","offset":[0,-100]})).unwrap();
    for (lift, attached) in [(0., true), (100., false)] {
        let mut reference = native.clone();
        let user = reference.players[0];
        reference.fighter_mut(user).body.y += lift;
        let id = notify_spawn(&mut reference);
        let WorldActorState::MouseTrap(trap) = &reference.actors.actors.get(id).unwrap().state else { panic!() };
        assert_eq!((trap.age, trap.attached), (0., attached), "native lift {lift}");
        let mut notify = w.clone();
        notify.fighter_mut(f).body.y += lift;
        let mut direct = notify.clone();
        notify_spawn(&mut notify);
        child.spawn(&mut direct, f, ActorRef::Fighter(f), None);
        let placement = |w: &World, owner| {
            let ActorRef::Actor(id) = *w.fighter(owner).items.spawned_actors.last().unwrap() else { panic!() };
            let a = w.actors.actors.get(id).unwrap();
            assert_eq!((a.owner, a.owner_id), (owner, w.fighter(owner).id));
            let b = entities::body(w, id).unwrap();
            assert_eq!((b.entity.creator, b.entity.role, b.entity.age), (f, 13, 0));
            let h = b.hazard.as_deref().expect("spawned hook must initialize the hazard");
            assert_eq!((b.x, b.y, h.attached, h.floor), (trap.x, trap.y, trap.attached, trap.floor), "lift {lift}");
            assert_eq!((crate::real(h.arm_at), crate::real(h.timeout_at)), (trap.gate_at, trap.life_at));
            hash_of(h)
        };
        let expected = placement(&notify, f);
        assert_eq!(placement(&direct, f), expected);

        // A reflected parent transfers ownership but retains its creator's
        // hazard rule. Neither fighter pays a spawn cost for the other's actor.
        let cls = w.lit(&format!("@shot:3#{ID}"));
        let mut p =
            projectile::Projectile::new(cls, ProjectileClass::ScriptedShot, Some(other), w.fighter(other).id, 0);
        p.ext = ProjectileExt::ScriptedShot(Box::new(entities::ScriptedShot::new(f, 3)));
        p.x = w.fighter(f).body.x;
        p.y = actor_y(&w, f) + lift;
        p.facing = 1.;
        let mut reflected = w.clone();
        let source = ActorRef::Projectile(reflected.actors.projectiles.insert(p));
        let ammo = |w: &World| [f, other].map(|id| w.fighter(id).abilities.abilities[0].ammo);
        let before = ammo(&w);
        child.spawn(&mut reflected, f, source, None);
        assert_eq!(placement(&reflected, other), expected);
        assert_eq!(ammo(&reflected), before);
        if attached {
            check_hazard(&mut reflected, f, other);
            check_moving_body(&mut reflected, f, other, source);
        }
    }
}

fn check_hazard(w: &mut World, f: FighterId, other: FighterId) {
    let a = *w.fighter(other).items.spawned_actors.last().unwrap();
    let ActorRef::Actor(id) = a else { panic!() };
    let actor = w.actors.actors.get(id).unwrap();
    assert_eq!(entities::body_event_fighter(w, actor, "shared"), Some(w.fighter(other).id));
    let cue = w.lit("pkg_expired");
    assert_eq!(crate::combat::hits::script_hit_bank(w, Some(a), cue), Some(f));
    // Let an ally holding the reflector's follow buff enter the trigger.
    // A package-owned bait upgrade cannot borrow that buff.
    w.fighter_mut(f).team.team = w.fighter(other).team.team;
    status::grant_follow(w, other, f);
    assert!(status::has_follow(w, other, f));
    let b = entities::body_mut(w, id).unwrap();
    b.entity.age = b.hazard.as_ref().unwrap().timeout_at;
    let y = b.y;
    w.fighter_mut(f).body.y = y;
    w.events.clear();
    hazard::tick(w, a);
    let h = entities::body(w, id).unwrap().hazard.as_deref().unwrap();
    let creator = w.fighter(f).id;
    assert!(h.inside.contains(&creator));
    assert!(!h.baited);
    hazard::end(w, id);
    let key = w
        .events
        .iter()
        .find_map(|e| match e {
            Event::Sound { fighter, ev, key, .. } if *fighter == creator && *ev == cue => *key,
            _ => None,
        })
        .unwrap();
    assert!(
        w.events.iter().any(|e| matches!(e, Event::SoundStop {fighter, key:k, ..} if *fighter == creator && *k == key))
    );
}

fn check_moving_body(w: &mut World, f: FighterId, other: FighterId, source: ActorRef) {
    Child::project("@body:10", 0.).spawn(w, f, source, None);
    let ActorRef::Actor(id) = *w.fighter(other).items.spawned_actors.last().unwrap() else { panic!() };
    let b = entities::body_mut(w, id).unwrap();
    assert_eq!(b.entity.role, 10);
    b.bounces = b.strike.as_ref().unwrap().sustain_bounces;
    let mut impacts = strike::Impacts::default();
    strike::rebound(b, 0, &mut impacts);
    w.events.clear();
    impacts.flush(w, id);
    assert!(life::damage(w, id, 1., ActorRef::Fighter(f), false));
    let creator = w.fighter(f).id;
    for cue in ["pkg_bounce", "pkg_hurt"] {
        assert!(
            w.events.iter().any(|e| matches!(e, Event::Sound { fighter, ev, .. }
            if *fighter == creator && w.names.str(*ev) == cue)),
            "{cue}"
        );
    }
    let vfx = w.lit(&format!("${ID}/hurt"));
    assert!(w.events.iter().any(|e| matches!(e, Event::ProjectileDeath { fighter, vfx: Some(ev), ..}
        if *fighter == creator && *ev == vfx)));
}
