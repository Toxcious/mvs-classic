//! Hit capsules (`combat::phases` hitSpheres, `capsule_scaled`): a CapsuleComponent hit shape is its segment and
//! radius at the notify's HitBoxScale, not a sphere of its radius. Finn's down air (Finn_Air_Attack_D_Montage, tag
//! Sword at HitBoxScale 2.5): SwordBase / SwordMid / SwordTip (r40, half height 60 / 60 / 70, bAbsoluteScale) are
//! capsules of radius 100 and half height 150 / 150 / 175, so each end of the blade reaches 50 / 50 / 75 past the
//! sphere of its radius the port took before.

use mvs_sim::Real;
use mvs_sim::combat::HitPacket;
use mvs_sim::combat::boxes::{CH_ALL, sample_of};
use mvs_sim::combat::packet::DataVec;
use mvs_sim::combat::phases::hit_spheres;
use mvs_sim_trace::harness;

#[test]
fn finns_down_air_sword_is_three_capsules_along_the_blade() {
    let Some(mut h) = harness::at("finn-finn", 5) else { return };
    let f = h.fighter(0);
    let ch = h.w.fighter(f).ch;
    let stride = h.w.data.chars[h.w.names.str(ch)].boxes.stride as usize;
    let p = HitPacket {
        hit_box_tags: vec![h.w.lit("Sword")],
        hit_box_scale: Some(DataVec { x: Some(2.5), y: Some(2.5), z: Some(2.5) }),
        ..HitPacket::default()
    };
    for time in [0.30, 0.34, 0.38] {
        let mut pose = vec![0f32; stride];
        assert!(sample_of(&h.w, ch, "Finn_Air_Attack_D", time, &mut pose), "Finn_Air_Attack_D at {time}");
        let shapes = hit_spheres(&mut h.w, f, &p, &pose, CH_ALL, 0.0, Real::INFINITY, None);
        assert_eq!(shapes.len(), 3, "the Sword tag's three shapes");
        let mut half = Vec::new();
        let (mut top, mut old_top) = (Real::NEG_INFINITY, Real::NEG_INFINITY);
        for s in &shapes {
            let g = s.seg.expect("a Sword shape is a capsule");
            let z = s.z.expect("a depth");
            assert!((s.r - 100.0).abs() < 1e-3, "radius 40 x 2.5: {}", s.r);
            let (dx, dy, dz) = (g[0] - s.x, g[1] - s.y, g[2] - z);
            half.push((dx * dx + dy * dy + dz * dz).sqrt() / 2.0);
            // the old sphere: the component's place (the capsule's centre) and its radius
            let (_, cy) = s.place();
            top = top.max(s.y.max(g[1]) + s.r);
            old_top = old_top.max(cy + s.r);
        }
        half.sort_by(Real::total_cmp);
        // half height less radius: (60, 60, 70) x 2.5 - 100; between two keys the sampler blends the ends, which
        // shortens a turning segment a little
        for (got, want) in half.iter().zip([50.0, 50.0, 75.0]) {
            assert!(*got <= want + 0.05 && *got >= want * 0.9, "at {time}: half lengths {half:?}");
        }
        // at 0.30 s the blade points up: the tip's capsule reaches about 74 above the sphere the port had
        if time == 0.30 {
            assert!(top - old_top > 70.0, "at {time}: the capsules' top {top}, the spheres' {old_top}");
        }
    }
}
