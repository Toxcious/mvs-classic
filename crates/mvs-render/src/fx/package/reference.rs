//! Developer comparison only. Read component placements from the local fighter,
//! and translate the actor hooks into the same attachment and cue settings.
use super::*;
use crate::fx::attach::{num, text, xyz};

fn transform(p: &Props) -> Transform {
    let rotation = p.get("RelativeRotation").and_then(Value::as_obj);
    Transform {
        location: xyz(p.get("RelativeLocation"), 0.),
        rotation: ["Pitch", "Yaw", "Roll"].map(|k| rotation.and_then(|r| num(r, k)).unwrap_or(0.)),
        scale: xyz(p.get("RelativeScale3D"), 1.),
    }
}

fn trail(actor: &ActorDef) -> Trail {
    let cs = &actor.components;
    let particle = cs["ParticleSystem"].as_obj().unwrap();
    let parent = text(particle, "AttachParent").unwrap();
    Trail {
        template: text(particle, "Template").unwrap().into(),
        parent: (parent != "Capsule").then(|| transform(cs[parent].as_obj().unwrap())),
        effect: transform(particle),
    }
}

impl PackageEffects {
    pub fn project(d: &mvs_data::CharData) -> Self {
        let actors = d.fighter.actors.as_ref().unwrap();
        let burst = &actors["Shaggy_AllyTeleportBurst_C"];
        let wave = &actors["ShaggyShockwaveActor_C"];
        let dc = wave.components["Decal"].as_obj().unwrap();
        let size = dc.get("DecalSize").and_then(Value::as_obj);
        let sc = xyz(dc.get("RelativeScale3D"), 1.);
        let extent =
            [0, 1, 2].map(|i| size.and_then(|s| num(s, ["X", "Y", "Z"][i])).unwrap_or([128., 256., 256.][i]) * sc[i]);
        let pickup = &actors["ScoobySnackBox_C"].components;
        let glow = pickup["PS_ShaggyScoobySnack"].as_obj().unwrap();
        let rage = d.fighter.components.pawn["Comp_Pawn_Rage_GEN_VARIABLE"].p.as_obj().unwrap();
        let hand = |template: &str, socket: &str, scale| Socket {
            template: template.into(),
            socket: socket.into(),
            scale: [scale; 3],
        };
        let cancel = "PS_WonderWomanBracers_Cancel";
        Self {
            bursts: Default::default(),
            particles: Default::default(),
            status: Default::default(),
            indicators: Default::default(),
            satchel: None,
            shots: Default::default(),
            throw: Some(trail(&actors["ShaggySandwichProjectile_C"])),
            heavy: Some(trail(&actors["ShaggyRageSandwichProjectile_C"])),
            burst: Some(trail(burst)),
            activation: Some(Activation {
                template: "PS_ShaggyRageSPN_Explosion".into(),
                scale: xyz(burst.p.get("GrowthScale"), 1.)[0] * 0.1,
            }),
            wave: Some(Wave {
                stages: std::array::from_fn(|i| text(&wave.p, &format!("Particle{i}")).unwrap().into()),
                decal: Some(GroundMark { location: xyz(dc.get("RelativeLocation"), 0.), extent }),
            }),
            pickup: Some(Glow {
                template: text(glow, "Template").unwrap().into(),
                parent: transform(pickup["ScoobySnackStaticMesh"].as_obj().unwrap()),
                offset: xyz(glow.get("RelativeLocation"), 0.),
            }),
            rage: Some(Rage {
                eyes: text(rage, "RedEyes").map(str::to_owned),
                aura: text(rage, "RedAura").map(str::to_owned),
                eye_scale: xyz(rage.get("EyeVFXScale"), 1.),
            }),
            on_hit: Some(Grant {
                applied: vec![
                    hand("PS_ShaggyScoobySnack_Pickup", "Root", 1.),
                    hand("PS_ShaggyScoobySnackBuff", "L_Hand", 1.),
                    hand("PS_ShaggyScoobySnackBuff", "R_Hand", 1.),
                    hand("PS_ShaggyRageAuraBuff_Loop", "Spine_Socket", 1.),
                ],
                removed: ["R_Hand", "L_Hand", "R_Hand", "L_Hand"].map(|s| hand(cancel, s, 0.25)).into(),
            }),
        }
    }
}
