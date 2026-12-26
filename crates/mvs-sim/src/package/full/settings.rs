//! Validate each shared notify at the package boundary. Property bags preserve
//! field order, explicit nulls and absent fields for the ordinary handlers.
use crate::actors::classes::scripted_role;
use mvs_data::{
    Props, Value,
    fighter::{Notify, NotifyTick},
};

type Fields = &'static [(&'static str, Kind)];

#[derive(Clone, Copy, Debug)]
enum Kind {
    Flag,
    Text,
    OptionalText,
    Rumble,
    Shake,
    Scalar,
    Positive,
    Nonnegative,
    Cooldown,
    Probability,
    Integer(i32, i32),
    Additive,
    AimType,
    Fade,
    Teleport,
    Actor,
    ActivationTarget,
    Buff,
    Grant,
    Contact,
    Removable,
    Condition,
    Null,
    Record(Fields),
    Complete(Fields),
    List(&'static Kind, usize),
}

use Kind::{
    Actor, Additive, AimType, Buff, Complete, Condition, Fade, Flag, Integer, List, Nonnegative, Null, OptionalText,
    Positive, Probability, Record, Scalar, Teleport, Text,
};

const XY: Kind = Complete(&[("X", Scalar), ("Y", Scalar)]);
const XYZ: Kind = Complete(&[("X", Scalar), ("Y", Scalar), ("Z", Scalar)]);
const ANGLES: Kind = Complete(&[("Pitch", Scalar), ("Roll", Scalar), ("Yaw", Scalar)]);
const AXES: Kind = Complete(&[("MirrorX", Flag), ("MirrorY", Flag), ("MirrorZ", Flag)]);
const ROTATION: Kind = Record(&[
    ("X", Scalar),
    ("Y", Scalar),
    ("Z", Scalar),
    ("W", Scalar),
    ("IsNormalized", Flag),
    ("Size", Nonnegative),
    ("SizeSquared", Nonnegative),
]);
const TRANSFORM: Kind = Complete(&[("Rotation", ROTATION), ("Scale3D", XYZ), ("Translation", XYZ)]);
const CONDITIONS: Kind = List(&Condition, 64);
const ACTIVATION: Kind = Complete(&[("ConditionNumber", Integer(0, 7)), ("ConditionValue", Flag)]);
pub(super) const AIMER: &str = "ProjectileAimer_C";
pub(super) const POINT: &str = "AnimNotify_PlayMontageNotify";
pub(super) const WINDOW: &str = "AnimNotify_PlayMontageNotifyWindow";
// The imported ForceFeedbackEffects. A package can name a curve, never drive
// the motors directly. The app still gates each play on the device and preferences.
pub(super) const RUMBLES: &[&str] = &[
    "SmallForceFeedbackRumbleEffect",
    "MediumForceFeedbackRumbleEffect",
    "HeavyForceFeedbackRumbleEffect",
    "ContinuousForceFeedbackRumbleEffect",
    "SmallLeft_ForceFeedbackRumbleEffect",
    "SmallRight_ForceFeedbackRumbleEffect",
    "MediumLeftForceFeedbackRumbleEffect",
    "MediumRightForceFeedbackRumbleEffect",
];
// Only the single-instance match effects in mvs_view::camera. The prematch
// rotation effect can stack arbitrarily and has no place on a fighter.
const SHAKES: &[&str] = &[
    "CameraShakeVeryLight_C",
    "CameraShakeLight_C",
    "CameraShakeMedium_C",
    "CameraShakeLarge_C",
    "CameraShakeWall_C",
    "CameraShakeBounces_C",
];
const BRANCH: Kind = Record(&[
    ("Attack", Text),
    ("Button", Text),
    ("Direction", Text),
    ("Conditions", CONDITIONS),
    ("Priority", Integer(i32::MIN, i32::MAX)),
    ("AbilitySlot", Integer(-1, 255)),
    ("AllowPreAttackRotation", Flag),
    ("DisplayName", OptionalText),
    ("UniqueId", Text),
]);

// combat/packet.rs reads both nested lists and their rows. A class in a hit
// packet must be checked just like the same class in an ApplyBuff.
const ON_HIT: Kind = Record(&[
    ("AppliedBuffs", Kind::Contact),
    ("ApplyBuffSelf?", Flag),
    ("ApplyBuffHit?", Flag),
    ("ApplyBuffAlly?", Flag),
    ("ApplyBuffEnemy?", Flag),
    ("RequireHitToApplyBuffToSelf", Flag),
    ("StackCount", Integer(0, 65535)),
    ("BuffDuration", Nonnegative),
]);
const VACUUM: Kind = Record(&[
    ("UseVacuumKnockBack", Flag),
    ("VacuumStrengthAlpha", Scalar),
    ("VacuumTowardsInstigatingFighter", Flag),
    ("VacuumTargetSocket", Text),
    ("VacuumSocketOffset", XY),
    ("VacuumDuration", Nonnegative),
    ("VacuumPause", Nonnegative),
    ("ForceSmallHitEffects", Flag),
    ("AccountForAttackerVelocity", Flag),
]);
pub(super) const SCALED_HIT: &str = "AnimNotify_HitframeWithSpecificScales_C";
const SCALES: &str = "Specific Scales Per Hit Box";
const HIT_SCALE: Kind =
    Complete(&[("Key", Text), ("Value", Complete(&[("X", Nonnegative), ("Y", Nonnegative), ("Z", Nonnegative)]))]);
const HIT: Fields = &[
    ("HitBoxTags", List(&Text, 128)),
    ("HitBoxScale", XYZ),
    ("KnockBackDirection", XY),
    ("Damage", Nonnegative),
    ("BaseKnockBack", Nonnegative),
    ("KnockBackScaling", Nonnegative),
    ("ChargeHitPauseMult", Scalar),
    ("HitReaction", Integer(0, 6)),
    ("HitPauseTime", Nonnegative),
    ("HitStunMult", Nonnegative),
    ("IgnoreKBI", Flag),
    ("KBI_Multiplier", Scalar),
    ("OnHitSound", Text),
    ("OnHitEffectOverride", Text),
    ("ControllerRumble", Kind::Rumble),
    ("KnockBackMirror", Flag),
    ("DirectionalKnockback", Flag),
    ("VelocityInsteadOfFacing", Flag),
    ("IgnoreFacing", Flag),
    ("DoLOSCheck", Flag),
    ("ForceKnockback", Flag),
    ("QueueHitPauseUntilPose", Flag),
    ("HitOnlyOneFighter", Flag),
    ("HitEachActorOnlyOnce", Flag),
    ("ApplyHitPauseToDamageDealer", Flag),
    ("ArmorPierce", Flag),
    ("DestroyProjectiles", Flag),
    ("ReflectProjectiles", Flag),
    ("AttackDecayType", Integer(0, 5)),
    ("AttackDecayName", Text),
    ("AdditiveKBMode", Additive),
    ("KBScalingStartingDmg", Scalar),
    ("KnockbackTargetSocket", Text),
    ("KnockbackSocketOffset", XY),
    ("Direct Knockback Toward Socket", Flag),
    ("Account for Velocity with Vacuum Knockback", Flag),
    ("VacuumInfo", VACUUM),
    ("ElementalBuffs", Complete(&[("ElementalBuffs", List(&Buff, 32))])),
    ("OnHitBuffs", Complete(&[("OnHitBuffs", List(&ON_HIT, 32))])),
];

// registry/spawner_notifies.rs and fighter/match_side/item_use.rs share the aiming data.
const AIM: Kind = Record(&[
    ("AimType", AimType),
    ("AimAngleMax", Scalar),
    ("AimAngleMin", Scalar),
    ("AimDistanceMax", Scalar),
    ("AimDistanceMin", Scalar),
    ("AimSpeed", Scalar),
    ("AimStartLocationOffset", XYZ),
    ("InputRotationOffset", Scalar),
    ("LaunchPowerMaxMultiplier", Scalar),
    ("LaunchPowerMinMultiplier", Scalar),
    ("LaunchPowerMultSpeed", Scalar),
    ("LockAimDirection", Flag),
    ("OnlyUseInputeY", Flag),
    ("StartAimDirection", XYZ),
    ("UseRightStickToAim", Flag),
]);
const SPAWN: Fields = &[
    ("ActorClass", Actor),
    ("Socket", Text),
    ("Transforms", TRANSFORM),
    ("AimInfo", AIM),
    ("ProjectileAimerTransform", TRANSFORM),
    ("AimOn", Flag),
    ("InitialMovementDirection", XYZ),
    ("InitialSpeed", Scalar),
    ("MaxSpeed", Scalar),
    ("ChargeAffectsInitialSpeed", Flag),
    ("ChargeSpeedMultiplier", Nonnegative),
    ("LifetimeSeconds", Nonnegative),
    ("EndSpawnChance", Probability),
    ("AttachToActor", Flag),
    ("DestroyAllActorsOnNotifyEnd", Flag),
    ("DestroyFirstActorsOnNotifyEnd", Flag),
    ("DestroyLastActorsOnNotifyEnd", Flag),
];
const MOVE: Fields = &[
    ("MoveVector", XY),
    ("XYOverride", Flag),
    ("ZOverride", Flag),
    ("BreakAttach", Flag),
    ("ClampSpeedOnEnd", Flag),
    ("StopOnEnd", Flag),
    ("SpeedClampMax", XY),
    ("SpeedClampMin", XY),
    ("ControlAngleMax", Scalar),
    ("ControlAngleMin", Scalar),
    ("ControlSpeed", Scalar),
    ("ControlSpeedDecay", Scalar),
    ("ControlSpeedFriction", Scalar),
    ("YStickInfluenceNeg", Scalar),
    ("YStickInfluencePos", Scalar),
    ("YStickMoveInfluence", Flag),
    ("UseAdditiveStickInfluence", Flag),
    ("BlockDownMovement", Flag),
    ("OnlyPerformOnGround", Flag),
    ("CornerCheck", Flag),
    ("DisablePredictiveHitboxes", Flag),
    ("WallSkate", Flag),
    ("IsEvade", Flag),
];
const EFFECT: Fields = &[
    ("SocketName", Text),
    ("ParticleTeam0", Text),
    ("ParticleTeam1", Text),
    ("VFX Scale", XYZ),
    ("ApplyMirroring", Flag),
    ("LocationMirroringVersionB", Flag),
    ("KillOnNotifyEnd", Flag),
    ("TeamVFX?", Flag),
    ("UseLocalOnlineColoring", Flag),
    ("UseTeamColorParam?", Flag),
    ("Location", XYZ),
    ("Rotation", ANGLES),
    ("FaceLeftOffset", XYZ),
    ("FaceRightOffset", XYZ),
    ("LocationMirrorAxisOverride", AXES),
    ("RotationMirrorAxisOverride", AXES),
    ("MirrorAxis", AXES),
];

fn instant(class: &str) -> Option<Fields> {
    Some(match class {
        POINT => &[("NotifyName", Text)],
        "Ak_OneShot_C" | "Ak_VO_Effort_C" => &[("AkEvent", Text), ("Attach Name", Text), ("Follow", Flag)],
        "Ak_OneShotWithCondition_C" => &[("AkEvent", Text), ("Condition", Condition)],
        "Ak_SurfaceEffect_C" => &[("AkEvent", Text), ("TraceFrom", Text)],
        "Ak_VO_C" => &[("AliasToPlay", Text), ("Probability", Probability), ("VO_PreviewDataTable", Text)],
        "AnimNotify_PlayParticleEffect" | "AnimNotify_PlaySingleShotVFX" => &[
            ("PSTemplate", Text),
            ("Scale", XYZ),
            ("Attached", Flag),
            ("SocketName", Text),
            ("LocationOffset", XYZ),
            ("RotationOffset", ANGLES),
        ],
        // Explicit markers in fighter/anim/notify_sink.rs. They carry no action.
        "AnimNotify_PlaySound" => &[("PitchMultiplier", Scalar)],
        "SpawnShockWaveOffset" => &[],
        _ => return None,
    })
}

fn state(class: &str) -> Option<Fields> {
    Some(match class {
        WINDOW => &[("NotifyName", Text)],
        "@ignore_offset" => &[("TurnOffOnEnd?", Flag)],
        "@low_probe"
        | "@step_behind"
        | "AnimNotify_OverrideMirror_C"
        | "AnimNotify_AbilityTrigger_C"
        | "AnimNotify_SetPlayerInvulnerable_C" => &[],
        "AnimNotify_SetGroundFriction_C" => &[("Friction Mult", Nonnegative), ("Modify Name", Text)],
        "AnimNotify_SetSubmeshVisibility_C" => {
            &[("SubmeshTag", Text), ("Visible", Flag), ("ReverseAtNotifyEnd", Flag), ("ReverseWhenAnimBlendsOut", Flag)]
        }
        "AnimNotify_HoldChargeSet_C" => &[
            ("ChargeNumber", Integer(0, 7)),
            ("Spend", Complete(&[("Damage", Nonnegative), ("KnockBack", Nonnegative)])),
        ],
        "AnimNotify_RemoveBuff_C" => &[("Buff", Kind::Removable), ("RemoveOnEnd", Flag)],
        "AnimNotify_SetAirControl_C" => &[("NewAirControl", Nonnegative)],
        "Ak_Continuous_C" | "Ak_VO_Effort_Continuous_C" => {
            &[("AkEvent", Text), ("AkEvent_End", Text), ("FadeCurve", Fade), ("TransitionDurationInMs", Nonnegative)]
        }
        "AnimNotify_ActivateSpawned_C" => &[
            ("SpawnedActorClass", Kind::ActivationTarget),
            ("ActivationConditions", List(&ACTIVATION, 8)),
            ("ActivateAllObjects", Flag),
            ("ActivateLastObject", Flag),
            ("ActivateFirstObject", Flag),
            ("UpdateCharge", Flag),
            ("ActivateOnEnd?", Flag),
            ("Conditions", CONDITIONS),
        ],
        "AnimNotify_ActivateTeleportToAlly_C" => &[("CompTeleportToAlly", Teleport)],
        "AnimNotify_AimItemThrow_C" => &[
            ("Aim Angle Max", Scalar),
            ("Aim Angle Min", Scalar),
            ("Aim Speed", Scalar),
            ("Aim Start Location Offset", XYZ),
            ("Input Rotation Offset", Scalar),
            ("Launch Power Max Multiplier", Scalar),
            ("Launch Power Min Multiplier", Scalar),
            ("Start Aim Direction", XYZ),
            ("ThrowStartOffset", XY),
            ("Use Right Stick to Aim", Flag),
        ],
        "AnimNotify_ApplyBuff_C" => &[
            ("Buff", Kind::Grant),
            ("BuffAllAllies", Flag),
            ("BuffDuration", Nonnegative),
            ("BuffSelf", Flag),
            ("Stacks", Integer(0, 65535)),
            ("Condition", Condition),
            ("DestroyBuffsOnNotifyEnd", Flag),
            // Imported empty slots cannot carry references to live actors.
            ("SpawnedBuffs", List(&Null, 2048)),
        ],
        "AnimNotify_ApplyBuffNearbyPlayer_C" => {
            &[("Buff", Buff), ("BuffAlly", Flag), ("BuffDuration", Nonnegative), ("Distance", Nonnegative)]
        }
        "AnimNotify_Armor_C" => &[
            ("ArmorAmount", Nonnegative),
            ("ArmorType", Text),
            ("CanOverride", Flag),
            ("CostDodgeMeter", Flag),
            ("DamageResistanceMultiplier", Scalar),
            ("KnockBackResistanceMultiplier", Scalar),
            ("HitStunResistanceMultiplier", Scalar),
            ("KnockBackThreshold", Nonnegative),
            ("MaxHits", Integer(0, 65535)),
        ],
        "AnimNotify_BranchWindow_C" => &[
            ("Branches", List(&BRANCH, 256)),
            ("BranchesToExclude", List(&Text, 256)),
            ("BranchGroups", List(&Text, 64)),
            ("BranchWindowConditions", CONDITIONS),
            ("CanBranchToEvade", Flag),
            ("CanBranchToJump", Flag),
            ("CanBranchToSameAttack", Flag),
            ("CanBranchToTaunt", Flag),
            ("Immediate", Flag),
            ("MakeBranchesAutomatic", Flag),
        ],
        "AnimNotify_CameraShake_C" => &[("CameraShake", Kind::Shake)],
        "AnimNotify_ChargeHoldUI_C" => &[("Use Charge Multiplier", Flag)],
        "AnimNotify_ChargingAttack_C" => &[
            ("Ak Charge Sound", OptionalText),
            ("Ak Stop Duration", Nonnegative),
            ("MaxBuffStackMultiplier", Scalar),
            ("MaxDamageMultiplier", Scalar),
            ("MaxKnockBackMultiplier", Scalar),
            ("MaxMovementMultiplier", Scalar),
            ("MontageSectionOveride", Text),
            ("OnCompleteMontageSectionOverride", Text),
            ("ModifyMontageWithChargeMultiplier", Flag),
            ("OnlyEndOnNotifyEnd", Flag),
            ("PressedButton", Integer(0, 3)),
        ],
        "AnimNotify_Spawner_C" | "AnimNotify_ConditionalSpawner_C" => SPAWN,
        "AnimNotify_ConditionPlayVFX_C" | "AnimNotify_PlayVFX_C" => EFFECT,
        "AnimNotify_ConditionSectionJump_C" | "AnimNotify_ConditionSectionJumpSingleCheck_C" => {
            &[("Conditions", CONDITIONS), ("JumpToSection", Text)]
        }
        "AnimNotify_InputSectionJump_C" => {
            &[("Conditions", CONDITIONS), ("InputeDirection", List(&Integer(0, 9), 10)), ("JumpToSection", Text)]
        }
        "AnimNotify_ControllerRumble_C" | "AnimNotify_ConditionalControllerRumble_C" => {
            &[("ControllerRumble", Kind::Rumble), ("Kill On Notify End", Flag)]
        }
        "AnimNotify_Equip_C" => &[
            ("EquipAtEnd", Flag),
            ("EquipAtStart", Flag),
            ("MeshTag", Text),
            ("RandomWeight", Integer(1, 1)),
            ("UnequipAtEnd", Flag),
        ],
        "AnimNotify_EvadeMoveCommand_C" | "AnimNotify_MoveCommand_C" => MOVE,
        "AnimNotify_FaceTowards_C" => &[
            ("Aim Y Axis", Flag),
            ("Aim Z Axis", Flag),
            ("MaxDistance", Nonnegative),
            ("Target", Integer(0, 3)),
            ("UseMaxDistance", Flag),
        ],
        "AnimNotify_Hitframe_C" | "AnimNotify_UpdateHitframeDamage_C" | SCALED_HIT => HIT,
        "AnimNotify_isAttackingFlag_C" => &[
            ("AllowAirControl", Flag),
            ("AllowGroundControl", Flag),
            ("AllowRotationChange", Flag),
            ("AllowWallSliding", Flag),
            ("NotifyBranchManager", Flag),
        ],
        "AnimNotify_ItemHolster_C" => &[("UnholsterEndNotify?", Flag)],
        "AnimNotify_ItemThrow_C" => &[("ThrowDirection", XYZ)],
        "AnimNotify_LaunchSelf_C" | "AnimNotify_ConditionalLaunchSelf_C" => &[
            ("CanFastFall", Flag),
            ("ChargeMult", Scalar),
            ("LaunchDirection", XYZ),
            ("LaunchOnHit", Flag),
            ("SpeedClamp", Flag),
            ("SpeedClampMax", XY),
            ("SpeedClampMin", XY),
            ("XYOverride", Flag),
            ("ZOverride", Flag),
        ],
        "AnimNotify_PlayEmoteVFX_C" => &[("Offset", XYZ)],
        "AnimNotify_RageCharge_C" => &[("PressedInput", Integer(0, 3))],
        "AnimNotify_RetainVelocityMoveCommand_C" => {
            &[("MoveVector", XY), ("XYOverride", Flag), ("ZOverride", Flag), ("Stop on End", Flag)]
        }
        "AnimNotify_SetAirAttackCoolDown_C" => &[("AirAttackCoolDown", Nonnegative)],
        "AnimNotify_SetGravity_C" => {
            &[("NewGravityScale", Scalar), ("NewMassScale", Positive), ("Set Gravity Scale?", Flag)]
        }
        "AnimNotify_SetNoWallSlide_C" => &[("HitNoWallSlideCD", Kind::Cooldown)],
        "AnimNotify_SubMeshAnimChange_C" => {
            &[("Mesh", Text), ("Animation", Text), ("LoopAnimation", Flag), ("MeshIndex", Integer(0, 0))]
        }
        "AnimNotify_SubMeshSpawn_C" => &[
            ("Animation", Text),
            ("LoopAnimation", Flag),
            ("Mesh", Text),
            ("MirrorLocationAxis", AXES),
            ("MirrorRotationAxis", AXES),
            ("MirrorScaleAxis", AXES),
            ("Offset", TRANSFORM),
            ("Socket", Text),
        ],
        "AnimNotifyState_PlayTimedVFX" | "AnimNotifyState_TimedParticleEffect" => {
            &[("PSTemplate", Text), ("SocketName", Text), ("LocationOffset", XYZ), ("RotationOffset", ANGLES)]
        }
        "FaceOverride_C" => &[("Expresion", Text)],
        "AnimNotify_AerialAttack_C"
        | "AnimNotify_BlockFastFall_C"
        | "AnimNotify_CrouchStopAnim_C"
        | "AnimNotify_HitPausePoseFrames_C"
        | "AnimNotify_IgnorePlatforms_C"
        | "AnimNotify_IncrementAirSpecial_C"
        | "AnimNotify_ItemPickUp_C"
        | "AnimNotify_ItemUse_C"
        | "AnimNotify_MovementStopAnim_C"
        | "AnimNotify_OffGroundStopAnim_C"
        | "AnimNotify_RemoveRage_C"
        | "AnimNotify_SetNoWallBounce_C"
        | "AnimNotify_SetRotationRightStick_C"
        | "AnimNotify_StopWalkOffEdge_C" => &[],
        _ => return None,
    })
}

fn record(path: &str, props: &Props, fields: Fields, extra: Fields) -> Result<(), String> {
    for (name, value) in props {
        let field = format!("{path}.{name}");
        let Some((_, kind)) = fields.iter().chain(extra).find(|(key, _)| *key == name) else {
            return Err(format!("{field}: unknown setting"));
        };
        validate(&field, value, *kind)?;
    }
    Ok(())
}

fn validate(path: &str, value: &Value, kind: Kind) -> Result<(), String> {
    let bad = |reason: &str| format!("{path}: {reason}");
    let bounded = |s: &str| !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control);
    match kind {
        List(item, limit) => {
            let values = value.as_arr().ok_or_else(|| bad("expected array"))?;
            if values.len() > limit {
                return Err(format!("{path}: more than {limit} entries"));
            }
            for (index, v) in values.iter().enumerate() {
                validate(&format!("{path}[{index}]"), v, *item)?;
            }
        }
        Record(fields) | Complete(fields) => {
            let props = value.as_obj().ok_or_else(|| bad("expected object"))?;
            record(path, props, fields, &[])?;
            for (name, field) in fields {
                if (matches!(kind, Complete(_)) || matches!(field, Buff | Kind::Contact)) && !props.contains_key(*name)
                {
                    return Err(format!("{path}.{name}: required"));
                }
            }
        }
        Null | OptionalText | Condition if value.is_null() => {}
        Flag if value.as_bool().is_some() => {}
        Text | OptionalText if value.as_str().is_some_and(bounded) => {}
        Kind::Rumble if value.as_str().is_some_and(|s| RUMBLES.contains(&s)) => {}
        Kind::Shake if value.as_str().is_some_and(|s| SHAKES.contains(&s)) => {}
        Actor | Kind::ActivationTarget | Buff | Kind::Grant | Kind::Contact | Kind::Removable | Condition => {
            let id = value.as_str().filter(|s| bounded(s)).ok_or_else(|| bad("expected class name"))?;
            let allowed = match kind {
                Actor => super::actor(id) || scripted_role(id).is_some(),
                Kind::ActivationTarget => matches!(id, AIMER | "@burst" | "@satchel") || scripted_role(id).is_some(),
                Buff => super::status::shared(id),
                Kind::Grant => {
                    super::status::direct(id) || id == super::capture::SLOW || super::status::effects::valid(id)
                }
                Kind::Removable => super::status::markers::valid(id),
                Kind::Contact => {
                    super::status::shared(id) || super::capture::local(id) || super::status::effects::valid(id)
                }
                _ => super::condition(id),
            };
            if !allowed {
                return Err(format!("{path}: unknown {kind:?} {id}"));
            }
        }
        Teleport if value.as_str() == Some("Comp_Pawn_TeleportToAlly_C") => {}
        Fade if value.as_str() == Some("EAkCurveInterpolation::Linear") => {}
        Additive
            if matches!(
                value.as_str(),
                Some(
                    "AdditiveKBMode::NewEnumerator0"
                        | "AdditiveKBMode::NewEnumerator1"
                        | "AdditiveKBMode::NewEnumerator2"
                )
            ) => {}
        AimType if matches!(value.as_f64(), Some(0.0 | 2.0 | 3.0)) => {}
        Scalar | Positive | Nonnegative | Kind::Cooldown | Probability | Integer(_, _) => {
            let n = value.as_f64().ok_or_else(|| bad("expected number"))?;
            let valid = match kind {
                Integer(lo, hi) => (f64::from(lo)..=f64::from(hi)).contains(&n) && n == n.trunc(),
                // SetNoWallSlide counts down one frame at a time in latent_frames.
                Kind::Cooldown => (0.0..=600.0).contains(&n),
                Probability => (0.0..=1.0).contains(&n),
                Positive => (1e-6..=1_000_000.).contains(&n),
                Nonnegative => (0.0..=1_000_000.).contains(&n),
                _ => (-1_000_000.0..=1_000_000.).contains(&n),
            };
            if !valid {
                return Err(format!("{path}: {n} outside {kind:?} range"));
            }
        }
        _ => return Err(format!("{path}: expected {kind:?}")),
    }
    Ok(())
}

// combat/phases.rs find_scale compares the notify's tags without ASCII case,
// before any mirrored or 2D component lookup. A tag without an entry takes HitBoxScale.
fn check_scales(path: &str, p: &Props) -> Result<(), String> {
    let rows = p.get(SCALES).and_then(Value::as_arr).unwrap_or_default();
    if rows.is_empty() {
        return Err(format!("{path}.{SCALES}: expected at least one scale"));
    }
    let tags = p.get("HitBoxTags").and_then(Value::as_arr).unwrap_or_default();
    let mut keys = std::collections::BTreeSet::new();
    for (i, row) in rows.iter().enumerate() {
        let Some(tag) = row.as_obj().and_then(|r| r.get("Key")).and_then(Value::as_str) else {
            return Err(format!("{path}.{SCALES}[{i}].Key: expected hit box tag"));
        };
        if !tags.iter().filter_map(Value::as_str).any(|s| tag.eq_ignore_ascii_case(s)) {
            return Err(format!("{path}.{SCALES}[{i}].Key: {tag} is absent from HitBoxTags"));
        }
        if !keys.insert(tag.to_ascii_lowercase()) {
            return Err(format!("{path}.{SCALES}[{i}].Key: duplicate {tag}"));
        }
    }
    Ok(())
}

// Comp_Spawner picks All, both ends or one end. The component conditions
// are separate from Conditions, the predicates guarding this call.
fn check_activation(path: &str, p: &Props) -> Result<(), String> {
    let enabled = |field: &str| p.get(field) == Some(&Value::Bool(true));
    if !enabled("ActivateAllObjects") && !enabled("ActivateLastObject") && !enabled("ActivateFirstObject") {
        return Err(format!("{path}: enable ActivateAllObjects, ActivateFirstObject or ActivateLastObject"));
    }
    let class = p.get("SpawnedActorClass").and_then(Value::as_str).unwrap_or_default();
    if class == AIMER && enabled("ActivateFirstObject") {
        return Err(format!("{path}.ActivateFirstObject: the aimer can only activate the current shot"));
    }
    let Some(rows) = p.get("ActivationConditions").and_then(Value::as_arr) else { return Ok(()) };
    if scripted_role(class).is_none() {
        return Err(format!("{path}.ActivationConditions: requires a scripted actor"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for (i, row) in rows.iter().enumerate() {
        let Some(number) = row.as_obj().and_then(|r| r.get("ConditionNumber")).and_then(Value::as_f64) else {
            return Err(format!("{path}.ActivationConditions[{i}].ConditionNumber: required"));
        };
        if !seen.insert(crate::math::dbl::to_int32(number)) {
            return Err(format!("{path}.ActivationConditions[{i}].ConditionNumber: duplicate {number}"));
        }
    }
    Ok(())
}

// apply_buff_notify grants to self by default. Only its other path queues
// an ally grant, which has no condition check or notify-end bookkeeping.
fn check_buff_targets(path: &str, p: &Props) -> Result<(), String> {
    let owner = p.get("BuffSelf").and_then(Value::as_bool).unwrap_or(true);
    let allies = p.get("BuffAllAllies").and_then(Value::as_bool).unwrap_or(false);
    if owner == allies {
        return Err(format!("{path}.BuffSelf: enable exactly one of BuffSelf and BuffAllAllies"));
    }
    if p.get("Buff").and_then(Value::as_str) == Some(super::status::SELF_SLOW)
        && p.get("DestroyBuffsOnNotifyEnd") != Some(&Value::Bool(true))
    {
        return Err(format!("{path}.DestroyBuffsOnNotifyEnd: required for a temporary slow"));
    }
    if allies {
        if p.get("Condition").is_some_and(|c| !c.is_null()) {
            return Err(format!("{path}.Condition: unsupported for ally grants"));
        }
        if p.get("DestroyBuffsOnNotifyEnd").and_then(Value::as_bool) == Some(true) {
            return Err(format!("{path}.DestroyBuffsOnNotifyEnd: unsupported for ally grants"));
        }
        // A zero duration leaves no expiry timer. Keep the timer small enough
        // to count down in f32 frames, as for the inherited transfer duration.
        if let Some(t) = p.get("BuffDuration").and_then(Value::as_f64)
            && (crate::math::narrow(t) <= 0.0 || t > 65535.0)
        {
            return Err(format!("{path}.BuffDuration: ally grants need a positive duration up to 65535 seconds"));
        }
    }
    Ok(())
}

// The imported VO list includes silent entries. Keep their indices: a missing
// alias draws no random number and a continuous effort still posts SoundStop.
// Only accept these queued shapes after record has checked every field.
fn silent_voice(n: &Notify) -> bool {
    if n.tick != NotifyTick::Queued {
        return false;
    }
    let p = &n.p;
    match n.cls.as_str() {
        "Ak_VO_C" => p.len() == 1 && p.get("Probability").and_then(Value::as_f64) == Some(1.0),
        "Ak_VO_Effort_C" => p.len() == 1 && p.get("Attach Name").and_then(Value::as_str) == Some("None"),
        "Ak_VO_Effort_Continuous_C" => {
            p.len() == 3
                && p.contains_key("FadeCurve")
                && p.contains_key("TransitionDurationInMs")
                && p.get("AkEvent_End")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case("None"))
        }
        _ => false,
    }
}

pub(super) fn check(path: &str, n: &Notify) -> Result<(), String> {
    let class = n.cls.as_str();
    // Each package feature owns its properties. Dispatch only for the phases
    // implemented by its handler, leaving the ordinary state/instant checks intact.
    let feature = match (class, n.state) {
        ("@clamp", _) | ("@travel" | "@gravity" | "@through_hit" | "@on_land", true) => {
            Some(super::travel::check(class, &n.p))
        }
        ("@empower" | "@empower_attack" | "@self_damage" | "@empower_consume", true) => {
            Some(super::empower::notify(class, &n.p))
        }
        ("@held_hit" | "@release", false) => Some(super::capture::notify(class, &n.p)),
        _ => None,
    };
    if (feature.is_some() || class == "@step_behind") && (n.tick != NotifyTick::Queued || n.seq.is_some()) {
        return Err(format!("{path}: expected a queued montage notify"));
    }
    if let Some(result) = feature {
        return result.map_err(|why| format!("{path}.p: {why}"));
    }
    let (stateful, fields) = if let Some(fields) = instant(class) {
        (false, fields)
    } else if let Some(fields) = state(class) {
        (true, fields)
    } else {
        return Err(format!("{path}.cls: unsupported notify {class}"));
    };
    if stateful != n.state {
        return Err(format!("{path}.state: expected {stateful} for {class}"));
    }
    let extra: Fields = match class {
        SCALED_HIT => &[(SCALES, List(&HIT_SCALE, 128))],
        "AnimNotify_UpdateHitframeDamage_C" => &[("Keep Unused Hit Boxes", Flag)],
        "AnimNotify_ConditionalSpawner_C"
        | "AnimNotify_Spawner_C"
        | "AnimNotify_ConditionalLaunchSelf_C"
        | "AnimNotify_ConditionPlayVFX_C"
        | "AnimNotify_ConditionalControllerRumble_C" => &[("Conditions", CONDITIONS)],
        _ => &[],
    };
    let path = format!("{path}.p");
    record(&path, &n.p, fields, extra)?;
    let required = match class {
        POINT | WINDOW => {
            if n.tick != NotifyTick::BranchingPoint || n.seq.is_some() {
                return Err(format!("{path}.NotifyName: expected a montage branching point"));
            }
            if n.p.get("NotifyName").and_then(Value::as_str).is_some_and(|s| {
                s.trim().is_empty() || s.len() > 256 || s.eq_ignore_ascii_case("None") || s.starts_with('@')
            }) {
                return Err(format!("{path}.NotifyName: expected a local cue name"));
            }
            "NotifyName"
        }
        "@ignore_offset" => "TurnOffOnEnd?",
        "AnimNotify_SetAirControl_C" => "NewAirControl",
        "AnimNotify_ConditionalSpawner_C" | "AnimNotify_Spawner_C" => "ActorClass",
        "AnimNotify_ActivateSpawned_C" => "SpawnedActorClass",
        "AnimNotify_ApplyBuff_C" => {
            check_buff_targets(&path, &n.p)?;
            "Buff"
        }
        "AnimNotify_ApplyBuffNearbyPlayer_C" => {
            if n.p.get("BuffAlly") != Some(&Value::Bool(true)) {
                return Err(format!("{path}.BuffAlly: nearby grants only target allies"));
            }
            // The nearby path defaults to zero rather than the class duration.
            if n.p
                .get("BuffDuration")
                .and_then(Value::as_f64)
                .is_none_or(|t| crate::math::narrow(t) <= 0.0 || t > 65535.0)
            {
                return Err(format!("{path}.BuffDuration: nearby grants need a positive duration up to 65535 seconds"));
            }
            "Buff"
        }
        "AnimNotify_Equip_C" => "RandomWeight",
        "AnimNotify_SubMeshAnimChange_C" => "Animation",
        "AnimNotify_CameraShake_C" => "CameraShake",
        "AnimNotify_ControllerRumble_C" => "ControllerRumble",
        "AnimNotify_ConditionalControllerRumble_C" => {
            if !n.p.get("Conditions").and_then(Value::as_arr).is_some_and(|c| c.iter().any(|slot| !slot.is_null())) {
                return Err(format!("{path}.Conditions: expected at least one condition"));
            }
            "ControllerRumble"
        }
        "AnimNotify_ConditionSectionJump_C" | "AnimNotify_ConditionSectionJumpSingleCheck_C" => "JumpToSection",
        "AnimNotify_InputSectionJump_C" => {
            if n.p.get("InputeDirection").and_then(Value::as_arr).is_none_or(|a| a.is_empty()) {
                return Err(format!("{path}.InputeDirection: expected at least one direction"));
            }
            if n.p.get("InputeDirection").and_then(Value::as_arr).is_some_and(|a| a.contains(&Value::Num(5.))) {
                return Err(format!("{path}.InputeDirection: 5 is reserved and never matches an input"));
            }
            "JumpToSection"
        }
        "AnimNotify_SetSubmeshVisibility_C" => "SubmeshTag",
        "AnimNotify_SetGroundFriction_C" => {
            if n.p.get("Friction Mult").and_then(Value::as_f64).is_some_and(|x| x > 16.) {
                return Err(format!("{path}.Friction Mult: expected 0..16"));
            }
            "Friction Mult"
        }
        "AnimNotify_RemoveBuff_C" => "Buff",
        "AnimNotify_HoldChargeSet_C" => "ChargeNumber",
        "AnimNotify_Hitframe_C" | "AnimNotify_UpdateHitframeDamage_C" | SCALED_HIT => "HitBoxTags",
        "Ak_VO_C" => "AliasToPlay",
        "Ak_OneShotWithCondition_C" => {
            if n.p.get("Condition").is_none_or(Value::is_null) {
                return Err(format!("{path}.Condition: required for {class}"));
            }
            "AkEvent"
        }
        "Ak_OneShot_C" | "Ak_SurfaceEffect_C" | "Ak_VO_Effort_C" | "Ak_Continuous_C" | "Ak_VO_Effort_Continuous_C" => {
            "AkEvent"
        }
        _ => return Ok(()),
    };
    if matches!(required, "AkEvent" | "AliasToPlay") {
        if !n.p.contains_key(required) && silent_voice(n) {
            return Ok(());
        }
        if n.p
            .get(required)
            .and_then(Value::as_str)
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("None") || s.trim().is_empty())
        {
            return Err(format!("{path}.{required}: expected event name"));
        }
    }
    if n.p.get(required).is_none_or(|v| matches!(v, Value::Arr(a) if a.is_empty())) {
        return Err(format!("{path}.{required}: required for {class}"));
    }
    if class == SCALED_HIT {
        check_scales(&path, &n.p)?;
    } else if class == "AnimNotify_ActivateSpawned_C" {
        check_activation(&path, &n.p)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_data::fighter::NotifyTick;
    use serde_json::json;

    fn check_state(class: &str, fields: serde_json::Value) -> Result<(), String> {
        check_fields(class, fields, true)
    }

    fn check_fields(class: &str, fields: serde_json::Value, state: bool) -> Result<(), String> {
        let n = Notify {
            cls: class.into(),
            inst: None,
            t: 0.,
            dur: if state { 0.1 } else { 0. },
            state,
            tick: NotifyTick::Queued,
            track: 0,
            p: serde_json::from_value(fields).unwrap(),
            seq: None,
            slot: None,
        };
        check("Palm.notifies[0]", &n)
    }

    #[test]
    fn a_charge_spend_needs_a_slot_and_both_limits() {
        let hold = |p| check_state("AnimNotify_HoldChargeSet_C", p);
        hold(json!({"ChargeNumber": 1})).unwrap();
        hold(json!({"ChargeNumber": 1, "Spend":{"Damage":1.5, "KnockBack":1}})).unwrap();
        for p in [
            json!({"Spend":{"Damage":1,"KnockBack":1}}),
            json!({"ChargeNumber": 1,"Spend":{"Damage":1}}),
            json!({"ChargeNumber": 1,"Spend":{"Damage":1,"KnockBack":-1}}),
            json!({"ChargeNumber": 1,"Spend":true}),
        ] {
            assert!(hold(p).is_err());
        }
    }

    #[test]
    fn checked_controls_and_jumps_accept_only_their_own_settings() {
        for class in ["AnimNotify_ConditionSectionJumpSingleCheck_C", "AnimNotify_ConditionSectionJump_C"] {
            check_state(class, json!({"JumpToSection":"Loop","Conditions":[]})).unwrap();
            assert!(check_state(class, json!({"JumpToSection":"Loop","Conditions":["MadeUp"]})).is_err());
        }
        let input = "AnimNotify_InputSectionJump_C";
        check_state(input, json!({"JumpToSection":"End","InputeDirection":[0,3,9]})).unwrap();
        for directions in [json!([]), json!([-1]), json!([4.5]), json!([5]), json!([10])] {
            assert!(check_state(input, json!({"JumpToSection":"End","InputeDirection":directions})).is_err());
        }
        let ground = "AnimNotify_SetGroundFriction_C";
        check_state(ground, json!({"Friction Mult":0,"Modify Name":"Ice"})).unwrap();
        check_state(ground, json!({"Friction Mult":1.5})).unwrap();
        assert!(check_state(ground, json!({"Friction Mult":-0.1})).is_err());
        assert!(check_fields(ground, json!({"Friction Mult":1}), false).is_err());
        assert!(check_state("AnimNotify_RemoveBuff_C", json!({"Buff":"Buff_ArmorPack_C"})).is_err());
    }

    #[test]
    fn feedback_needs_known_match_effects_and_named_stops() {
        const DIRECT: &str = "AnimNotify_ControllerRumble_C";
        const GUARDED: &str = "AnimNotify_ConditionalControllerRumble_C";
        const SHAKE: &str = "AnimNotify_CameraShake_C";
        let valid = "SmallForceFeedbackRumbleEffect";
        for &name in SHAKES {
            check_state(SHAKE, json!({"CameraShake":name})).unwrap();
        }
        for &name in RUMBLES {
            check_state(DIRECT, json!({"ControllerRumble":name,"Kill On Notify End":true})).unwrap();
        }
        for (class, props, field) in [
            (SHAKE, json!({}), "CameraShake"),
            (SHAKE, json!({"CameraShake":"PM_CameraShake_C"}), "CameraShake"),
            (DIRECT, json!({"Kill On Notify End":true}), "ControllerRumble"),
            (DIRECT, json!({"ControllerRumble":"typo"}), "ControllerRumble"),
            (DIRECT, json!({"ControllerRumble":valid,"Kill On Notify End":1}), "Kill On Notify End"),
            (GUARDED, json!({"ControllerRumble":valid,"Conditions":[null]}), "Conditions"),
            (GUARDED, json!({"ControllerRumble":valid,"Conditions":["Typo_C"]}), "Conditions[0]"),
            ("AnimNotify_Hitframe_C", json!({"HitBoxTags":["Hand"],"ControllerRumble":"typo"}), "ControllerRumble"),
        ] {
            let err = check_state(class, props).unwrap_err();
            assert!(err.contains(&format!("Palm.notifies[0].p.{field}:")), "{err}");
        }
    }

    #[test]
    fn silent_voice_entries_preserve_queued_stops_and_reject_malformed_cues() {
        const VO: &str = "Ak_VO_C";
        const EFFORT: &str = "Ak_VO_Effort_C";
        const HELD: &str = "Ak_VO_Effort_Continuous_C";
        let stop =
            json!({"AkEvent_End":"Stop", "FadeCurve":"EAkCurveInterpolation::Linear", "TransitionDurationInMs":20});
        check_fields(VO, json!({"Probability":1}), false).unwrap();
        check_fields(EFFORT, json!({"Attach Name":"None"}), false).unwrap();
        check_state(HELD, stop.clone()).unwrap();
        for (class, props, state) in [
            (VO, json!({}), false),
            (VO, json!({"Probability":2}), false),
            (VO, json!({"Probability":1,"AliasToPlay":"None"}), false),
            (EFFORT, json!({"Attach Name":"None","AkEvent":null}), false),
            (EFFORT, json!({"Attach Name":"Root"}), false),
            (EFFORT, json!({"Attach Name":"None","Follow":true}), false),
            (HELD, json!({"AkEvent_End":"Stop"}), true),
            ("Ak_Continuous_C", stop.clone(), true),
            ("Ak_OneShot_C", json!({"Attach Name":"None"}), false),
        ] {
            assert!(check_fields(class, props, state).is_err(), "{class}");
        }
        for (key, bad) in [
            ("AkEvent_End", json!("None")),
            ("FadeCurve", json!("Unknown")),
            ("TransitionDurationInMs", json!(-1)),
            ("AkEvent", json!(" ")),
        ] {
            let mut props = stop.clone();
            props[key] = bad;
            assert!(check_state(HELD, props).is_err(), "{key}");
        }
    }

    #[test]
    fn conditional_one_shots_require_both_guard_and_cue() {
        let shot = |p| check_fields("Ak_OneShotWithCondition_C", p, false);
        shot(json!({"AkEvent":"Tap","Condition":"PlayerInAirCondition_C"})).unwrap();
        for props in [json!({"AkEvent":"Tap"}), json!({"AkEvent":"Tap","Condition":null})] {
            assert!(shot(props).unwrap_err().contains(".p.Condition:"));
        }
        for props in [
            json!({"Condition":"PlayerInAirCondition_C"}),
            json!({"Condition":"PlayerInAirCondition_C","AkEvent":"None"}),
        ] {
            assert!(shot(props).unwrap_err().contains(".p.AkEvent:"));
        }
    }

    #[test]
    fn settings_are_checked_before_binding() {
        let hit = |fields| check_state("AnimNotify_Hitframe_C", fields);
        hit(json!({"HitBoxTags":["Hand"], "KnockBackDirection":{"X":1,"Y":2}})).unwrap();
        for (fields, field) in [
            (json!({"HitBoxTags":["Hand"], "HitReaction":1.5}), "HitReaction"),
            (json!({"HitBoxTags":["Hand"], "KnockBackDirection":{"X":1}}), "KnockBackDirection.Y"),
            (json!({"HitBoxTags":["Hand"], "VacuumInfo":{"KnocBack":true}}), "VacuumInfo.KnocBack"),
            (
                json!({"HitBoxTags":["Hand"], "OnHitBuffs":{"OnHitBuffs":[{"AppliedBuffs":"unknown"}]}}),
                "OnHitBuffs.OnHitBuffs[0].AppliedBuffs",
            ),
            (
                json!({"HitBoxTags":["Hand"], "OnHitBuffs":{"OnHitBuffs":[{"AppliedBuffs":"@threshold"}]}}),
                "OnHitBuffs.OnHitBuffs[0].AppliedBuffs",
            ),
            (json!({"HitBoxTags":["Hand"], "@hold":true}), "@hold"),
        ] {
            let err = hit(fields).unwrap_err();
            assert!(err.contains(&format!("Palm.notifies[0].p.{field}:")), "{err}");
        }
    }

    #[test]
    fn wall_slide_cooldown_is_bounded_before_counting_frames() {
        let cooldown = |t| check_state("AnimNotify_SetNoWallSlide_C", json!({"HitNoWallSlideCD":t}));
        cooldown(0.0).unwrap();
        cooldown(600.0).unwrap();
        for t in [-0.01, 600.01, 1_000_000.0] {
            assert!(cooldown(t).unwrap_err().contains("Palm.notifies[0].p.HitNoWallSlideCD:"));
        }
    }

    #[test]
    fn nearby_grants_require_an_ally_and_an_expiry() {
        let nearby = |fields| check_state("AnimNotify_ApplyBuffNearbyPlayer_C", fields);
        nearby(json!({"Buff":"Buff_Cleanse_C","BuffAlly":true,"BuffDuration":8})).unwrap();
        for fields in [
            json!({"Buff":"Buff_Cleanse_C","BuffAlly":true}),
            json!({"Buff":"Buff_Cleanse_C","BuffAlly":true,"BuffDuration":0}),
            json!({"Buff":"Buff_Cleanse_C","BuffDuration":8}),
        ] {
            assert!(nearby(fields).is_err());
        }
    }

    #[test]
    fn a_temporary_slow_ends_with_the_owners_notify() {
        let class = super::super::status::SELF_SLOW;
        let grant = |fields| check_state("AnimNotify_ApplyBuff_C", fields);
        grant(json!({"Buff":class,"DestroyBuffsOnNotifyEnd":true})).unwrap();
        for fields in [json!({"Buff":class}), json!({"Buff":class,"DestroyBuffsOnNotifyEnd":false})] {
            assert!(grant(fields).unwrap_err().contains(".p.DestroyBuffsOnNotifyEnd:"));
        }
        assert!(
            grant(json!({"Buff":class,"BuffSelf":false,"BuffAllAllies":true,"DestroyBuffsOnNotifyEnd":true})).is_err()
        );
        assert!(check_state("AnimNotify_ApplyBuffNearbyPlayer_C", json!({"Buff":class,"BuffAlly":true})).is_err());
    }

    #[test]
    fn equip_requires_a_certain_weight() {
        let equip = |fields| check_state("AnimNotify_Equip_C", fields);
        equip(json!({"RandomWeight":1})).unwrap();
        for p in [json!({}), json!({"RandomWeight":0}), json!({"RandomWeight":0.5}), json!({"RandomWeight":2})] {
            assert!(equip(p).unwrap_err().contains("Palm.notifies[0].p.RandomWeight:"));
        }
    }

    #[test]
    fn ally_grants_must_expire_without_notify_cleanup() {
        let grant = |fields| check_state("AnimNotify_ApplyBuff_C", fields);
        grant(json!({"Buff":"@on_hit", "Condition":"PlayerInAirCondition_C",
                    "BuffDuration":0, "DestroyBuffsOnNotifyEnd":true}))
        .unwrap();
        let ally = json!({"Buff":"@on_hit","BuffSelf":false,"BuffAllAllies":true,
                         "Condition":null,"DestroyBuffsOnNotifyEnd":false});
        grant(ally.clone()).unwrap();
        for (field, value) in [
            ("BuffSelf", json!(true)),
            ("Condition", json!("PlayerInAirCondition_C")),
            ("DestroyBuffsOnNotifyEnd", json!(true)),
            ("BuffDuration", json!(0)),
            ("BuffDuration", json!(1e-50)),
            ("BuffDuration", json!(1_000_000.0)),
        ] {
            let mut p = ally.clone();
            p[field] = value;
            let err = grant(p).unwrap_err();
            assert!(err.contains(&format!("Palm.notifies[0].p.{field}:")), "{err}");
        }
        let mut p = ally;
        p["BuffDuration"] = json!(5);
        grant(p).unwrap();
        assert!(grant(json!({"Buff":"@on_hit","BuffSelf":false})).unwrap_err().contains("BuffSelf"));
    }

    #[test]
    fn null_guards_preserve_their_slots() {
        validate("Conditions", &Value::Arr(vec![Value::Null]), CONDITIONS).unwrap();
        assert!(validate("Conditions", &Value::Arr(vec![Value::Bool(true)]), CONDITIONS).is_err());
    }
}
