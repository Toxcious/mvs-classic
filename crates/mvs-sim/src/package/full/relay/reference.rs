//! Developer-only conversion of the two launch graphs from the local import.
use super::{CharData, Contact, Feedback, Guidance, Impact, Relay, to_int32};
use crate::{
    fighter::common::latent_frames,
    registry::props::{num_or, obj},
};

pub(crate) fn project(d: &CharData) -> [(u8, Relay); 2] {
    let rows = d.fighter.actors.as_ref().unwrap();
    let ticks = |s| to_int32(latent_frames(s));
    let capsules = |name: &str| {
        let body = &rows[name].components;
        ["Capsule", "ProjectileHurtBox"]
            .into_iter()
            .filter_map(|k| {
                let shape = obj(body, k)?;
                let scale = obj(shape, "RelativeScale3D").map_or(1., |v| num_or(v, "Z", 1.));
                Some([num_or(shape, "CapsuleRadius", 0.) * scale, num_or(shape, "CapsuleHalfHeight", 0.) * scale])
            })
            .collect()
    };
    let explosion = || Some(("PS_TomJerryRocket_Explosion".into(), 0.5));
    let kick = Relay {
        radius: 200.,
        impact: Some(Impact {
            minimum_vertical: 0.2,
            hit: obj(&rows["JerryKickedRocket_C"].p, "ExplosionDamage").unwrap().clone(),
        }),
        guidance: None,
        contact: None,
        pause_ticks: ticks(0.375),
        reflect_scale: None,
        reflect_sound: None,
        feedback: Feedback {
            launch: None,
            looping: None,
            impact: Some("sfx_shared_item_dynamite_explode".into()),
            explosion: explosion(),
        },
    };
    let aim = Relay {
        radius: 200.,
        impact: None,
        guidance: Some(Guidance {
            aim_tick: ticks(0.033),
            boost_tick: ticks(0.2),
            magnitude: 13000.,
            missing_tick: ticks(0.3),
        }),
        contact: Some(Contact {
            bodies: [(10, capsules("Jerry_SpawnedActor_C")), (11, capsules("Jerry_SpawnedActor_TempInvincibility_C"))]
                .into(),
            radius: 350.,
            damage: [8., 1650., 16.],
            montage: Some("Tom_and_Jerry_Only_Jerry_HR_03_Montage".into()),
            effect_scale: 1.,
        }),
        pause_ticks: 0,
        reflect_scale: Some(1.5),
        reflect_sound: Some(("sfx_cha_tomandjerry_rocket_reflected".into(), ticks(0.066))),
        feedback: Feedback {
            launch: Some("sfx_cha_tomandjerry_rocket_launch".into()),
            looping: Some([
                "tjaim".into(),
                "sfx_cha_tomandjerry_rocket_loop".into(),
                "sfx_cha_tomandjerry_rocket_loop_stop".into(),
            ]),
            impact: Some("sfx_cha_tomandjerry_rocket_hit".into()),
            explosion: explosion(),
        },
    };
    [(4, kick), (5, aim)]
}
