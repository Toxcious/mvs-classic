//! Local shot and world actor declarations. The shared projectile constructor
//! reads these settings. World actors are placed by the owner and their script.
use super::{Body, Field, Props, Value, XYZ, check_fields, number};

#[cfg(feature = "package-parity")]
mod projection;
#[cfg(feature = "package-parity")]
pub(super) use projection::project;
#[cfg(test)]
mod tests;

const COMPONENTS: &[&str] =
    &["Capsule", "HitBox", "HitBox2D", "HurtBox", "ProjectileMovement", "Comp_Actor_Destructible"];
const PASSIVE: &str = "Comp_Pawn_PassiveBuffManager";

// Named profiles replace the serialized object channel and response array
// (fighter/traces.rs). The capsule's separate platform override stays authorable.
const SHAPES: [(&str, &str); 3] = [("HitBox", "HitBox"), ("HitBox2D", "HitBox"), ("HurtBox", "ProjectileDestructible")];

pub(super) fn field(scope: &str, key: &str) -> Option<Field> {
    use Field::{Choices, Flag, Integer, Names, Number, Object, Rows, Text, Vector};
    Some(match (scope, key) {
        ("@body", "RoundExitClock") => Flag,
        ("@body" | "@shot", "MaxLifetime") => Number(0.001, 60.),
        ("@body" | "@shot", "NumberOfActorsAllowed") => Integer(32),
        ("@body" | "@shot", "TriggerAbilityIndex") => Integer(255),
        ("@shot", "EndCooldown") => Integer(255),
        ("@shot", "BounceDelay") => Integer(255),
        ("@shot", "SpawnSound" | "EndSound" | "BounceSound" | "BounceLayer") => Text,
        (
            "@body" | "@shot",
            "Die With Instigator"
            | "DestroyOnExitedArena?"
            | "ForceSpawnPositionInsideBlastBox"
            | "TriggerAbilityOnSpawnIndex"
            | "ReceiveChargeValuesFromInstigator",
        ) => Flag,
        (
            "@shot",
            "AimDownProjectileMovement"
            | "ApplyHitPauseToOwner"
            | "CanAimReflect"
            | "CanBeReflected"
            | "CanProjectileClank"
            | "DestroyedOnHit"
            | "DestroyOnBlocked"
            | "DestroyOnCollideWithEnvironment"
            | "DestroyOnHitDestructibleEnvironment"
            | "DestroyOnHitFighter"
            | "DestroyOnHitHeavyProjectile"
            | "DestroyOnHitProjectile"
            | "EnableProjectileMovement"
            | "HitBoxOn?"
            | "PointHit"
            | "PolymorphScaleUp?"
            | "QueueEndSound"
            | "TargetFrontOnly"
            | "HomingCallsAbility"
            | "EndOnOwnerKnockback"
            | "ContactProbe"
            | "Supports2DHitboxes"
            | "TakesDamage",
        ) => Flag,
        // Comp_ReflectProjectile reads all three from the shot on reflection.
        // Before reflection only the parent's MaxLifetime timer is active.
        ("@shot", "MinReflectAngle") => Number(-180., 0.),
        ("@shot", "MaxReflectAngle") => Number(0., 180.),
        ("@shot", "InitialLifeSpan") => Number(0.001, 60.),
        ("@shot", "Ak Death Location" | "DeathVFX" | "HomingLoop" | "HomingStop" | "FlightLoop" | "FlightStop") => Text,
        ("@shot", "GrowRadius") => Flag,
        ("@shot", "HitVoice") => Text,
        ("@shot", "HitVoiceChance") => Number(0., 1.),
        ("@shot", "HitDelay") => Number(0.001, 60.),
        ("@shot", "HitForward") => Number(-65535., 65535.),
        ("@shot", "LocalMinDistance") => Number(0., 65535.),
        ("@shot", "ProjectileAttackType") => Integer(4),
        ("@shot", "HitBoxDamage") => Object("shot_hit"),
        ("@shot", "On Hit Buffs") => Object("shot_contacts"),
        ("shot_contacts", "OnHitBuffs") => Rows("shot_contact", 16),
        ("shot_contact", _) => return super::field("contact", key),
        (
            "@shot",
            "DurationToGravity"
            | "Projectile Gravity Scale"
            | "AllyDeflectBufferDuration"
            | "Health"
            | "HitBoxScale"
            | "Death VFX Offset"
            | "DeathVFXRotation"
            | "DeathVFXScale",
        ) => return super::field("settings", key),
        ("shot_hit", "AdditiveKBMode") => Choices(&[
            "AdditiveKBMode::NewEnumerator0",
            "AdditiveKBMode::NewEnumerator1",
            "AdditiveKBMode::NewEnumerator2",
        ]),
        ("shot_hit", _) => return super::field("hit", key),
        ("Capsule", "bAbsoluteScale") | ("HurtBox", "bGenerateOverlapEvents") => Flag,
        ("Capsule", "BodyInstance") => Object("shot_root"),
        ("shot_root", "CollisionProfileName") => {
            Choices(&["ProjectileNavNoPlatform", "ProjectileNavPlatform", "NoCollision"])
        }
        ("shot_root", "CollisionEnabled") => return super::field("body", key),
        ("shot_root", "CollisionResponses") => Object("shot_responses"),
        ("shot_responses", "ResponseArray") => Rows("platform", 1),
        ("platform", "Channel") => Choices(&["Platform"]),
        ("platform", "Response") => return super::field("channel", key),
        ("Capsule", "CapsuleRadius" | "CapsuleHalfHeight")
        | ("HitBox2D", "CapsuleRadius")
        | ("HitBox" | "HurtBox", "SphereRadius") => Number(0.01, 65535.),
        ("HitBox" | "HitBox2D" | "HurtBox", "AttachParent") => Choices(&["Capsule"]),
        ("HitBox" | "HitBox2D", "ComponentTags") => Names,
        ("HurtBox", "RelativeLocation") => Vector(XYZ, -65535., 65535.),
        ("Comp_Actor_Destructible", "IsProjectile" | "FriendlyFire" | "DamageDisabled") => Flag,
        (
            "ProjectileMovement",
            "bRotationFollowsVelocity" | "bShouldBounce" | "bBounceAngleAffectsFriction" | "bIsHomingProjectile",
        ) => Flag,
        ("ProjectileMovement", "StartSpeedFactor") => Number(0.125, 1.),
        ("ProjectileMovement", "StartSpeedSeconds" | "ReverseAfterPause") => Number(0.001, 60.),
        ("ProjectileMovement", "HomingAccelerationMagnitude" | "MaxSpeed") => Number(0., 65535.),
        ("ProjectileMovement", "Bounciness" | "Friction" | "MinFrictionFraction") => Number(0., 1.),
        ("ProjectileMovement", "BounceVelocityStopSimulatingThreshold") => Number(0., 65535.),
        ("ProjectileMovement", "ProjectileGravityScale") => return super::field("movement", key),
        _ => return None,
    })
}

/// Compile a single launch phase into the shared passive manager. A reversal
/// pauses movement and lifetime while retaining the shot's launch velocity.
fn launch_phase(path: &str, body: &mut Body) -> Result<(), String> {
    let Some(Value::Obj(movement)) = body.components.get("ProjectileMovement") else {
        return Ok(());
    };
    let factor = movement.get("StartSpeedFactor");
    let duration = movement.get("StartSpeedSeconds");
    let pause = movement.get("ReverseAfterPause");
    let (class, time, stacks) = match (factor, duration, pause) {
        (None, None, None) => return Ok(()),
        (Some(factor), Some(duration), None) => {
            let defaults =
                Props::from([("SpeedReduction".into(), factor.clone()), ("EffectGravity".into(), Value::Bool(false))]);
            body.settings.insert("@start_speed".into(), Value::Obj(defaults));
            ("Buff_Slow30PercentProjectile_C", duration.clone(), 0.)
        }
        (None, None, Some(pause)) => {
            let defaults = Props::from([("DurationOfPause".into(), pause.clone())]);
            body.settings.insert("@launch_reverse".into(), Value::Obj(defaults));
            ("Buff_C018ReverseProjectile_C", Value::Num(0.), 1.)
        }
        (_, _, Some(_)) => {
            return Err(format!("{path}.components.ProjectileMovement: ReverseAfterPause conflicts with start speed"));
        }
        _ => {
            return Err(format!(
                "{path}.components.ProjectileMovement: StartSpeedFactor and StartSpeedSeconds must be paired"
            ));
        }
    };
    if body.settings.get("EnableProjectileMovement") != Some(&Value::Bool(true)) {
        return Err(format!("{path}.components.ProjectileMovement: launch phase requires enabled movement"));
    }
    let grant = Value::Obj(Props::from([
        ("Buff".into(), Value::Str(class.into())),
        ("BuffSelf".into(), Value::Bool(true)),
        ("Duration".into(), time),
        ("StartingStacks".into(), Value::Num(stacks)),
    ]));
    body.components.insert(PASSIVE.into(), Value::Obj(Props::from([("Buffs".into(), Value::Arr(vec![grant]))])));
    Ok(())
}

fn require<'a>(path: &str, obj: &'a Props, key: &str) -> Result<&'a Value, String> {
    obj.get(key).ok_or_else(|| format!("{path}.{key} required"))
}

pub(super) fn install(
    name: &str,
    kind: &str,
    body: &mut Body,
    abilities: &[mvs_data::def::AbilityDef],
) -> Result<&'static str, String> {
    let path = format!("objects.bodies.{name}");
    let p = &body.settings;
    let cs = &body.components;
    check_fields(&format!("{path}.settings"), kind, p)?;
    if p.get("NumberOfActorsAllowed").and_then(Value::as_f64) == Some(0.) {
        return Err(format!("{path}.settings.NumberOfActorsAllowed: expected 1..32 or omit"));
    }
    // SpawnedActorParent defaults a missing index to the first slot.
    let trigger = "TriggerAbilityOnSpawnIndex";
    let index = "TriggerAbilityIndex";
    if p.contains_key(index) || p.get(trigger) == Some(&Value::Bool(true)) {
        require(&format!("{path}.settings"), p, trigger)?;
        let slot = p.get(index).and_then(Value::as_f64).unwrap_or(0.);
        if usize::try_from(crate::math::dbl::to_int32(slot)).map_or(true, |s| s >= abilities.len()) {
            return Err(format!("{path}.settings.{index}: unknown ability slot {slot}"));
        }
    }
    if let Some(alt) = p.get("EndCooldown").and_then(Value::as_f64) {
        let ordinal = |x| usize::try_from(crate::math::dbl::to_int32(x)).ok();
        let timer = p
            .get(index)
            .and_then(Value::as_f64)
            .and_then(ordinal)
            .and_then(|slot| abilities.get(slot))
            .and_then(|ability| ability.alternate_cooldowns.as_ref())
            .and_then(|times| times.get(ordinal(alt)?));
        if timer.is_none() {
            return Err(format!("{path}.settings.EndCooldown: expected an alternate timer for {index}"));
        }
    }
    if kind == "@body" {
        // SpawnedActorParent applies these rows before BeginPlay, before a
        // movement or pickup can grant a non-passive copy of the same buff.
        for (component, value) in cs {
            let at = format!("{path}.components.{component}");
            if component != PASSIVE {
                return Err(format!("{at}: unsupported world actor component"));
            }
            let manager = value.as_obj().ok_or_else(|| format!("{at}: expected an object"))?;
            check_fields(&at, "passive", manager)?;
            let rows = require(&at, manager, "Buffs")?.as_arr().ok_or_else(|| format!("{at}.Buffs: expected rows"))?;
            for (i, row) in rows.iter().enumerate() {
                let row = row.as_obj().ok_or_else(|| format!("{at}.Buffs[{i}]: expected an object"))?;
                if row.get("BuffSelf") != Some(&Value::Bool(true))
                    || !matches!(
                        row.get("Buff").and_then(Value::as_str),
                        Some("Buff_Elemental_Fireproof_C" | "Buff_Elemental_Iceproof_C")
                    )
                {
                    return Err(format!("{at}.Buffs[{i}]: expected elemental protection with BuffSelf"));
                }
            }
        }
        return Ok("SpawnedActorParent_C Actor");
    }
    let settings = format!("{path}.settings");
    if p.contains_key("DurationToGravity") != p.contains_key("Projectile Gravity Scale") {
        return Err(format!("{settings}.DurationToGravity requires Projectile Gravity Scale and vice versa"));
    }
    if p.contains_key("HitDelay") && p.get("HitBoxOn?") != Some(&Value::Bool(true)) {
        return Err(format!("{settings}.HitDelay requires HitBoxOn?"));
    }
    if p.contains_key("QueueEndSound") && !p.contains_key("Ak Death Location") {
        return Err(format!("{settings}.QueueEndSound requires Ak Death Location"));
    }
    if p.get("Ak Death Location")
        .and_then(Value::as_str)
        .is_some_and(|s| s.trim().is_empty() || s.trim().eq_ignore_ascii_case("None"))
    {
        return Err(format!("{settings}.Ak Death Location: expected an event name"));
    }
    for key in ["HitBoxDamage", "HitBoxOn?", "EnableProjectileMovement"] {
        require(&settings, p, key)?;
    }
    let reflectable = p.get("CanBeReflected") == Some(&Value::Bool(true));
    if reflectable && super::super::payload::has_marker(p) {
        return Err(format!("{settings}.CanBeReflected: shots with local marker grants must keep their owner"));
    }
    for key in ["CanAimReflect", "MinReflectAngle", "MaxReflectAngle", "InitialLifeSpan"] {
        if !reflectable && p.contains_key(key) {
            return Err(format!("{settings}.{key}: requires CanBeReflected"));
        }
    }
    if p.contains_key("CanAimReflect") || p.contains_key("MinReflectAngle") || p.contains_key("MaxReflectAngle") {
        for key in ["CanAimReflect", "MinReflectAngle", "MaxReflectAngle"] {
            require(&settings, p, key)?;
        }
    }
    if p.get("TakesDamage") == Some(&Value::Bool(true)) && !p.get("Health").is_some_and(|v| number(v, 0.001, 65535.)) {
        return Err(format!("{settings}.Health: expected positive health for a damageable shot"));
    }
    for key in ["HitBoxScale", "DeathVFXScale"] {
        if let Some(scale) = p.get(key).and_then(Value::as_obj)
            && (scale["X"] != scale["Y"] || scale["Y"] != scale["Z"])
        {
            return Err(format!("{settings}.{key}: expected uniform scale"));
        }
    }
    let components = format!("{path}.components");
    for (name, value) in cs {
        let at = format!("{components}.{name}");
        if !COMPONENTS.contains(&name.as_str()) {
            return Err(format!("{at}: unsupported shot component"));
        }
        let obj = value.as_obj().ok_or_else(|| format!("{at}: expected an object"))?;
        check_fields(&at, name, obj)?;
        match name.as_str() {
            "Capsule" => {
                // make_projectile uses the native 22/44 dimensions for omitted axes.
                let radius = obj.get("CapsuleRadius").and_then(Value::as_f64).unwrap_or(22.);
                let height = obj.get("CapsuleHalfHeight").and_then(Value::as_f64).unwrap_or(44.);
                if height < radius {
                    return Err(format!("{at}.CapsuleHalfHeight: smaller than CapsuleRadius"));
                }
                let root = require(&at, obj, "BodyInstance")?.as_obj().expect("checked root");
                let profile = require(&format!("{at}.BodyInstance"), root, "CollisionProfileName")?.as_str();
                if (profile == Some("NoCollision"))
                    != (root.get("CollisionEnabled").and_then(Value::as_str) == Some("ECollisionEnabled::NoCollision"))
                {
                    return Err(format!("{at}.BodyInstance: inconsistent collision profile and mode"));
                }
                // make_projectile reads the response itself. Without it
                // platforms block even if the profile's name says otherwise.
                let response = root
                    .get("CollisionResponses")
                    .and_then(Value::as_obj)
                    .and_then(|r| r.get("ResponseArray"))
                    .and_then(Value::as_arr)
                    .and_then(|rows| rows.first())
                    .and_then(Value::as_obj)
                    .and_then(|r| r.get("Response"))
                    .and_then(Value::as_str);
                if profile == Some("ProjectileNavNoPlatform") && response != Some("ECR_Ignore") {
                    return Err(format!("{at}.BodyInstance.CollisionResponses: expected Platform ECR_Ignore"));
                }
            }
            "HitBox" | "HitBox2D" => {
                require(&at, obj, "AttachParent")?;
                require(&at, obj, if name == "HitBox" { "SphereRadius" } else { "CapsuleRadius" })?;
                if !matches!(require(&at, obj, "ComponentTags")?.as_arr(), Some([tag]) if tag.as_str() == Some(name.as_str()))
                {
                    return Err(format!("{at}.ComponentTags: expected only {name}"));
                }
            }
            "HurtBox" => {
                require(&at, obj, "AttachParent")?;
                if let Some(v) = obj.get("RelativeLocation").and_then(Value::as_obj)
                    && ["X", "Y"].iter().any(|&axis| v[axis].as_f64() != Some(0.))
                {
                    return Err(format!("{at}.RelativeLocation: shot hurt boxes only support Z offsets"));
                }
            }
            "Comp_Actor_Destructible" if obj.get("IsProjectile") != Some(&Value::Bool(true)) => {
                return Err(format!("{at}.IsProjectile: expected true"));
            }
            _ => {}
        }
    }
    for key in ["Capsule", "ProjectileMovement"] {
        require(&components, cs, key)?;
    }
    let movement = cs["ProjectileMovement"].as_obj().expect("checked movement");
    let homing = movement.get("bIsHomingProjectile") == Some(&Value::Bool(true));
    let options = ["LocalMinDistance", "TargetFrontOnly", "HomingLoop", "HomingStop", "HomingCallsAbility"];
    if homing != movement.contains_key("HomingAccelerationMagnitude")
        || (!homing && (movement.contains_key("MaxSpeed") || options.iter().any(|&k| p.contains_key(k))))
        || (homing && p.get("EnableProjectileMovement") != Some(&Value::Bool(true)))
    {
        return Err(format!(
            "{components}.ProjectileMovement: homing requires enabled movement, bIsHomingProjectile and HomingAccelerationMagnitude"
        ));
    }
    if homing {
        require(&settings, p, "LocalMinDistance")?;
    }
    if p.contains_key("HitVoice") != p.contains_key("HitVoiceChance")
        || (p.contains_key("HitVoice") && p.get("HomingCallsAbility") == Some(&Value::Bool(true)))
        || p.get("HitVoice")
            .and_then(Value::as_str)
            .is_some_and(|alias| !alias.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-')))
    {
        return Err(format!(
            "{settings}.HitVoice requires a voice alias and HitVoiceChance without HomingCallsAbility"
        ));
    }
    if p.contains_key("HomingStop") {
        require(&settings, p, "HomingLoop")?;
    }
    if p.contains_key("FlightStop") {
        require(&settings, p, "FlightLoop")?;
    }
    if p.contains_key("FlightLoop") && p.contains_key("HomingLoop") {
        return Err(format!("{settings}.FlightLoop conflicts with HomingLoop"));
    }
    if p.contains_key("BounceDelay") || p.contains_key("BounceLayer") {
        require(&settings, p, "BounceSound")?;
    }
    for key in
        ["HomingLoop", "HomingStop", "FlightLoop", "FlightStop", "SpawnSound", "EndSound", "BounceSound", "BounceLayer"]
    {
        if let Some(s) = p.get(key).and_then(Value::as_str)
            && !super::super::equipment::cue_name(s)
        {
            return Err(format!("{settings}.{key}: expected a cue name"));
        }
    }
    // A point uses the ordinary zero-radius sphere at the shot origin. It
    // can still meet a hurt shape. Never infer one from a missing component.
    if p.get("PointHit") == Some(&Value::Bool(true)) {
        if p.get("HitBoxOn?") != Some(&Value::Bool(true))
            || cs.contains_key("HitBox")
            || cs.contains_key("HitBox2D")
            || p.contains_key("HitForward")
            || p.contains_key("HitBoxScale")
            || p.get("GrowRadius") == Some(&Value::Bool(true))
        {
            return Err(format!("{settings}.PointHit needs HitBoxOn? without a hit shape, offset or scale"));
        }
    } else if p.get("HitBoxOn?") == Some(&Value::Bool(true)) || p.contains_key("HitForward") {
        require(&components, cs, "HitBox")?;
    }
    if p.get("Supports2DHitboxes") == Some(&Value::Bool(true)) {
        require(&components, cs, "HitBox2D")?;
    }
    if p.get("TakesDamage") == Some(&Value::Bool(true)) || reflectable {
        require(&components, cs, "HurtBox")?;
        require(&components, cs, "Comp_Actor_Destructible")?;
    }
    if super::super::probes::enabled(p) {
        super::super::probes::validate(&path, p, cs)?;
    }
    for (key, profile) in SHAPES {
        let Some(Value::Obj(shape)) = body.components.get_mut(key) else { continue };
        let fields = [("CollisionProfileName".into(), Value::Str(profile.into()))];
        shape.insert("BodyInstance".into(), Value::Obj(fields.into()));
    }
    launch_phase(&path, body)?;
    Ok("ParentProjectilePhysics_C SpawnedActorParent_C Actor")
}

pub(super) fn spawner(at: &str, kind: &str, p: &Props, socket: Option<&str>, attached: bool) -> Result<(), String> {
    let body = kind == "@body";
    let aim = p.get("AimOn") == Some(&Value::Bool(true));
    if body && (socket.is_some() || attached || aim) {
        return Err(format!("{at}: world actors spawn independently without Socket, AttachToActor or AimOn"));
    }
    if aim && attached {
        return Err(format!("{at}.AttachToActor: aimed shots spawn independently"));
    }
    if body && let Some(t) = p.get("Transforms").and_then(Value::as_obj) {
        let depth = t.get("Translation").and_then(Value::as_obj).and_then(|v| v.get("X")).and_then(Value::as_f64);
        let turned = t.get("Rotation").and_then(Value::as_obj).is_some_and(|q| {
            XYZ.iter().any(|&axis| q.get(axis).and_then(Value::as_f64).is_some_and(|x| x != 0.))
                || q.get("W").and_then(Value::as_f64).is_some_and(|w| w.abs() != 1.)
        });
        if depth.is_some_and(|x| x != 0.) || turned {
            return Err(format!("{at}.Transforms: world actors only use translation on the YZ plane"));
        }
    }
    for key in ["InitialSpeed", "MaxSpeed"] {
        if let Some(v) = p.get(key)
            && !number(v, 0., if body { 0. } else { 65535. })
        {
            return Err(format!("{at}.{key}: unsupported spawn speed for {kind}"));
        }
    }
    if let Some(dir) = p.get("InitialMovementDirection") {
        let limit = if body { 0. } else { 1. };
        if !super::vector(dir, XYZ, -limit, limit) || dir.as_obj().and_then(|v| v["X"].as_f64()) != Some(0.) {
            return Err(format!(
                "{at}.InitialMovementDirection: expected a planar direction for shots, zero for bodies"
            ));
        }
    }
    if let Some(scale) = p.get("Transforms").and_then(Value::as_obj).and_then(|t| t.get("Scale3D")) {
        if !super::vector(scale, XYZ, 0.001, 1000.) {
            return Err(format!("{at}.Transforms.Scale3D: expected a positive uniform scale"));
        }
        let v = scale.as_obj().expect("checked scale");
        if v["X"] != v["Y"] || v["Y"] != v["Z"] || (body && v["X"].as_f64() != Some(1.)) {
            return Err(format!("{at}.Transforms.Scale3D: expected uniform scale for shots, unit scale for bodies"));
        }
    }
    Ok(())
}
