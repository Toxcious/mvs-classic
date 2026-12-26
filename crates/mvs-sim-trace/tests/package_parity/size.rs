//! A reflected actor's passive still reads the package that declared the actor.
use mvs_sim::{
    InputState, MatchSetup, World,
    actors::{ActorRef, ProjectileClass},
    combat::{BuffClass, defense::enable_rage, elem, reflect::reflect_projectile},
    fighter::moves::V2,
    input::{Dir, NO_INPUT},
    package::{Definition, lab_world, reference_source},
    setup::MatchPlayer,
    snapshot::SnapshotRing,
    state::hash_of,
};

#[test]
#[ignore = "needs MVS_STORE"]
fn reflected_heavy_keeps_size_after_buff_change() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    if store.kind(mvs_data::KIND).unwrap().has(mvs_data::path::BUFF_DEFAULTS) {
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    }
    let (source, samples) = reference_source(&data.chars["shaggy"]);
    let ids = ["mod.test.reflector", "mod.test.thrower"];
    let package = |id: &str, size: u32| {
        let mut fields: serde_json::Value = serde_json::from_slice(&source).unwrap();
        fields["status"]["size"] = size.into();
        fields["objects"]["bodies"]["@heavy"]["settings"]["CanBeReflected"] = true.into();
        Definition::new(id, Default::default())
            .unwrap()
            .with_simulation(&serde_json::to_vec(&fields).unwrap(), &samples)
            .unwrap()
    };
    // Put the reflector first so the first peer with a size entry is wrong too.
    let setup = MatchSetup {
        players: ids.map(|id| MatchPlayer { character: Some(id.into()), ..Default::default() }).into(),
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[package(ids[0], 3), package(ids[1], 2)]).unwrap();
    let (to, from) = (w.players[0], w.players[1]);
    assert_ne!(w.fighter(to).team.team, w.fighter(from).team.team);
    for _ in 0..90 {
        w.step(&[NO_INPUT; 2]);
    }
    for (f, x, facing) in [(from, 0., 1.), (to, 850., -1.)] {
        let b = &mut w.fighter_mut(f).body;
        b.x = x;
        b.prev_x = x;
        b.facing_dir = facing;
    }
    enable_rage(&mut w, from, false);
    let down = InputState { special: true, atk_dir: Some(Dir::Down), ..NO_INPUT };
    let id = (0..120)
        .find_map(|tick| {
            w.step(&[NO_INPUT, if tick == 0 { down } else { NO_INPUT }]);
            w.actors
                .projectiles
                .iter()
                .find_map(|(id, p)| (!p.dead && p.class == ProjectileClass::HeavyHealingThrow).then_some(id))
        })
        .expect("heavy throw");
    let a = ActorRef::Projectile(id);
    let shot = w.actors.projectiles.get(id).unwrap();
    assert_eq!(shot.owner, Some(from));
    assert_eq!(shot.scale, 2.);
    let (hit, hurt) = (shot.hit_radius, shot.hurt_radius);
    assert!(hit > 0. && hurt > 0.);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let run = |w: &mut World| {
        assert!(reflect_projectile(w, to, a, V2 { x: 1., y: 0. }, None));
        let check = |w: &World, scale, hit, hurt| {
            let p = w.actors.projectiles.get(id).unwrap();
            assert_eq!(p.owner, Some(to));
            assert_eq!((p.scale, p.hit_radius, p.hurt_radius), (scale, hit, hurt));
        };
        check(w, 2., hit, hurt);
        // Adding and ending an unrelated actor buff both recalculate size.
        let cls = w.lit("Buff_Weakened_C");
        let serial = elem::spawn_actor_buff(w, a, cls, 1, 1., true, Some(to)).unwrap();
        check(w, 2., hit, hurt);
        elem::end_actor_buff(w, a, serial);
        check(w, 2., hit, hurt);
        assert!(elem::remove_actor_buff(w, a, BuffClass::PackageSize));
        check(w, 1., hit / 2., hurt / 2.);
        hash_of(w)
    };
    let hash = run(&mut w);
    assert!(ring.load(0, &mut w));
    assert_eq!(hash, run(&mut w));
}
