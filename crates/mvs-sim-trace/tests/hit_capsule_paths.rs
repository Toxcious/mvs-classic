//! Finn's hit shapes are his "2D" ones (`combat::phases` hitSpheres): Pawn_Finn's BPI_Use2DHitboxes @0 returns his
//! `Use2D_Hitboxes` (CDO true), so GetHitBoxes finds a tag other than FullBody as tag + "2D". His down air
//! (Finn_Air_Attack_D_Montage, Hitframe tag Sword at HitBoxScale 2.5, montage 0.25039 to 0.31874 s; the clip at play
//! rate 1.2, so 0.30046 to 0.38249 s of Finn_Air_Attack_D) deals with SwordBase2D / SwordMid2D / SwordTip2D (r40,
//! half height 750 along the depth, bAbsoluteScale): three circles of radius 100 in the play plane, no depth and no
//! segment, not the SwordBase / Mid / Tip capsules.

use mvs_sim::Real;
use mvs_sim::combat::HitPacket;
use mvs_sim::combat::boxes::{CH_ALL, sample_of};
use mvs_sim::combat::packet::DataVec;
use mvs_sim::combat::phases::hit_spheres;
use mvs_sim_trace::harness;

#[test]
fn finns_down_air_sword_is_three_2d_circles() {
    let Some(mut h) = harness::at_baseline("finn-finn", 5) else { return };
    let f = h.fighter(0);
    let ch = h.w.fighter(f).ch;
    assert!(h.w.data.chars[h.w.names.str(ch)].def.use_2d, "Pawn_Finn's Use2D_Hitboxes");
    let stride = h.w.data.chars[h.w.names.str(ch)].boxes.stride as usize;
    let p = HitPacket {
        hit_box_tags: vec![h.w.lit("Sword")],
        hit_box_scale: Some(DataVec { x: Some(2.5), y: Some(2.5), z: Some(2.5) }),
        ..HitPacket::default()
    };
    for time in [0.31, 0.34, 0.38] {
        let mut pose = vec![0f32; stride];
        assert!(sample_of(&h.w, ch, "Finn_Air_Attack_D", time, &mut pose), "Finn_Air_Attack_D at {time}");
        let shapes = hit_spheres(&mut h.w, f, &p, &pose, CH_ALL, 0.0, Real::INFINITY, None);
        assert_eq!(shapes.len(), 3, "at {time}: the Sword2D tag's three shapes");
        for s in &shapes {
            assert!(s.seg.is_none(), "at {time}: a Sword2D shape is a circle, not a capsule");
            assert!(s.z.is_none(), "at {time}: a Sword2D shape has no depth");
            assert!((s.r - 100.0).abs() < 1e-3, "at {time}: radius 40 x 2.5: {}", s.r);
        }
        // three places along the blade: no two at one place, none further than the blade from another
        for (i, a) in shapes.iter().enumerate() {
            for b in &shapes[i + 1..] {
                let d = ((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y)).sqrt();
                assert!(d > 1.0 && d < 400.0, "at {time}: circles {d} apart");
            }
        }
    }
}
