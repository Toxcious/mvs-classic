//! Spawned bodies and their contact data. A package chooses local roles. Only the
//! compiler supplies the engine classes and interfaces used by the shared handlers.
mod satchel;
mod scripted;

use crate::actors::classes::scripted_role;
use mvs_data::{
    CharData, GameData, Props, Value,
    boxes::BoxKind,
    fighter::{ActorDef, Map},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const DROP: &str = "Item_Sandwich_C";
const WAVE: [&str; 5] = ["Shockwave0", "Shockwave1", "Shockwave2", "Shockwave3", "ShockwaveDefault"];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Objects {
    bodies: Map<Body>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Body {
    /// A local class filter for spawns and activations. Settings and hooks
    /// still come from the actor's own declaration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end_spawn: Option<super::payload::EndSpawn>,
    settings: Props,
    components: Props,
}

impl Objects {
    #[cfg(feature = "package-parity")]
    pub(super) fn project(d: &CharData) -> Self {
        if d.key == "tomandjerry" {
            return scripted::project(d);
        }
        let mut bodies = Map::new();
        for (name, a) in d.fighter.actors.iter().flatten() {
            if name == DROP {
                continue;
            }
            // Only project the sim inputs. The mesh, particle systems, replicated
            // defaults, timer handles and the initial copies of variables stay out.
            let mut settings = a.p.clone();
            settings.retain(|key, _| field("settings", key).is_some());
            let mut components = a.components.clone();
            components.retain(|key, _| component(key).is_some());
            bodies.insert(name.clone(), Body { parent: None, end_spawn: None, settings, components });
        }
        Self { bodies }
    }

    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        let mut actors = Map::new();
        let mut ids = BTreeSet::new();
        let mut parents = Map::new();
        let mut payloads = Map::new();
        if self.bodies.contains_key("@heavy") && !self.bodies.contains_key("@throw") {
            return Err("objects.@heavy requires @throw".into());
        }
        for (name, mut body) in self.bodies {
            let script = scripted_role(&name);
            if super::probes::enabled(&body.settings) {
                if body.parent.is_some() || body.end_spawn.is_some() {
                    return Err(format!("objects.bodies.{name}: ContactProbe forbids parent and end_spawn"));
                }
                super::probes::check_marker(d, &name, &body.settings)?;
            }
            if let Some(end) = body.end_spawn.take() {
                if !matches!(script, Some(("@shot", _))) {
                    return Err(format!("objects.bodies.{name}.end_spawn requires a shot"));
                }
                payloads.insert(name.clone(), end);
            }
            if let Some(parent) = body.parent.take() {
                if !matches!((script, scripted_role(&parent)), (Some((a, _)), Some((b, _))) if a == b) {
                    return Err(format!("objects.bodies.{name}.parent: expected a local actor of the same kind"));
                }
                parents.insert(name.clone(), parent);
            }
            let parent = if let Some((kind, id)) = script {
                if !ids.insert(id) {
                    return Err(format!("objects.{name}: repeated actor index {id}"));
                }
                scripted::install(&name, kind, &mut body, &d.def.abilities)?
            } else if name == "@satchel" {
                satchel::install(&mut body, d.def.abilities.len())?;
                "SpawnedActorParent_C Actor"
            } else {
                let parent = match name.as_str() {
                    "@throw" | "@burst" => "ParentProjectilePhysics_C SpawnedActorParent_C Actor",
                    "@heavy" => "@throw ParentProjectilePhysics_C SpawnedActorParent_C Actor",
                    "@wave" | "@pickup" => "SpawnedActorParent_C Actor",
                    _ => return Err(format!("objects.{name}: unknown actor role")),
                };
                body.check(&name)?;
                parent
            };
            super::status::check_grants(d, &format!("objects.{name}.settings"), &body.settings)?;
            super::status::check_grants(d, &format!("objects.{name}.components"), &body.components)?;
            let ifaces = if name == "@pickup" || matches!(script, Some(("@body", _))) {
                "BPI_SpawnedActor_C BPI_ElementalSystem_C BPI_Attacker_C"
            } else {
                "BPI_Projectiles_C BPI_SpawnedActor_C BPI_ElementalSystem_C BPI_Attacker_C"
            };
            actors.insert(
                name,
                ActorDef {
                    p: body.settings,
                    components: body.components,
                    supers: Some(parent.into()),
                    ifaces: Some(ifaces.into()),
                },
            );
        }
        // Flatten the local chain after all slots have been checked. The
        // engine uses this same list for both class filters and spawn caps.
        for name in parents.keys() {
            let mut cursor = name;
            let mut chain = String::new();
            let mut seen = BTreeSet::from([name]);
            while let Some(parent) = parents.get(cursor) {
                if !actors.contains_key(parent) || !seen.insert(parent) {
                    return Err(format!("objects.bodies.{name}.parent: missing or cyclic ancestor {parent}"));
                }
                if super::probes::enabled(&actors[parent].p) {
                    return Err(format!("objects.bodies.{name}.parent: ContactProbe cannot be a parent"));
                }
                chain.push_str(parent);
                chain.push('#');
                chain.push_str(&d.key);
                chain.push(' ');
                cursor = parent;
            }
            let actor = actors.get_mut(name).expect("declared child");
            chain.push_str(actor.supers.as_deref().expect("installed family"));
            actor.supers = Some(chain);
        }
        super::payload::install(d, &mut actors, payloads)?;
        // Item declarations already carry their package key.
        if let Some(previous) = d.fighter.actors.take() {
            actors.extend(previous.into_iter().filter(|(k, _)| k.starts_with("@actor.item.")));
        }
        d.fighter.actors = Some(actors);
        Ok(())
    }
}

/// Check each spawn site against the owning fighter's shape layout and the
/// lifetime rules of its actor. These are independent of activation requests.
pub(super) fn validate_spawners(d: &CharData) -> Result<(), String> {
    let sockets: BTreeSet<_> =
        d.boxes.shapes.iter().filter(|s| s.kind == BoxKind::Socket).map(|s| s.name.to_lowercase()).collect();
    let root = d.boxes.shapes.iter().any(|s| s.kind == BoxKind::Socket && s.name == "socket:Root");
    let lists = d.fighter.montages.iter().map(|(key, m)| (key, &m.notifies)).chain(d.def.seq_notifies.iter());
    for (key, notes) in lists {
        for (i, n) in notes.iter().enumerate() {
            let Some(role) = n.p.get("ActorClass").and_then(Value::as_str) else { continue };
            let at = format!("{key}.notifies[{i}] ({}).p", n.cls);
            let body = d
                .fighter
                .actors
                .as_ref()
                .and_then(|a| a.get(role))
                .ok_or_else(|| format!("{at}.ActorClass: undeclared actor {role}"))?;
            let socket = n.p.get("Socket").and_then(Value::as_str).filter(|s| *s != "None");
            let attached = n.p.get("AttachToActor").and_then(Value::as_bool) == Some(true);
            let shot = matches!(scripted_role(role), Some(("@shot", _)));
            super::payload::site(&at, &n.p, &body.p, shot, attached)?;
            if super::probes::enabled(&body.p) {
                super::probes::site(&at, &n.cls, &n.p)?;
            }
            if let Some((kind, _)) = scripted_role(role) {
                scripted::spawner(&at, kind, &n.p, socket, attached)?;
            }
            if attached && matches!(role, "@wave" | "@pickup" | "@satchel") {
                return Err(format!("{at}.AttachToActor: {role} spawns independently"));
            }
            match role {
                "@wave" => {
                    // ground_wave::spawn resolves only the exact Root shape.
                    if socket != Some("Root") || !root {
                        return Err(format!("{at}.Socket: @wave requires Root and a socket:Root shape"));
                    }
                    continue;
                }
                "@pickup" => {
                    if socket.is_some() {
                        return Err(format!("{at}.Socket: @pickup spawns at the owner without a socket"));
                    }
                    continue;
                }
                _ => {}
            }
            // Reflection changes the owner. follow_at would then read a socket
            // index from the old fighter against the new fighter's sampler.
            let reflectable = body.p.get("CanBeReflected").and_then(Value::as_bool) == Some(true);
            if attached && reflectable {
                return Err(format!("{at}.AttachToActor: {role} has CanBeReflected enabled"));
            }
            if let Some(socket) = socket {
                if !sockets.contains(&format!("socket:{socket}").to_lowercase()) {
                    return Err(format!("{at}.Socket: unknown socket {socket} for {role}"));
                }
            } else if attached && !shot {
                return Err(format!("{at}.Socket: attached {role} requires a declared socket"));
            }
            // A conditional spawner tests its guards again on interruption.
            // A reflected shot leaves the list used by DestroyAllActorsOnNotifyEnd.
            if role == "@burst"
                && !body.p.contains_key("MaxLifetime")
                && (reflectable
                    || n.cls != "AnimNotify_Spawner_C"
                    || n.p.get("AimOn").and_then(Value::as_bool) == Some(true)
                    || n.p.get("DestroyAllActorsOnNotifyEnd").and_then(Value::as_bool) != Some(true))
            {
                return Err(format!(
                    "{at}.DestroyAllActorsOnNotifyEnd: @burst needs MaxLifetime or unconditional cleanup of a non-reflectable direct spawn"
                ));
            }
        }
    }
    Ok(())
}

/// Bind references after all checks on the short source names, before adding
/// any shared item. A reflected shot can then use ordinary peer lookup.
pub(crate) fn scope(d: &mut CharData) -> Result<(), String> {
    let fighter = &mut d.fighter;
    let actors = fighter.actors.as_mut().ok_or("missing actor table")?;
    let key = |role: &str| format!("{role}#{}", d.key);
    let montage = fighter.montages.values_mut().chain(fighter.actor_montages.iter_mut().flat_map(Map::values_mut));
    let seq = fighter.seq_notifies.iter_mut().flat_map(Map::values_mut).chain(d.def.seq_notifies.values_mut());
    for n in montage.flat_map(|m| &mut m.notifies).chain(seq.flatten()) {
        for field in ["ActorClass", "SpawnedActorClass"] {
            if let Some(Value::Str(role)) = n.p.get_mut(field) {
                // The built-in aimer is selected by this literal before actor
                // lookup. Only a checked activation may refer to it.
                if field == "SpawnedActorClass"
                    && n.cls == "AnimNotify_ActivateSpawned_C"
                    && role == "ProjectileAimer_C"
                {
                    continue;
                }
                if !actors.contains_key(role.as_str()) {
                    return Err(format!("{}.{field}: undeclared actor {role}", n.cls));
                }
                if field == "SpawnedActorClass" && super::probes::enabled(&actors[role.as_str()].p) {
                    return Err(format!("{}.{field}: cannot activate a ContactProbe", n.cls));
                }
                *role = key(role);
            }
        }
    }
    let mut scoped = Map::new();
    for (role, mut actor) in std::mem::take(actors) {
        if role.starts_with("@actor.item.") {
            scoped.insert(role, actor);
            continue;
        }
        if role == "@heavy"
            && let Some(s) = &mut actor.supers
        {
            *s = s.replacen("@throw", &key("@throw"), 1);
        }
        scoped.insert(key(&role), actor);
    }
    *actors = scoped;
    Ok(())
}

// The fixed throws can drop a shared item. Its original settings
// must be available even when both fighters are packages and stage items are off.
pub(crate) fn bind_item(d: &mut CharData, data: &GameData) -> Result<(), String> {
    let Some(actors) = &mut d.fighter.actors else { return Ok(()) };
    if actors.values().any(|a| a.p.get("ActorClassSpawnedAtDeath").and_then(Value::as_str) == Some(DROP)) {
        let item = data
            .default_char()
            .fighter
            .actors
            .as_ref()
            .and_then(|a| a.get(DROP))
            .ok_or_else(|| format!("{}: missing shared item {DROP}", d.key))?;
        actors.insert(DROP.into(), item.clone());
    }
    Ok(())
}

fn component(k: &str) -> Option<&'static str> {
    match k {
        "Comp_Pawn_PassiveBuffManager" => Some("passive"),
        "Comp_Actor_Destructible" => Some("destructible"),
        "Comp_Pawn_DamageManager" => Some("damage_manager"),
        "ProjectileMovement" => Some("movement"),
        "Capsule" | "SceneRoot" | "HitBox" | "HitBox2D" | "HurtBox" => Some("shape"),
        _ if WAVE.contains(&k) => Some("shape"),
        _ => None,
    }
}

impl Body {
    fn check(&self, name: &str) -> Result<(), String> {
        let path = format!("objects.{name}");
        let p = &self.settings;
        check_fields(&format!("{path}.settings"), "settings", p)?;
        let item = p.get("ActorClassSpawnedAtDeath").and_then(Value::as_str);
        if item.is_some() != (p.get("SpawnActorAtDeath") == Some(&Value::Bool(true)))
            || (item.is_some() && !matches!(name, "@throw" | "@heavy"))
        {
            return Err(format!("{path}.settings.SpawnActorAtDeath: expected a shared drop on a thrown actor"));
        }
        if p.contains_key("DurationToGravity") != p.contains_key("Projectile Gravity Scale") {
            return Err(format!("{path}.settings.DurationToGravity: requires Projectile Gravity Scale and vice versa"));
        }
        let cs = &self.components;
        let projectile = matches!(name, "@throw" | "@heavy" | "@burst");
        if !projectile && p.get("CanBeReflected") == Some(&Value::Bool(true)) {
            return Err(format!("{path}.settings.CanBeReflected: only projectiles can be reflected"));
        }
        for (k, v) in cs {
            let at = format!("{path}.components.{k}");
            let kind = component(k).ok_or_else(|| format!("{at}: unknown component"))?;
            let obj = v.as_obj().ok_or_else(|| format!("{at}: expected a table"))?;
            check_fields(&at, kind, obj)?;
            // The component hierarchy is a small tree, never arbitrary links.
            let parent = match k.as_str() {
                "SceneRoot" if name == "@wave" => Some("Capsule"),
                "HitBox" | "HitBox2D" | "HurtBox" if projectile => Some("Capsule"),
                _ if name == "@wave" && WAVE.contains(&k.as_str()) => Some("SceneRoot"),
                "Capsule" => None,
                _ if kind != "shape" => None,
                _ => return Err(format!("{at}: shape is not used by this actor")),
            };
            if parent != obj.get("AttachParent").and_then(Value::as_str) {
                return Err(format!("{at}.AttachParent: invalid attachment"));
            }
        }
        let cap =
            cs.get("Capsule").and_then(Value::as_obj).ok_or_else(|| format!("{path}.components.Capsule required"))?;
        if name == "@pickup" {
            let r = cap.get("CapsuleRadius").and_then(Value::as_f64);
            let h = cap.get("CapsuleHalfHeight").and_then(Value::as_f64);
            if !matches!((r,h), (Some(r), Some(h)) if h >= r) {
                return Err(format!("{path}.components.Capsule: expected radius and half height >= radius"));
            }
        }
        if name == "@wave" {
            for key in ["DamageAmounts", "VacuumLocations", "HitDamage", "VacuumConfig"] {
                if !p.contains_key(key) {
                    return Err(format!("{path}.settings.{key} required"));
                }
            }
            for key in WAVE.into_iter().chain(["SceneRoot"]) {
                if !cs.contains_key(key) {
                    return Err(format!("{path}.components.{key} required"));
                }
            }
        }
        if projectile {
            for key in ["HitBox", "HitBox2D", "HurtBox", "ProjectileMovement"] {
                if !cs.contains_key(key) {
                    return Err(format!("{path}.components.{key} required"));
                }
            }
            if !p.contains_key("HitBoxDamage") {
                return Err(format!("{path}.settings.HitBoxDamage required"));
            }
            if name != "@burst" && !p.contains_key("MaxLifetime") {
                return Err(format!("{path}.settings.MaxLifetime required for a thrown actor"));
            }
        }
        Ok(())
    }
}

enum Field {
    Flag,
    Number(f64, f64),
    Integer(u16),
    Text,
    OptionalText,
    Empty,
    Choices(&'static [&'static str]),
    Names,
    Buff,
    Object(&'static str),
    Rows(&'static str, usize),
    Vector(&'static [&'static str], f64, f64),
    Damage,
    Positions,
}

const XY: &[&str] = &["X", "Y"];
const XYZ: &[&str] = &["X", "Y", "Z"];
const ROT: &[&str] = &["Pitch", "Roll", "Yaw"];

// A field is valid only in the record its handler reads. Delay and lifetime
// fields feed countdown loops at spawn, so bound them before narrowing.
fn field(scope: &str, key: &str) -> Option<Field> {
    use Field::{
        Buff, Choices, Damage, Empty, Flag, Integer, Names, Number, Object, OptionalText, Positions, Rows, Text, Vector,
    };
    Some(match (scope, key) {
        (
            "settings",
            "AimDownProjectileMovement"
            | "ApplyHitPauseToOwner"
            | "CanBeReflected"
            | "CanProjectileClank"
            | "DestroyedOnHit"
            | "DestroyOnBlocked"
            | "DestroyOnCollideWithEnvironment"
            | "DestroyOnExitedArena?"
            | "DestroyOnHitDestructibleEnvironment"
            | "DestroyOnHitFighter"
            | "DestroyOnHitHeavyProjectile"
            | "DestroyOnHitProjectile"
            | "Die With Instigator"
            | "EnableProjectileMovement"
            | "HitBoxOn?"
            | "PolymorphScaleUp?"
            | "ReceiveChargeValuesFromInstigator"
            | "SpawnActorAtDeath"
            | "Supports2DHitboxes"
            | "TakesDamage"
            | "UpdateAttackID"
            | "ForceSpawnPositionInsideBlastBox",
        ) => Flag,
        ("settings", "ActorClassSpawnedAtDeath") => Choices(&[DROP]),
        ("settings", "SpawnAtDeathChance") => Number(0., 1.),
        ("settings", "Ak Death Location" | "AK_Rock_Explosion" | "DeathVFX" | "FinalHitEffectOverride" | "MeshTag") => {
            OptionalText
        }
        ("settings", "ProjectileAttackType") => Integer(2),
        ("settings", "Death VFX Offset") => Vector(XYZ, -65535., 65535.),
        ("settings", "DeathVFXRotation") | ("shape", "RelativeRotation") => Vector(ROT, -65535., 65535.),
        ("settings", "DeathVFXScale" | "HitBoxScale") | ("shape", "RelativeScale3D") => Vector(XYZ, 0.0001, 1000.),
        ("settings", "HitBoxDamage" | "HitDamage") => Object("hit"),
        ("settings", "Health" | "HP") => Number(0., 65535.),
        ("settings", "HitBoxTags" | "Tags") | ("shape", "ComponentTags") => Names,
        ("settings", "On Hit Buffs" | "On Hit Buffs Param") => Object("contacts"),
        ("contacts", "OnHitBuffs") => Rows("contact", 16),
        ("contact", "AppliedBuffs") | ("status", "Buff") => Buff,
        (
            "contact",
            "ApplyBuffSelf?" | "ApplyBuffHit?" | "ApplyBuffAlly?" | "ApplyBuffEnemy?" | "RequireHitToApplyBuffToSelf",
        ) => Flag,
        ("contact", "StackCount") | ("status", "StartingStacks") => Integer(255),
        ("settings", "MaxLifetime") => Number(0.001, 600.),
        (
            "settings",
            "DurationToGravity"
            | "Collectable_Timer"
            | "AllyDeflectBufferDuration"
            | "FinalHitPauseTime"
            | "VacuumHitPause",
        )
        | ("contact", "BuffDuration")
        | ("status", "Duration")
        | ("hit", "HitPauseTime")
        | ("vacuum", "VacuumDuration" | "VacuumPause") => Number(0., 600.),
        ("settings", "Projectile Gravity Scale") | ("movement", "ProjectileGravityScale") => Number(-1000., 1000.),
        ("settings", "VacuumConfig") | ("hit", "VacuumInfo") => Object("vacuum"),
        ("settings", "DamageAmounts") => Damage,
        ("settings", "VacuumLocations") => Positions,
        (
            "hit",
            "AccountForVelocityWithVacuumKnockback"
            | "ApplyHitPauseToDamageDealer"
            | "ArmorPierce"
            | "DestroyProjectiles"
            | "DirectKnockbackTowardsSocket"
            | "DirectionalKnockback"
            | "DoLOSCheck"
            | "ForceKnockback"
            | "HitEachActorOnlyOnce"
            | "HitOnlyOneFighter"
            | "IgnoreFacing"
            | "IgnoreKBI"
            | "KnockBackMirror"
            | "PlayOnHitEffects"
            | "QueueHitPauseUntilPoses"
            | "ReflectProjectiles"
            | "VacuumKnockback"
            | "VelocityInsteadOfFacing",
        ) => Flag,
        ("hit", "AttackAnimation" | "IgnoreActor") | ("status", "Icon") => Empty,
        ("hit", "AttackDecayName" | "AttackTag" | "KnockbackTargetSocket") | ("vacuum", "VacuumTargetSocket") => Text,
        ("hit", "ControllerRumble") => Choices(super::settings::RUMBLES),
        ("hit", "OnHitAudio" | "OnHitEffectOverride") => OptionalText,
        (
            "hit",
            "BaseKnockBack" | "Damage" | "HitStunMult" | "KBI_Multiplier" | "KBScalingStartingDmg" | "KnockBackScaling",
        ) => Number(0., 65535.),
        ("hit", "AdditiveKBMode") => Choices(&["AdditiveKBMode::NewEnumerator0", "AdditiveKBMode::NewEnumerator2"]),
        ("hit", "AttackID") => Integer(65535),
        ("hit", "AttackDecayType") => Integer(0),
        ("hit", "HitReaction") => Integer(6),
        ("hit", "KnockBackDirectionVector" | "KnockbackSocketOffset") | ("vacuum", "VacuumSocketOffset") => {
            Vector(XY, -65535., 65535.)
        }
        (
            "vacuum",
            "UseVacuumKnockBack"
            | "VacuumTowardsInstigatingFighter"
            | "ForceSmallHitEffects"
            | "AccountForAttackerVelocity",
        ) => Flag,
        ("vacuum", "VacuumStrengthAlpha") => Number(0., 1.),
        ("passive", "Buffs") => Rows("status", 16),
        ("status", "BuffSelf" | "BuffAllies" | "BuffOpponents") => Flag,
        ("damage_manager", "CanTakeDamage") | ("destructible", "IsProjectile") => Flag,
        ("movement", "bRotationFollowsVelocity") => Flag,
        ("movement", "InitialSpeed" | "MaxSpeed") => Number(0., 65535.),
        ("movement", "Velocity") | ("shape", "RelativeLocation") => Vector(XYZ, -65535., 65535.),
        ("shape", "BodyInstance") => Object("body"),
        ("shape", "AttachParent") => Text,
        ("shape", "CapsuleHalfHeight" | "CapsuleRadius" | "SphereRadius") => Number(0.01, 65535.),
        ("shape", "AreaClass") => Choices(&["NavArea_Obstacle"]),
        ("shape", "CanCharacterStepUpOn") => Choices(&["ECB_No"]),
        (
            "shape",
            "bAbsoluteScale"
            | "bGenerateOverlapEvents"
            | "bAbsoluteRotation"
            | "bApplyImpulseOnDamage"
            | "bIgnoreRadialForce"
            | "bIgnoreRadialImpulse",
        ) => Flag,
        (
            "body",
            "bEnableGravity"
            | "bLockXTranslation"
            | "bNotifyRigidBodyCollision"
            | "bLockYRotation"
            | "bLockZRotation"
            | "bOverrideMass"
            | "bSimulatePhysics",
        ) => Flag,
        ("body", "InertiaTensorScale") => Vector(XYZ, 0.001, 1_000_000.),
        ("body", "MassInKgOverride") => Number(0.001, 65535.),
        ("body", "AngularDamping" | "LinearDamping") => Number(0., 65535.),
        ("body", "CollisionEnabled") => Choices(&[
            "ECollisionEnabled::NoCollision",
            "ECollisionEnabled::QueryAndPhysics",
            "ECollisionEnabled::QueryOnly",
        ]),
        ("body", "CollisionProfileName") => Choices(&[
            "Custom",
            "ProjectileNavNoPlatform",
            "ProjectileNavPlatform",
            "HitBox",
            "ProjectileDestructible",
            "NoCollision",
        ]),
        ("body", "ObjectType") => {
            Choices(&["ECC_GameTraceChannel3", "ECC_GameTraceChannel8", "ECC_PhysicsBody", "ECC_WorldStatic"])
        }
        ("body", "CollisionResponses") => Object("responses"),
        ("responses", "ResponseArray") => Rows("channel", 32),
        ("channel", "Channel") => Choices(&[
            "WorldDynamic",
            "WorldStatic",
            "Pawn",
            "Visibility",
            "Camera",
            "PhysicsBody",
            "Vehicle",
            "Destructible",
            "Platform",
            "DamageDestructible",
            "Item",
            "Cleanse",
            "HitBox",
            "ItemDestructible",
            "ProjectileDestructible",
            "Portal",
            "HurtBox",
        ]),
        ("channel", "Response") => Choices(&["ECR_Block", "ECR_Ignore", "ECR_Overlap"]),
        _ => return None,
    })
}

fn text(v: &Value) -> bool {
    v.as_str().is_some_and(|s| (1..=192).contains(&s.len()) && !s.chars().any(char::is_control))
}

fn number(v: &Value, lo: f64, hi: f64) -> bool {
    v.as_f64().is_some_and(|n| (lo..=hi).contains(&n))
}

fn vector(v: &Value, axes: &[&str], lo: f64, hi: f64) -> bool {
    v.as_obj()
        .is_some_and(|p| p.len() == axes.len() && axes.iter().all(|&k| p.get(k).is_some_and(|x| number(x, lo, hi))))
}

pub(super) fn check_fields(path: &str, scope: &str, obj: &Props) -> Result<(), String> {
    for (key, v) in obj {
        let at = format!("{path}.{key}");
        let Some(kind) =
            field(scope, key).or_else(|| scripted::field(scope, key)).or_else(|| satchel::field(scope, key))
        else {
            return Err(format!("{at}: unknown field"));
        };
        let bad = || format!("{at}: invalid value");
        let valid = match kind {
            Field::Flag if scope == "status" && matches!(key.as_str(), "BuffAllies" | "BuffOpponents") => {
                v.as_bool() == Some(false)
            }
            Field::Flag => v.as_bool().is_some(),
            Field::Number(lo, hi) => number(v, lo, hi),
            Field::Integer(max) => number(v, 0., f64::from(max)) && v.as_f64().is_some_and(|n| n % 1. == 0.),
            Field::Text => text(v),
            Field::OptionalText => v.is_null() || text(v),
            Field::Empty => v.is_null(),
            Field::Choices(options) => {
                (matches!(key.as_str(), "ActorClassSpawnedAtDeath" | "ControllerRumble") && v.is_null())
                    || v.as_str().is_some_and(|s| options.contains(&s))
            }
            Field::Names => v.as_arr().is_some_and(|a| a.len() <= 32 && a.iter().all(text)),
            Field::Buff if scope == "status" => {
                matches!(v.as_str(), Some("@size" | "Buff_Elemental_Fireproof_C" | "Buff_Elemental_Iceproof_C"))
            }
            Field::Buff if v.as_str().is_some_and(super::status::markers::valid) => {
                scope == "shot_contact"
                    && obj.get("ApplyBuffSelf?") == Some(&Value::Bool(true))
                    && ["ApplyBuffHit?", "ApplyBuffAlly?", "ApplyBuffEnemy?"]
                        .iter()
                        .all(|&key| obj.get(key) != Some(&Value::Bool(true)))
            }
            Field::Buff => v.as_str().is_some_and(super::status::shared),
            Field::Object(child) => {
                check_fields(&at, child, v.as_obj().ok_or_else(bad)?)?;
                true
            }
            Field::Rows(child, max) => {
                let rows = v.as_arr().filter(|a| a.len() <= max).ok_or_else(bad)?;
                for (i, row) in rows.iter().enumerate() {
                    check_fields(&format!("{at}[{i}]"), child, row.as_obj().ok_or_else(bad)?)?;
                }
                true
            }
            Field::Vector(axes, lo, hi) => vector(v, axes, lo, hi),
            Field::Damage => v.as_arr().is_some_and(|a| a.len() == 4 && a.iter().all(|x| number(x, 0., 65535.))),
            Field::Positions => {
                v.as_arr().is_some_and(|a| a.len() == 4 && a.iter().all(|x| vector(x, XY, -65535., 65535.)))
            }
        };
        if !valid {
            return Err(bad());
        }
    }
    let required: &[&str] = match scope {
        "contact" | "shot_contact" => &["AppliedBuffs"],
        "status" => &["Buff"],
        "channel" | "platform" => &["Channel", "Response"],
        _ => &[],
    };
    for &key in required {
        if !obj.contains_key(key) {
            return Err(format!("{path}.{key} required"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawn_site(role: &str, cls: &str, settings: &str, fields: &str) -> CharData {
        use mvs_data::fighter::{Notify, NotifyTick};
        let mut d = crate::package::body("mod.test.spawners", Default::default());
        for name in ["socket:Root", "socket:Hand"] {
            let mut socket = d.boxes.shapes[0].clone();
            socket.kind = BoxKind::Socket;
            socket.name = name.into();
            d.boxes.shapes.push(socket);
        }
        let a = ActorDef {
            p: serde_json::from_str(settings).unwrap(),
            components: Props::new(),
            supers: None,
            ifaces: None,
        };
        d.fighter.actors = Some([(role.into(), a)].into());
        let mut p: Props = serde_json::from_str(fields).unwrap();
        p.insert("ActorClass".into(), Value::Str(role.into()));
        let n = Notify {
            cls: cls.into(),
            inst: None,
            t: 0.,
            dur: 0.1,
            state: true,
            tick: NotifyTick::BranchingPoint,
            track: 0,
            p,
            seq: None,
            slot: None,
        };
        d.def.seq_notifies.insert("Palm".into(), vec![n]);
        d
    }

    #[test]
    fn preview_binds_the_same_actor_keys_and_notify_references_as_a_match() {
        use crate::package::Definition;
        use std::sync::Arc;

        for role in ["@satchel", "@shot:0", "@body:1"] {
            let mut d = spawn_site(role, "AnimNotify_Spawner_C", "{}", "{}");
            d.fighter.pawn.insert("@simulation".into(), Value::Bool(true));
            let item = format!("@actor.item.0#{}", d.key);
            let actors = d.fighter.actors.as_mut().unwrap();
            let actor = actors[role].clone();
            actors.insert(item.clone(), actor);

            let def = Definition(Arc::new(d), None, None, None, None);
            let preview = def.clone().into_preview_data().unwrap();
            let mut bound = (**def.data()).clone();
            scope(&mut bound).unwrap();
            let class = format!("{role}#{}", bound.key);
            let keys = |data: &CharData| data.fighter.actors.as_ref().unwrap().keys().cloned().collect::<Vec<_>>();
            assert_eq!(keys(&preview), keys(&bound));
            assert_eq!(keys(&preview), [class.clone(), item]);
            assert_eq!(preview.def.seq_notifies["Palm"][0].p["ActorClass"].as_str(), Some(class.as_str()));
            assert!(def.data().fighter.actors.as_ref().unwrap().contains_key(role));
        }
    }

    #[test]
    fn reflected_shots_cannot_keep_a_foreign_socket_index() {
        let site = |fields: &str| {
            spawn_site("@throw", "AnimNotify_Spawner_C", r#"{"CanBeReflected":true,"MaxLifetime":2}"#, fields)
        };
        let bad = site(r#"{"Socket":"Hand","AttachToActor":true}"#);
        let e = validate_spawners(&bad).unwrap_err();
        assert!(e.contains("Palm.notifies[0]") && e.contains(".p.AttachToActor"), "{e}");
        validate_spawners(&site(r#"{"Socket":"hand"}"#)).unwrap();
        validate_spawners(&site("{}")).unwrap();
        let typo = site(r#"{"Socket":"Hnd"}"#);
        assert!(validate_spawners(&typo).unwrap_err().contains(".p.Socket"));
    }

    #[test]
    fn waves_need_the_exact_root_shape() {
        let site = |fields: &str| spawn_site("@wave", "AnimNotify_Spawner_C", "{}", fields);
        let mut wave = site(r#"{"Socket":"Root"}"#);
        validate_spawners(&wave).unwrap();
        wave.boxes.shapes.retain(|s| s.name != "socket:Root");
        assert!(validate_spawners(&wave).unwrap_err().contains(".p.Socket"));
        let attached = site(r#"{"Socket":"Root","AttachToActor":true}"#);
        assert!(validate_spawners(&attached).unwrap_err().contains(".p.AttachToActor"));
        let other = site(r#"{"Socket":"Hand"}"#);
        assert!(validate_spawners(&other).unwrap_err().contains(".p.Socket"));
    }

    #[test]
    fn burst_teardown_survives_a_miss_or_interruption() {
        let spawn = "AnimNotify_Spawner_C";
        let conditional = "AnimNotify_ConditionalSpawner_C";
        let all = r#"{"DestroyAllActorsOnNotifyEnd":true,"Socket":"Root","AttachToActor":true}"#;
        let burst = |cls, settings, fields| spawn_site("@burst", cls, settings, fields);
        validate_spawners(&burst(spawn, "{}", all)).unwrap();
        validate_spawners(&burst(conditional, r#"{"MaxLifetime":0.5}"#, "{}")).unwrap();
        for d in [
            burst(spawn, "{}", "{}"),
            burst(conditional, "{}", all),
            burst(spawn, r#"{"CanBeReflected":true}"#, r#"{"DestroyAllActorsOnNotifyEnd":true}"#),
            burst(spawn, "{}", r#"{"DestroyLastActorsOnNotifyEnd":true}"#),
        ] {
            let e = validate_spawners(&d).unwrap_err();
            assert!(e.contains(".p.DestroyAllActorsOnNotifyEnd") && e.contains("MaxLifetime"), "{e}");
        }
    }

    #[test]
    fn projectile_hit_rumble_can_be_absent_but_must_resolve_when_set() {
        let check = |value| {
            let packet = [("ControllerRumble".into(), value)].into();
            check_fields("objects.@throw.settings.HitBoxDamage", "hit", &packet)
        };
        check(Value::Null).unwrap();
        check(Value::Str("HeavyForceFeedbackRumbleEffect".into())).unwrap();
        assert!(check(Value::Str("typo".into())).unwrap_err().contains("HitBoxDamage.ControllerRumble"));
    }

    #[test]
    fn reject_passive_targets_the_actor_does_not_apply() {
        for target in ["BuffAllies", "BuffOpponents"] {
            let p = [(target.to_owned(), Value::Bool(true))].into();
            let e = check_fields("objects.@heavy.passive", "status", &p).unwrap_err();
            assert!(e.contains(target), "{e}");
        }
    }

    #[test]
    fn reject_recursive_spawns_unknown_hit_fields_and_unbounded_delays() {
        for (key, value) in [
            ("ActorClassSpawnedAtDeath", Value::Str("@throw".into())),
            ("ActorClassSpawnedAtDeath", Value::Str("ForeignActor_C".into())),
            ("HitBoxDamage", Value::Obj([("OtherClass".into(), Value::Null)].into())),
            ("DurationToGravity", Value::Num(1e20)),
            ("Collectable_Timer", Value::Num(f64::NAN)),
            ("VacuumLocations", Value::Arr(Vec::new())),
        ] {
            let p = [(key.to_owned(), value)].into();
            let e = check_fields("objects.@throw.settings", "settings", &p).unwrap_err();
            assert!(e.contains(key), "{e}");
        }
    }
}
