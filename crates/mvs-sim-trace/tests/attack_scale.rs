//! Hitframes with unequal scales. UpdateBodyScale (142c67450) takes the smallest axis for a sphere and
//! the larger horizontal axis for a capsule. Check contact at the edge of each move against idle Shaggy.

use mvs_sim::Real;
use mvs_sim::combat::HitPacket;
use mvs_sim::combat::boxes::{CH_HURT, WorldSphere, first_hurt, sample_of};
use mvs_sim::combat::buffs::set_size_scale_to;
use mvs_sim::combat::phases::hit_spheres;
use mvs_sim::fighter::anim::box_pose::scale_boxes;
use mvs_sim::fighter::{mesh_wx, mesh_wy};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

fn pair(attacker: &str) -> Option<Harness> {
    let player = |c: &str| MatchPlayer { character: Some(c.into()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player(attacker), player("shaggy")], ..MatchSetup::default() };
    harness::fresh(&setup, 1)
}

/// Sample a pose inside the hit window without depending on how long the player holds the attack.
fn attack(h: &mut Harness, clip: &str, time: Real) -> Vec<WorldSphere> {
    let f = h.fighter(0);
    h.w.fighter_mut(f).body.facing_dir = 1.0;
    let ch = h.w.fighter(f).ch;
    let data = &h.w.data.chars[h.w.names.str(ch)];
    let montage = &data.fighter.montages[&format!("{clip}_Montage")];
    let hit = montage.notifies.iter().find(|n| n.p.contains_key("HitBoxTags")).expect("hitframe");
    let packet = HitPacket::from_props(&h.w.names, &hit.p, None);
    let mut pose = vec![0.0; data.boxes.stride as usize];
    assert!(sample_of(&h.w, ch, clip, time, &mut pose), "{clip}");
    scale_boxes(&h.w, f, &mut pose);
    hit_spheres(&mut h.w, f, &packet, &pose, CH_HURT, 0.0, Real::INFINITY, None)
}

/// Shaggy faces the attacker. The offsets are between the two mesh origins.
fn connects(h: &Harness, shapes: &[WorldSphere], dx: Real, dy: Real) -> bool {
    let f = h.fighter(0);
    let ch = h.w.fighter(h.fighter(1)).ch;
    let mut pose = vec![0.0; h.w.data.chars[h.w.names.str(ch)].boxes.stride as usize];
    assert!(sample_of(&h.w, ch, "Shaggy_Idle", 0.0, &mut pose));
    let (x, y) = (mesh_wx(&h.w, f) + dx, mesh_wy(&h.w, f) + dy);
    let sampler = &h.w.fixed.samplers[&ch];
    shapes.iter().any(|s| first_hurt(sampler, s, &pose, x, y, -1.0, None, None) >= 0.0)
}

#[test]
fn sword_of_ares_uses_the_smallest_axis() {
    let Some(mut h) = pair("wonderwoman") else { return };
    let swing = attack(&mut h, "WonderWoman_Attack_2HandSwingForward", 0.905);
    // At key 54, the sphere scaled by 1.2 clears Shaggy's arm at 570. Scaling by X (1.35) reaches it.
    assert!(connects(&h, &swing, 550.0, -8.0));
    assert!(!connects(&h, &swing, 570.0, -8.0));
}

#[test]
fn quip_master_uses_the_larger_capsule_axis() {
    let Some(mut h) = pair("velma") else { return };
    // Specific Scales Per Hit Box overrides the uniform scale for HitCollision2D on each strike.
    for (n, time, radius) in [(1, 0.30, 120.0), (2, 0.30, 160.0), (3, 0.37, 190.0)] {
        let jab = attack(&mut h, &format!("Velma_Attack_Normal_Combo_0{n}"), time);
        assert!(jab.iter().any(|s| s.z.is_none() && (s.r - radius).abs() < 1e-3), "strike {n}, radius {radius}");
        if n == 3 {
            assert!(connects(&h, &jab, 553.0, -10.0));
            assert!(!connects(&h, &jab, 620.0, -10.0));
        }
    }
}

#[test]
fn enlarge_moves_absolute_hitboxes_but_only_grows_relative_ones() {
    // At 14298b070 bAbsoluteScale keeps the socket's translation and replaces its scale.
    // Buff_Enlarge moves Velma's HitCollision2D forward. Its radius stays 190.
    let Some(mut h) = pair("velma") else { return };
    let f = h.fighter(0);
    set_size_scale_to(&mut h.w, f, 1.4);
    let jab = attack(&mut h, "Velma_Attack_Normal_Combo_03", 0.37);
    assert!(connects(&h, &jab, 660.0, -10.0));
    assert!(!connects(&h, &jab, 720.0, -10.0));

    // Wonder Woman's HitCollision inherits the scale. The extra radius reaches Shaggy's arm.
    let Some(mut h) = pair("wonderwoman") else { return };
    let f = h.fighter(0);
    set_size_scale_to(&mut h.w, f, 1.4);
    let swing = attack(&mut h, "WonderWoman_Attack_2HandSwingForward", 0.905);
    assert!(connects(&h, &swing, 720.0, -8.0));
}

#[test]
fn enlarge_preserves_the_ground_box_extents() {
    // Superman_LeapAttack puts Ground2D below the root. All three of its axes use bAbsoluteScale.
    let Some(mut h) = pair("superman") else { return };
    let f = h.fighter(0);
    let leap = attack(&mut h, "Superman_LeapAttack", 0.70);
    let axes = leap.iter().find_map(|s| s.bx).expect("Ground2D");
    set_size_scale_to(&mut h.w, f, 1.4);
    let enlarged = attack(&mut h, "Superman_LeapAttack", 0.70);
    let ground = enlarged.iter().find(|s| s.bx.is_some()).expect("enlarged Ground2D");
    assert!((ground.y - mesh_wy(&h.w, f) + 189.0 * 1.4).abs() < 1e-3);
    assert_eq!(ground.bx, Some(axes));
}
