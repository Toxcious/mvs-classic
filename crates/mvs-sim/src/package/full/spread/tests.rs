use super::*;
use crate::package::full::objects::{Objects, scope};
use serde_json::json;

const ID: &str = "mod.test.spread";
const PARENT: &str = "@shot:0";
const CHILD_ROLE: &str = "@shot:1";

fn bodies(d: &mut CharData) {
    let shot = json!({
        "settings":{"HitBoxDamage":{},"HitBoxOn?":false,"EnableProjectileMovement":true,
            "MaxLifetime":2,"NumberOfActorsAllowed":2},
        "components":{
            "Capsule":{"BodyInstance":{"CollisionProfileName":"ProjectileNavPlatform"}},
            "ProjectileMovement":{"ProjectileGravityScale":0},
            "HitBox":{"AttachParent":"Capsule","ComponentTags":["HitBox"],"SphereRadius":12},
            "HitBox2D":{"AttachParent":"Capsule","ComponentTags":["HitBox2D"],"CapsuleRadius":12},
            "HurtBox":{"AttachParent":"Capsule"},
            "Comp_Actor_Destructible":{"IsProjectile":true}
        }
    });
    let source = json!({"bodies":{PARENT:shot, CHILD_ROLE:shot, "@body:2":{"settings":{},"components":{}}}});
    serde_json::from_value::<Objects>(source).unwrap().install(d).unwrap();
}

fn group(child: &str, count: usize) -> Spread {
    let launches = (0..count).map(|i| Launch { degrees: [30., -30., 0.][i % 3], rise: 0. }).collect();
    Spread { child: child.into(), launches }
}

fn radial() -> Blast {
    Blast { radius: 90., direction: [0., 1.], hit: [("Damage".into(), Value::Num(4.))].into() }
}

#[test]
fn validate_before_compiling_any_part_of_a_role() {
    let mut d = crate::package::body(ID, Default::default());
    bodies(&mut d);
    for role in ["@body:2", "@shot:3", "@shot:1#mod.x.y", "Foreign_C"] {
        assert!(install(&mut d, role, None, vec![radial()]).is_err());
        assert!(install(&mut d, PARENT, Some(group(role, 1)), vec![]).is_err());
    }
    for n in [0, MAX_CHILDREN + 1] {
        assert!(install(&mut d, PARENT, Some(group(CHILD_ROLE, n)), vec![]).is_err());
    }
    let mut bad = group(CHILD_ROLE, 1);
    bad.launches[0].degrees = f64::NAN;
    assert!(install(&mut d, PARENT, Some(bad), vec![]).is_err());
    let mut hit = radial();
    hit.hit.insert("Damage".into(), Value::Num(-1.));
    for invalid in [
        vec![hit],
        vec![Blast { radius: 0., ..radial() }],
        vec![Blast { direction: [0., 0.], ..radial() }],
        vec![radial(); MAX_BLASTS + 1],
    ] {
        assert!(install(&mut d, PARENT, Some(group(CHILD_ROLE, 3)), invalid).is_err());
        assert!(!d.fighter.actors.as_ref().unwrap()[PARENT].p.contains_key(CHILD));
    }
    install(&mut d, PARENT, Some(group(CHILD_ROLE, 3)), vec![radial()]).unwrap();
    scope(&mut d).unwrap();
    let actors = d.fighter.actors.unwrap();
    assert_eq!(actors["@shot:0#mod.test.spread"].p[CHILD].as_str(), Some("@shot:1#mod.test.spread"));
}

#[test]
fn launch_applies_signed_rotation_before_the_spawner_mirrors() {
    for vx in [-1., 1.] {
        let (up, speed) = launch(vx, 0., 30.);
        let (down, _) = launch(vx, 0., -30.);
        assert_eq!(speed, 1.);
        assert_eq!(up[1], down[1]);
        assert!(up[2].unwrap() > 0.);
        assert_eq!(up[2], Some(-down[2].unwrap()));
        assert_eq!(launch(vx, 0., 0.).0, [Some(0.), Some(1.), Some(0.)]);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn child_order_limit_credit_and_single_blast_survive_rewind() {
    use crate::{
        InputState, MatchSetup,
        actors::{Projectile, ProjectileClass, projectile::Origin},
        package::{Definition, full::entities::ScriptedShot, lab_world},
        setup::MatchPlayer,
        snapshot::SnapshotRing,
        state::hash_of,
    };
    use std::sync::Arc;
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let ids = [ID, "mod.test.peer"];
    let mut defs = ids.map(|id| Definition::new(id, Default::default()).unwrap());
    for def in &mut defs {
        let d = Arc::make_mut(&mut def.0);
        bodies(d);
        for role in [PARENT, CHILD_ROLE] {
            install(d, role, Some(group(CHILD_ROLE, 3)), vec![radial()]).unwrap();
        }
        scope(d).unwrap();
    }
    let players = ids.map(|id| MatchPlayer { character: Some(id.into()), ..Default::default() }).into();
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &defs).unwrap();
    for _ in 0..90 {
        w.step(&[InputState::default(); 2]);
        w.events.clear();
    }
    // Both players have matching slot numbers. The reflected parent's
    // creator supplies the class and origin while the opponent gets credit.
    let (creator, owner) = (w.players[0], w.players[1]);
    let cls = w.lit("@shot:0#mod.test.spread");
    let child = w.lit("@shot:1#mod.test.spread");
    let mut p = Projectile::new(cls, ProjectileClass::ScriptedShot, Some(owner), w.fighter(owner).id, 1);
    let mut s = ScriptedShot::new(creator, 0);
    s.origin = Some(Origin { creator: w.fighter(creator).id, cast: 19, ..Default::default() });
    p.ext = ProjectileExt::ScriptedShot(Box::new(s));
    p.y = 400.;
    p.vx = 100.;
    p.max_speed = 200.;
    let id = w.actors.projectiles.insert(p);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let run = |w: &mut World| {
        assert!(emit(w, id));
        assert!(!emit(w, id));
        let rows: Vec<_> = w.actors.projectiles.iter().filter(|(_, p)| p.cls == child && !p.dead).collect();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].1.vy < 0.);
        assert_eq!(rows[1].1.vy, 0.);
        for (_, p) in &rows {
            let ProjectileExt::ScriptedShot(s) = &p.ext else { panic!("missing child state") };
            assert!(s.child);
            assert_eq!(s.entity.creator, creator);
            assert_eq!(s.origin.as_ref().unwrap().cast, 19);
            assert_eq!(p.owner, Some(owner));
        }
        let next = rows[0].0;
        assert!(!emit(w, next));
        let b = &w.fighter(creator).body;
        let (x, y) = (b.x, b.y);
        let p = w.actors.projectiles.get_mut(id).unwrap();
        (p.x, p.y) = (x, y);
        p.dead = true;
        assert!(!blast(w, id, 1, None));
        let mut blocked = w.clone();
        assert!(blast(&mut blocked, id, 0, Some(crate::actors::ActorRef::Fighter(creator))));
        assert_eq!(blocked.fighter(creator).stats.damage, 0.);
        assert!(blast(w, id, 0, None));
        assert!(w.fighter(creator).stats.damage > 0.);
        assert_eq!(w.fighter(owner).stats.damage, 0.);
        let hash = hash_of(w);
        assert!(!blast(w, id, 0, None));
        assert_eq!(hash_of(w), hash);
        hash
    };
    let after = run(&mut w);
    assert!(ring.load(0, &mut w));
    assert_eq!(run(&mut w), after);
}
