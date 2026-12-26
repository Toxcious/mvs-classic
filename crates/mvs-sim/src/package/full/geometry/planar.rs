//! Optional play-plane test for one fighter's melee against another.
//! Only the buffers lent to the current pair are projected.

use crate::{
    World,
    chars::CharState,
    combat::boxes::{BoxSampler, WorldSphere},
    fighter::FighterId,
};

pub(super) const KEY: &str = "@planar_melee";

pub(crate) fn prepare(w: &World, att: FighterId, vic: FighterId, mut pose: Vec<f32>) -> (Vec<f32>, bool) {
    let enabled =
        matches!(&w.fighter(att).cs, CharState::Package(_)) && w.char_data(att).fighter.pawn.contains_key(KEY);
    // A special point pose uses a different layout from the sampled hurt tracks.
    if enabled && !w.fighter(vic).hooks.char.normal_hitboxes_off.is_some_and(|off| off(w, vic)) {
        hurt(&w.fixed.samplers[&w.fighter(vic).ch], &mut pose);
    }
    (pose, enabled)
}

fn hurt(sampler: &BoxSampler, pose: &mut [f32]) {
    let t = &sampler.tests;
    for &i in &t.hurt {
        let depth = t.offsets[i] + 2;
        if let Some(z) = pose.get_mut(depth) {
            *z = 0.;
        }
        if t.capsule[i]
            && let Some(z) = pose.get_mut(depth + 3)
        {
            *z = 0.;
        }
    }
}

pub(crate) fn hits(shapes: &mut [WorldSphere]) {
    for s in shapes {
        // A shape already extruded along depth keeps that property.
        if let Some(z) = &mut s.z {
            *z = 0.;
        }
        if let Some(end) = &mut s.seg {
            end[2] = 0.;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::boxes::spheres_hit_hurt;

    #[test]
    fn both_capsules_meet_only_after_projection_and_only_in_range() {
        let d = crate::package::body("mod.test.plane", Default::default());
        let sampler = BoxSampler::new(&d.boxes, &mut Default::default()).unwrap();
        let mut pose = [0., 0., 0., -5., 4096., 0., 5., 4096., 1.];
        let mut attack =
            [WorldSphere { x: -1., z: Some(-4096.), seg: Some([1., 0., -4096.]), r: 2., ..Default::default() }];
        let touches = |hits: &[WorldSphere], pose: &[f32], x| {
            spheres_hit_hurt(&sampler, hits, pose, x, 0., 1., None, None).is_some()
        };
        assert!(!touches(&attack, &pose, 0.));
        hits(&mut attack);
        assert!(!touches(&attack, &pose, 0.));
        assert_eq!(attack[0].seg, Some([1., 0., 0.]));
        hurt(&sampler, &mut pose);
        assert_eq!(pose, [0., 0., 0., -5., 0., 0., 5., 0., 1.]);
        assert!(touches(&attack, &pose, 0.));
        assert!(!touches(&attack, &pose, 4096.));
    }

    #[test]
    fn spheres_leave_neighboring_tracks_and_extruded_shapes_intact() {
        let mut s = BoxSampler::default();
        s.tests.hurt = vec![1];
        s.tests.offsets = vec![2, 6];
        s.tests.capsule = vec![false, false];
        let mut pose = [1.; 12];
        hurt(&s, &mut pose);
        assert_eq!(pose, [1., 1., 1., 1., 1., 1., 1., 1., 0., 1., 1., 1.]);
        let mut shapes = [WorldSphere { z: Some(55.), ..Default::default() }, WorldSphere::default()];
        hits(&mut shapes);
        assert_eq!(shapes[0].z, Some(0.));
        assert_eq!(shapes[1].z, None);
    }
}
