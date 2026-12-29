//! Superman's ice pellet runs its HitBox handler before Buff_Elemental_Ice's ElementalIceOverlap.
//! A friendly actor gains ice. An enemy fire wall loses one stack to the pellet and, unless Iceproof,
//! two more to the passive.

use mvs_sim::actors::projectile::hurt_y;
use mvs_sim::actors::{ActorRef, ProjectileId};
use mvs_sim::combat::BuffClass;
use mvs_sim::combat::elem::elem_of;
use mvs_sim::input::NO_INPUT;
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness::{self, Harness};

/// Use the match's FireSlam loadout. Start both projectiles apart so their first overlap happens
/// only after the test has set the wall's owner and Iceproof status.
fn setup() -> Option<(Harness, ProjectileId)> {
    let mut h = harness::at_baseline("superman-combat", 0)?;
    let superman = h.fighter(0);
    for _ in 0..60 {
        h.step(&[NO_INPUT; 2]);
    }
    let y = h.w.fighter(superman).body.y + 1000.0;
    let still = [Some(0.0); 3];
    let fire = h.w.lit("FireWallHazard_C");
    let ice = h.w.lit("Superman_IceBreath_C");
    let wall = comp_spawn_projectile(&mut h.w, superman, fire, -500.0, y, still, 0.0, 0.0, None).expect("fire wall");
    let pellet = comp_spawn_projectile(&mut h.w, superman, ice, 500.0, y, still, 0.0, 0.0, None).expect("ice pellet");
    h.step(&[NO_INPUT; 2]);

    let p = h.w.actors.projectiles.get(pellet).expect("live pellet");
    let (x, y) = (p.x, p.y);
    let p = h.w.actors.projectiles.get_mut(wall).expect("live wall");
    p.x = x;
    p.y += y - hurt_y(p);
    Some((h, wall))
}

fn drop_elem(h: &mut Harness, id: ProjectileId, c: BuffClass) {
    let st = h.w.actors.projectiles.get_mut(id).unwrap().elem.as_mut().expect("the wall's elementals");
    st.buffs.retain(|b| b.class != c);
}

fn stacks(h: &Harness, id: ProjectileId, c: BuffClass) -> Option<i32> {
    elem_of(&h.w, ActorRef::Projectile(id), c).map(|b| b.stacks)
}

#[test]
fn a_same_team_actor_gets_elemental_ice() {
    let Some((mut h, wall)) = setup() else { return };
    // (its Elemental_Fire stays: a fire wall without it ends)
    drop_elem(&mut h, wall, BuffClass::BuffElementalIceproof);
    assert_eq!(stacks(&h, wall, BuffClass::BuffElementalIce), None);
    h.step(&[NO_INPUT; 2]);
    assert_eq!(stacks(&h, wall, BuffClass::BuffElementalIce), Some(1), "ElementalIceOverlap @1375");
}

#[test]
fn an_enemy_actor_with_elemental_fire_loses_two_more() {
    let Some((mut h, wall)) = setup() else { return };
    let shaggy = h.fighter(1);
    let superman = h.fighter(0);
    drop_elem(&mut h, wall, BuffClass::BuffElementalIceproof);
    {
        let p = h.w.actors.projectiles.get_mut(wall).unwrap();
        p.owner = Some(shaggy);
        p.lookup_fighter = Some(superman); // its class data stays Superman's
    }
    let before = stacks(&h, wall, BuffClass::BuffElementalFire).expect("the wall's fire");
    assert!(before > 3, "enough stacks to see both removals: {before}");
    h.step(&[NO_INPUT; 2]);
    assert_eq!(
        stacks(&h, wall, BuffClass::BuffElementalFire),
        Some(before - 3),
        "the class's 1 (@1424), then the elemental's 2 (@1170)"
    );
}

#[test]
fn an_iceproof_enemy_wall_loses_only_the_class_stack() {
    let Some((mut h, wall)) = setup() else { return };
    let shaggy = h.fighter(1);
    let superman = h.fighter(0);
    {
        let p = h.w.actors.projectiles.get_mut(wall).unwrap();
        p.owner = Some(shaggy);
        p.lookup_fighter = Some(superman);
    }
    let before = stacks(&h, wall, BuffClass::BuffElementalFire).expect("the wall's fire");
    h.step(&[NO_INPUT; 2]);
    assert_eq!(stacks(&h, wall, BuffClass::BuffElementalFire), Some(before - 1), "Iceproof: ElementalIceOverlap @666");
}
