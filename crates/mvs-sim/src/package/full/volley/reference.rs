//! Developer-only conversion of local actor data and return constants.
use super::{CharData, Steering, Strike, Volley, Windows};
use crate::{
    math::to_int32,
    registry::props::{flag, num_in, num_or, obj},
};

impl Volley {
    pub(crate) fn project(d: &CharData, role: u8, mut returning: Steering, rebound: Steering) -> Self {
        let actors = d.fighter.actors.as_ref().expect("imported actors");
        let body = &actors["Jerry_SpawnedActor_C"].components;
        let bounds = obj(body, "Box").expect("contact box");
        let hurt = obj(body, "ProjectileHurtBox").expect("hurt capsule");
        let size = num_in(hurt, "RelativeScale3D", "Z").unwrap_or(1.);
        let class = if role == 2 { "Tom_and_Jerry_TennisBall_C" } else { "Tom_and_Jerry_TennisBall_Reflected_C" };
        let row = &actors[class].p;
        if let Steering::Return { gravity, .. } = &mut returning {
            *gravity = num_or(row, "KnockBackGravityScale", 0.);
        }
        // Only the racket window occurs in an actor montage. A serve
        // belongs to a separate pawn montage with no actor playback.
        Self {
            bodies: vec![10, 11],
            windows: Windows { racket: "TennisRacket".into(), serve: None },
            loop_montage: "Tom_and_Jerry_Only_Jerry_TennisLoop_Montage".into(),
            swing_montage: "Tom_and_Jerry_Only_Jerry_ReflectSwing_Montage".into(),
            spawn_reach: 250.,
            idle_homing: obj(&actors[class].components, "ProjectileMovement")
                .is_some_and(|p| flag(p, "bIsHomingProjectile")),
            contact_box: ["Y", "Z"].map(|axis| num_in(bounds, "BoxExtent", axis).expect("contact extent")),
            capsule: ["CapsuleRadius", "CapsuleHalfHeight"].map(|key| num_or(hurt, key, 0.) * size),
            swing_z: 25.,
            swing_radius: 100.,
            swing: Strike { damage: 6., base: 1350., scaling: 16., direction: [0.5, 0.5] },
            returning,
            rebound,
            max_bounces: u8::try_from(to_int32(num_or(row, "MaxBounceCount", 0.))).expect("bounce count"),
            reflected_bounces: 2,
            scale: 1.25,
            carried_scale: 1.5,
            carried_hit_scale: 1.5,
            reflected: Strike { damage: 7., base: 1800., scaling: 20., direction: [1., 0.5] },
            bounce_sound: Some("sfx_cha_tomandjerry_paddleball_bounce_physics".into()),
            return_sound: Some("sfx_cha_tomandjerry_tennis_return".into()),
            reflected_sound: Some("sfx_cha_tomandjerry_tennis_ball_reflected".into()),
            hit_sound: Some("sfx_cha_tomandjerry_attack_combo_03_hit".into()),
        }
    }
}
