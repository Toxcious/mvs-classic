//! Developer-only trajectory commands for the imported comparison. Actor classes,
//! property names and graph constants are resolved before package installation.

use super::{CharData, Steering, deg_atan2};
use crate::registry::props::{num, num_in, num_or, obj};

pub(crate) fn commands(d: &CharData) -> Vec<(&'static str, Steering)> {
    let actors = d.fighter.actors.as_ref().expect("imported actor definitions");
    let sling = obj(&actors["TomAndJerry_SlingShot_Aim_02_C"].p, "AimInfo").unwrap();
    let aim = |reset| Steering::Aim {
        start: [
            num_in(sling, "StartAimDirection", "Y").unwrap_or(0.),
            num_in(sling, "StartAimDirection", "Z").unwrap_or(0.),
        ],
        limits: [num_or(sling, "AimAngleMin", 0.), num_or(sling, "AimAngleMax", 0.)],
        speed: num_or(sling, "AimSpeed", 0.),
        trace: Some([150., 800., 240., 850.]),
        reset,
    };

    let rocket = &actors["JerryRocket_C"].p;
    let base = obj(rocket, "StartAimVector").map_or(0., |p| deg_atan2(num_or(p, "Z", 0.), num_or(p, "Y", 0.)));
    let drive = |controlled: bool, accelerate: bool| Steering::Drive {
        turn: controlled.then(|| num_or(rocket, "ControlSpeed", 0.)),
        acceleration: if accelerate { num_or(rocket, "Aceleration", 0.) } else { 0. },
        aim: Some([base - 50., base + 90., 1000.]),
    };
    let arc = |reset| Steering::Arc {
        keys: vec![
            [0., 0., 6.7642055, 2.8191934],
            [0.38835645, 0.7448537, 0.94500446, 0.9450021],
            [0.9, 1., 0.02461551, 0.024615496],
        ],
        reset,
    };

    let companion = &actors["Jerry_SpawnedActor_C"].components;
    let mesh = obj(companion, "JerryMesh").unwrap();
    let anchor = obj(companion, "HomingAim").unwrap();
    let dz = num_in(mesh, "RelativeLocation", "Z").unwrap_or(0.)
        + num_in(anchor, "RelativeLocation", "Z").unwrap_or(0.) * num_in(mesh, "RelativeScale3D", "Z").unwrap_or(1.);
    let ball = &actors["Tom_and_Jerry_TennisBall_C"];
    let gravity = num_or(&ball.p, "KnockBackGravityScale", 0.);
    let flight = Some([3., 0.6]);
    let magnitude = |actor: &str| {
        obj(&actors[actor].components, "ProjectileMovement")
            .and_then(|pm| num(pm, "HomingAccelerationMagnitude"))
            .unwrap_or(0.)
    };
    let free = &actors["TomAndJerry_NoJerry_SlingShot_Aim_C"].p;
    let base =
        deg_atan2(num_in(free, "StartAimVector", "Z").unwrap_or(0.), num_in(free, "StartAimVector", "Y").unwrap_or(0.));
    let target = Steering::Target {
        socket: Some("socket:tom_un_c_neck_a".into()),
        ahead: Some(500.),
        offset: [0., 80.],
        speed: None,
        aim: Some([base, num_or(free, "AimAngleMin", 0.), num_or(free, "AimAngleMax", 0.)]),
    };
    vec![
        ("AimReset", aim(true)),
        ("Aim", aim(false)),
        ("DriveControlled", drive(true, false)),
        ("DriveFree", drive(false, false)),
        ("DriveControlledAccel", drive(true, true)),
        ("DriveFreeAccel", drive(false, true)),
        ("ArcReset", arc(true)),
        ("Arc", arc(false)),
        ("Return", Steering::Return { lift: 2000., gravity, lead: 200., minimum: 400., flight, disable_hitbox: true }),
        ("Home", Steering::Home { offset: [0.; 2], magnitude: magnitude("TomAimRocket1_C") }),
        ("Target", target),
        ("Launch", Steering::Launch { speed: 3500., from_target: true, socket: None }),
        ("Bounce", Steering::Bounce { speed: [500., 1000.], flight, disable_hitbox: true }),
        ("HomeStrong", Steering::Home { offset: [0.; 2], magnitude: 13000. }),
        ("BallHome", Steering::Home { offset: [0., dz], magnitude: magnitude("Tom_and_Jerry_TennisBall_C") }),
        (
            "BallLaunch",
            Steering::Launch { speed: 4000., from_target: true, socket: Some("socket:tom_un_c_neck_a".into()) },
        ),
    ]
}
