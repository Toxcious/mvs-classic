//! Interrupt the same move with and without notify cleanup. The attached
//! projectile never touches an opponent, so only its declared end can remove it.
use mvs_anim::montage::PROXY_NONE;
use mvs_sim::{
    MatchSetup, World,
    actors::ProjectileClass,
    events::Event,
    fighter::anim::{start_montage, stop_montage},
    input::NO_INPUT,
    package::{Definition, lab_world, reference_source},
    setup::MatchPlayer,
    snapshot::SnapshotRing,
    state::hash_of,
};
use serde_json::Value;

const MOVE: &str = "Shaggy_Start_Ally_GroundNeutralSpecial_Montage";

fn miss(w: &mut World) {
    w.step(&[NO_INPUT; 2]);
    assert!(!w.events.iter().any(|e| matches!(e, Event::Hit { .. })));
    w.events.clear();
}

#[test]
#[ignore = "needs MVS_STORE"]
fn attached_burst_ends_on_interrupt_or_at_its_own_deadline() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    if store.kind(mvs_data::KIND).unwrap().has(mvs_data::path::BUFF_DEFAULTS) {
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    }
    let (source, samples) = reference_source(&data.chars["shaggy"]);
    let setup = MatchSetup {
        players: [super::ID, "shaggy"]
            .map(|id| MatchPlayer { character: Some(id.into()), ..Default::default() })
            .into(),
        ..Default::default()
    };
    for timed in [false, true] {
        let mut fields: Value = serde_json::from_slice(&source).unwrap();
        if timed {
            fields["objects"]["bodies"]["@burst"]["settings"]["MaxLifetime"] = 0.125.into();
            let notes = fields["timeline"]["montages"][MOVE]["notifies"].as_array_mut().unwrap();
            let spawn = notes.iter_mut().find(|n| n["p"]["ActorClass"] == "@burst").unwrap();
            spawn["p"]["DestroyAllActorsOnNotifyEnd"] = false.into();
        }
        let def = Definition::new(super::ID, Default::default())
            .unwrap()
            .with_simulation(&serde_json::to_vec(&fields).unwrap(), &samples)
            .unwrap();
        let mut w = lab_world(data.clone(), 7, &setup, &[def]).unwrap();
        for _ in 0..90 {
            miss(&mut w);
        }
        let owner = w.players[0];
        for (f, x) in [(owner, 0.), (w.players[1], -680.)] {
            let b = &mut w.fighter_mut(f).body;
            b.x = x;
            b.prev_x = x;
        }
        let name = w.lit(MOVE);
        start_montage(&mut w, owner, name, &PROXY_NONE, None);
        let id = (0..120)
            .find_map(|_| {
                miss(&mut w);
                w.actors
                    .projectiles
                    .iter()
                    .find_map(|(id, p)| (p.class == ProjectileClass::ChargeBurst && !p.dead).then_some(id))
            })
            .expect("attached burst");
        let shot = w.actors.projectiles.get(id).unwrap();
        assert!(shot.attached && shot.owner == Some(owner));
        // 0.125 seconds elapse after eight 60 Hz ticks plus the spawn tick.
        assert_eq!(shot.life_ticks, if timed { 9 } else { 0 });
        let remaining = if timed { shot.life_ticks - shot.age } else { 1 };
        assert!(!timed || remaining > 1);
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(0, &w);
        let run = |w: &mut World| {
            let m = &w.fighter(owner).montages.montage.as_ref().unwrap().montage;
            assert_eq!(m.name, name);
            stop_montage(w, owner, Some(0.), None);
            for tick in 1..=remaining {
                miss(w);
                let live = w.actors.projectiles.get(id).is_some_and(|p| !p.dead);
                assert_eq!(live, tick < remaining, "timed={timed}, tick={tick}");
            }
            hash_of(w)
        };
        let hash = run(&mut w);
        assert!(ring.load(0, &mut w));
        assert_eq!(hash, run(&mut w));
    }
}
