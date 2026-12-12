//! The tutorials' hooks on a fighter.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- tutorial

impl TutorialEvent {
    /// The event of byte `b` (TutorialEventTypes); a byte past the enum's is None.
    pub fn from_byte(b: i32) -> TutorialEvent {
        usize::try_from(b).ok().and_then(|i| TUTORIAL_EVENTS.get(i)).copied().unwrap_or(TutorialEvent::None)
    }

    /// The event's byte.
    pub fn byte(self) -> i32 {
        self as i32
    }
}

/// TutorialEventTypes by byte.
pub(super) const TUTORIAL_EVENTS: [TutorialEvent; 90] = {
    use TutorialEvent as T;
    [
        T::None,
        T::NeutralNormalHit,
        T::DownNormalHit,
        T::UpNormalHit,
        T::ForwardNormalHit,
        T::NeutralSpecialHit,
        T::DownSpecialHit,
        T::UpSpecialHit,
        T::ForwardSpecialHit,
        T::NeutralAerialNormalHit,
        T::DownAerialNormalHit,
        T::UpAerialNormalHit,
        T::ForwardAerialNormalHit,
        T::NeutralsAerialSpecialHit,
        T::DownAerialSpecialHit,
        T::UpAerialSpecialHit,
        T::ForwardAerialSpecialHit,
        T::Jump,
        T::HoldJump,
        T::DoubleJump,
        T::WallJump,
        T::LedgeSlide,
        T::RingOut,
        T::FastFall,
        T::ChargeUp,
        T::ComboChain,
        T::Equip,
        T::Unequip,
        T::CustomActorEvent,
        T::NeutralNormalUse,
        T::DownNormalUse,
        T::UpNormalUse,
        T::ForwardNormalUse,
        T::NeutralSpecialUse,
        T::DownSpecialUse,
        T::UpSpecialUse,
        T::ForwardSpecialUse,
        T::NeutralAerialNormalUse,
        T::DownAerialNormalUse,
        T::UpAerialNormalUse,
        T::ForwardAerialNormalUse,
        T::NeutralAerialSpecialUse,
        T::DownAerialSpecialUse,
        T::UpAerialSpecialUse,
        T::ForwardAerialSpecialUse,
        T::MoveRight,
        T::MoveLeft,
        T::Crouch,
        T::Up,
        T::DropThroughPlatform,
        T::EvadeThroughPlatform,
        T::Evade,
        T::EvadeGroundNeutral,
        T::EvadeGroundRight,
        T::EvadeGroundLeft,
        T::EvadeAirNeutral,
        T::EvadeAirUp,
        T::EvadeAirUpRight,
        T::EvadeAirRight,
        T::EvadeAirDownRight,
        T::EvadeAirDown,
        T::EvadeAirDownLeft,
        T::EvadeAirLeft,
        T::EvadeAirUpLeft,
        T::EvadeGroundToAirUp,
        T::EvadeGroundToAirUpRight,
        T::EvadeGroundToAirUpLeft,
        T::EvadeAir,
        T::ArmorBreak,
        T::FastFallJump,
        T::EvadeJump,
        T::UsedUpAllAirMoves,
        T::UniqueCharacterMechanic0,
        T::UniqueCharacterMechanic1,
        T::UniqueCharacterMechanic2,
        T::UniqueCharacterMechanic3,
        T::UniqueCharacterMechanic4,
        T::UniqueCharacterMechanic5,
        T::DodgeJumpCancel,
        T::FastfallDuringAttack,
        T::MaximumAttackDecay,
        T::NoAttackDecay,
        T::AnyAttackDecay,
        T::DodgeSuccess,
        T::DodgeMeterEmpty,
        T::DodgeMeterFull,
        T::KBILeft,
        T::KBIRight,
        T::KBIUp,
        T::ElementalFireBuff,
    ]
};

/// `tutorialWorld`: whether a tutorial runs on the fighter's World (`World.tutorial`
/// set).
pub fn tutorial_world(w: &World, _f: FighterId) -> bool {
    crate::modes::tutorial::running(w)
}

/// `tutorialEventOf`: BPI_ProcessTutorialEvent from a fighter or one of its components.
pub fn tutorial_event_of(w: &mut World, _f: FighterId, ev: TutorialEvent) {
    flow::tutorial_event(w, ev);
}

/// HandleAirMoveDesaturation (BaseFighter, after the double jump @8383, the air special's adds @31055 / @99334 and the
/// air evade's @43591; `airMovesUsedTutorial`, for the tutorial event): with
/// AirSpecialNumber == AirSpecialMax, CurrentJumpNumber == MaxJumpNumber and AirEvadeNumber == AirEvadeMax,
/// CharacterMaterialSaturation(0.7) @204 (ubergraph @143877: Mesh.SetScalarParameterValueOnMaterials(Diffuse_Mult);
/// only BatmanBase_MAT, 0_C020_MAT and Creature_Mat have the parameter), then UsedUpAllAirMoves (@323) in a
/// tutorial. ResetJump sets it back to 1.0 ([`air_saturation_reset`]).
// Deviation: the 0.7 is sent only when the mesh is not already at it (`AirControl::desaturated`); the build sets it
// again at each evaluation that passes, which draws the same.
pub fn handle_air_move_desaturation(w: &mut World, f: FighterId) {
    let fm = w.fighter(f);
    if crate::real(fm.air.air_specials) == fighter::air_special_max(w, f)
        && crate::real(fm.jump.jumps) == moves::max_jumps(w, f)
        && crate::real(fm.air.air_evades) == C::AIR_EVADE_MAX
    {
        if !w.fighter(f).air.desaturated {
            w.fighter_mut(f).air.desaturated = true;
            control::mat_scalar(w, f, crate::name!("Diffuse_Mult"), 0.7);
        }
        if tutorial_world(w, f) {
            flow::tutorial_event(w, TutorialEvent::UsedUpAllAirMoves);
        }
    }
}

/// ResetJump's CharacterMaterialSaturation(1.0) (BaseFighter @2256; SetJumpData's @21424 goes there too).
// Deviation: sent only when HandleAirMoveDesaturation left the mesh at 0.7; the build sets 1.0 at every ResetJump,
// which draws the same.
pub fn air_saturation_reset(w: &mut World, f: FighterId) {
    if w.fighter(f).air.desaturated {
        w.fighter_mut(f).air.desaturated = false;
        control::mat_scalar(w, f, crate::name!("Diffuse_Mult"), 1.0);
    }
}

/// The move input's call: the MoveX call's MoveLeft for MoveXAxisValue < 0 (@127368), MoveRight for > 0 (@127548);
/// then MoveY's: Up for MoveYAxisValue > 0 (@128789). `x_event` / `y_event`: the frame made that call.
// Unverified: a bot's MoveX / MoveY calls of one frame are one call here.
pub fn move_axis_tutorial(w: &mut World, f: FighterId, x_event: bool, y_event: bool) {
    if !((x_event || y_event) && tutorial_world(w, f)) {
        return;
    }
    let inp = w.fighter(f).controls.inp;
    if x_event && inp.x != 0.0 {
        let ev = if inp.x < 0.0 { TutorialEvent::MoveLeft } else { TutorialEvent::MoveRight };
        tutorial_event_of(w, f, ev);
    }
    if y_event && inp.y > 0.0 {
        tutorial_event_of(w, f, TutorialEvent::Up);
    }
}

/// The Hit bytes by EActionDirection (0 Up, 1 Down, 2 Forward, 3 Back, 4 Neutral, 5 Default, 6 ForwardUp,
/// 7 ForwardDown, 8 BackUp, 9 BackDown); a Use byte is its Hit byte + 28. BaseFighter's free attacks (the switches
/// ahead of @28155, @31296, @58279, @65482): ground normal, air normal, ground special, air special.
pub(super) const FREE_HIT: [[i32; 10]; 4] = [
    [3, 2, 4, 4, 1, 1, 3, 2, 3, 2],
    [11, 10, 12, 12, 9, 9, 11, 10, 11, 10],
    [7, 6, 8, 8, 5, 5, 7, 6, 7, 6],
    [15, 14, 16, 16, 13, 13, 15, 14, 15, 14],
];
pub(super) const USE_OFFSET: i32 = TutorialEvent::NeutralNormalUse as i32 - TutorialEvent::NeutralNormalHit as i32;

/// `FREE_HIT[t][dir] ?? 0`.
pub(super) fn free_hit(t: usize, dir: Real) -> i32 {
    index(dir).and_then(|i| FREE_HIT[t].get(i)).copied().unwrap_or(0)
}

/// `freeAttackTutorial`: BaseFighter's free attack start (the attack table's montage
/// played): LastAttackTutorialEvent = the Hit byte (@58279 ground normal, @65482 air normal, @28155 ground special,
/// @31296 air special), then BPI_ProcessTutorialEvent(the Use byte) (@58822, @66025, @28698, @31839). `air`: the
/// table the press took, `dir`: the press's direction.
// Deviation: LastAttackTutorialEvent is written only while a tutorial runs; its other readers (the quests) are not
// ported, so outside a tutorial the write is unobservable.
pub fn free_attack_tutorial(w: &mut World, f: FighterId, special: bool, air: bool, dir: Real) {
    if !tutorial_world(w, f) {
        return;
    }
    let hit = free_hit(usize::from(special) * 2 + usize::from(air), dir);
    w.fighter_mut(f).tutorial.last_attack_tutorial_event = Some(TutorialEvent::from_byte(hit));
    flow::tutorial_event(w, TutorialEvent::from_byte(hit + USE_OFFSET));
}

/// EActionDirection's bytes by name.
pub(super) fn dir_byte(s: &str) -> Option<i32> {
    Some(match s {
        "AD_Up" => 0,
        "AD_Down" => 1,
        "AD_Forward" => 2,
        "AD_Back" => 3,
        "AD_Neutral" => 4,
        "AD_Default" => 5,
        "AD_ForwardUp" => 6,
        "AD_ForwardDown" => 7,
        "AD_BackUp" => 8,
        "AD_BackDown" => 9,
        _ => return None,
    })
}

/// `branchRowTutorial`: the branch row's event (`branch_attack_tutorial`), its bytes
/// read only in a tutorial.
pub fn branch_row_tutorial(w: &mut World, f: FighterId, button: &str, direction: &str) {
    if !tutorial_world(w, f) {
        return;
    }
    let (b, d) = branch_row_bytes(button, direction);
    branch_attack_tutorial(w, f, b, d);
}

/// `branchRowBytes`: a branch row's button and direction (EActionButton /
/// EActionDirection names) as bytes: 0 normal, 1 special, -1 for any other button (the taunt's row).
pub(super) fn branch_row_bytes(button: &str, direction: &str) -> (Real, Real) {
    let b = common::strip_enum(button);
    let b = match b {
        "AB_BasicAttack" | "AB_HeavyAttack" => 0.0,
        "AB_SpecialAttack" => 1.0,
        _ => -1.0,
    };
    (b, crate::real(dir_byte(common::strip_enum(direction)).unwrap_or(5)))
}

/// `branchAttackTutorial`: Comp_Pawn_BranchManager HandleBranchedAttackTutorialEvents
/// (Trigger Current Attack Client @8689, after AddRecentAttackToQueue): the triggering row's button and
/// RequiredDirectionInput pick the byte from the free tables, except Default, which gives 0 (None);
/// CharacterMovement.IsFalling picks air or ground. LastAttackTutorialEvent = the Hit byte (@692 normal, @4145
/// special), BPI_ProcessTutorialEvent(the Use byte) (@2833 / @6286), then ComboChain for a Forward normal row
/// (@3409). `button` -1 (a taunt): nothing.
// Deviation: the write is gated as freeAttackTutorial's.
pub fn branch_attack_tutorial(w: &mut World, f: FighterId, button: Real, dir: Real) {
    if button != 0.0 && button != 1.0 {
        return;
    }
    if !tutorial_world(w, f) {
        return;
    }
    let air = moves::is_falling(w, f);
    let hit = if dir == 5.0 { 0 } else { free_hit(if button == 1.0 { 2 } else { 0 } + usize::from(air), dir) };
    w.fighter_mut(f).tutorial.last_attack_tutorial_event = Some(TutorialEvent::from_byte(hit));
    flow::tutorial_event(w, TutorialEvent::from_byte(if hit == 0 { 0 } else { hit + USE_OFFSET }));
    if button == 0.0 && dir == 2.0 {
        flow::tutorial_event(w, TutorialEvent::ComboChain);
    }
}

/// The evade bytes by Get8WayDirectionNoFacing (4 for a neutral evade press): BaseFighter's evade start, air
/// (EvadeAir's table), ground to air and plain ground.
pub(super) const EVADE_AIR: [i32; 10] = [56, 60, 58, 62, 55, 55, 57, 59, 63, 61];
pub(super) const EVADE_GTA: [i32; 10] = [64, 52, 53, 54, 52, 52, 65, 53, 66, 54];
pub(super) const EVADE_GROUND: [i32; 10] = [52, 52, 53, 54, 52, 52, 53, 53, 54, 54];

/// `evadeTutorialByte`.
pub fn evade_tutorial_byte(kind: EvadeTutorialByteKind, d: Real) -> TutorialEvent {
    let t = match kind {
        EvadeTutorialByteKind::Air => &EVADE_AIR,
        EvadeTutorialByteKind::Gta => &EVADE_GTA,
        EvadeTutorialByteKind::Ground => &EVADE_GROUND,
    };
    TutorialEvent::from_byte(index(d).and_then(|i| t.get(i)).copied().unwrap_or(0))
}
