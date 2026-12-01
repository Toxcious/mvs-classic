//! BoomBox_SpawnedActor's ProjectileCollision (r 32, ProjectileDestructible) as its hurt sphere: an enemy hit with
//! DestroyProjectiles detonates it (ReceiveAnyDamage @3063 -> Detonate @2716), any other does not, and Stripe's saw
//! capsules (Pawn alone) do not meet it. No match hits a boombox. On fresh Worlds; without a store they check nothing.
//! Unverified: no oracle probe exists; the asserts are the build's graphs and data.

use std::sync::Arc;

use indexmap::IndexSet;
use mvs_data::boxes::BoxKind;
use mvs_data::value::{Props, Value};
use mvs_sim::actors::{ActorRef, ProjectileExt, ProjectileId};
use mvs_sim::combat::HitPacket;
use mvs_sim::combat::hit::ActiveHit;
use mvs_sim::combat::melee_actors::melee_projectile_test;
use mvs_sim::combat::phases::hit_spheres;
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::sampled_boxes;
use mvs_sim::input::NO_INPUT;
use mvs_sim::names::Name;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness::{self, Harness};

/// Stripe on team 0 with a boombox high above him, and `enemy` on team 1 and on team 0, ten ticks in.
fn boombox(enemy: &str) -> Option<(Harness, ProjectileId)> {
    let p = |c: &str, t| MatchPlayer { character: Some(c.to_owned()), team: Some(t), ..MatchPlayer::default() };
    let players = vec![p("stripe", 0), p(enemy, 1), p(enemy, 0)];
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1)?;
    for _ in 0..10 {
        step(&mut h);
    }
    let (f, cls) = (h.fighter(0), h.w.lit("BoomBox_SpawnedActor_C"));
    let (x, y) = (h.w.fighter(f).body.x, h.w.fighter(f).body.y + 800.0);
    let id = comp_spawn_projectile(&mut h.w, f, cls, x, y, [Some(0.0); 3], 0.0, 0.0, None).expect("the boombox");
    assert!((h.w.actors.projectiles.get(id).expect("it lives").hurt_radius - 32.0).abs() < 1e-3);
    assert_eq!(detonations(&h, id), 0);
    Some((h, id))
}

fn step(h: &mut Harness) {
    h.step(&[NO_INPUT; 3]);
}

fn detonations(h: &Harness, id: ProjectileId) -> i32 {
    match &h.w.actors.projectiles.get(id).expect("the boombox").ext {
        ProjectileExt::BoomBox(b) => b.detonations,
        _ => panic!("no boombox"),
    }
}

/// A sandwich of fighter `by` on the boombox, as in harley_clank_paths.
#[test]
fn a_shot_detonates_it_only_with_destroy_projectiles() {
    for (by, destroys, want) in [(1, true, true), (1, false, false), (2, true, false)] {
        let Some((mut h, id)) = boombox("shaggy") else { return };
        let (f, cls) = (h.fighter(by), h.w.lit("ShaggySandwichProjectile_C"));
        let (x, y) = {
            let p = h.w.actors.projectiles.get(id).expect("the boombox");
            (p.x, p.y)
        };
        let s = comp_spawn_projectile(&mut h.w, f, cls, x + 1500.0, y, [Some(0.0); 3], 0.0, 0.0, None);
        let p = h.w.actors.projectiles.get_mut(s.expect("the shot")).expect("it lives");
        (p.x, p.y, p.vx, p.vy, p.hit_on, p.hit_var) = (x, y, 0.0, 0.0, true, true);
        p.hit.damage = Some(5.0);
        p.hit.destroy_projectiles = Some(destroys);
        step(&mut h);
        assert_eq!(detonations(&h, id) > 0, want, "fighter {by}, DestroyProjectiles {destroys}");
    }
}

/// Puts the boombox on the first hit shape of `tag` of fighter `by`'s pose, gives the fighter an open hit box of that
/// tag, and runs the fighters' test against projectiles: whether it detonates.
fn melee(h: &mut Harness, id: ProjectileId, by: usize, tag: &str, destroys: bool) -> bool {
    let f: FighterId = h.fighter(by);
    let mut props = Props::new();
    props.insert("HitBoxTags".into(), Value::Arr(vec![Value::Str(tag.into())]));
    props.insert("DestroyProjectiles".into(), Value::Bool(destroys));
    props.insert("Damage".into(), Value::Num(5.0));
    let mut packet = HitPacket::default();
    packet.read_props(&h.w.names, &props, None);
    let pose = sampled_boxes(&h.w, f).expect("its pose");
    let at = hit_spheres(&mut h.w, f, &packet, &pose, 31, 0.0, f32::INFINITY, None);
    let s = at.first().expect("a shape of the tag");
    {
        let p = h.w.actors.projectiles.get_mut(id).expect("the boombox");
        (p.x, p.y) = (s.x, s.y);
    }
    let hit = ActiveHit {
        n: NotifyRef { montage: Name::NONE, index: 0 },
        idx: 0,
        hit_set: IndexSet::new(),
        charged_time: 0.0,
        attack_id: 0,
        attack_name: Name::NONE,
        open_pose: None,
        copy_pose: None,
        p: Some(Arc::new(props)),
    };
    h.w.fighter_mut(f).montages.active_hits.insert(0, hit);
    melee_projectile_test(&mut h.w, f);
    detonations(h, id) > 0
}

/// A tag of Stripe's sphere hit shapes with the HitBox profile's own channels.
fn plain_tag(h: &Harness) -> String {
    let shapes = &h.w.data.chars["stripe"].boxes.shapes;
    let s = shapes.iter().find(|s| {
        s.kind == BoxKind::Hit && !s.capsule && s.overlaps.is_none() && !s.is_2d && s.radius > 0.0 && !s.tags.is_empty()
    });
    s.expect("a plain hit shape").tags[0].clone()
}

#[test]
fn a_fighters_hit_box_detonates_it_only_with_destroy_projectiles() {
    for (by, destroys, want) in [(1, true, true), (1, false, false), (2, true, false)] {
        let Some((mut h, id)) = boombox("stripe") else { return };
        let tag = plain_tag(&h);
        assert_eq!(melee(&mut h, id, by, &tag, destroys), want, "fighter {by}, DestroyProjectiles {destroys}");
    }
}

/// The saw's capsules overlap Pawn alone, not ProjectileDestructible.
#[test]
fn the_saw_does_not_meet_it() {
    let Some((mut h, id)) = boombox("stripe") else { return };
    assert!(!melee(&mut h, id, 1, "ChainSawHitBox", true));
}

#[test]
fn its_sphere_is_a_body_of_the_traces() {
    let Some((h, id)) = boombox("shaggy") else { return };
    let mut out = Vec::new();
    mvs_sim::actors::projectile::projectile_collision_bodies(&h.w, ActorRef::Projectile(id), &mut out);
    assert_eq!(out.len(), 1);
    assert!((out[0].r - 32.0).abs() < 1e-3);
}
