//! The actions: a frame's button presses, attack execution and the attack's states.

#[allow(clippy::wildcard_imports)]
use super::*;
use crate::world::wheel_risk::moves as wheel_moves;

// ---- the call surface of actions: the button presses of a frame, attack execution and the attack spam
// delay

/// BaseFighter StickAttackXDeadzone.
pub(super) const STICK_ATTACK_X_DEADZONE: Real = 0.25;

/// `pressDir`: the attack direction of this press. The bot passes it with
/// NormalAttackPressed / SpecialAttackPressed, players get it from the stick: PFGPlayerController's press handlers pass
/// BaseFighter.GetDirection of the pair (GamePadInputEnabled ? RawAnalogXMove / YMove : AxisMoveX2 / Y2;
/// @17131-17363, @38559-38732, @79344-79517), so one of Up / Down / Forward / Back / Neutral, the larger axis winning
/// and a tie going to the vertical (`get_direction`). The pair is the press handler's (`press_stick_begin`).
/// A player's directional action passes the absolute byte, which the attack lookup reads as Forward / Back against the
/// facing. A direction passed with the press (a bot's literal, `atk_dir`) goes on as it is, a diagonal too: the attack
/// lookup compares the byte exactly (BranchManagerGetAttack @2791-2878) and nothing on this path folds 6-9 to Up /
/// Down (the one fold, Comp_Pawn_BranchManager CovertToAttackDirection @0-393, folds the stick in the InputBufferHold
/// test, not the press's byte), so a diagonal finds only a row of that diagonal or of any direction.
pub fn press_dir(w: &World, f: FighterId) -> Dir {
    let me = w.fighter(f);
    let facing = me.body.facing_dir;
    let inp = &me.controls.inp;
    if let Some(fd) = inp.force_dir {
        return match fd {
            2 if facing > 0.0 => Dir::Fwd,
            2 => Dir::Back,
            3 if facing < 0.0 => Dir::Fwd,
            3 => Dir::Back,
            _ => dir_of(i32::from(fd)).expect("a directional action's byte"),
        };
    }
    match inp.atk_dir {
        Some(a) if a != Dir::Default => a,
        _ => get_direction(inp.x, inp.y, facing),
    }
}

/// `rawPressDir`: UnmodifiedDirInputParam (what Comp_AbilityOverrideManager.IsOverrideValid
/// compares): the same byte, as the controller passes GetDirection's and nothing folds it afterwards.
pub fn raw_press_dir(w: &World, f: FighterId) -> Dir {
    press_dir(w, f)
}

/// `swappedDir`: Comp_Pawn_BranchManager GetSwappedAttackDirs(IsInAir, Button, Direction)
/// @0-1201: the direction an attack lookup takes (BFGetAttack @34 with GetIsInAir, SetActiveAttackFromBranch @994 with
/// BPI_GetIsInAir). Only for button 0 (the basic attack), with SwappedAttackStyleGround on the ground or
/// SwappedAttackStyleAir in the air, and not IsBotControlled (@499-978): SwapForwardAndNeutralDirection @145-411 makes
/// Forward and Back Neutral and Neutral Forward, or Back facing left (BPI_IsFacingLeft); every other direction stays.
/// The unmodified one stays the override check's and the turn's. `b`: `None` for 'taunt' / 'none'.
pub fn swapped_dir(w: &World, f: FighterId, b: Option<Btn>, d: Dir, air: bool) -> Dir {
    let me = w.fighter(f);
    let c = &me.controls;
    let swapped = if air { c.prefs.swapped_air } else { c.prefs.swapped_ground };
    if b != Some(Btn::Attack) || c.bot_controlled || !swapped {
        return d;
    }
    match d {
        Dir::Fwd | Dir::Back => Dir::Neutral,
        Dir::Neutral if me.body.facing_dir < 0.0 => Dir::Back,
        Dir::Neutral => Dir::Fwd,
        _ => d,
    }
}

/// `pressStickBegin`: the stick a press handler reads. UPlayerInput::ProcessInputStack
/// 142e91450 runs every press and release delegate of a frame before any axis delegate, so on a gamepad a press
/// handler finds RawAnalogXMove / YMove, and the pawn's MoveXAxisValue / MoveYAxisValue, as the axis events of the
/// frame BEFORE left them; this frame's stick arrives after the handlers and before the pawn ticks. The port takes a
/// tick's presses and its stick as one InputState, so while the press handlers of a tick run (`actions`,
/// `buffer_during_hitpause`, `free_pause_actions`, `pawn_presses`) the fighter's input has the pair of the tick
/// before, `prev`: sim state, so a rollback gives the same press.
/// Only with `axis` set (GamePadInputEnabled after this frame's axis events). Keys, the d-pad and a bot write the
/// pawn's pair in their own events, which the port has as this tick's pair: their order against a press of the same
/// tick is not carried, the press reads the tick's last value as before. With the flag set in this very tick (the
/// stick left its dead zone) the handler read AxisMoveX2 / Y2, the keys' ints, which for a player not using both
/// devices is the pair of the tick before as well.
/// Deviation: the pair of the tick before only when this tick's stick is back at neutral (both axes 0: let go on the
/// press frame, the direction held is pressed, as the build); a stick that points anywhere on the press tick is read
/// as it is. In the build a stick turned on the press frame gave the direction it left: forward turned up or down
/// with a Special gave the side special (Batman's grapple for his up or down special), and online a stalled
/// frame's stick move lands on the tick of the next press, so a poor connection made it happen more often.
/// Returns the real pair for `press_stick_end`, or `None` when nothing was swapped.
pub(super) fn press_stick_begin(w: &mut World, f: FighterId) -> Option<(Real, Real)> {
    let c = &mut w.fighter_mut(f).controls;
    let (i, p) = (&c.inp, &c.prev);
    if !i.axis || i.x != 0.0 || i.y != 0.0 || (p.x == 0.0 && p.y == 0.0) {
        return None;
    }
    let real = (i.x, i.y);
    (c.inp.x, c.inp.y) = (c.prev.x, c.prev.y);
    Some(real)
}

/// `pressStickEnd`.
pub(super) fn press_stick_end(w: &mut World, f: FighterId, real: Option<(Real, Real)>) {
    if let Some((x, y)) = real {
        let inp = &mut w.fighter_mut(f).controls.inp;
        (inp.x, inp.y) = (x, y);
    }
}

/// PFGPlayerController passes a direction with each NormalAttackPressed and SpecialAttackPressed.
/// A tagged direction belongs only to that attack. Item and evade still read the movement stick.
/// A bot's untagged direction applies to any button.
fn press_override(inp: &InputState, b: Btn) -> (Option<u8>, bool) {
    match (inp.force_press, attack_btn(b)) {
        (Some(_), None) => (None, false),
        (Some(owner), Some(button)) if button != owner => (inp.other_force_dir, inp.other_force),
        _ => (inp.force_dir, inp.force),
    }
}

/// Expose this button's pair to press_dir and forced_press for the duration of its handler.
fn with_press<T>(w: &mut World, f: FighterId, b: Btn, run: impl FnOnce(&mut World) -> T) -> T {
    let inp = &mut w.fighter_mut(f).controls.inp;
    let saved = (inp.force_dir, inp.force);
    let current = press_override(inp, b);
    if current == saved {
        return run(w);
    }
    (inp.force_dir, inp.force) = current;
    let result = run(w);
    let inp = &mut w.fighter_mut(f).controls.inp;
    (inp.force_dir, inp.force) = saved;
    result
}

/// `forcedPress`.
pub fn forced_press(w: &World, f: FighterId) -> Option<ForcedPress> {
    let inp = &w.fighter(f).controls.inp;
    if !inp.force {
        return None;
    }
    inp.force_dir.map(|d| ForcedPress { dir: i32::from(d) })
}

/// `saveBranchInput`: Comp_Pawn_BranchManager InputTriggered_Event @3032-3345, at every
/// ButtonPress of a locally controlled pawn (BaseFighter ubergraph 131186 broadcasts InputTriggered before the press's
/// own handling; the air special over its limit still gets here, @4975 -> @3032): InputAxisX / InputAxisY =
/// BPI_GetMoveAxisValues, the pawn's MoveXAxisValue / MoveYAxisValue as the press handler finds them
/// (`press_stick_begin`: on a gamepad let go on the press frame, the pair of the frame before), and RightStickInputX =
/// BPI_GetStickAttackX.
/// Before the windows are written, so whether or not a window is on. The port calls it where its press loops hand a
/// press to the manager (after the gates the build tests before ButtonPress); on the frames those loops do not run,
/// `save_presses_only`.
/// The same broadcast reaches the buffs bound to it (BuffSignal FighterInputTriggered): ButtonPress's InputType and
/// Direction (@131186), the presser's own buffs first (Buff_AttachToAlly binds its owner's), then the other fighters'
/// (Buff_C015_TeamFightCloud binds its ally's). The branch manager's binding (BeginPlay) is the delegate's first, so
/// the pair is written before the buffs hear the press.
/// ButtonPress also sets ButtonStates[InputType] (@131126). Attack and Special share their state
/// with directional bindings even without InputBufferHold. ButtonRelease clears each until the next press.
/// Deviation: glide, bots and some conditions still read the physical level.
pub fn save_branch_input(w: &mut World, f: FighterId, input: i32, dir: i32) {
    let me = w.fighter_mut(f);
    if me.controls.prefs.input_buffer_hold || matches!(input, 0 | 1) {
        me.branching.button_states = Some(me.branching.button_states.unwrap_or(0) | (1 << input));
    }
    let inp = &me.controls.inp;
    let (x, y, rsx) = (inp.x, inp.y, inp.rsx.unwrap_or(0.0));
    let b = &mut me.branching;
    b.br_axis_x = x;
    b.br_axis_y = y;
    b.br_stick_x = rsx;
    input_triggered(w, f, input, dir);
}

/// ButtonPress's InputType per press (Enum_InputButton).
pub(super) fn button_of(b: Btn) -> i32 {
    match b {
        Btn::Attack => 0,
        Btn::Special => 1,
        Btn::Jump => 2,
        Btn::Dodge => 3,
        Btn::Item => 5,
    }
}

/// `pressInput`: ButtonPress's InputType and its Direction: the jump's ButtonPress(2, 5)
/// (@116509), the others the direction the controller passed (`press_dir`).
pub(super) fn press_input(w: &mut World, f: FighterId, b: Btn) {
    let d = if b == Btn::Jump { Dir::Default } else { press_dir(w, f) };
    save_branch_input(w, f, button_of(b), dir_num(d));
}

/// A teammate can bind to both pickup paths. The neutral attack reaches its listener on
/// InputPreTriggered, before the state checks. ItemInputPressed comes after the item action.
fn ally_pickup(w: &mut World, f: FighterId) {
    let team = w.fighter(f).team.team;
    for i in 0..w.pawns.as_ref().unwrap_or(&w.players).len() {
        let ally = w.pawns.as_ref().unwrap_or(&w.players)[i];
        if ally != f
            && !w.fighter(ally).life.is_minion
            && w.fighter(ally).team.team == team
            && let Some(pickup) = w.fighter(ally).hooks.char.ally_pickup
        {
            pickup(w, ally, f);
        }
    }
}

/// `prePress`: BaseFighter InputPreTriggered(InputType, Direction): the first statement of
/// each press event, ahead of every test (NormalAttackPressed @126257: 0; Special Attack Pressed Logic @136859: 1;
/// EvadeButtonPressed @123338 / @188521: 3; ItemButtonPressed @168937: 5), the press's Direction (`press_dir`). The
/// pawn's binding takes it here (`CharHooks::input_pre_triggered`: Comp_JakeEat's JakeSpitEvent); the jump's (2, 5) is
/// `jump_pressed_dispatch`'s (`CharHooks::jump_pressed`), the taunt's (4, 5) tauntPress's.
/// `pressActions` sends each press's at its turn, before the press's own handling; controllerTick's `pre_trigger_end`
/// sends those of a frame whose press no loop got to (hitstun, dead, a pause; ahead of the handling there).
/// Deviation: on those frames all of the frame's pre-triggers come ahead of the presses' handling (in the build each
/// press is its own event, so one press's handling would come before the next one's pre-trigger); the Direction there
/// is the live stick's except for the pickup check. The buffs' bindings (BuffSignal InputPreTriggered:
/// polymorph's taunt, Buff_VelmaAttachToAlly's ActivatedLaunch) get each press's ahead of the pawn's (as tauntPress),
/// the jump's in `jump_pressed_dispatch`.
/// `Controls::pre_sent` / `pre_mask`: the frame's marker between the calls (as `jump_sent`), not sim state.
pub(super) fn pre_press(w: &mut World, f: FighterId, b: Btn) {
    let h = w.fighter(f).hooks.char.input_pre_triggered;
    let pickup = b == Btn::Attack && w.fighter(f).controls.prefs.attack_picks_up_items;
    if (h.is_none() && w.fighter(f).buffs.buffs.is_empty() && !pickup) || b == Btn::Jump {
        return;
    }
    if !w.fighter(f).controls.pre_sent {
        clear_pre_sent(w);
        let c = &mut w.fighter_mut(f).controls;
        c.pre_sent = true;
        c.pre_mask = 0;
    }
    let bit = 1 << button_of(b);
    let c = &mut w.fighter_mut(f).controls;
    if c.pre_mask & bit != 0 {
        return;
    }
    c.pre_mask |= bit;
    let dir = dir_num(press_dir(w, f));
    if !w.fighter(f).buffs.buffs.is_empty() {
        let arg = BuffSignalArg { input: Some(button_of(b)), dir: Some(crate::real(dir)), ..BuffSignalArg::default() };
        buff_signal(w, f, BuffSignal::InputPreTriggered, arg);
    }
    if let Some(h) = h {
        h(w, f, button_of(b), dir);
    }
    if pickup && dir == dir_num(Dir::Neutral) {
        // A pre-trigger outside the normal press loop can still see the released pad.
        let real = press_stick_begin(w, f);
        let neutral = press_dir(w, f) == Dir::Neutral;
        press_stick_end(w, f, real);
        if neutral {
            ally_pickup(w, f);
        }
    }
}

/// Clears the module-wide `preSent`: no fighter is the marked one.
pub(super) fn clear_pre_sent(w: &mut World) {
    for i in 0..w.fighters.len() {
        let id = w.fighters.nth(i).expect("a live fighter");
        let c = &mut w.fighter_mut(id).controls;
        c.pre_sent = false;
        c.pre_mask = 0;
    }
}

/// The presses in `PRESS_ORDER`.
pub(super) const PRESS_ORDER: [Btn; 5] = [Btn::Attack, Btn::Special, Btn::Jump, Btn::Dodge, Btn::Item];

/// `preTriggerEnd`.
pub fn pre_trigger_end(w: &mut World, f: FighterId) {
    // (controllerTick's one call every frame)
    button_releases(w, f);
    let me = w.fighter(f);
    if me.hooks.char.input_pre_triggered.is_some()
        || !me.buffs.buffs.is_empty()
        || (me.controls.prefs.attack_picks_up_items && pressed(w, f, Btn::Attack))
    {
        for b in PRESS_ORDER {
            if pressed(w, f, b) {
                with_press(w, f, b, |w| pre_press(w, f, b));
            }
        }
    }
    clear_pre_sent(w);
}

/// `buttonReleases`: ButtonRelease(InputType) clears ButtonStates[InputType]: each release
/// event calls it (NormalAttackReleased @126303, SpecialAttackReleased @131661, the jump's @120934 / @127724, the
/// evade's @123497 / @162709, the taunt's @144204 / @146556, ItemButtonReleased @169712), a directional attack
/// action's own release too while the button is still held.
/// Unverified: the release events are taken as ungated (the port reads each key's up from the frame's input).
pub(in crate::fighter) fn button_releases(w: &mut World, f: FighterId) {
    let me = w.fighter_mut(f);
    let Some(mut s) = me.branching.button_states.filter(|&s| s != 0) else { return };
    let (i, p) = (&me.controls.inp, &me.controls.prev);
    if (p.attack && !i.attack) || i.released_last(AttackBtn::Attack) {
        s &= !1;
    }
    if (p.special && !i.special) || i.released_last(AttackBtn::Special) {
        s &= !2;
    }
    if p.jump && !i.jump {
        s &= !4;
    }
    if p.dodge && !i.dodge {
        s &= !8;
    }
    if p.taunt_held && !i.taunt_held {
        s &= !16;
    }
    if p.item && !i.item {
        s &= !32;
    }
    me.branching.button_states = Some(s);
}

/// `inputTriggered`.
pub(super) fn input_triggered(w: &mut World, f: FighterId, input: i32, dir: i32) {
    let arg =
        BuffSignalArg { presser: Some(f), input: Some(input), dir: Some(crate::real(dir)), ..BuffSignalArg::default() };
    if !w.fighter(f).buffs.buffs.is_empty() {
        buff_signal(w, f, BuffSignal::FighterInputTriggered, arg.clone());
    }
    let mut i = 0;
    while let Some(&o) = w.pawns.as_deref().unwrap_or(&w.players).get(i) {
        i += 1;
        if o != f && !w.fighter(o).buffs.buffs.is_empty() {
            buff_signal(w, o, BuffSignal::FighterInputTriggered, arg.clone());
        }
    }
    // The actors bound to it (FighterSignal InputTriggered).
    // Unverified: their place among the delegate's bindings (behind the buffs') is not read.
    signal_bound(w, f, FighterSignal::InputTriggered, false, crate::real(input), Name::NONE, None);
}

/// `savePressesOnly`: a frame whose press loops do not run (knockback hitstun) or a pause
/// the hitpause buffer leaves (no montage, a launch waiting): InputTriggered_Event has no hitpause test, so a press
/// that reaches ButtonPress saves the pair all the same. The evade press always does (EvadeButtonPressed @123236 ->
/// ButtonPress @123368 tests nothing, and PFGPlayerController calls it with no test of the pawn, @1505); the attack,
/// special and item presses only out of hitstun and buff stun, not wall sliding and not dead (ubergraph 117196 /
/// 117474 / 117925), the jump only out of hitstun and not dead (116236-116499). A taunt press of such a frame saves
/// nothing here (Deviation: TauntPressedLogic's gates, 144994-145183, are not taken over). A dead frame saves the
/// evade press's pair too: the controller still reaches the pawn (PFGPlayerController @9670-10008, Get Keyboard
/// Fighter's K2_GetPawn fallback @677 with no dead test); the other presses test isDead (the `free` test below).
/// Each press that reaches ButtonPress broadcasts InputTriggered (`save_branch_input`), in the order attack, special,
/// jump, evade, item.
/// Deviation: the frame's own press order (InputState.order) is not taken here; the pair each writes is the same.
pub fn save_presses_only(w: &mut World, f: FighterId) {
    let me = w.fighter(f);
    let free = me.hit.launch.is_none() && me.hit.hitstun <= 0.0 && !me.buffs.buff_stunned && me.life.dead <= 0.0;
    let atk = free && !me.wall.wall_sliding && attack_enabled(w, f);
    // (the attack and special presses' GetInputTypeDirectionEnabled reads the press's direction: in the bracket)
    let reach = |w: &World, b: Btn| {
        pressed(w, f, b)
            && match b {
                Btn::Dodge => true,
                Btn::Jump => free && jump_enabled(w, f),
                Btn::Attack => atk && press_type_enabled(w, f, 0),
                Btn::Special => atk && press_type_enabled(w, f, 1),
                Btn::Item => atk,
            }
    };
    let real = press_stick_begin(w, f);
    for b in PRESS_ORDER {
        with_press(w, f, b, |w| {
            if reach(w, b) {
                press_input(w, f, b);
                if b == Btn::Item && !is_attacking(w, f) {
                    ally_pickup(w, f);
                }
            }
        });
    }
    press_stick_end(w, f, real);
}

/// `preAttackRotation`: DoPreAttackRotation(AttackDirection, ForceAttackDirection,
/// RightStickX) on MoveXAxisValue `x`: AttackDirection 3 / 2 gives LocalAttackFacing -1 / +1 (@0-45, @785-830), Up /
/// Down take it from RightStickX past StickAttackXDeadzone (@973-1261) unless the fighter's IgnoreRightStickDiagonals
/// is on (@904-968: then 0), Neutral and Default leave 0. A forced press runs HandleLockedRotationWindow and turns only
/// to LocalAttackFacing; otherwise a non-zero MoveX turns to the stick first (@637-757: the sign alone, at any size),
/// else LocalAttackFacing (@1289-1371: SetRotation(LAF < 0)).
/// `dir`: the press's direction byte. The trigger of a window that held no press passes Default (5;
/// SetActiveAttackFromBranch @2582, Comp_Pawn_BranchManager ubergraph @9342): MoveX alone turns him, the right stick
/// does not. The byte is read as an absolute side, forced or not: a forced press's 2 / 3 is Right / Left, and so is a
/// non-forced Forward / Back (EActionDirection 2 / 3) when MoveX is 0 (a bot's NormalAttackPressed(2) with the stick
/// centred), whichever side the fighter faces. A player's non-forced Forward / Back has MoveX != 0, so the MoveX turn
/// decides first.
/// The free press passes the live pair and StickAttackX (BaseFighter @90730, @90948, @145735); a branch, the automatic
/// one and the delayed spammed attack the manager's saved pair and RightStickInputX (`execute_branch`).
pub fn pre_attack_rotation(w: &mut World, f: FighterId, force: Option<ForcedPress>, dir: Dir, x: Real, rsx: Real) {
    let ignore = w.fighter(f).controls.prefs.ignore_right_stick_diagonals;
    // LocalAttackFacing (@0-1284)
    let local_facing = |d: i32| -> Real {
        match d {
            3 => -1.0,
            2 => 1.0,
            _ if d <= 1 && !ignore => {
                if rsx < -STICK_ATTACK_X_DEADZONE {
                    -1.0
                } else if rsx > STICK_ATTACK_X_DEADZONE {
                    1.0
                } else {
                    0.0
                }
            }
            _ => 0.0,
        }
    };
    if let Some(force) = force {
        let me = w.fighter_mut(f);
        me.controls.rot_lock_until = crate::real(me.clock.tick) + latent_frames(0.25);
        let laf = local_facing(force.dir);
        if laf != 0.0 {
            set_facing(w, f, laf);
        }
        return;
    }
    if x != 0.0 {
        set_facing(w, f, if x < 0.0 { -1.0 } else { 1.0 });
    } else {
        let laf = local_facing(dir_num(dir));
        if laf != 0.0 {
            set_facing(w, f, laf);
        }
    }
}

/// `pressEnabled`: GetJumpEnabled / GetAttackEnabled before a press's ButtonPress
/// (JumpPressedLocal @116333, NormalAttackPressed @117605, SpecialAttackPressed @118123, ItemButtonPressed @169131);
/// the evade press's ButtonPress has no such test (GetEvadeEnabled is EvadeFromBranch's).
/// NormalAttackPressed and SpecialAttackPressed AND GetInputTypeDirectionEnabled(0 / 1, Direction) in the same test
/// (@117548, @117999): the press's direction (`press_dir`, inside the press handler's stick bracket).
pub fn press_enabled(w: &World, f: FighterId, b: Btn) -> bool {
    if w.sandbox.is_some() && crate::sandbox::combat::can_cancel(w, f, b) {
        return true;
    }
    match b {
        Btn::Dodge => true,
        Btn::Jump => jump_enabled(w, f),
        Btn::Attack => attack_enabled(w, f) && press_type_enabled(w, f, 0),
        Btn::Special => attack_enabled(w, f) && press_type_enabled(w, f, 1),
        Btn::Item => attack_enabled(w, f),
    }
}

/// GetInputTypeDirectionEnabled(type, the press's Direction).
pub(super) fn press_type_enabled(w: &World, f: FighterId, t: u8) -> bool {
    !input_type_disabled_any(w, f, t) || input_type_direction_enabled(w, f, t, dir_num(press_dir(w, f)))
}

/// EvadeFromBranch's GetInputTypeDirectionEnabled(3, Direction == 4 ? 4 : Get8WayDirection) (@139063-139136), on
/// the pair (`x`, `y`) and the facing ahead of its own MoveX turn.
pub(super) fn evade_type_enabled(w: &World, f: FighterId, neutral: bool, x: Real, y: Real) -> bool {
    if !input_type_disabled_any(w, f, 3) {
        return true;
    }
    let d = if neutral { Dir::Neutral } else { crate::input::get8_way(x, y, w.fighter(f).body.facing_dir) };
    input_type_direction_enabled(w, f, 3, dir_num(d))
}

/// An InputState's button `b`.
pub(super) fn held(i: &InputState, b: Btn) -> bool {
    match b {
        Btn::Attack => i.attack,
        Btn::Special => i.special,
        Btn::Jump => i.jump,
        Btn::Dodge => i.dodge,
        Btn::Item => i.item,
    }
}

/// `pressed`.
pub fn pressed(w: &World, f: FighterId, k: Btn) -> bool {
    let c = &w.fighter(f).controls;
    (held(&c.inp, k) && !held(&c.prev, k))
        || match k {
            Btn::Attack => c.inp.attack_press(AttackBtn::Attack),
            Btn::Special => c.inp.attack_press(AttackBtn::Special),
            Btn::Dodge => c.inp.neutral_evade,
            _ => false,
        }
}

/// `jumpPressedDispatch`: BaseFighter JumpPressedLocal's head (@122712-122732), once per
/// jump press and ahead of everything else the event does (the hitstun, JumpEnabled, InputEnabled and dead tests are
/// behind it, @116236): broadcast JumpPressedDispatch(self) to the actors bound to it (`jump_listeners`,
/// `ActorEntry::jump_pressed`), then InputPreTriggered(Jump), which the pawn's own graph binds
/// (`CharHooks::jump_pressed`: Pawn_C017's GroundHoverJump). The press loops call it at the jump press's turn, before
/// that press's handling, so the jump logic reads the state the listeners left; controllerTick's `jump_dispatch_end`
/// sends it on a frame where no loop got there. BPI_JumpPressedLocal (@99672, a bot's press: `jump_local`) is the same
/// event, so it broadcasts too.
/// `Controls::jump_sent` is the frame's marker between the two calls, not sim state: no fighter holds it outside
/// controllerTick.
pub fn jump_pressed_dispatch(w: &mut World, f: FighterId) {
    if w.fighter(f).controls.jump_sent {
        return;
    }
    clear_jump_sent(w);
    w.fighter_mut(f).controls.jump_sent = true;
    let mut dead = false;
    let mut i = 0;
    while let Some(&l) = w.fighter(f).frame.jump_listeners.get(i) {
        i += 1;
        let ActorRef::Actor(a) = l.actor else { continue };
        let Some(act) = w.actors.actors.get(a) else {
            dead = true;
            continue;
        };
        if act.dead {
            dead = true;
            continue;
        }
        let h = match w.registry.actors.get(w.names.str(act.cls)).map(|k| &k.hooks) {
            Some(ActorHooks::World(h)) => h.jump_pressed,
            _ => None,
        };
        if let Some(h) = h {
            h(w, a, f);
        }
    }
    if dead {
        let mut ls = std::mem::take(&mut w.fighter_mut(f).frame.jump_listeners);
        ls.retain(|l| match l.actor {
            ActorRef::Actor(a) => w.actors.actors.get(a).is_some_and(|act| !act.dead),
            _ => true,
        });
        w.fighter_mut(f).frame.jump_listeners = ls;
    }
    if !w.fighter(f).buffs.buffs.is_empty() {
        // the buffs' binding, then the pawn's
        let arg = BuffSignalArg { input: Some(2), dir: Some(5.0), ..BuffSignalArg::default() };
        buff_signal(w, f, BuffSignal::InputPreTriggered, arg);
    }
    let h = w.fighter(f).hooks.char.jump_pressed;
    if let Some(h) = h {
        h(w, f);
    }
}

/// Clears the module-wide `jumpSent`.
pub(super) fn clear_jump_sent(w: &mut World) {
    for i in 0..w.fighters.len() {
        let id = w.fighters.nth(i).expect("a live fighter");
        w.fighter_mut(id).controls.jump_sent = false;
    }
}

/// `jumpDispatchEnd`.
pub fn jump_dispatch_end(w: &mut World, f: FighterId) {
    if pressed(w, f, Btn::Jump) {
        jump_pressed_dispatch(w, f);
    }
    clear_jump_sent(w);
}

// ---- actions

/// A notify's Conditions array as `condsOk` takes it (`None`: the notify has none).
pub(super) fn notify_conds(w: &World, n: &Notify) -> Option<Vec<Option<Name>>> {
    notify_names(w, n, "Conditions")
}

/// The notify `n`'s flag `key` (`n.p[key]`, false when the notify or the flag is not in the data).
pub(super) fn notify_flag(data: &GameData, w: &World, f: FighterId, n: NotifyRef, key: &str) -> bool {
    notify_def(data, w, f, n).and_then(|d| d.p.get(key)).and_then(Value::as_bool).unwrap_or(false)
}

/// A notify's array of names `key` as `condsOk` takes it (`None`: the notify has none).
pub(super) fn notify_names(w: &World, n: &Notify, key: &str) -> Option<Vec<Option<Name>>> {
    let Some(Value::Arr(a)) = n.p.get(key) else { return None };
    Some(
        a.iter()
            .map(|c| match c {
                Value::Str(s) => Some(data_name(w, s)),
                _ => None,
            })
            .collect(),
    )
}

/// `f.condsOk(n.p.Conditions)` of the notify `n`.
pub(super) fn notify_conds_ok(w: &mut World, f: FighterId, n: NotifyRef) -> bool {
    let data = w.data.clone();
    let conds = notify_def(&data, w, f, n).and_then(|d| notify_conds(w, d));
    conds_ok(w, f, conds.as_deref(), false)
}

/// The class of the notify `n` (`n.cls`), `""` for a notify the data lacks.
pub(super) fn notify_cls<'a>(data: &'a GameData, w: &World, f: FighterId, n: NotifyRef) -> &'a str {
    notify_def(data, w, f, n).map_or("", |d| d.cls.as_str())
}

/// `attackingFlags`: the active AnimNotify_isAttackingFlag states, and the
/// AnimNotify_ConditionalIsAttacking ones (its child, Received_NotifyBegin / End @121-190 call the parent's only when
/// the owner's BPI_CheckConditions(Conditions) passes) whose conditions pass now.
/// Deviation: the conditions are read at each use, not latched at the begin (the one placement,
/// C018_Air_UpBlaster's Condition_C018HasNoAimPerk, holds for the whole match).
pub fn attacking_flags(w: &mut World, f: FighterId) -> Vec<NotifyRef> {
    let flag = crate::name!("AnimNotify_isAttackingFlag_C");
    let cond = crate::name!("AnimNotify_ConditionalIsAttacking_C");
    let mut out: Vec<NotifyRef> = active_of(w, f, flag, None).into_iter().map(|a| a.n).collect();
    if has_active(w, f, cond, -1.0) {
        for a in active_of(w, f, cond, None) {
            if notify_conds_ok(w, f, a.n) {
                out.push(a.n);
            }
        }
    }
    // A state of a montage stopped after the frame's dispatch keeps its Allow values until its late NotifyEnd: the
    // ...ThruATKFlag counters it raised are lowered there (AnimNotify_isAttackingFlag Received_NotifyEnd), with the
    // AttackIsActive count IsAttacking reads.
    let data = w.data.clone();
    let ends: Vec<NotifyRef> = w.fighter(f).branching.pending_ends.iter().map(|e| e.0).collect();
    for n in ends {
        let cls = notify_cls(&data, w, f, n);
        if cls == "AnimNotify_isAttackingFlag_C"
            || (cls == "AnimNotify_ConditionalIsAttacking_C" && notify_conds_ok(w, f, n))
        {
            out.push(n);
        }
    }
    out
}

/// `condAttacking`: whether a ConditionalIsAttacking state with NotifyBranchManager is
/// active and its conditions pass.
pub fn cond_attacking(w: &mut World, f: FighterId) -> bool {
    let cond = crate::name!("AnimNotify_ConditionalIsAttacking_C");
    if !has_active(w, f, cond, -1.0) {
        return false;
    }
    let data = w.data.clone();
    for a in active_of(w, f, cond, None) {
        let manager = notify_def(&data, w, f, a.n).and_then(|d| d.p.get("NotifyBranchManager"));
        if !matches!(manager, Some(Value::Bool(false))) && notify_conds_ok(w, f, a.n) {
            return true;
        }
    }
    false
}

/// `latePress`: a press in the frame of a montage stopped after the frame's dispatch, whose
/// windows are kept in `late_branch` until their late NotifyEnd. While that end owes the AttackIsActive count's
/// NotifyEnd (AttackIsActive above 0 until that dispatch) the free action does nothing, so the late end resolves the
/// press: Shaggy's mashed Knee lands and the press starts Shaggy_NeutralAttack1 through it. Not attacking, the press
/// also runs the free action: a free attack or special calls ClearQueuedAttack first (ubergraph 115600 / 118431) and a
/// second StartJump of the frame repeats the ground jump, so only an evade is left: the late end starts it again
/// through BPI_EvadeFromBranch (no gate on the ground). The press is written into every window `late_branch` kept:
/// those the earlier press was in and those kept for a row of no button. A buffered CanBranchToEvade window with no
/// stored press and no such row is not kept over a late stop (`stop_montage`), so an evade press does not reach it.
/// `b` `None`: the taunt, whose slot `taunt` names when the slot has a branch.
/// Deviation: several presses in that frame drop the buffer (`many`).
pub fn late_press(w: &mut World, f: FighterId, b: Option<Btn>, many: bool, taunt: Option<Box<Branch>>) {
    let Some(lb) = &w.fighter(f).branching.late_branch else { return };
    let data = w.data.clone();
    let evade_window =
        b == Some(Btn::Dodge) && lb.ws.iter().any(|&(n, _)| notify_flag(&data, w, f, n, "CanBranchToEvade"));
    let keep = !many && (is_attacking(w, f) || evade_window);
    if !keep {
        w.fighter_mut(f).branching.late_branch = None;
        return;
    }
    let force = match b {
        Some(Btn::Dodge) => evade_force(w, f),
        Some(Btn::Jump) | None => None,
        Some(_) => forced_press(w, f),
    };
    let press = b.map_or(QueuedBtn::Taunt, QueuedBtn::Press);
    let p = QueuedPress { press, dir: press_dir(w, f), force, taunt, raw: raw_press_dir(w, f) };
    let lb = w.fighter_mut(f).branching.late_branch.take().expect("the late branch tested above");
    let mut windows: Vec<i32> = lb.q.as_ref().map_or_else(Vec::new, |q| q.windows.clone());
    for &(_, i) in &lb.ws {
        if !windows.contains(&i) {
            windows.push(i);
        }
    }
    let q = write_press(w, f, lb.q, p, &windows);
    w.fighter_mut(f).branching.late_branch = Some(LateBranch { ws: lb.ws, cur: lb.cur, q });
}

/// `bufferDuringHitpause`: presses during our own hitpause (after landing a hit): the branch
/// manager's input event has no hitpause test (InputTriggered_Event @5132-5362; Trigger Current Attack Client rejects
/// only dead or hitstun, @5546-5754), so a press is buffered and an Immediate window acts on it under the pause. Free
/// actions are not run here: the free evade needs GetHitPauseTime <= 0 (ubergraph 114515-114716) and the fighter is
/// attacking.
pub fn buffer_during_hitpause(w: &mut World, f: FighterId) {
    let me = w.fighter(f);
    let grouped =
        w.sandbox.is_some() && me.montages.grouped.is_some() && crate::sandbox::combat::can_cancel(w, f, Btn::Attack);
    if (me.montages.montage.is_none() && !grouped) || me.hit.launch.is_some() {
        save_presses_only(w, f);
        return;
    }
    let real = press_stick_begin(w, f);
    for b in ordered_presses(w, f) {
        if b == Btn::Jump {
            jump_pressed_dispatch(w, f);
        }
        if matches!(b, Btn::Item | Btn::Attack | Btn::Special) && w.fighter(f).wall.wall_sliding {
            continue;
        }
        if with_press(w, f, b, |w| {
            if !press_enabled(w, f, b) {
                return false;
            }
            press_input(w, f, b);
            if w.fighter(f).montages.montage.is_none() && !grouped {
                // an earlier press of the frame cancelled the attack
                return true;
            }
            if b == Btn::Special {
                air_special_cue(w, f);
            }
            if w.sandbox.is_some() && crate::sandbox::combat::cancel(w, f, b) {
                return true;
            }
            if !window_press(w, f, b, true) && b == Btn::Item && !is_attacking(w, f) {
                ally_pickup(w, f);
            }
            false
        }) {
            break;
        }
    }
    if let Some(slot) = w.fighter(f).controls.inp.taunt {
        taunt_press(w, f, i32::from(slot), true);
    }
    press_stick_end(w, f, real);
}

/// `freePauseActions`: presses under the pause of a hit that left no HitstunTimer (a bounce
/// out of hitstun, a hit with HitStun 0; `freeLaunch`): CheckHitstunActive is false, so the input events run as for any
/// fighter. The attack, special and item presses have no hitpause test (BaseFighter ubergraph 117605-117886,
/// 117925-118337: hitstun, wall slide, attack / input enabled, dead), nor has JumpPressedLocal (115409 -> 76454); only
/// the free evade wants GetHitPauseTime <= 0 (114515-114716). What starts sits at its first frame until the pause is
/// over (meshTickInner), and DMHitPauseEnd's ApplyKnockback then launches the fighter whatever it started.
/// The rest of `actions` runs here as well: the stop-anim notifies tick with the mesh under the dilation (no pause or
/// hitstun test in their NotifyTick; `stop_anim_ticks`, at the end of controllerTick as after `actions`),
/// Comp_Pawn_Rage's InputReleased_Event has none either (controllerTick), and TauntPressedLogic (144630-145221) tests
/// CheckHitstunActive, BaseFighter's own PendingLaunch and IsMovingOnGround, not the pause or the DamageManager's
/// launch.
/// Unverified: not seen in a capture.
pub fn free_pause_actions(w: &mut World, f: FighterId) {
    let real = press_stick_begin(w, f);
    free_pause_presses(w, f);
    press_stick_end(w, f, real);
}

/// `freePausePresses`.
pub(super) fn free_pause_presses(w: &mut World, f: FighterId) {
    let presses = ordered_presses(w, f);
    if presses.iter().any(|&b| b != Btn::Jump && b != Btn::Dodge) {
        emit(w, f, |fighter| Event::CombatInput { fighter });
    }
    for b in presses {
        if b == Btn::Jump {
            jump_pressed_dispatch(w, f);
        }
        if matches!(b, Btn::Item | Btn::Attack | Btn::Special) && w.fighter(f).wall.wall_sliding {
            continue;
        }
        if with_press(w, f, b, |w| {
            if !press_enabled(w, f, b) {
                return false;
            }
            if b == Btn::Special {
                air_special_cue(w, f);
            }
            press_input(w, f, b);
            if w.sandbox.is_some() && crate::sandbox::combat::cancel(w, f, b) {
                return true;
            }
            if has_attack_inst(w, f) && window_press(w, f, b, true) {
                return true;
            }
            // after ButtonPress, with or without an attack instance (`press_actions`)
            if is_attacking(w, f) || b == Btn::Dodge {
                return false;
            }
            if matches!(b, Btn::Attack | Btn::Special) {
                clear_queued_attack(w, f);
            }
            free_press(w, f, b);
            false
        }) {
            return;
        }
    }
    if let Some(slot) = w.fighter(f).controls.inp.taunt {
        taunt_press(w, f, i32::from(slot), false);
    }
}

/// `COPY_INST` / `POLY_INST`: the instance numbers of a Disguise's copy and a Polymorph's mesh.
pub(super) const COPY_INST: Real = 2048.0;
pub(super) const POLY_INST: Real = 2049.0;

/// A second mesh's montage and its default blend-out: the copy's (`COPY_INST`, the montages of the Disguise's victim)
/// or the Polymorph's (`POLY_INST`, those of the data `Polymorph::from` names: a character, else the items part).
pub(super) fn foreign_montage(data: &GameData, w: &World, f: FighterId, inst: Real) -> (Name, Real) {
    let me = w.fighter(f);
    let (name, key) = if inst == COPY_INST {
        let d = me.shapes.disguise.as_ref().expect("a disguise with its copy");
        (d.copy.as_ref().expect("the copy's play").m.montage.name, w.fighter(d.from).ch)
    } else {
        let p = me.shapes.polymorph.as_ref().expect("a polymorph with its play");
        (p.play.as_ref().expect("the polymorph's play").m.montage.name, p.from.expect("the polymorph's data"))
    };
    let n = w.names.str(name);
    let m = match data.chars.get(w.names.str(key)) {
        Some(c) => c.fighter.montages.get(n),
        None => data.items.as_ref().and_then(|i| i.montages.get(n)),
    };
    (name, crate::math::narrow(m.expect("a second mesh's montage in its data").blend_out))
}

/// A second mesh's play that the stop-anim ticks read: on, not stopped and not blending out.
pub(super) fn foreign_live(w: &World, f: FighterId, inst: Real) -> bool {
    let me = w.fighter(f);
    let play = if inst == COPY_INST {
        me.shapes.disguise.as_ref().and_then(|d| d.copy.as_ref())
    } else {
        me.shapes.polymorph.as_ref().and_then(|p| p.play.as_ref())
    };
    play.is_some_and(|p| !p.stopped && !p.m.blending_out())
}

/// The grouped entry `i`'s instance number (0: none) and whether it fades.
pub(super) fn grouped_inst(w: &World, f: FighterId, i: usize) -> (i32, bool) {
    let e = &w.fighter(f).montages.grouped.as_ref().expect("the grouped list of an active entry").0[i];
    (e.inst.unwrap_or(0), e.fade.is_some())
}

/// `stopAnimTicks`: the NotifyTicks of the stop-anim notifies.
/// - AnimNotify_MovementStopAnim: IsFalling (@477-523), only MoveY < 0 stops the montage (BPI_MovementStopAnim, default
///   blend-out). Otherwise any MoveX, MoveY < 0 or Jumping stops it, and |MoveX| >= 0.3 then calls
///   BPI_DashFromMovementStopAnim -> DashDanceClient(SkipDashAnim) unless IsFlying or IsFalling (@1357-1487): the dash
///   impulse with no dash montage. Nothing while HitstunBuffActive (MovementStopAnim @172-223): a montage played under a
///   buff stun (the dance of `combat::holds` buffStunVisuals) is not stopped by the stick.
/// - AnimNotify_CrouchStopAnim (361-421): nothing while the CMC IsFalling; otherwise MoveY < 0 stops it.
/// - AnimNotify_OffGroundStopAnim: CharacterMovement.IsFalling (@219-287): `is_falling`. False in a buff stun's
///   suspension and an item's weld (MOVE_Flying) and under a Blueprint's DisableMovement (MOVE_None:
///   Comp_C023A_AllyAttach @2534, Gizmo on an ally), though `grounded` is false there.
///   Unverified: Jumping (BPI_GetJumpInfo @1647) is not among the stops when not falling.
/// - Each tests Animation == GetCurrentActiveMontage first (MovementStopAnim @627-707, OffGroundStopAnim @343-423,
///   CrouchStopAnim @578-620): nothing while a grouped instance played over the montage is the active one.
/// - AnimNotify_OffWallStopAnim: on authority @42-84 (every fighter of the port), the owner a Base_Fighter, not
///   IsWallSliding @219, Animation == GetCurrentActiveMontage @368: BPI_MovementStopAnim(GetCurrentActiveMontage, its
///   GetDefaultBlendOutTime) @583-633, the montage's own blend-out. No input, hitstun or dash test. (C021_Attack_Wall
///   0.002-1.669 s: the wall attack stops when the wall slide ends; AttackNormalWall, its route, has no bytecode reader,
///   so only the smoke sweep plays it.)
pub fn stop_anim_ticks(w: &mut World, f: FighterId) {
    let data = w.data.clone();
    let ground_attack = crate::name!("AnimNotify_GroundAttack_C");
    let movement = crate::name!("AnimNotify_MovementStopAnim_C");
    let off_ground = crate::name!("AnimNotify_OffGroundStopAnim_C");
    let crouch = crate::name!("AnimNotify_CrouchStopAnim_C");
    let off_wall = crate::name!("AnimNotify_OffWallStopAnim_C");
    let ge = if w.fighter(f).montages.grouped.is_some() { active_grouped(w, f) } else { None };
    // `montage`'s own states (an attack instance of another slot group has its turn below; hasActive counts the states
    // of a Disguise's copy and a Polymorph's mesh too: they have their own turn below)
    let on0 = |w: &mut World, cls: Name| {
        let s = &w.fighter(f).shapes;
        if w.fighter(f).montages.grouped.is_some() || s.disguise.is_some() || s.polymorph.is_some() {
            !active_of(w, f, cls, Some(0.0)).is_empty()
        } else {
            has_active(w, f, cls, -1.0)
        }
    };
    let on = |w: &mut World, cls: Name, inst: Real| !active_of(w, f, cls, Some(inst)).is_empty();
    // AnimNotify_GroundAttack Received_NotifyTick: the owner's CharacterMovementComponent (none: nothing @122) not
    // Walking (MovementMode != 1 @229: Falling or Flying, `grounded` false), Animation == MeshComp's
    // GetCurrentActiveMontage @396, then Montage_Stop(0.0, GetCurrentActiveMontage) @532 on that anim instance: no
    // BPI_MovementStopAnim, no hitstun test, blend-out 0. Steven_Special_BarrierThrow_Montage holds the only instance.
    // A Disguise's copy (MeshComp the second mesh, the pawn's CMC): Montage_Stop(0) on that mesh (`stop_copy_montage`).
    // A Polymorph's mesh plays the Creature's montages, which have none.
    // Ahead of the stop-anim ticks below: the NotifyTicks of one montage run in its Notifies index order and
    // Steven_Special_BarrierThrow_Montage has GroundAttack at 3, OffGroundStopAnim at 4 and MovementStopAnim at 19, so
    // its Montage_Stop(0) comes first and the stopped montage is no longer the active one for theirs.
    // Deviation: the order is fixed here (GroundAttack first), not read from each montage's indices.
    let allow_ground = w.sandbox.is_some() && crate::sandbox::settings(w, f).ground_in_air;
    if !grounded(w, f) && !allow_ground {
        if w.fighter(f).montages.montage.is_some() && ge.is_none() && on0(w, ground_attack) {
            stop_montage(w, f, Some(0.0), None);
        } else if let Some(i) = ge {
            let (inst, fade) = grouped_inst(w, f, i);
            if inst != 0 && !fade && on(w, ground_attack, crate::real(inst)) {
                stop_grouped_entry(w, f, i, 0.0, false);
            }
        }
        if foreign_live(w, f, COPY_INST) && on(w, ground_attack, COPY_INST) {
            stop_copy_montage(w, f);
        }
    }
    let falling = is_falling(w, f);
    let (x, y) = {
        let inp = &w.fighter(f).controls.inp;
        (inp.x, inp.y)
    };
    // MovementStopAnim's stick test, its BPI_DashFromMovementStopAnim, CrouchStopAnim's
    let move_stop = y < 0.0 || (!falling && x != 0.0);
    let move_dash = !falling && !is_flying(w, f) && x.abs() >= 0.3;
    let crouch_stop = !falling && y < 0.0;
    let msa =
        w.fighter(f).montages.montage.is_some() && !w.fighter(f).buffs.buff_stunned && on0(w, movement) && move_stop;
    if w.fighter(f).montages.montage.is_some()
        && ge.is_none()
        && (msa
            || (falling && !allow_ground && on0(w, off_ground))
            || (crouch_stop && on0(w, crouch))
            || (!w.fighter(f).wall.wall_sliding && on0(w, off_wall)))
    {
        stop_montage(w, f, None, None);
        if msa && move_dash {
            dash_dance(w, f, true);
        }
    }
    // The same NotifyTicks of an attack instance of another slot group while it is the active montage (the test above;
    // C017_WeaponMode_EnergyDisc_Montage 0.802-1.611 s): BPI_MovementStopAnim(GetCurrentActiveMontage, its default
    // blend-out) stops that instance alone.
    if let Some(i) = ge {
        let (inst, fade) = grouped_inst(w, f, i);
        if inst != 0 && !fade {
            let inst = crate::real(inst);
            let gm = !w.fighter(f).buffs.buff_stunned && on(w, movement, inst) && move_stop;
            if gm
                || (falling && !allow_ground && on(w, off_ground, inst))
                || (crouch_stop && on(w, crouch, inst))
                || (!w.fighter(f).wall.wall_sliding && on(w, off_wall, inst))
            {
                let key = w.fighter(f).montages.grouped.as_ref().expect("the grouped list").0[i].m.montage.name;
                let blend = montage_def(&data, w, f, key).expect("a grouped montage in the data").blend_out;
                stop_grouped_entry(w, f, i, crate::math::narrow(blend), false);
                if gm && move_dash {
                    dash_dance(w, f, true);
                }
            }
        }
    }
    // The same NotifyTicks of a Disguise's copy (`combat::disguise`): MeshComp is the second mesh, so the test is
    // against that mesh's own active montage, the copy, and the owner is the pawn. MovementStopAnim does nothing while
    // HitstunBuffActive (@121-223); OffGroundStopAnim's and CrouchStopAnim's NotifyTicks (@219-650, @121-885) have no
    // such test. BPI_MovementStopAnim(the copy's montage, its
    // default blend-out) on the pawn: BaseFighter (@106241, authority) "Movement Stop Animation Multicast All", whose Montage_Stop(Blendout, Montage) on the pawn's Mesh finds
    // no instance of that montage; the pawn's override stops it on the second mesh (`CharHooks::movement_stop_anim`).
    // The dash of the MovementStopAnim case is the pawn's as ever. OffWallStopAnim on the copy: no hitstun test (above),
    // the pawn's IsWallSliding.
    // The same NotifyTicks of a Polymorph's mesh (`combat::polymorph`): the copy's rules, with that mesh's montage.
    // BPI_MovementStopAnim(its montage) reaches the pawn's Montage_Stop by montage, which finds no instance of it on the
    // pawn's Mesh: the creature montage plays on (a pawn's own override, Arya's, is called as for the copy). The dash
    // of the MovementStopAnim case is the pawn's as ever (its DashTriggered(false) plays the creature's turn montage).
    for inst in [COPY_INST, POLY_INST] {
        if !foreign_live(w, f, inst) {
            continue;
        }
        let cm = !in_hitstun(w, f) && on(w, movement, inst) && move_stop;
        if cm
            || (falling && !allow_ground && on(w, off_ground, inst))
            || (crouch_stop && on(w, crouch, inst))
            || (!w.fighter(f).wall.wall_sliding && on(w, off_wall, inst))
        {
            if let Some(h) = w.fighter(f).hooks.char.movement_stop_anim {
                let (name, blend) = foreign_montage(&data, w, f, inst);
                h(w, f, name, blend);
            }
            if cm && move_dash {
                dash_dance(w, f, true);
            }
        }
    }
    // The same NotifyTick on a montage without attack state (C019_Nav_Wall_Jump_Montage 0.359-3.417 s): nothing while
    // HitstunBuffActive (@121-223), then the rule above with the montage's own blend-out.
    if let Some(key) = w.fighter(f).montages.dash_montage.as_ref().map(|d| d.montage.name)
        && !in_hitstun(w, f)
        && plain_active(w, f, movement)
        && move_stop
    {
        let blend = montage_def(&data, w, f, key).expect("the dash montage in the data").blend_out;
        stop_dash_montage(w, f, blend);
        if move_dash {
            dash_dance(w, f, true);
        }
    }
}

/// `plainActive`: a notify state of the montage without attack state that is on (its
/// NotifyTick runs).
pub fn plain_active(w: &World, f: FighterId, cls: Name) -> bool {
    let Some(d) = &w.fighter(f).montages.dash_montage else { return false };
    let Some(m) = montage_def(&w.data, w, f, d.montage.name) else { return false };
    let c = w.names.str(cls);
    d.active.iter().any(|&i| m.notifies[i].cls == c)
}

/// `actions`: the releases, the delayed spammed attack, then the press handlers on the stick
/// they read (`press_stick_begin`).
pub fn actions(w: &mut World, f: FighterId) {
    charge_release_input(w, f);
    rage_release_input(w, f);
    fire_spam_delayed(w, f);
    let real = press_stick_begin(w, f);
    press_actions(w, f);
    press_stick_end(w, f, real);
}

/// CharHooks.pressed's button of an attack or special press.
pub(super) fn attack_btn(b: Btn) -> Option<AttackBtn> {
    match b {
        Btn::Attack => Some(AttackBtn::Attack),
        Btn::Special => Some(AttackBtn::Special),
        _ => None,
    }
}

/// The pawn's own press handling (`CharHooks::pressed`) of an attack or special press.
pub(super) fn pawn_pressed(w: &mut World, f: FighterId, b: Btn) {
    if let Some(ab) = attack_btn(b)
        && let Some(h) = w.fighter(f).hooks.char.pressed
    {
        h(w, f, ab);
    }
}

/// A press's rank in the frame's key order (`InputState::order`): its index, or the list's length when it is not there.
pub(super) fn order_rank(order: &[Btn], b: Btn) -> usize {
    order.iter().position(|&o| o == b).unwrap_or(order.len())
}

/// InputTriggered_Event @4674-4864 overwrites the stored press on each ButtonPress,
/// so the last press wins even during hitpause. Keep PRESS_ORDER for inputs without a key order.
pub(crate) fn ordered_presses(w: &World, f: FighterId) -> Vec<Btn> {
    let mut presses: Vec<Btn> = PRESS_ORDER.into_iter().filter(|&b| pressed(w, f, b)).collect();
    if let Some(order) = w.fighter(f).controls.inp.order
        && presses.len() > 1
    {
        let order: Vec<Btn> = order.iter().collect();
        // (a stable sort)
        presses.sort_by_key(|&b| order_rank(&order, b));
    }
    presses
}

/// `pressActions`.
pub(super) fn press_actions(w: &mut World, f: FighterId) {
    let presses = ordered_presses(w, f);
    if presses.iter().any(|&b| b != Btn::Jump && b != Btn::Dodge) {
        emit(w, f, |fighter| Event::CombatInput { fighter });
    }
    // (`late_press`)
    let many = presses.len() > 1;
    let mut branched = None;
    for b in presses {
        // Pawn_C017's NormalAttackPressed / SpecialAttackPressed overrides call the parent event, then their own
        // handling (`weaponInput`), whatever the parent did (@17650-17670, @16388-16408: no test between the two
        // calls). Each press is its own call from the controller, so a later press of the frame reaches the override
        // too.
        with_press(w, f, b, |w| {
            // InputPreTriggered, ahead of the press's every test
            pre_press(w, f, b);
            if b == Btn::Jump {
                jump_pressed_dispatch(w, f);
            }
            if press_turn(w, f, b, many, branched) {
                branched = Some(b);
            }
            // BaseFighter JumpPressed @122760-122789 ends with CancelInvuln even on a refused
            // jump. A dodge pressed later this tick starts its own window after that call.
            if b == Btn::Jump && !w.fighter(f).controls.inp.jump_local {
                cancel_invuln(w, f, true);
            }
            pawn_pressed(w, f, b);
        });
    }
    if branched.is_some() {
        return;
    }
    if let Some(slot) = w.fighter(f).controls.inp.taunt {
        taunt_press(w, f, i32::from(slot), false);
    }
}

/// True if an immediate window took the press. A previous branch limits what can start this tick.
fn press_turn(w: &mut World, f: FighterId, b: Btn, many: bool, branched: Option<Btn>) -> bool {
    // ItemButtonPressed: not in hitstun, not wall sliding, not dead; then ButtonPress and, unless IsAttacking, BFGetAttack
    // with the Item button (only an override answers it). The attack and special presses have the same wall slide gate
    // before ButtonPress (ubergraph 117657 / 118108), so they neither start an attack nor reach a branch window.
    if matches!(b, Btn::Item | Btn::Attack | Btn::Special) && w.fighter(f).wall.wall_sliding {
        return false;
    }
    // JumpEnabled / AttackEnabled, ANDed with the tests below: a disabled press does nothing.
    if !press_enabled(w, f, b) {
        return false;
    }
    // A branch can disable input after the frame's input was sampled. Evade reaches ButtonPress regardless.
    if branched.is_some() && b != Btn::Dodge && !crate::fighter::moves::input_enabled(w, f) {
        return false;
    }
    // Every press tests CheckHitstunActive before anything else (HitstunSourcesActive or BuffstunSourcesActive above
    // 0): the item, attack and special presses (ubergraph 117196 / 117474 / 117925) and the jump (116236) do nothing
    // then, the evade press (116543) goes to the escape (116757: only with EscapeAvailable, never true here:
    // CanUseEscape is false in the CDO and nothing sets it). A knockback hitstun's frame does not come here; a buff
    // stun's does, and so does a press that took a hit earlier in the frame: the jump press's own JumpPressedDispatch,
    // broadcast ahead of its test (@122712 -> @122755 -> @116236), reaches HarleyJackInTheBox AfterJumpTriggered
    // (@8827-9155: pfgDoDamage with AllyHitBox, then ResetJump(0)), so the jump itself is refused and a later press of
    // the frame too; or an earlier press's overlap update (a free attack's DoPreAttackRotation turn). Each press is its
    // own input event with its own CheckHitstunActive, so the test is made again per press, on the handler's sources
    // (HitstunSourcesActive: `stun_source`, set by the hit's AddHitstunSource @2556; the buff stun's
    // HitstunBuffActive), not `in_hitstun` (which counts a pull without a buff stun). The jump and the item, attack and
    // special presses also test isDead (116432; 117196 / 117474 / 117925 with the InputEnabled gates); a dead pawn's
    // evade press still saves the pair (PFGPlayerController @9670-10008 reaches its EvadeButtonPressed).
    // The evade press is not the escape path: EvadeButtonPressed (@123236 -> @123319 -> ButtonPress @123368) tests
    // nothing (StartEvade tests hitstun), so it reaches InputTriggered_Event in a hitstun too.
    let me = w.fighter(f);
    if me.attackers.stun_source || me.buffs.buff_stunned || me.life.dead > 0.0 {
        if b == Btn::Dodge {
            press_input(w, f, b);
            late_press(w, f, Some(b), many, None);
        }
        return false;
    }
    // TriggeringActiveAttack gates the branch manager (@5469), not BaseFighter.ButtonPress (@131186).
    // Other listeners still get the press, including Comp_C023A_AllyAttach's dismount on jump or evade.
    // A jump branch resets that gate and keeps immediate windows (@7240 -> @5968-6004), or all on refusal
    // (@7377). A later press can use those windows, as for a dodge out of Gizmo's bow.
    if let Some(previous) = branched
        && (previous != Btn::Jump || !has_attack_inst(w, f))
    {
        press_input(w, f, b);
        return false;
    }
    if b == Btn::Special {
        air_special_cue(w, f);
    }
    // Evade press (ubergraph 123319 / 188502): WasEvading = isEvading, ButtonPress, then while isEvading no StartEvade;
    // in the air with every air evade used and WasEvading, the cooldown cue.
    let was_evading = w.fighter(f).evade.evading;
    // ButtonPress -> InputTriggered_Event, before the windows and the free action
    press_input(w, f, b);
    late_press(w, f, Some(b), many, None);
    if w.sandbox.is_some() && crate::sandbox::combat::cancel(w, f, b) {
        return true;
    }
    if has_attack_inst(w, f) {
        let done = window_press(w, f, b, false);
        if b == Btn::Dodge && w.fighter(f).evade.evading {
            if was_evading && in_air(w, f) && crate::real(w.fighter(f).air.air_evades) == air_evade_max(w, f) {
                sfx(w, f, Some(crate::name!("ui_ability_cooldown_alt")));
            }
            return done;
        }
        if done {
            return true;
        }
    }
    // IsAttacking after ButtonPress, with or without an attack instance: the attack (115469), special (118371), item
    // (169333) and jump (115409) presses and the free evade (StartEvade @114515) do nothing while the branch manager
    // counts an active attack. Without a montage that is a buff's AddActiveAttack, which can be made inside
    // ButtonPress's own broadcast (Buff_C015AttachToDogpile BeginPlay @703, spawned by the TeamFightCloud perk).
    if branched.is_some() || is_attacking(w, f) {
        return false;
    }
    // Each press is its own input event: a later press of the frame sees what the earlier one started. Not attacking,
    // the attack and special press call ClearQueuedAttack before BFGetAttack (ubergraph 115600 / 118431), whether or
    // not an attack starts.
    if matches!(b, Btn::Attack | Btn::Special) {
        clear_queued_attack(w, f);
    }
    free_press(w, f, b);
    false
}

/// ItemButtonPressed @169333 checks IsAttacking after ButtonPress. Even when BFGetAttack
/// finds no montage, @68198 goes to ItemInputPressServer and the broadcast at @173979.
fn free_press(w: &mut World, f: FighterId, b: Btn) {
    free_action(w, f, b);
    if b == Btn::Item {
        ally_pickup(w, f);
    }
}

/// `pawnPresses`: the pawn's own press handling (`CharHooks::pressed`) on a frame `actions`
/// does not run (a hit pause, hitstun, dead). PFGPlayerController calls NormalAttackPressed / SpecialAttackPressed with
/// no test of the pawn's state (@144214, @151325, @98748 ...); the tests (hitstun, wall slide, attack / input enabled,
/// dead, the input type's direction: BaseFighter ubergraph 117474-117876, 117925-118337) are inside the parent's event,
/// and Pawn_C017's overrides run NormalInputeServer / SpecialInputeServer after it whatever it did (@17650-17670,
/// @16388-16408). So the handler's own tests decide. The frame's order is the press order (`actions`).
/// Deviation: the parent's handling of every press of such a frame runs before this (in the build, per press).
pub fn pawn_presses(w: &mut World, f: FighterId) {
    let Some(h) = w.fighter(f).hooks.char.pressed else { return };
    let (a, s) = (pressed(w, f, Btn::Attack), pressed(w, f, Btn::Special));
    if !a && !s {
        return;
    }
    let mut special_first = false;
    if a && s
        && let Some(o) = w.fighter(f).controls.inp.order
    {
        let o: Vec<Btn> = o.iter().collect();
        special_first = order_rank(&o, Btn::Special) < order_rank(&o, Btn::Attack);
    }
    let real = press_stick_begin(w, f);
    if s && special_first {
        with_press(w, f, Btn::Special, |w| h(w, f, AttackBtn::Special));
    }
    if a {
        with_press(w, f, Btn::Attack, |w| h(w, f, AttackBtn::Attack));
    }
    if s && !special_first {
        with_press(w, f, Btn::Special, |w| h(w, f, AttackBtn::Special));
    }
    press_stick_end(w, f, real);
}

/// `bfTaunt`: BFTaunt(slot) (BotTaunt): BranchedTauntSlot = slot, then TauntPressedLogic.
pub fn bf_taunt(w: &mut World, f: FighterId, slot: i32) {
    let in_hitpause = w.fighter(f).hit.hitpause > 0.0;
    taunt_press(w, f, slot, in_hitpause);
}

/// `tauntPress`: BFTaunt(slot) -> BranchedTauntSlot, TauntPressedLogic (ubergraph 144630):
/// only when not in hitstun, not dead, attack and input enabled, not BlockTauntAnims, not Jumping / JumpScheduled /
/// PendingLaunch and IsMovingOnGround. Then ButtonPress(4, 5): a branch window with CanBranchToTaunt offers only the
/// slot's GetTauntBranchStruct (Montage, Conditions, Priority, AllowPreAttackRotation true). Not attacking, it calls
/// BFGetAttack with that struct (no spam delay for taunts), AddRecentAttackToQueue, DoPreAttackRotation(5) (the turn to
/// the stick), BeginAttack and plays the montage. An empty slot (no montage) does nothing.
pub fn taunt_press(w: &mut World, f: FighterId, slot: i32, in_hitpause: bool) {
    // TauntPressedLogic @144630: broadcast InputPreTriggered(4, 5) ahead of every test (its listener:
    // `combat::polymorph`).
    // Unverified: the locally controlled press event's own broadcast @144583 (then ButtonPress, goto 79091) is taken as
    // the same press's, sent once.
    if !w.fighter(f).buffs.buffs.is_empty() {
        let arg = BuffSignalArg { input: Some(4), dir: Some(5.0), ..BuffSignalArg::default() };
        buff_signal(w, f, BuffSignal::InputPreTriggered, arg);
    }
    // the pawn's binding (`CharHooks::input_pre_triggered`), after the buffs'
    if let Some(h) = w.fighter(f).hooks.char.input_pre_triggered {
        h(w, f, 4, 5);
    }
    // TauntPressedLogic @144927 (Pawn_C017's weapon mode)
    if w.fighter(f).controls.block_taunt_anims {
        return;
    }
    // GetAttackEnabled @144761
    if !attack_enabled(w, f) {
        return;
    }
    // 144994-145183: !(Jumping || JumpScheduled || PendingLaunch) && IsMovingOnGround
    if in_hitstun(w, f) || w.fighter(f).life.dead > 0.0 || !grounded(w, f) {
        return;
    }
    let me = w.fighter(f);
    if me.moves.cmd_jumped
        || me.moves.ground_jump.is_some()
        || (me.hit.launch.is_some() && !me.hit.free_launch)
        || me.moves.jump_launched
    {
        return;
    }
    // GetTauntBranchStruct
    let br = taunt_branch(w, f, slot);
    // TauntSlotToExecute (Comp_Pawn_TauntManager; AnimNotify_PlayEmoteVFX reads it): absent while it is 0.
    let record_slot = |w: &mut World| {
        let c = &mut w.fighter_mut(f).controls;
        if slot != c.taunt_slot.unwrap_or(0) {
            c.taunt_slot = Some(slot);
        }
    };
    // ButtonPress(4, 5) @145231
    save_branch_input(w, f, 4, dir_num(Dir::Default));
    // Unverified: not attacking, the taunt press drops the late buffer as a free attack's ClearQueuedAttack does; no
    // ClearQueuedAttack on the free taunt path is read.
    late_press(w, f, None, false, br.clone().map(Box::new));
    if w.fighter(f).montages.montage.is_some() {
        // ButtonPress(4, 5): the buffered windows take the press (an empty slot too), an Immediate one acts now. An
        // automatic Immediate window is in CurrentImmediateBranchData as well (BranchNotifyStart @586-1127) and
        // SetActiveAttackFromBranch tests the taunt (@3484-3917) before it skips automatic windows (@3922), so a taunt
        // press inside one finds the slot's branch (Shaggy_Taunt_ShirtRip 0-0.413 s). The press stores ButtonPress's
        // Direction 5 (Default, @145231), not the stick's, so the branch's DoPreAttackRotation at the window's end turns
        // as the free taunt's does.
        let wrote = buffer_press(w, f, QueuedBtn::Taunt, Dir::Default, None, br.as_ref());
        // SetActiveAttackFromBranch @3734 sets TauntSlotToExecute = BranchedTauntSlot (BFTaunt's slot) where a window
        // takes the taunt.
        // Deviation: a buffered window's is written at the press here (its branch is this press's too), not at the
        // window's end.
        if wrote {
            record_slot(w);
        }
        let data = w.data.clone();
        let imm = open_windows(w, f, None).into_iter().any(|o| {
            notify_flag(&data, w, f, o.n, "Immediate") && notify_flag(&data, w, f, o.n, "CanBranchToTaunt") && {
                let conds = notify_def(&data, w, f, o.n).and_then(|d| notify_names(w, d, "BranchWindowConditions"));
                conds_ok(w, f, conds.as_deref(), false)
            }
        });
        if let Some(b) = &br
            && imm
            && row_ok(w, f, &branch_row(w, b))
        {
            record_slot(w);
            execute(w, f, ExecuteKind::Branch, Some(b), None, Dir::Default);
            return;
        }
        if is_attacking(w, f) || in_hitpause {
            return;
        }
    }
    // TauntSlotToExecute = slot @145310, ahead of BFGetAttack
    record_slot(w);
    let Some(br) = br else { return };
    if !row_ok(w, f, &branch_row(w, &br)) {
        return;
    }
    // DoPreAttackRotation(5, false, StickAttackX) @145735
    free_rotation(w, f, None, Dir::Default);
    let attack = data_name(w, &br.attack);
    add_recent_attack(w, f, Btn::Attack, Some(attack));
    attack_begin(w, f, true);
    w.fighter_mut(f).abilities.attack_slot = br.ability_slot.unwrap_or(-1);
    start_montage(w, f, attack, &PROXY_NONE, None);
    wheel_moves::taunt(w, f, attack);
}

/// `rowOk`'s row of a branch: its conditions (an empty one the none name) and ability slot.
pub(super) fn branch_row(w: &World, br: &Branch) -> RowOkR {
    let conditions = br.conditions.iter().map(|c| c.as_deref().map_or(Name::NONE, |s| data_name(w, s))).collect();
    RowOkR { conditions: Some(conditions), ability_slot: br.ability_slot }
}

/// `freeRotation`: the free press's call: its own direction, the live pair and StickAttackX.
pub(super) fn free_rotation(w: &mut World, f: FighterId, force: Option<ForcedPress>, dir: Dir) {
    let (x, rsx) = {
        let inp = &w.fighter(f).controls.inp;
        (inp.x, inp.rsx.unwrap_or(0.0))
    };
    pre_attack_rotation(w, f, force, dir, x, rsx);
}

// The override selects a move table without changing collision, position or movement state.
fn attack_air(w: &World, f: FighterId) -> bool {
    let air = in_air(w, f);
    if w.sandbox.is_some() { crate::sandbox::combat::air_table(w, f, air) } else { air }
}

/// `freeAction`: normal (non-window) actions: attack tables, jump, dodge.
pub fn free_action(w: &mut World, f: FighterId, b: Btn) -> bool {
    match b {
        Btn::Jump => {
            // JumpPressedLocal, when not attacking (ubergraph 115409 -> 76454; a drop through a platform returns before
            // it): CrouchJump = isCrouching || bIsCrouched, then StartJump. A jump branched out of an attack
            // (BPI_StartJump) keeps the last value.
            // The drop (76454 -> 76755): isPushingDown, not GetIsInAir and the movement base's owner is a
            // BasePlatformBP: isDroppingDown, HandlePlatformCollision, FastFallTriggered = false, SetCrouching(false),
            // and no jump. The same steps run on a SpawnedPlatformParent whose CanPassThrough(the fighter's team) is
            // true (76807-77060; Morty's ship: AlliesDropThrough true, EnemiesDropThrough false). The ship's pieces stay
            // solid all the same (Ship.canPassThrough), so there the press only does these four things.
            // A bot's BPI_DownPressed right before its JumpPressed (BotMoveTo) has set isPushingDown by now; the port
            // runs that call with the fast fall handler, after this.
            let me = w.fighter(f);
            let direct = me.controls.inp.down_btn && !me.crouch.down_btn && !in_hitstun(w, f) && me.life.dead <= 0.0;
            if (me.crouch.pushing_down || direct) && !in_air(w, f) && drop_base(w, f) {
                let me = w.fighter_mut(f);
                me.platforms.dropping_down = true;
                let vy = me.body.vy;
                handle_platform_collision(w, f, vy);
                w.fighter_mut(f).fast_fall.ff_triggered = false;
                set_crouching(w, f, false);
                return true;
            }
            let me = w.fighter_mut(f);
            me.jump.crouch_jump = me.crouch.crouching || me.capsule.cmc_crouched;
            try_jump(w, f)
        }
        Btn::Dodge => {
            // StartEvade -> EvadeFromBranch -> 39171: an air evade refused (count or EvadeGate) goes to 43606, the
            // cooldown cue when AirEvadeNumber == AirEvadeMax. BPI_EvadeFromBranch (a window's branch) has no cue.
            // EvadeFromBranch @139063-139336: GetEvadeEnabled (and InputEnabled) before the body, so a disabled evade
            // does nothing, the cue neither.
            if !evade_enabled(w, f) {
                return false;
            }
            let neutral = evade_force(w, f).is_some();
            // GetInputTypeDirectionEnabled(3, ...) of the same test (@139136)
            let (x, y) = (w.fighter(f).controls.inp.x, w.fighter(f).controls.inp.y);
            if !evade_type_enabled(w, f, neutral, x, y) {
                return false;
            }
            let ok = try_dodge(w, f, neutral);
            if !ok && in_air(w, f) && crate::real(w.fighter(f).air.air_evades) == air_evade_max(w, f) {
                sfx(w, f, Some(crate::name!("ui_ability_cooldown_alt")));
            }
            ok
        }
        Btn::Attack | Btn::Special | Btn::Item => {
            // BFGetAttack: BranchManagerGetAttack (CheckForOverride before the attack table), then the spam delay. Its
            // "AirAttackAvailable?" is the function's parameter (EX_LocalVariable @404), not the cooldown flag: true
            // for normals and AirSpecialNumber < AirSpecialMax for the air special (118638), where an attack that
            // carries AirSpecialLimitCondition has already passed the same test, so the drop at 598 is never reached.
            // The lookup's direction is GetSwappedAttackDirs' (BFGetAttack @34, GetIsInAir @11); the override check
            // (@126 UnmodifiedDir) and the turn take the press's own.
            let d = press_dir(w, f);
            let air = attack_air(w, f);
            // the table BFGetAttack was given (GetIsInAir, 118523)
            let air_special = b == Btn::Special && air;
            let sd = swapped_dir(w, f, Some(b), d, air);
            let Some(e) = pick_attack(w, f, b, sd, d, None) else { return false };
            if spammed_attack(w, f, b, sd, e.montage, d) {
                return true;
            }
            // Pre-attack rotation: the fighter turns to the stick's side (or the forced direction) first. The free
            // path calls DoPreAttackRotation whatever AllowPreAttackRotation says (only the branch path checks it).
            let force = forced_press(w, f);
            free_rotation(w, f, force, d);
            add_recent_attack(w, f, b, Some(e.montage));
            attack_begin(w, f, true);
            w.fighter_mut(f).abilities.attack_slot = e.ability_slot.unwrap_or(-1);
            start_montage(w, f, e.montage, &PROXY_ATTACK, None);
            if !e.item {
                wheel_moves::attack(w, f, e.montage, b, air);
            }
            // The air special's free start (ubergraph 118583 -> 30916, after the montage play): AirSpecialNumber + 1
            // unless ByPassAirAttack (the attack has no AirSpecialLimitCondition). No movement mode test here.
            let limit = crate::name!("AirSpecialLimitCondition_C");
            if air_special && e.conditions.as_ref().is_some_and(|c| c.contains(&limit)) {
                increment_air_special(w, f);
            }
            if matches!(b, Btn::Attack | Btn::Special) {
                free_attack_tutorial(w, f, b == Btn::Special, air, crate::real(dir_num(d)));
            }
            true
        }
    }
}

/// `forceAttack`: BaseFighter BPI_ForceAttack(Attack) (ubergraph 105081 -> 105065
/// PerformedAttack = false -> 102439; caller: Comp_JakeEat). Out of hitstun (CheckHitstunActive: the handler's
/// sources), not attacking (IsAttacking) and not dead (@102439-102692), else nothing:
/// - ButtonPress(row button, row direction, false) @102702: the InputTriggered broadcast with that pair
///   (`save_branch_input`; a special's air special cue is the branch manager's InputTriggered_Event);
/// - ClearQueuedAttack @102753 and EndJump(0, false, false) @102789, whether or not an attack starts;
/// - BFGetAttack([row], [], button, direction, AirAttackAvailable? true, ForceAttackDirection false) @102852:
///   CheckForOverride before the row, the row's conditions and ability check, then HandleDelayedSpammedAttack;
/// - with a montage (@102978): AddRecentAttackToQueue, DoPreAttackRotation(direction, false, StickAttackX) on the live
///   MoveX, the attack start (AirControlGate, DashFallGate, CheckLateralFriction: `attack_begin` without its
///   CancelInvuln, which this path never calls), BeginAttack, RemoveQueuedHitPause @103181, the montage, then 37660
///   (NormalAttackPressedServer / SpecialAttackPressedServer). No air special count (the free special's 30916 is not on
///   this path). Returns whether an attack started (PerformedAttack).
///   Deviation: RemoveQueuedHitPause (@103181) is not taken: no attack start of the port runs it (the free press's own
///   @90685 / @90994 included).
///
/// The row's button 0 goes through GetSwappedAttackDirs (BFGetAttack @34): under the swap a Forward, Back or Neutral row
/// finds no match in its one-row table. ButtonPress sets ButtonStates[button] (`save_branch_input`; no release follows
/// here).
/// Deviation: ButtonPress also offers the press to an open Immediate branch window (the manager's
/// InputTriggered_Event); the port does not (IsAttacking false leaves only a window of a montage whose attack flag has
/// ended).
pub fn force_attack(w: &mut World, f: FighterId, row: &AttackEntry) -> bool {
    let me = w.fighter(f);
    if me.attackers.stun_source || me.buffs.buff_stunned || is_attacking(w, f) || me.life.dead > 0.0 {
        return false;
    }
    let b = match row.required_button_input {
        0 => Some(Btn::Attack),
        1 => Some(Btn::Special),
        5 => Some(Btn::Item),
        _ => None,
    };
    let d = row.required_direction_input;
    save_branch_input(w, f, row.required_button_input, d);
    if b == Some(Btn::Special) {
        air_special_cue(w, f);
    }
    clear_queued_attack(w, f);
    end_jump_at_start(w, f);
    let Some(b) = b else {
        let msg = format!("BPI_ForceAttack: button {} has no attack press", row.required_button_input);
        warn_text(w, &msg);
        return false;
    };
    let d = dir_of(d).expect("an attack row's direction byte");
    let air = in_air(w, f);
    let sd = swapped_dir(w, f, Some(b), d, air);
    let Some(e) = pick_attack(w, f, b, sd, d, Some(std::slice::from_ref(row))) else { return false };
    if spammed_attack(w, f, b, sd, e.montage, d) {
        return false;
    }
    add_recent_attack(w, f, b, Some(e.montage));
    free_rotation(w, f, None, d);
    attack_begin(w, f, false);
    w.fighter_mut(f).abilities.attack_slot = e.ability_slot.unwrap_or(-1);
    // Unverified: BPI_ForceAttack's play is taken as one of BaseFighter's free-attack proxies (BeginAttack = false).
    start_montage(w, f, e.montage, &PROXY_ATTACK, None);
    if !e.item {
        wheel_moves::attack(w, f, e.montage, b, air);
    }
    true
}

/// `bpiSetBlockTaunt`: BaseFighter BPI_SetBlockTaunt(BlockTaunt): BlockTauntAnims =
/// BlockTaunt (read by TauntPressedLogic @144927). Callers: Pawn_C017's weapon mode (writes the field itself), Gizmo
/// (C023A).
pub fn bpi_set_block_taunt(w: &mut World, f: FighterId, block: bool) {
    w.fighter_mut(f).controls.block_taunt_anims = block;
}

/// `incrementAirSpecial`: BPI_IncrementAirSpecialNumber (ubergraph 99261) and the free
/// start's own add: AirSpecialNumber + 1.
pub fn increment_air_special(w: &mut World, f: FighterId) {
    w.fighter_mut(f).air.air_specials += 1;
    // HandleAirMoveDesaturation @31055 / @99334
    handle_air_move_desaturation(w, f);
}

/// `triggerAirSpecialCost`: Trigger Current Attack Client @9406-9895 (a branch, an
/// automatic branch, the delayed spammed attack), before the montage plays: BPI_IncrementAirSpecialNumber(1) when the
/// CMC IsFlying or IsFalling (so not in the knockback mode and not for a ground jump before liftoff), the attack's
/// button is the special and it carries AirSpecialLimitCondition.
pub fn trigger_air_special_cost(w: &mut World, f: FighterId, special: bool, conds: Option<&[Name]>) {
    let limit = crate::name!("AirSpecialLimitCondition_C");
    if !special || !conds.is_some_and(|c| c.contains(&limit)) {
        return;
    }
    if is_flying(w, f) || is_falling(w, f) {
        increment_air_special(w, f);
    }
}

/// `execute`: Trigger Current Attack Client. Returns false for a jump or an evade that did
/// not start (@7377, @8508: the function leaves without clearing the maps); everything else ends at @5768
/// (ActiveAttack reset, Map_Clear of CurrentBranchData and CurrentAutoBranchData).
/// `dir`: the stored press's direction (BranchInfo.BranchInputDirection, SetActiveAttackFromBranch @3995 -> @2582);
/// Default for the branch of a window that held no press (`pre_attack_rotation`).
pub fn execute(
    w: &mut World,
    f: FighterId,
    kind: ExecuteKind,
    br: Option<&Branch>,
    force: Option<ForcedPress>,
    dir: Dir,
) -> bool {
    if !execute_branch(w, f, kind, br, force, dir) {
        return false;
    }
    // Both paths through the jump branch set StopImemediateBranchClear (@7226-7372).
    let keep = kind == ExecuteKind::Jump;
    clear_foreign_windows(w, f, keep);
    // @5768 -> @5993 PreviousAttackCancelled = false on every exit past ActiveAttack's reset (both
    // StopImemediateBranchClear branches: @5968 -> @6036 -> @5982 -> @5993; the evade @8443 / @8503, the taunt @6982,
    // the jump @7251), after the evade path's read (@7579, branchEvade)
    clear_attack_cancelled(w, f);
    let b = &mut w.fighter_mut(f).branching;
    b.late_auto = None;
    // Trigger Current Attack Client clears CurrentBranchData when it is done
    b.late_branch = None;
    true
}

/// `executeBranch`. The stick: the evade path (@7737-8457) saves the pawn's
/// MoveXAxisValue / MoveYAxisValue, writes InputAxisX / InputAxisY (the last press's pair, `save_branch_input`) over
/// them for BPI_EvadeFromBranch and puts the saved pair back after it; the attack path (@9006-9342) writes InputAxisX
/// alone over MoveXAxisValue and calls BPI_HandlePreAttackRotation with RightStickInputX, so the turn reads the press's
/// stick, not the window end's. The jump path reads the live pair (StartJump). A trigger at the press itself (an
/// Immediate window) finds the pair it has just saved.
/// Deviation: the attack path does not put MoveXAxisValue back, and the evade path does not put the pair back when
/// BPI_EvadeFromBranch answers CanEvade false (@8239 -> @8508). On a gamepad the next frame's axis event writes it
/// again, so the rest of the frame (the manager's own tick, the move commands) reads the press's pair; on keys the
/// value stays until the next Left / Right key event. The port gives the press's pair to the turn and the evade alone
/// and has the live pair back after the call.
pub fn execute_branch(
    w: &mut World,
    f: FighterId,
    kind: ExecuteKind,
    br: Option<&Branch>,
    force: Option<ForcedPress>,
    dir: Dir,
) -> bool {
    match kind {
        ExecuteKind::Jump => {
            // BPI_StartJump (BaseFighter): StartJump only with CurrentJumpNumber < MaxJumpNumber, so a branch cannot
            // reach StartJump's wall traces with the jumps spent, where the free press (JumpPressedLocal) can. The
            // jump itself decides whether to stop the montage.
            // (the port's own Flood: a swimmer's strokes are not counted)
            let free = crate::world::own_rules::swimming(w, f);
            if !free && crate::real(w.fighter(f).jump.jumps) >= max_jumps(w, f) {
                return false;
            }
            // BPI_StartJump @0-82 reports CanJump by count. Whether the jump is gated or keeps an attack
            // playing, the branch manager @7240 -> @5768 consumes the press and keeps only immediate windows.
            try_jump(w, f);
            w.fighter_mut(f).branching.queued = None;
            crate::fighter::anim::clear_montage_windows(w, f, true);
            return true;
        }
        ExecuteKind::Dodge => {
            let neutral = force.is_some_and(|p| p.dir == dir_num(Dir::Neutral));
            // @7459-7617: ApplyCancelEvadeBuffs
            branch_evade(w, f, neutral);
            // BPI_EvadeFromBranch -> EvadeFromBranch (ubergraph 139063 -> 116543 -> 114740): while isEvading the event
            // goes to 77199 and starts nothing (in the air only the cooldown cue at 43606, which the press's caller
            // plays), so an evade's own window (CanBranchToEvade) cannot start the evade again. BPI_EvadeFromBranch
            // still answers CanEvade true (@141) unless in the air with every air evade used (@75 -> @157). Before
            // EvadeFromBranch it calls DoPreAttackRotation(Direction, false, 0) (@89), with no test of isEvading
            // (RotateInAnyMovementMode is on in the class default): he turns to the press's X (the pair written in at
            // @7925-8050). Direction is the evade press's (5, or 4 for Neutral Evade), for which LocalAttackFacing
            // stays 0. With the evade disabled (GetEvadeEnabled false, EvadeFromBranch @139336 pops) the same: the
            // count test, the turn and CanEvade true, no evade. Not evading, the turn @89 comes ahead of
            // EvadeFromBranch all the same, so the evade's Get8WayDirection reads the turned facing (`try_dodge`,
            // whose own turn to MoveX @116642-116729 then finds him turned). With every air evade used nothing past
            // the count test @75 runs: no stop, no EndJump.
            if in_air(w, f) && crate::real(w.fighter(f).air.air_evades) >= air_evade_max(w, f) {
                return false;
            }
            let (bx, by) = {
                let b = &w.fighter(f).branching;
                (b.br_axis_x, b.br_axis_y)
            };
            pre_attack_rotation(w, f, None, Dir::Default, bx, 0.0);
            if w.fighter(f).evade.evading || !evade_enabled(w, f) || !evade_type_enabled(w, f, neutral, bx, by) {
                // CanEvade is true even though the current montage keeps playing. Comp_Pawn_BranchManager
                // @8503 -> @5768-6036 clears its buffered and immediate windows.
                clear_queued_attack(w, f);
                return true;
            }
            let inp = &mut w.fighter_mut(f).controls.inp;
            let live = (inp.x, inp.y);
            (inp.x, inp.y) = (bx, by);
            // BPI_EvadeFromBranch @118-141 answers true even when EvadeGate prevents the start.
            let r = super::evade::start_dodge(w, f, neutral, true);
            let inp = &mut w.fighter_mut(f).controls.inp;
            (inp.x, inp.y) = live;
            return r;
        }
        ExecuteKind::Branch => {}
    }
    let Some(br) = br else { return true };
    let special = strip_enum(&br.button) == "AB_SpecialAttack";
    let attack = data_name(w, &br.attack);
    // Trigger Current Attack
    add_recent_attack(w, f, if special { Btn::Special } else { Btn::Attack }, Some(attack));
    branch_row_tutorial(w, f, &br.button, &br.direction);
    let conds: Vec<Name> = br.conditions.iter().map(|c| c.as_deref().map_or(Name::NONE, |s| data_name(w, s))).collect();
    trigger_air_special_cost(w, f, special, Some(&conds));
    attack_begin(w, f, true);
    w.fighter_mut(f).abilities.attack_slot = br.ability_slot.unwrap_or(-1);
    // Comp_Pawn_BranchManager @8712: StopAnimMontage(null) before the play
    stop_active_grouped(w, f);
    // ... and before the turn (@9342), whatever the stop ended
    if br.allow_pre_attack_rotation {
        let (bx, bs) = {
            let b = &w.fighter(f).branching;
            (b.br_axis_x, b.br_stick_x)
        };
        pre_attack_rotation(w, f, force, dir, bx, bs);
    }
    // Trigger Current Attack Client's attack play @12224 (proxy 2CFFE2); its taunt play @6381 (proxy 604235) binds
    // nothing that writes.
    // Unverified: the port keeps the clears of a play with no proxy for the taunt play.
    // A taunt's row has no button (tauntBranch).
    let proxy = if br.button.is_empty() { PROXY_NONE } else { PROXY_BRANCH_ATTACK };
    start_montage(w, f, attack, &proxy, None);
    wheel_moves::branch(w, f, attack, &br.button);
    true
}

/// `attackBegin`: attack start (attack table, branch, automatic branch): CancelInvuln(false).
/// invuln false: BPI_ForceAttack's start, which has no CancelInvuln (@102439-104487, 37660-38151).
pub fn attack_begin(w: &mut World, f: FighterId, invuln: bool) {
    end_jump_at_start(w, f);
    if invuln {
        cancel_invuln(w, f, false);
    }
    lateral_friction_event(w, f, true, false);
}

/// `airAttackCoolDown`: BaseFighter AirAttackCoolDown (AnimNotify_SetAirAttackCoolDown):
/// only from available; Delay(cd) sets it back. A Delay already pending is not restarted (UE latent Delay ignores
/// repeat calls). Jumps, air evades, platform evades, landing and SetJumpData also set it back.
pub fn air_attack_cool_down(w: &mut World, f: FighterId, cd: Real) {
    let air = &mut w.fighter_mut(f).air;
    if !air.air_attack_available {
        return;
    }
    air.air_attack_available = false;
    if air.air_attack_delay <= 0.0 {
        air.air_attack_delay = js::max(1.0, js::round(cd * 60.0));
    }
}

/// `addRecentAttack`: Comp_Pawn_BranchManager AddRecentAttackToQueue (locally controlled):
/// called by every started attack (free start and branch), evade (the air and up entries carry their montage, the
/// ground evade none) and jump (ground, double, wall; no montage). It clears the SpammedAttackDelayTimer, inserts at 0,
/// stamps AttackSpamTimes and keeps 4 entries.
pub fn add_recent_attack(w: &mut World, f: FighterId, btn: Btn, montage: Option<Name>) {
    let me = w.fighter_mut(f);
    let time = me.clock.time;
    let c = &mut me.controls;
    c.spam_delayed = None;
    c.recent_attacks.insert(0, (btn, montage));
    c.attack_spam_times.insert(montage, time);
    while crate::real(u32::try_from(c.recent_attacks.len()).unwrap_or(u32::MAX)) > RECENT_ATTACK_QUEUE {
        c.recent_attacks.pop();
    }
}

/// `spammedAttack`: HandleDelayedSpammedAttack (from BFGetAttack, so only for attacks
/// started outside a branch): the newest entry is a jump or an evade, the new attack is neither (nor a taunt), and its
/// montage is entry 1 or 2 -> if less than AttackSpamTimeWindow has passed since that montage's last entry, the attack
/// is not returned; its button and directions are kept and a timer for the rest of the window runs
/// DoDelayedSpammedAttack. A repeated press sets the timer again (same expiry). `d`: the matched row's direction
/// (BranchManager @1153, DelayedSpammedAttackDirection, after GetSwappedAttackDirs), `u`: the press's unmodified one
/// (@1208, DelayedSpammedAttackUnmoddedDir).
/// Timer frame (stock UE 4.26 FTimerManager, not read in the exe): a timer set in the pawn tick is pending until that
/// frame's timer tick (after the actor tick groups), which starts it without counting the frame's delta; it fires at
/// the first later timer tick with elapsed > rate, and the montage first advances a frame later: the trigger runs at
/// the start of the next tick. The rate is a float32 world-clock difference, so the clock's step rounding decides the
/// tie (the start + 46 frames at 100 s, + 47 at 3900 s in memory).
/// The rule is read in the exe: InternalSetTimer 142e3de10, FTimerManager::Tick 142e45520, called from UWorld::Tick
/// 142b4e150 after the tick groups and latent actions with the world's DeltaSeconds.
#[allow(
    clippy::neg_cmp_op_on_partial_ord,
    reason = "the negated comparison `!(delay < 0)` and `!(el > rate)`, which a NaN passes"
)]
pub fn spammed_attack(w: &mut World, f: FighterId, b: Btn, d: Dir, montage: Name, u: Dir) -> bool {
    if w.sandbox.is_some() && crate::sandbox::settings(w, f).cancel {
        return false;
    }
    let force = forced_press(w, f).map(|p| u8::try_from(p.dir).expect("a directional action's byte"));
    let me = w.fighter_mut(f);
    let c = &me.controls;
    let q = &c.recent_attacks;
    if q.first().is_none_or(|e| e.0 != Btn::Jump && e.0 != Btn::Dodge) {
        return false;
    }
    let at = |i: usize| q.get(i).and_then(|e| e.1);
    if at(1) != Some(montage) && at(2) != Some(montage) {
        return false;
    }
    // LocalSpammedAttackDelay = (GetGameTimeInSeconds - AttackSpamTimes[montage]) - AttackSpamTimeWindow (float);
    // the timer rate is its negation. FTimerManager's own clock adds DeltaSeconds per timer tick and fires at the
    // first tick with elapsed > rate.
    let last = c.attack_spam_times.get(&Some(montage)).copied().unwrap_or(-1e9);
    let delay = (me.clock.time - last) - ATTACK_SPAM_WINDOW;
    if !(delay < 0.0) {
        return false;
    }
    let rate = -delay;
    let mut k = 0.0;
    // (FTimerManager's clock: a double sum of the float frame times)
    let mut el: crate::Clock = 0.0;
    while !(el > f64::from(rate)) {
        el += f64::from(DELTA_SECONDS);
        k += 1.0;
    }
    let at = crate::real(me.clock.tick) + k + 1.0;
    me.controls.spam_delayed = Some(SpamDelayed { b, d, at, force, u: (u != d).then_some(u) });
    true
}

/// `fireSpamDelayed`: DoDelayedSpammedAttackLogic: BranchManagerGetAttack over all attacks
/// with the kept button and direction (conditions as they are now), then Trigger Current Attack Client: nothing when
/// dead or in hitstun (step), else the branch path (queue entry, StopAnimMontage, pre-attack rotation from the kept
/// input direction on the manager's saved pair, montage; no AirAttackAvailable check). The lookup takes the kept row
/// direction (@147), the turn the unmodified one (Trigger Current Attack Client's UnmoddedDir, @333).
pub fn fire_spam_delayed(w: &mut World, f: FighterId) {
    let me = w.fighter(f);
    let Some(s) = &me.controls.spam_delayed else { return };
    if crate::real(me.clock.tick) < s.at {
        return;
    }
    let s = w.fighter_mut(f).controls.spam_delayed.take().expect("the delayed attack tested above");
    // BranchManagerGetAttack @147 takes DelayedSpammedAttackDirection as its UnmodifiedDir too, so the override check
    // compares the kept row direction, not the live stick.
    let air = attack_air(w, f);
    let Some(e) = pick_attack(w, f, s.b, s.d, s.d, None) else { return };
    // Trigger Current Attack Client(DelayedSpammedAttackForceDir, DelayedSpammedAttackUnmoddedDir) @333: the attack
    // path's MoveXAxisValue = InputAxisX and RightStickInputX, the last press's.
    if e.allow_pre_attack_rotation {
        let force = s.force.map(|d| ForcedPress { dir: i32::from(d) });
        let (bx, bs) = {
            let b = &w.fighter(f).branching;
            (b.br_axis_x, b.br_stick_x)
        };
        pre_attack_rotation(w, f, force, s.u.unwrap_or(s.d), bx, bs);
    }
    add_recent_attack(w, f, s.b, Some(e.montage));
    // The row's button and direction are the kept pair (the tables match them exactly); an item row has neither.
    let button = match s.b {
        _ if e.item => -1.0,
        Btn::Attack => 0.0,
        Btn::Special => 1.0,
        _ => -1.0,
    };
    branch_attack_tutorial(w, f, button, crate::real(dir_num(s.d)));
    trigger_air_special_cost(w, f, s.b == Btn::Special && !e.item, e.conditions.as_deref());
    attack_begin(w, f, true);
    w.fighter_mut(f).abilities.attack_slot = e.ability_slot.unwrap_or(-1);
    // Comp_Pawn_BranchManager @8712
    stop_active_grouped(w, f);
    // Trigger Current Attack Client's play @12224
    start_montage(w, f, e.montage, &PROXY_BRANCH_ATTACK, None);
    if !e.item {
        wheel_moves::attack(w, f, e.montage, s.b, air);
    }
    // the trigger's exit (@5768-6036)
    clear_foreign_windows(w, f, false);
}

/// What `pickAttack` answers: the row's montage, AllowPreAttackRotation, Conditions and AbilitySlot, and whether it is
/// an item row.
#[derive(Clone, Debug)]
pub struct PickedAttack {
    pub montage: Name,
    pub allow_pre_attack_rotation: bool,
    pub conditions: Option<Vec<Name>>,
    pub ability_slot: Option<i32>,
    pub item: bool,
}

/// An attack row as `pickAttack` answers it.
pub(super) fn picked(w: &World, a: &AttackEntry, item: bool) -> PickedAttack {
    PickedAttack {
        montage: data_name(w, &a.attack_montage),
        allow_pre_attack_rotation: a.allow_pre_attack_rotation,
        // (an empty slot is skipped by condsOk: it is left out)
        conditions: Some(a.conditions.iter().flatten().map(|c| data_name(w, c)).collect()),
        ability_slot: a.ability_slot,
        item,
    }
}

/// The first row of `table` with the button `btn` and the direction `d` whose `rowOk` passes.
pub(super) fn first_row(
    w: &mut World,
    f: FighterId,
    table: &[AttackEntry],
    btn: i32,
    d: Dir,
    swapped: Option<bool>,
) -> Option<AttackEntry> {
    for t in table {
        if t.required_button_input != btn || t.required_direction_input != dir_num(d) {
            continue;
        }
        let mut conditions = t.conditions.iter().flatten().map(|c| data_name(w, c)).collect();
        if let Some(air) = swapped
            && !crate::sandbox::combat::table_conditions(w, f, air, &mut conditions)
        {
            continue;
        }
        let r = RowOkR { conditions: Some(conditions), ability_slot: t.ability_slot };
        if row_ok(w, f, &r) {
            return Some(t.clone());
        }
    }
    None
}

/// `pickAttack`: BranchManagerGetAttack: CheckForOverride (the item pickup), else the first
/// matching entry in table order (Rage / perk entries fail their conditions). `raw`: the press's unmodified direction
/// (the default is `raw_press_dir`); `rows`: the table BFGetAttack was handed (BPI_ForceAttack's one row,
/// `force_attack`), else the pawn's for the button and GetIsInAir.
pub fn pick_attack(
    w: &mut World,
    f: FighterId,
    b: Btn,
    d: Dir,
    raw: Dir,
    rows: Option<&[AttackEntry]>,
) -> Option<PickedAttack> {
    if let Some(ov) = item_override(w, f, b, raw) {
        return Some(PickedAttack {
            montage: ov,
            allow_pre_attack_rotation: true,
            conditions: None,
            ability_slot: None,
            item: true,
        });
    }
    // Comp_AbilityOverrideManager's other packs (`fighter::anim` overrides). BFGetAttack @126 and
    // DoDelayedSpammedAttackLogic @147 pass CanBranchToSameAtk true and no excludes; a row that the pack names and that
    // fails the second match is no attack (the table is not read).
    if w.fighter(f).branching.override_packs.is_some() {
        match override_attack(w, f, Some(b), raw, None, true, None) {
            Override::Row(a) => return Some(picked(w, &a, a.required_button_input == 5)),
            Override::Refused => return None,
            Override::None => {}
        }
    }
    // A handed table is matched on any button, the Item one (5) too (BPI_ForceAttack's row); the pawn's tables only
    // answer the attack and special buttons.
    let btn = match b {
        Btn::Attack => 0,
        Btn::Special => 1,
        Btn::Item if rows.is_some() => 5,
        _ => return None,
    };
    if btn == 5 {
        let r = first_row(w, f, rows.expect("a handed table"), 5, d, None)?;
        return Some(picked(w, &r, true));
    }
    let r = match rows {
        Some(rows) => first_row(w, f, rows, btn, d, None),
        None => {
            let air = attack_air(w, f);
            let swapped = (w.sandbox.is_some() && air != in_air(w, f)).then_some(air);
            let key = match (b == Btn::Attack, air) {
                (true, false) => "AttacksNormalGround",
                (true, true) => "AttacksNormalAir",
                (false, false) => "AttacksSpecialGround",
                (false, true) => "AttacksSpecialAir",
            };
            let data = w.data.clone();
            let table = pawn_table(&data, w, f, key);
            #[cfg(feature = "custom-fighters")]
            let d = crate::package::variant::direction(w, f, key, d);
            first_row(w, f, &table, btn, d, swapped)
        }
    }?;
    Some(picked(w, &r, false))
}

/// `airSpecialCue`: Comp_Pawn_BranchManager InputTriggered_Event @2801-4975 (every special
/// ButtonPress of a locally controlled fighter, with or without a montage): ui_ability_cooldown_alt while
/// AirSpecialNumber is not under AirSpecialMax. The AirAttackCoolDown flag (AirAttackAvailable?) gates no attack: only
/// the AnimBPs read it.
pub fn air_special_cue(w: &mut World, f: FighterId) {
    if crate::real(w.fighter(f).air.air_specials) >= air_special_max(w, f) {
        sfx(w, f, Some(crate::name!("ui_ability_cooldown_alt")));
    }
}

#[test]
fn a_carried_special_cannot_redirect_an_item_press() {
    let mut i = InputState { y: -1., axis: true, item: true, special: true, ..InputState::default() };
    i.set_press_dir(AttackBtn::Special, 0, false);
    assert_eq!(press_override(&i, Btn::Special), (Some(0), false));
    assert_eq!(press_override(&i, Btn::Item), (None, false));

    i.set_press_dir(AttackBtn::Attack, 3, true);
    assert_eq!(press_override(&i, Btn::Attack), (Some(3), true));
    assert_eq!(press_override(&i, Btn::Special), (Some(0), false));
    for b in [Btn::Item, Btn::Jump, Btn::Dodge] {
        assert_eq!(press_override(&i, b), (None, false));
    }
    let bot = InputState { force_dir: Some(3), force: true, ..InputState::default() };
    assert_eq!(press_override(&bot, Btn::Item), (Some(3), true));
}
