//! Tom and Jerry paths no trace match runs: a Jerry gone from the World that a projectile's hit set still names (kept
//! in `gone_actors` and written whole, as the oracle writes the object), a pack of the class data in a fighter's
//! override packs (written as `{static: "object"}`), and Taz's chomp on the mouse trap (its carry hooks).
//! Unverified: no oracle probe of the same World was run; the asserts are the oracle's record rules, and for the trap
//! the build's graphs (Buff_C015HitProjectile @674-1322, MouseTrap_SpawnedActor @3894).

use mvs_sim::actors::ActorRef;
use mvs_sim::chars::tom_and_jerry::jerry::spawn_jerry;
use mvs_sim::fighter::anim::OverridePack;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

fn player(c: &str) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() }
}

#[test]
fn a_dead_jerry_a_hit_set_names_is_kept_and_written_whole() {
    let setup = MatchSetup { players: vec![player("tomandjerry"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let (t, s) = (h.fighter(0), h.fighter(1));
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let (x, y) = (h.w.fighter(t).body.x, h.w.fighter(t).body.y + 300.0);
    let j = spawn_jerry(&mut h.w, t, x, y, 0.0, 0.0, false, 0.0).expect("Jerry spawns");
    let sandwich = h.w.lit("ShaggySandwichProjectile_C");
    let p =
        comp_spawn_projectile(&mut h.w, s, sandwich, x + 900.0, y, [Some(0.0), Some(0.0), Some(0.0)], 0.0, 0.0, None)
            .expect("a projectile spawns");
    h.w.actors.projectiles.get_mut(p).expect("it lives").hit_actors.insert(ActorRef::Actor(j));
    h.w.actors.actors.get_mut(j).expect("Jerry lives").dead = true;
    h.step(&[NO_INPUT, NO_INPUT]);
    assert!(h.w.actors.actors.get(j).is_none(), "the dead Jerry left the list");
    assert!(h.w.actors.gone_actors.iter().any(|(g, _)| *g == j), "the hit set keeps him");
    let text = format!("{:?}", h.record());
    assert!(text.contains("Jerry_SpawnedActor_C"), "the record writes the object whole");
    h.step(&[NO_INPUT, NO_INPUT]);
    h.w.actors.projectiles.get_mut(p).expect("it lives").hit_actors.clear();
    h.step(&[NO_INPUT, NO_INPUT]);
    assert!(h.w.actors.gone_actors.is_empty(), "nothing names him now");
}

#[test]
fn a_pack_of_the_class_data_is_written_as_static() {
    let setup = MatchSetup { players: vec![player("tomandjerry"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let t = h.fighter(0);
    h.step(&[NO_INPUT, NO_INPUT]);
    h.w.fighter_mut(t).branching.override_packs =
        Some(vec![OverridePack { priority: 0.0, overrides: Vec::new(), from_data: true }]);
    let text = format!("{:?}", h.record());
    assert!(text.contains("\"static\""), "a data pack is written by its kind alone");
}

/// BPI_SetMobilityToStationary on a Jerry (a reflect's pause, Marvin's bubble or reverse): the root's count holds his
/// ProjectileMovement still until the last release, and the record writes the count and the mobility in his rest.
#[test]
fn a_stationary_jerry_holds_his_place() {
    use mvs_sim::combat::holds::set_mobility_to_stationary;
    let setup = MatchSetup { players: vec![player("tomandjerry"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let t = h.fighter(0);
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let (x, y) = (h.w.fighter(t).body.x, h.w.fighter(t).body.y + 600.0);
    let j = spawn_jerry(&mut h.w, t, x, y, 800.0, 0.0, false, 0.0).expect("Jerry spawns");
    h.step(&[NO_INPUT, NO_INPUT]);
    let a = ActorRef::Actor(j);
    set_mobility_to_stationary(&mut h.w, a, true);
    set_mobility_to_stationary(&mut h.w, a, true);
    let at = format!("{:?}", h.record());
    assert!(at.contains("stationaryCount"), "the record writes the count");
    let place = |h: &harness::Harness| mvs_sim::actors::world_actor::actor_place(&h.w, a).expect("Jerry lives");
    let before = place(&h);
    h.step(&[NO_INPUT, NO_INPUT]);
    assert_eq!(place(&h), before, "a Stationary root holds his place");
    set_mobility_to_stationary(&mut h.w, a, false);
    h.step(&[NO_INPUT, NO_INPUT]);
    assert_eq!(place(&h), before, "the count is still above 0");
    set_mobility_to_stationary(&mut h.w, a, false);
    let wa = h.w.actors.actors.get(j).expect("Jerry lives");
    assert_eq!((wa.mobility, wa.stationary_count), (None, None));
    h.step(&[NO_INPUT, NO_INPUT]);
    assert_ne!(place(&h), before, "Movable again, he moves");
}

/// Taz's chomp on an enemy trap at rest on the floor in front of him: Buff_C015HitProjectile takes it
/// (SpawnedActorParent, ProjectileAttackType 0): its collision off, its bodies, ProjectileCollision and volume gone, so
/// even armed it does not snap on Taz; the shrink carries it to him though it is attached to the floor, the timeline's
/// end destroys it and the ability's ammo is back (UpdateAbilityAmmo(3, 1)).
#[test]
fn tazs_chomp_eats_an_enemy_trap() {
    use mvs_anim::montage::PROXY_NONE;
    use mvs_sim::actors::world_actor::WorldActorState;
    use mvs_sim::chars::tom_and_jerry::trap::MouseTrap;
    use mvs_sim::combat::elem::ElemExt;
    use mvs_sim::events::NotifyRef;
    use mvs_sim::fighter::anim::montages::start_montage;
    use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
    use mvs_sim::fighter::moves::V2;
    use mvs_sim::names::Name;
    use mvs_sim::world::spawning::spawn_world_actor;

    let players = vec![
        MatchPlayer { character: Some("taz".into()), team: Some(0), ..MatchPlayer::default() },
        MatchPlayer { character: Some("tomandjerry".into()), team: Some(1), ..MatchPlayer::default() },
    ];
    let Some(mut h) = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1) else { return };
    for _ in 0..40 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let (taz, tom) = (h.fighter(0), h.fighter(1));
    for (f, x) in [(taz, -800.0), (tom, -650.0)] {
        let b = &mut h.w.fighter_mut(f).body;
        (b.x, b.prev_x) = (x, x);
    }
    h.w.fighter_mut(taz).body.facing_dir = 1.0;
    h.step(&[NO_INPUT, NO_INPUT]);
    let at = V2 { x: h.w.fighter(taz).body.x + 150.0, y: mvs_sim::fighter::actor_y(&h.w, taz) };
    let r = SpawnRequest {
        cls: h.w.lit("MouseTrap_SpawnedActor_C"),
        n: NotifyRef { montage: Name::NONE, index: 0 },
        attack_id: h.w.fighter(tom).decay.attack_count,
        foreign: Foreign::None,
        copy: None,
        charge: None,
        aim: None,
        props: Some(std::sync::Arc::new(mvs_data::value::Props::new())),
        instigator: None,
        origin: Some(at),
    };
    let t = spawn_world_actor(&mut h.w, tom, &r).expect("the trap spawns");
    let b = &mut h.w.fighter_mut(tom).body;
    (b.x, b.prev_x) = (-100.0, -100.0);
    let trap = |h: &harness::Harness| -> Option<MouseTrap> {
        match &h.w.actors.actors.get(t).filter(|a| !a.dead)?.state {
            WorldActorState::MouseTrap(s) => Some(MouseTrap {
                x: s.x,
                y: s.y,
                attached: s.attached,
                no_collision: s.no_collision,
                sprung: s.sprung,
                has_hit: s.has_hit,
                trigger_gate: s.trigger_gate,
                ..MouseTrap::default()
            }),
            _ => None,
        }
    };
    let s = trap(&h).expect("the trap lives");
    assert!(s.attached && !s.trigger_gate, "attached to the floor, not armed yet");
    // lifted level with Taz, where his detectors reach (still attached: the eat moves it all the same)
    if let Some(WorldActorState::MouseTrap(s)) = h.w.actors.actors.get_mut(t).map(|a| &mut a.state) {
        (s.x, s.y) = (at.x, at.y);
    }
    h.w.fighter_mut(taz).abilities.abilities[3].ammo = 0.0;
    let m = h.w.lit("C015_Eat_Ground_Montage2");
    start_montage(&mut h.w, taz, m, &PROXY_NONE, None);
    let eaten = |h: &harness::Harness| {
        let elem = h.w.actors.actors.get(t).and_then(|a| a.elem.as_ref());
        elem.is_some_and(|e| {
            e.buffs.iter().any(|b| matches!(b.ext, ElemExt::C015HitProjectile(x) if x.act == Some(true)))
        })
    };
    let mut n = 0;
    while !eaten(&h) {
        n += 1;
        assert!(n < 70 && trap(&h).is_some_and(|s| !s.has_hit), "the chomp eats the trap before it snaps");
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    assert_eq!(h.w.fighter(taz).abilities.abilities[3].ammo, 1.0, "UpdateAbilityAmmo(3, 1)");
    let s = trap(&h).expect("the trap lives");
    assert!(s.no_collision, "SetActorEnableCollision(false)");
    let mut d = (s.x - h.w.fighter(taz).body.x).abs();
    let mut bodies = Vec::new();
    for k in 1..=20 {
        // armed now, with Taz in reach: still no snap
        if let Some(WorldActorState::MouseTrap(s)) = h.w.actors.actors.get_mut(t).map(|a| &mut a.state) {
            s.trigger_gate = true;
        }
        h.step(&[NO_INPUT, NO_INPUT]);
        let Some(s) = trap(&h) else {
            assert!(k > 2, "the shrink takes its time: gone at tick {k}");
            return;
        };
        assert!(!s.sprung && !s.has_hit, "tick {k}: no snap while eaten");
        let gap = (s.x - h.w.fighter(taz).body.x).abs();
        assert!(gap < d, "tick {k}: the shrink carries it to Taz ({gap} after {d})");
        d = gap;
        bodies.clear();
        let hooks = match h.w.registry.actors.get("MouseTrap_SpawnedActor_C").map(|e| &e.hooks) {
            Some(mvs_sim::registry::entries::ActorHooks::World(k)) => *k,
            _ => panic!("the trap's entry"),
        };
        (hooks.bodies.expect("its bodies hook"))(&h.w, t, &mut bodies);
        assert!(bodies.is_empty(), "tick {k}: no body while eaten");
        assert!((hooks.hurt_box.expect("its hurt box hook"))(&h.w, t).is_none(), "tick {k}: no ProjectileCollision");
    }
    panic!("the trap is still there after 20 ticks");
}

/// The trap's root Capsule is in the store's merged class data (SpawnedActorParent's) and is a body of its own:
/// OverlapAllDynamic, WorldDynamic, 22 / 44.
#[test]
fn the_traps_root_capsule_is_a_world_dynamic_body() {
    use mvs_sim::events::NotifyRef;
    use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
    use mvs_sim::fighter::moves::V2;
    use mvs_sim::names::Name;
    use mvs_sim::world::spawning::spawn_world_actor;

    let setup = MatchSetup { players: vec![player("tomandjerry"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let t = h.fighter(0);
    h.step(&[NO_INPUT, NO_INPUT]);
    let at = V2 { x: h.w.fighter(t).body.x, y: h.w.fighter(t).body.y + 800.0 };
    let r = SpawnRequest {
        cls: h.w.lit("MouseTrap_SpawnedActor_C"),
        n: NotifyRef { montage: Name::NONE, index: 0 },
        attack_id: 0,
        foreign: Foreign::None,
        copy: None,
        charge: None,
        aim: None,
        props: Some(std::sync::Arc::new(mvs_data::value::Props::new())),
        instigator: None,
        origin: Some(at),
    };
    let id = spawn_world_actor(&mut h.w, t, &r).expect("the trap spawns");
    let hooks = match h.w.registry.actors.get("MouseTrap_SpawnedActor_C").map(|e| &e.hooks) {
        Some(mvs_sim::registry::entries::ActorHooks::World(k)) => *k,
        _ => panic!("the trap's entry"),
    };
    let mut out = Vec::new();
    (hooks.bodies.expect("its bodies hook"))(&h.w, id, &mut out);
    let cap = out.iter().find(|b| b.component == h.w.lit("Capsule")).expect("the root Capsule");
    assert_eq!((cap.object_type, cap.r, cap.by - cap.ay), (1, 22.0, 44.0), "WorldDynamic, r 22, half height 44");
    assert_eq!(cap.profile, h.w.lit("OverlapAllDynamic"));
}
