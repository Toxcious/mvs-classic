//! Marvin's bubble no trace match runs (`chars/marvin/bubble.rs`): a bubble of Marvin's over a projectile of Shaggy's
//! (the other team): the capture (a reflect, the scale, Buff_C018BubbledProjectile with its carry), the held actor
//! riding the bubble, and the release when the bubble ends (the buff ended, the collision back); a projectile no one
//! owns caught the same way, and The Court's idle ball, which no bubble meets and which is not viable for it.
//! Unverified: no oracle probe of the same World was run; the asserts are the oracle's rules, not its printed values.

use mvs_sim::actors::{ActorRef, ProjectileExt, ProjectileId};
use mvs_sim::chars::marvin::bubble::BubbledExt;
use mvs_sim::chars::marvin::reverse::reverse_projectiles;
use mvs_sim::combat::elem::ElemExt;
use mvs_sim::input::NO_INPUT;
use mvs_sim::registry::ActorHooks;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::{comp_spawn_projectile, destroy_projectile};
use mvs_sim_trace::harness;

fn player(c: &str) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() }
}

#[test]
fn a_bubble_holds_an_enemy_projectile_and_lets_it_go() {
    let setup = MatchSetup { players: vec![player("marvin"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let (m, s) = (h.fighter(0), h.fighter(1));
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let sandwich = h.w.lit("ShaggySandwichProjectile_C");
    let bubble = h.w.lit("C018BubbleProj_C");
    let (x, y) = (h.w.fighter(s).body.x, h.w.fighter(s).body.y + 700.0);
    let held = comp_spawn_projectile(&mut h.w, s, sandwich, x, y, [Some(0.0), Some(0.0), Some(0.0)], 0.0, 0.0, None)
        .expect("Shaggy's projectile spawns");
    let b = comp_spawn_projectile(&mut h.w, m, bubble, x, y, [Some(0.0), Some(0.0), Some(0.0)], 0.0, 0.0, None)
        .expect("the bubble spawns");
    let bubbled = |h: &harness::Harness| -> Option<BubbledExt> {
        let p = h.w.actors.projectiles.get(held)?;
        p.elem.as_ref()?.buffs.iter().find_map(|b| match b.ext {
            ElemExt::C018Bubbled(e) => Some(e),
            _ => None,
        })
    };
    let mut caught = false;
    for _ in 0..20 {
        h.step(&[NO_INPUT, NO_INPUT]);
        if h.w
            .actors
            .projectiles
            .get(b)
            .is_some_and(|p| matches!(&p.ext, ProjectileExt::BubbleProj(e) if e.captured.is_some()))
        {
            caught = true;
            break;
        }
    }
    let state =
        h.w.actors
            .projectiles
            .iter()
            .map(|(_, p)| (h.w.names.str(p.cls).to_owned(), p.x, p.y, p.dead, p.hit_var))
            .collect::<Vec<_>>();
    assert!(caught, "the bubble caught the projectile: {state:?}");
    let ProjectileExt::BubbleProj(e) = &h.w.actors.projectiles.get(b).unwrap().ext else { panic!("a bubble") };
    assert_eq!(e.captured, Some(ActorRef::Projectile(held)));
    assert!(e.has_projectile);
    let seq = h.w.actors.projectiles.get(b).unwrap().seq;
    let ext = bubbled(&h).expect("the Bubbled buff");
    assert_eq!(ext.bubble, Some(seq));
    assert!(ext.activated || ext.wait, "{ext:?}");
    h.step(&[NO_INPUT, NO_INPUT]);
    h.step(&[NO_INPUT, NO_INPUT]);
    let (bx, by) = {
        let p = h.w.actors.projectiles.get(b).unwrap();
        (p.x, p.y)
    };
    let p = h.w.actors.projectiles.get(held).expect("the held projectile");
    if bubbled(&h).is_some_and(|e| e.activated) {
        assert_eq!((p.x, p.y, p.no_collision), (bx, by, true), "it rides the bubble");
    }
    destroy_projectile(&mut h.w, b, false);
    let p = h.w.actors.projectiles.get(held).expect("the held projectile");
    assert!(bubbled(&h).is_none(), "the buff ended with the bubble");
    assert!(!p.no_collision, "the collision is back");
}

/// The bubble's own begin handler (HandleProjectileOverlap @1663), as the projectile pass calls it.
fn begin_overlap(h: &mut harness::Harness, b: ProjectileId, other: ActorRef) {
    let ActorHooks::Projectile(hooks) = &h.w.registry.actors.get("C018BubbleProj_C").expect("entered").hooks else {
        panic!("a projectile's hooks");
    };
    (hooks.hitbox_begin_overlap.expect("its begin handler"))(&mut h.w, b, other);
}

fn captured(h: &harness::Harness, b: ProjectileId) -> Option<ActorRef> {
    match &h.w.actors.projectiles.get(b)?.ext {
        ProjectileExt::BubbleProj(e) => e.captured,
        e => panic!("a bubble: {e:?}"),
    }
}

/// SpawnedActorParent @3249–3594 resumes the timer only after both the bubble and the reversal let go.
#[test]
fn swap_shot_keeps_its_remaining_life_through_reversal_when_the_bubble_pops() {
    let setup = MatchSetup { players: vec![player("marvin"), player("shaggy")], ..MatchSetup::default() };
    for reverse in [false, true] {
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        for _ in 0..10 {
            h.step(&[NO_INPUT; 2]);
        }
        let m = h.fighter(0);
        let bubble = h.w.lit("C018BubbleProj_C");
        let swap = h.w.lit("C018SwapProjectile_C");
        let y = h.w.fighter(m).body.y + 600.0;
        let dir = [Some(0.0), Some(1.0), Some(0.0)];
        // At the two montage speeds the shot catches up with less life left than the reversal pause.
        let b = comp_spawn_projectile(&mut h.w, m, bubble, 0.0, y, dir, 600.0, 600.0, None).expect("bubble");
        let shot = comp_spawn_projectile(&mut h.w, m, swap, -610.0, y, dir, 1750.0, 1750.0, None).expect("swap shot");
        let deadline = h.w.actors.projectiles.get(shot).unwrap().life_ticks;
        for _ in 0..deadline {
            h.step(&[NO_INPUT; 2]);
            if captured(&h, b) == Some(ActorRef::Projectile(shot)) {
                break;
            }
        }
        assert_eq!(captured(&h, b), Some(ActorRef::Projectile(shot)));
        let p = h.w.actors.projectiles.get(shot).unwrap();
        let left = deadline - p.age;
        assert!(left > 0 && p.no_collision && p.life_ticks == 0);
        if reverse {
            reverse_projectiles(&mut h.w, m);
        }
        destroy_projectile(&mut h.w, b, false);
        let p = h.w.actors.projectiles.get(shot).expect("released shot");
        assert!(!p.no_collision);
        assert_eq!(p.mobility.is_some(), reverse);
        let mut x = p.x;
        let mut moved = 0;
        for _ in 0..2 * deadline {
            h.step(&[NO_INPUT; 2]);
            let Some(p) = h.w.actors.projectiles.get(shot).filter(|p| !p.dead) else { break };
            if p.x != x {
                assert_eq!(p.x < x, reverse);
                moved += 1;
                x = p.x;
            }
        }
        assert_eq!(moved, left, "remaining flight ticks with reverse={reverse}");
    }
}

/// A bubble of Marvin's over The Court's ball lying where it fell, which no one owns: its Sphere is off (no
/// CanBeHitWhileIdle), the one body of it the bubble's HitBox profile overlaps (Item and WorldDynamic ignored), so no
/// begin overlap and the ball stays no one's. Were the begin called, HandleProjectileOverlap has no owner gate, but
/// BPI_IsViableForProjectileTweaks refuses the ball: its hit box is off and it is not thrown.
#[test]
fn a_bubble_over_the_courts_idle_ball() {
    let setup = MatchSetup { players: vec![player("marvin"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh_on(&setup, 1, "m010") else { return };
    let m = h.fighter(0);
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let ball = h.w.lit("Item_Basketball_C");
    let it = mvs_sim::world::items::spawn_stage_item(&mut h.w, ball, 300.0, 200.0).expect("the ball");
    for _ in 0..90 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let (x, y) = {
        let i = h.w.actors.items.get(it).filter(|i| !i.dead).expect("the ball lies there");
        assert_eq!((i.owner, i.hurt_radius()), (None, 0.0), "no one's, its Sphere off");
        (i.x, i.y)
    };
    let bubble = h.w.lit("C018BubbleProj_C");
    let b = comp_spawn_projectile(&mut h.w, m, bubble, x, y, [Some(0.0); 3], 0.0, 0.0, None).expect("the bubble");
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
        assert_eq!(captured(&h, b), None, "no begin overlap with the idle ball");
    }
    assert_eq!(h.w.actors.items.get(it).expect("the ball").owner, None);
    begin_overlap(&mut h, b, ActorRef::Item(it));
    assert_eq!(captured(&h, b), None, "not viable: the idle ball's hit box is off");
    assert_eq!(h.w.actors.items.get(it).expect("the ball").owner, None, "not reflected");
}

/// A projectile no one owns (a stage's or an item's) under the bubble's hit box: the projectile pass's begin, no owner
/// gate; its TeamIndex -1 is another team, so it is reflected (made Marvin's) and captured.
#[test]
fn a_bubble_holds_a_projectile_no_one_owns() {
    let setup = MatchSetup { players: vec![player("marvin"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let (m, s) = (h.fighter(0), h.fighter(1));
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let sandwich = h.w.lit("ShaggySandwichProjectile_C");
    let bubble = h.w.lit("C018BubbleProj_C");
    let (x, y) = (h.w.fighter(s).body.x, h.w.fighter(s).body.y + 700.0);
    let held = comp_spawn_projectile(&mut h.w, s, sandwich, x, y, [Some(0.0); 3], 0.0, 0.0, None).expect("spawns");
    let p = h.w.actors.projectiles.get_mut(held).expect("alive");
    (p.owner, p.lookup_fighter) = (None, Some(s)); // as a world-owned one (`lookup`)
    let b = comp_spawn_projectile(&mut h.w, m, bubble, x, y, [Some(0.0); 3], 0.0, 0.0, None).expect("the bubble");
    for _ in 0..20 {
        h.step(&[NO_INPUT, NO_INPUT]);
        if captured(&h, b).is_some() {
            break;
        }
    }
    assert_eq!(captured(&h, b), Some(ActorRef::Projectile(held)), "the bubble caught it");
    assert_eq!(h.w.actors.projectiles.get(held).expect("alive").owner, Some(m), "reflected onto Marvin's team");
}
