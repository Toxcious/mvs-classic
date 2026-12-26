//! Aerial down special into the racket. The first two children start 10 cm
//! higher than the third and can miss the hitframe that split their parent.
#![cfg(feature = "package-parity")]

use mvs_data::GameData;
use mvs_sim::{
    InputState, MatchSetup, World, actors::ActorRef, input::NO_INPUT, setup::MatchPlayer, snapshot::SnapshotRing,
    state::hash_of,
};
use std::sync::Arc;

const PARENT: &str = "Dynamite_SpawnedActor_C";
const CHILD: &str = "CantSplitDynamite_SpawnedActor_C";

fn native(data: Arc<GameData>, perk: bool) -> World {
    let mut tom = MatchPlayer { character: Some("tomandjerry".into()), team: Some(0), ..Default::default() };
    if perk {
        tom.perks.push("Perk_TomAndJerry_DynamiteSplit".into());
    }
    let other = MatchPlayer { character: Some("shaggy".into()), team: Some(1), ..Default::default() };
    let mut w = World::new(data, 1, &MatchSetup { players: vec![tom, other], ..Default::default() }).unwrap();
    for _ in 0..400 {
        step(&mut w, NO_INPUT);
    }
    w
}

fn step(w: &mut World, input: InputState) {
    w.step(&[input, NO_INPUT]);
    w.events.clear();
}

#[derive(Clone, Copy, Debug)]
struct Swing {
    jump: u32,
    wait: u32,
}

impl Swing {
    fn input(self, tick: u32) -> InputState {
        if tick < self.jump {
            return InputState { jump: true, ..NO_INPUT };
        }
        if tick == self.jump {
            return InputState { y: -1., special: true, ..NO_INPUT };
        }
        let first = self.jump + 1 + self.wait;
        InputState { attack: (first..first + 24).contains(&tick) && (tick - first).is_multiple_of(4), ..NO_INPUT }
    }
}

#[derive(Debug, PartialEq)]
struct Split {
    ordinal: i32,
    reflected: bool,
    velocity: [f32; 2],
}

fn children(w: &World, child: &str, first: i32) -> Vec<Split> {
    let owner = w.players[0];
    let listed = &w.fighter(owner).items.spawned_actors;
    w.actors
        .projectiles
        .iter()
        .filter(|(_, p)| !p.dead && w.names.str(p.cls) == child)
        .map(|(id, p)| {
            assert_eq!(p.owner, Some(owner));
            let reflected = p.reflect.as_ref().is_some_and(|r| r.unlisted);
            assert_eq!(!listed.contains(&ActorRef::Projectile(id)), reflected);
            Split { ordinal: p.seq - first, reflected, velocity: [p.vx, p.vy] }
        })
        .collect()
}

fn replay(mut w: World, swing: Swing, tick: u32) {
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(tick, &w);
    let mut expected = Vec::new();
    for t in tick..tick + 9 {
        step(&mut w, swing.input(t));
        expected.push(hash_of(&w));
    }
    assert!(ring.load(tick, &mut w));
    for (t, hash) in (tick..).zip(expected) {
        step(&mut w, swing.input(t));
        assert_eq!(hash_of(&w), hash, "{swing:?} replay tick {t}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn racket_reflects_new_children_before_the_next_spawn_limit() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = Arc::new(GameData::load(&store, &["tomandjerry", "shaggy"], "trainingroomsmall").unwrap());
    let base = native(data.clone(), true);
    let mut seen = [false; 2];
    let mut counts = [0; 4];
    for jump in [10, 4, 6, 8, 12, 14, 16, 18, 20, 22] {
        for wait in (12..=48).chain(0..12) {
            let swing = Swing { jump, wait };
            let mut w = base.clone();
            for tick in 0..jump + 1 + wait + 65 {
                let first = w.actors.actor_seq;
                let parent = w.actors.projectiles.iter().any(|(_, p)| !p.dead && w.names.str(p.cls) == PARENT);
                step(&mut w, swing.input(tick));
                if w.actors.actor_seq == first {
                    continue;
                }
                let v = children(&w, CHILD, first);
                if v.is_empty() {
                    continue;
                }
                assert!(parent && !w.actors.projectiles.iter().any(|(_, p)| !p.dead && w.names.str(p.cls) == PARENT));
                assert_eq!(w.actors.actor_seq - first, 3, "{swing:?} tick {tick}");
                counts[v.len()] += 1;
                let class = match &v[..] {
                    [a, b] if [a.ordinal, b.ordinal] == [1, 2] && b.reflected => 0,
                    [a, b, c] if [a.ordinal, b.ordinal, c.ordinal] == [0, 1, 2] && v.iter().all(|s| s.reflected) => 1,
                    _ => {
                        if counts[v.len()] == 1 {
                            eprintln!("other outcome: {swing:?} tick {tick} {v:?}");
                        }
                        break;
                    }
                };
                if seen[class] {
                    break;
                }
                eprintln!("{swing:?} tick {tick} {v:?}");
                let evicted = w.actors.gone_motion.iter().any(|g| g.tick == w.flow.tick && g.seq == first);
                assert_eq!(evicted, v.len() == 2);
                if let [up, down, middle] = &v[..] {
                    assert!(up.velocity[1] > middle.velocity[1] && middle.velocity[1] > down.velocity[1], "{v:?}");
                }
                let mut matched = base.clone();
                for t in 0..tick {
                    step(&mut matched, swing.input(t));
                }
                replay(matched, swing, tick);
                let mut plain = native(data.clone(), false);
                let mut reflected = false;
                for t in 0..tick + 9 {
                    step(&mut plain, swing.input(t));
                    for (_, p) in plain.actors.projectiles.iter() {
                        assert_ne!(plain.names.str(p.cls), CHILD);
                        reflected |= plain.names.str(p.cls) == PARENT && p.reflect.as_ref().is_some_and(|r| r.unlisted);
                    }
                }
                assert!(reflected, "the racket must still reflect the parent without the perk");
                seen[class] = true;
                if seen == [true; 2] {
                    return;
                }
                break;
            }
        }
    }
    panic!("observed [first evicted, all reflected] = {seen:?}, cases by live child count {counts:?}");
}
