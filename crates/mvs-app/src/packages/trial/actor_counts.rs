//! Check the trial's first-slot actor count against both live arenas, then
//! restore the states on either side of the spawn.
use super::observe::observe;
use crate::packages::tests::reference_world;
use mvs_sim::{
    InputState, World,
    actors::{ProjectileClass, WorldActorClass},
    combat::defense::enable_rage,
    fighter,
    input::{Dir, NO_INPUT},
    snapshot::SnapshotRing,
    state::hash_of,
};

#[test]
#[ignore = "needs MVS_STORE"]
fn full_actor_counts_survive_rewind() {
    let mut start = reference_world("observe-actors");
    for _ in 0..90 {
        start.step(&[NO_INPUT; 2]);
        start.events.clear();
    }

    // Both throws use the same down special as the ground wave. Removing the
    // held object selects the wave. The opponent's throw is a negative control.
    for (slot, charged, shot) in [
        (0, false, Some(ProjectileClass::HealingThrow)),
        (0, true, Some(ProjectileClass::HeavyHealingThrow)),
        (0, true, None),
        (1, false, Some(ProjectileClass::ShaggySandwichProjectile)),
    ] {
        let mut w = start.clone();
        let owner = w.players[slot];
        for (f, x) in [(owner, 0.), (w.players[1 - slot], -680.)] {
            let body = &mut w.fighter_mut(f).body;
            body.x = x;
            body.prev_x = x;
            body.facing_dir = if f == owner { 1. } else { -1. };
        }
        if shot.is_none() {
            let tag = w.lit("RockMesh");
            fighter::unequip_object(&mut w, owner, tag);
        }
        if charged {
            enable_rage(&mut w, owner, false);
        }
        w.events.clear();
        let before = observe(&w, None);
        assert_eq!(before["actors"], 0);
        assert_eq!(before["projectiles"], 0);
        let mut ring = SnapshotRing::new(2, &w);
        ring.save(0, &w);
        let advance = |w: &mut World, tick: usize| {
            let mut input = [NO_INPUT; 2];
            if tick == 0 {
                input[slot] = InputState { special: true, atk_dir: Some(Dir::Down), ..NO_INPUT };
            }
            w.step(&input);
            w.events.clear();
        };
        let spawned = (0..210)
            .find(|&tick| {
                advance(&mut w, tick);
                match shot {
                    Some(class) => {
                        w.actors.projectiles.iter().any(|(_, p)| !p.dead && p.owner == Some(owner) && p.class == class)
                    }
                    None => w
                        .actors
                        .actors
                        .iter()
                        .any(|(_, a)| !a.dead && a.owner == owner && a.class == WorldActorClass::GroundWave),
                }
            })
            .unwrap_or_else(|| panic!("no live actor for slot {slot}, shot {shot:?}"));
        let live = observe(&w, None);
        assert_eq!(live["actors"], usize::from(slot == 0), "slot {slot}, shot {shot:?}");
        assert_eq!(live["projectiles"], usize::from(shot.is_some()), "slot {slot}, shot {shot:?}");
        let hash = hash_of(&w);
        ring.save(1, &w);

        assert!(ring.load(0, &mut w));
        assert_eq!(observe(&w, None), before);
        for tick in 0..=spawned {
            advance(&mut w, tick);
        }
        assert_eq!(hash_of(&w), hash);
        assert_eq!(observe(&w, None), live);
        assert!(ring.load(0, &mut w));
        assert!(ring.load(1, &mut w));
        assert_eq!(hash_of(&w), hash);
        assert_eq!(observe(&w, None), live);
    }
}
