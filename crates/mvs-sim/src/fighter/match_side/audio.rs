//! A fighter's sound, voice lines and skin audio.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---- sound

/// `surfaceSocket`: the socket shape of a box index by an Ak_SurfaceEffect's TraceFrom.
/// Socket names are FNames (compared without case): Shaggy_Idle_Sit_Intro names L_Foot_End for L_Foot_end.
pub fn surface_socket(w: &World, b: &BoxSampler, sock: &str) -> Option<u32> {
    let by = |s: &str| -> Option<u32> { b.by_name.get(&w.names.get(s)?).copied() };
    let mut cap = sock.chars();
    let up = cap.next().map_or_else(String::new, |c| c.to_uppercase().chain(cap).collect());
    by(&format!("socket:{sock}"))
        .or_else(|| by(&format!("socket:{up}")))
        .or_else(|| b.by_lower.get(&format!("socket:{}", sock.to_lowercase())).copied())
}

/// `flushSurfaceTraces`: the pawn's Mesh's traces. A Disguise's second mesh traces its own
/// from its skeleton (`combat::disguise` flushCopyTraces, in that mesh's tick).
pub fn flush_surface_traces(w: &mut World, f: FighterId, prev_anim: Name, prev_time: Real) {
    let traces = std::mem::take(&mut w.fighter_mut(f).frame.surface_traces);
    for t in &traces {
        let sock = w.names.str(t.sock).to_owned();
        let at = {
            let sampler = &w.fixed.samplers[&w.fighter(f).ch];
            let i = surface_socket(w, sampler, &sock);
            let pose = if t.queued { anim::sampled_boxes(w, f) } else { anim::posed_boxes(w, f, prev_anim, prev_time) };
            let at = match (i, &pose) {
                (Some(i), Some(pose)) => {
                    let o = sampler.offsets[i as usize] as usize;
                    Ok((crate::real(pose[o]), crate::real(pose[o + 1])))
                }
                (i, _) => Err(i.is_none()),
            };
            if let Some(pose) = pose {
                anim::put_pose(w, pose);
            }
            at
        };
        match at {
            Ok((px, py)) => {
                let facing = w.fighter(f).body.facing_dir;
                let oy = fighter::mesh_wy(w, f) + py;
                let x = fighter::mesh_wx(w, f) + px * facing;
                surface_sfx(w, f, t.ev, oy, false, None, Some(x));
            }
            Err(no_socket) => {
                // No pose: the clip is not in the box data (a clip of another skeleton: C016_GroundAimSlam_Montage's).
                common::warn_text(
                    w,
                    &if no_socket {
                        format!("surface trace socket not sampled: {sock}")
                    } else {
                        format!("surface trace: no pose to read {sock} from")
                    },
                );
                // The port's fallback: the capsule's bottom as it is now.
                let oy = w.fighter(f).body.y - fighter::cap_half(w, f);
                surface_sfx(w, f, t.ev, oy, false, None, None);
            }
        }
    }
    // Hand the list back for reuse (it is emptied in place).
    let mut traces = traces;
    traces.clear();
    let l = &mut w.fighter_mut(f).frame.surface_traces;
    if l.is_empty() {
        *l = traces;
    }
}

/// `matchStartVO`: PlayMatchStartVO's call: pfgPlayVO(matchstart, "", AlwaysPlayVO true);
/// Success ends the game mode's loop.
pub fn match_start_vo(w: &mut World, f: FighterId) -> bool {
    let alias = crate::name!("matchstart");
    play_vo(w, f, alias, &[], true)
}

/// `moveFx`: the BaseFighter functions behind these spawn the dust and post the sounds:
/// SFX_Jump (SFX_Jump by PF_Surface_Effect_Trace, VO_Jump on the root AkComponent), SFX_Jump_Double (SFX_Jump_Double,
/// VO_Jump), VFX_SFX_Land (SFX_Land by surface trace, VO_Land), SFX_FastFall (sfx_shared_combat_fastfall once the
/// emitter is valid), SFX_Wall_Enter (SFX Wall Slide, kept as WallSlideID, and SFX_Wall_Attach) and SFX_Wall_Exit
/// (stops WallSlideID over 100 ms, SFX_Wall_Exit), SFX_Wall_Disable (stops WallSlideID over 100 ms). Jump, land and wall jump trace a line from the actor location -
/// Trace Offset 01; the wall sounds a sphere from the actor location (`surface_sfx`).
pub fn move_fx(w: &mut World, f: FighterId, kind: MoveFxKind) {
    let (fighter, x, y) = {
        let fm = w.fighter(f);
        (fm.id, fm.body.x, fm.body.y)
    };
    push(w, f, Event::MoveFx { fighter, kind, x, y });
    let key = own_key(w, f, TAG_WALL_SLIDE);
    let sfx_of = |w: &World, s: &str| common::lit(w, s);
    let opt = |w: &World, s: &Option<String>| s.as_deref().map(|s| common::lit(w, s));
    let d = &common::data_of(w, f).def.sfx;
    match kind {
        MoveFxKind::Jump => {
            let (ev, vo) = (sfx_of(w, &d.jump), opt(w, &d.vo_jump));
            surface_sfx(w, f, ev, y - C::TRACE_OFFSET_01, false, None, None);
            sfx(w, f, vo);
        }
        MoveFxKind::DoubleJump => {
            let (ev, vo) = (sfx_of(w, &d.jump_double), opt(w, &d.vo_jump));
            sfx(w, f, Some(ev));
            sfx(w, f, vo);
        }
        MoveFxKind::Land => {
            let (ev, vo) = (sfx_of(w, &d.land), opt(w, &d.vo_land));
            surface_sfx(w, f, ev, y - C::TRACE_OFFSET_01, false, None, None);
            sfx(w, f, vo);
        }
        MoveFxKind::FastFall => {
            let ev = crate::name!("sfx_shared_combat_fastfall");
            sfx(w, f, Some(ev));
        }
        MoveFxKind::WallOn => {
            let (slide, attach) = (crate::name!("sfx_shared_foley_medium_gen_wall_slide"), sfx_of(w, &d.wall_attach));
            surface_sfx(w, f, slide, y, true, Some(key), None);
            surface_sfx(w, f, attach, y, true, None, None);
        }
        MoveFxKind::WallOff => {
            let exit = sfx_of(w, &d.wall_exit);
            sound_stop(w, f, key, C::WALL_SLIDE_STOP_FADE);
            surface_sfx(w, f, exit, y, true, None, None);
        }
        MoveFxKind::WallDisable => sound_stop(w, f, key, C::WALL_SLIDE_STOP_FADE),
    }
}

/// `windRush`: BaseFighter ReceiveTick (not dead): falling (Velocity.Z < 0) sets
/// cha_wind_rush from the per-frame drop and, once, posts SFX_FallWind (PF_Post_Event, kept as WindRushID);
/// otherwise, if it was on, cha_wind_rush 0 and WindRushID stops over 10 ms. GetVelocity is the last CMC result; DT
/// is dilated in hitpause (0.005). SFX_Death stops WindRushID but leaves SetWindAudioTo1 set.
pub fn wind_rush(w: &mut World, f: FighterId) {
    let fm = w.fighter(f);
    let (vy, paused, on) = (fm.body.vy, fm.hit.hitpause > 0.0, fm.hit.wind_on);
    let key = own_key(w, f, TAG_WIND);
    if vy < 0.0 {
        let dt = C::DT * if paused { 0.005 } else { 1.0 };
        let v = math::min(1.0, math::max(0.0, 1.0 - (vy * dt) / C::WIND_RUSH_RANGE));
        rtpc(w, f, crate::name!("cha_wind_rush"), v);
        if !on {
            w.fighter_mut(f).hit.wind_on = true;
            let fighter = fid(w, f);
            let ev = crate::name!("sfx_shared_gen_fallwind");
            push(w, f, Event::SoundStart { fighter, ev, key });
        }
    } else if on {
        w.fighter_mut(f).hit.wind_on = false;
        rtpc(w, f, crate::name!("cha_wind_rush"), 0.0);
        sound_stop(w, f, key, C::WIND_STOP_FADE);
    }
}

/// `stopWindForDeath`.
pub fn stop_wind_for_death(w: &mut World, f: FighterId) {
    let key = own_key(w, f, TAG_WIND);
    sound_stop(w, f, key, C::WIND_STOP_FADE);
}

/// `postVO`: Lib_Audio PF_Post_VO_Event: RandomFloat <= Probability (@28), then BPI_PlayVo
/// with, for a context fighter, the context's BPI_GetVoContextTags (@238; BaseFighter's returns
/// Comp_Actor_VO.GetVOTagForEnemies, the context's own CharacterVO_TagForEnemies) as the extra tags, and none without
/// one (@441). The tags and rows are the applied skin's (InitVOData @863 / @1005 / @1301).
pub fn post_vo(w: &mut World, f: FighterId, alias: Name, context: Option<FighterId>, probability: Real) {
    if w.fighter_mut(f).rng.next() <= probability {
        match context {
            Some(c) => {
                let data = Arc::clone(&w.data);
                let tag = vo_tag_in(&data, w, c, false);
                play_vo(w, f, alias, &[tag], false);
            }
            None => {
                play_vo(w, f, alias, &[], false);
            }
        }
    }
}

/// `allyOpponentTags`: Comp_Actor_VO.SetAllyOpponentTags: every other FighterCharacter
/// (GetAllActorsOfClass, the world's fighters) with a Comp_Actor_VO adds, on the speaker's team
/// (Comp_Actor_Destructible.TeamIndex), its CharacterVO_TagForAllies and AnyFriend (@905-1087), else its
/// CharacterVO_TagForEnemies and AnyEnemy (@1262-1443); an empty tag adds neither (the pop_flow at @958 / @1315
/// comes before both adds). AnyFriend / AnyEnemy go in once (Array_AddUnique).
/// A fighter between its ring-out and its respawn is a peer: the build reuses the pawn (RespawnCharacter:
/// BPI_ResetFighter @432, isDead false @1214, the same pawn returned @1583; @2973 is another class's branch).
pub(super) fn ally_opponent_tags<'a>(data: &'a GameData, w: &World, f: FighterId, tags: &mut Vec<&'a str>) {
    let team = w.fighter(f).team.team;
    for &o in common::peers(w) {
        if o == f {
            continue;
        }
        let ally = w.fighter(o).team.team == team;
        let tag = vo_tag_in(data, w, o, ally);
        if tag.is_empty() {
            continue;
        }
        tags.push(tag);
        let any = if ally { "AnyFriend" } else { "AnyEnemy" };
        if !tags.contains(&any) {
            tags.push(any);
        }
    }
}

/// `playVO`: Comp_Actor_VO.pfgPlayVO: nothing while this fighter speaks
/// (IsCurrentlySpeaking) or, without AlwaysPlayVO (only the respawn line passes it), while any VO speaker is counted
/// (VoiceOverEnabled is on). A bot-controlled pawn goes straight to the row search (`select_vo`), past all three
/// checks, so its lines can overlap. The rows' tags are looked up in VO_TagContainer (@4488) and the extra tags
/// (ParseIntoArray on '|', empty parts culled, @415; @4768). With both empty (@669) SetAllyOpponentTags fills the
/// extra tags (SetMapTags adds none: no MapNameToVOTags entry is used by these rows).
/// The tag compare ignores the case of ASCII letters: the LeBronFriend rows match LeBron's LebronFriend.
/// VOLocal posts the line (the bot's through VOMulticast, the same offline) with an end-of-event callback; an event
/// without "eff" becomes CurrentAkEventID, is added to PreviousAkEventIDs, adds a speaker (PandaGameState
/// BPI_AddVOSpeaker: +1) and sets IsCurrentlySpeaking. No DTVO_Shaggy row has an "eff" event, so every callback here
/// belongs to a tracked line.
/// VO_TagContainer ([`set_attack_vo_tags`], [`set_help_vo_tags`]): a row's tag passes when it is in the container
/// (@4488) or in the extra tags (@4768), so the two lists are searched as one; SetAllyOpponentTags runs only with both
/// empty (@669). The container is the build's.
pub fn play_vo(w: &mut World, f: FighterId, alias: Name, extra: &[&str], always: bool) -> bool {
    // The data and the names are shared, not state: held apart from the World so the fighter's random stream can be
    // drawn while the rows are read.
    let data = Arc::clone(&w.data);
    let names = Arc::clone(&w.names);
    let Some(rows) = vo_rows_in(&data, w, f) else { return false };
    let fm = w.fighter(f);
    if !fm.team.bot_controlled && (fm.vo.vo_speaking || (!always && w.flow.vo_shared.speakers != 0)) {
        return false;
    }
    let container = fm.vo.vo_tags.clone();
    let mut tags: Vec<&str> = extra.iter().flat_map(|t| t.split('|')).filter(|t| !t.is_empty()).collect();
    if tags.is_empty() && container.is_empty() {
        ally_opponent_tags(&data, w, f, &mut tags);
    }
    tags.extend(container.iter().map(String::as_str));
    let recent = fm.vo.vo_recent;
    let rng = &mut w.fighter_mut(f).rng;
    let pick = select_vo(rows, names.str(alias), &tags, recent, |n| rng.int(n));
    let Ok(pick) = usize::try_from(pick) else { return false };
    if rows[pick].3.as_deref().is_none_or(str::is_empty) {
        return false;
    }
    w.fighter_mut(f).vo.vo_recent = crate::real(i32::try_from(pick).expect("a row index"));
    vo_local_post(w, f, &rows[pick])
}

/// Comp_Actor_VO.VOLocal(VOIndex) called by a graph (ubergraph @717): VO_DataStructArray[VOIndex] (the VO table's rows
/// in their row order) posted on the owner as `play_vo`'s pick is, with no speaking or speaker test, no row search and
/// no SetMostRecentLine. The mature language setting is off (the port has none): a row whose Alias holds "mature"
/// posts nothing (@1664). An index past the rows reads an empty row: nothing.
/// Not ported: ShowVOSubtitle (@898).
pub fn vo_local(w: &mut World, f: FighterId, index: usize) -> bool {
    let data = Arc::clone(&w.data);
    let Some(row) = vo_rows_in(&data, w, f).and_then(|r| r.get(index)) else { return false };
    if row.0.to_ascii_lowercase().contains("mature") {
        return false;
    }
    vo_local_post(w, f, row)
}

/// VOLocal's post (@839-1652): the row's event on the owner's AkComponent; an event without "eff" becomes the tracked
/// line (CurrentAkEventID, PreviousAkEventIDs, BPI_AddVOSpeaker, IsCurrentlySpeaking).
pub(super) fn vo_local_post(w: &mut World, f: FighterId, row: &VoRow) -> bool {
    let names = Arc::clone(&w.names);
    let (_, _, _, ev, dur) = row;
    let Some(ev) = ev.as_deref().filter(|e| !e.is_empty()) else { return false };
    let tracked = if ev.contains("eff") { None } else { *dur };
    // Unverified: a VO row's event is taken to be interned at the bind (the data's strings); one that is not posts
    // the empty name.
    let ev = names.get(ev).unwrap_or(Name::NONE);
    let fighter = fid(w, f);
    let time = w.fighter(f).clock.time;
    match tracked {
        Some(dur) => {
            let vo = &mut w.fighter_mut(f).vo;
            let n = vo.vo_seq;
            vo.vo_seq += 1;
            let key = SoundKey { tag: TAG_VO, n };
            push(w, f, Event::SoundStart { fighter, ev, key });
            let vo = &mut w.fighter_mut(f).vo;
            vo.vo_current = Some(n);
            vo.vo_lines.push(VoLine { key: n, until: time + crate::math::narrow(dur) });
            w.flow.vo_shared.speakers += 1;
            w.fighter_mut(f).vo.vo_speaking = true;
        }
        None => sound(w, f, ev, None),
    }
    true
}

/// Comp_Actor_VO.SetAttackVOTags, bound at its BeginPlay (@374-468) to the owner's Comp_HitBoxHandler HitEnemyPlayer
/// (pfgDoDamage @22770): RemoveAllVOTagsWithSubstring(attack) @2819, then, with the owner IsLocallyControlled
/// (@2497) and a Comp_Actor_VO on the hit player, AddVOTag(its CharacterVO_TagForEnemies) @2694 and
/// RetriggerableDelay(1.0) @2739, whose link @15 removes every tag holding "enemy".
/// IsLocallyControlled is taken as true for every fighter: offline every pawn is (AController /
/// APlayerController IsLocalController), and the sim must be the same on every peer (the pick draws the fighter's
/// random stream).
// Deviation: online the build adds the tag only on the attacker's own machine (and the server for a bot); here on
// every peer.
// Unverified: Comp_Actor_VO's listener is taken to run ahead of the buffs' and the pawn's own (its BeginPlay binds
// before them).
pub fn set_attack_vo_tags(w: &mut World, f: FighterId, hit: FighterId) {
    remove_vo_tags_with(w, f, "attack");
    let data = Arc::clone(&w.data);
    let tag = vo_tag_in(&data, w, hit, false).to_owned();
    add_vo_tag(w, f, tag);
    w.fighter_mut(f).vo.vo_enemy_delay = 1.0;
}

/// Comp_Actor_VO.SetHelpVOTags, bound (@580-603) to the owner's Comp_HitBoxHandler HitAlly (NotifyAllyOfHit @886):
/// RemoveAllVOTagsWithSubstring(help) @2794, then, with the owner IsLocallyControlled (@2105, taken as true: see
/// [`set_attack_vo_tags`]) and a Comp_Actor_VO on the ally, AddVOTag(its CharacterVO_TagForAllies) @2302 and
/// RetriggerableDelay(1.0) @2347, whose link @186 removes every tag holding "friend".
pub fn set_help_vo_tags(w: &mut World, f: FighterId, ally: FighterId) {
    remove_vo_tags_with(w, f, "help");
    let data = Arc::clone(&w.data);
    let tag = vo_tag_in(&data, w, ally, true).to_owned();
    add_vo_tag(w, f, tag);
    w.fighter_mut(f).vo.vo_friend_delay = 1.0;
}

/// Comp_Actor_VO's two RetriggerableDelays (FDelayAction: TimeRemaining -= the world's delta, done at <= 0, a
/// retrigger sets it back), in the world's leftover latent pass. A delay set by a hit counts the hit's frame.
// Unverified: Comp_Actor_VO is taken not to tick (its graph has no ReceiveTick; its CDO's PrimaryComponentTick is
// not dumped), so its latent actions run in UWorld::Tick's leftover pass, after the frame's hits.
pub fn vo_tags_latent(w: &mut World, f: FighterId) {
    let vo = &mut w.fighter_mut(f).vo;
    let enemy = latent_step(&mut vo.vo_enemy_delay);
    let friend = latent_step(&mut vo.vo_friend_delay);
    // Unverified: with both done in one pass, the attack delay's link is taken first (its action was made first
    // only when its first hit came first; the two links touch different tags, so the order changes nothing).
    if enemy {
        remove_vo_tags_with(w, f, "enemy");
    }
    if friend {
        remove_vo_tags_with(w, f, "friend");
    }
}

/// One FDelayAction update of a pending delay (> 0): true when it is done.
pub(super) fn latent_step(t: &mut Real) -> bool {
    if *t <= 0.0 {
        return false;
    }
    *t -= C::DELTA_SECONDS;
    *t <= 0.0
}

/// AddVOTag: Array_AddUnique(VO_TagContainer, tag) (FString ==: the case of ASCII letters ignored). An empty tag goes
/// in too, and no removal takes it out again (FindSubstring in an empty string fails).
pub(super) fn add_vo_tag(w: &mut World, f: FighterId, tag: String) {
    let tags = &mut w.fighter_mut(f).vo.vo_tags;
    if !tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
        tags.push(tag);
    }
}

/// RemoveAllVOTagsWithSubstring: every tag holding `sub` (FindSubstring, bUseCase false) is removed.
pub(super) fn remove_vo_tags_with(w: &mut World, f: FighterId, sub: &str) {
    w.fighter_mut(f).vo.vo_tags.retain(|t| !t.to_ascii_lowercase().contains(sub));
}

/// `interruptVO`: Comp_Actor_VO InterruptVO: stops CurrentAkEventID (the last line posted;
/// nothing at -1) over the transition time; the line's end-of-event callback (VODonePlaying) then comes at the end
/// of the fade (captured: the gate frees in the ring-out frame).
pub fn interrupt_vo(w: &mut World, f: FighterId, fade: Real) {
    let fm = w.fighter(f);
    let Some(cur) = fm.vo.vo_current else { return };
    let Some(i) = fm.vo.vo_lines.iter().position(|l| l.key == cur) else { return };
    let time = fm.clock.time;
    let key = SoundKey { tag: TAG_VO, n: cur };
    sound_stop(w, f, key, fade);
    let l = &mut w.fighter_mut(f).vo.vo_lines[i];
    l.until = math::min(l.until, time + fade);
}

/// `tickVO`: VODonePlaying, once per ended line: Array_Remove(PreviousAkEventIDs, 0) (the
/// oldest entry, whichever line ended), and only when the array is then empty: CurrentAkEventID = -1,
/// BPI_RemoveVOSpeaker (one Max(ActiveVOSpeakers - 1, 0), however many lines added a speaker) and
/// IsCurrentlySpeaking = false. A bot whose lines overlapped so leaves the count raised, which keeps the player's
/// lines (all but respawn) silent.
pub fn tick_vo(w: &mut World, f: FighterId) {
    let mut i = w.fighter(f).vo.vo_lines.len();
    while i > 0 {
        i -= 1;
        let fm = w.fighter_mut(f);
        if fm.clock.time < fm.vo.vo_lines[i].until {
            continue;
        }
        // Only the array's length is read, so which entry goes makes no difference.
        fm.vo.vo_lines.remove(i);
        if fm.vo.vo_lines.is_empty() {
            fm.vo.vo_current = None;
            fm.vo.vo_speaking = false;
            let s = &mut w.flow.vo_shared.speakers;
            *s = (*s - 1).max(0);
        }
    }
}

/// `surfaceBlocked`: Lib_Audio PF_Surface_Effect_Trace (trace channel 3 =
/// ProjectileGroundTrace, which the Lab's Floor profile box blocks; nothing else in the Lab does) and
/// PF_Surface_Effect. Line: from the origin 200 cm down. Sphere: radius 150 from the origin to 5 cm above it, an
/// initial overlap counting. A hit returns the box's physical material, the engine DefaultPhysicalMaterial (no
/// override; SurfaceType 0 -> DefaultPhysmatInGame 6); a miss leaves the PhysMat invalid -> PM_Rock (SurfaceType1).
/// PF_Set_Physmat sets the physmat switch on the fighter's root AkComponent (6 flesh, 1 rock), then
/// cha_foley_land_intensity = BPI_GetVelocityClamped, then PF_Post_Event_Surface (cha_locally_controlled 1: every
/// pawn is local offline, also its default) posts it.
/// Flesh on the floor is the build's answer, not a hit on a body. Both traces are simple (bTraceComplex false) with
/// an empty ignore list; a fighter's capsule (PhysMaterialOverride PM_Flesh) and hurtboxes leave the channel at its
/// default, Ignore, so only world boxes answer. No floor, platform or floor material of the Lab or Sky Arena names a
/// physical material, and switch value 6 and the default surface 0 both play physmat-flesh. The other blockers of the
/// channel count too: the stage's pass-through platforms (profile Platform) and a ship's pieces (the run under the
/// trace; the 12 / 24 gaps between pieces are not modelled).
#[allow(clippy::too_many_arguments, reason = "the call's parameters")]
pub fn surface_blocked(
    x: Real,
    oy: Real,
    sphere: bool,
    left: Real,
    right: Real,
    top: Real,
    bottom: Real,
    len: Real,
) -> bool {
    if !sphere {
        return x >= left && x <= right && oy - len <= top && oy >= bottom;
    }
    let dx = math::max(math::max(left - x, 0.0), x - right);
    let dy = math::max(math::max(bottom - (oy + 5.0), 0.0), oy - top);
    dx * dx + dy * dy <= C::SURFACE_SPHERE_RADIUS * C::SURFACE_SPHERE_RADIUS
}

/// `groundTrace`: a trace of type 3 (ProjectileGroundTrace) against the world boxes that
/// block it: the line from (x, oy) `len` down, or the surface sounds' sphere.
pub fn ground_trace(w: &mut World, f: FighterId, x: Real, oy: Real, sphere: bool, len: Real) -> bool {
    let g = w.stage.ground;
    if surface_blocked(
        x,
        oy,
        sphere,
        crate::math::narrow(g.left),
        crate::math::narrow(g.right),
        crate::math::narrow(g.top),
        crate::math::narrow(g.bottom),
        len,
    ) {
        return true;
    }
    for &i in &w.fighter(f).platforms.stage_platforms {
        let p = &w.stage.stage_platforms[i as usize];
        if surface_blocked(x, oy, sphere, p.left, p.right, p.top, p.bottom, len) {
            return true;
        }
    }
    let mut i = 0;
    while let Some(&p) = w.fighter(f).platforms.platforms.get(i) {
        i += 1;
        let near = sphere.then_some(C::SURFACE_SPHERE_RADIUS);
        let Some(s) = body::trace_span(w, p, x, near) else { continue };
        if surface_blocked(x, oy, sphere, s.left, s.right, s.top, s.bottom, len) {
            return true;
        }
    }
    false
}

/// `surfaceSfx`: the physmat switch, the land intensity and the post (a kept sound with
/// `key`). `x`: the trace's origin, the fighter's place by default.
pub fn surface_sfx(
    w: &mut World,
    f: FighterId,
    ev: Name,
    oy: Real,
    sphere: bool,
    key: Option<SoundKey>,
    x: Option<Real>,
) {
    let x = x.unwrap_or(w.fighter(f).body.x);
    let hit = ground_trace(w, f, x, oy, sphere, C::SURFACE_LINE_LENGTH);
    let fighter = fid(w, f);
    let (group, value) = (crate::name!("physmat"), if hit { crate::name!("flesh") } else { crate::name!("rock") });
    push(w, f, Event::Switch { fighter, group, value });
    let v = w.fighter(f).body.vel_clamped;
    rtpc(w, f, crate::name!("cha_foley_land_intensity"), v);
    match key {
        Some(key) => push(w, f, Event::SoundStart { fighter, ev, key }),
        None => sfx(w, f, Some(ev)),
    }
}

/// `sfx`: an AkEvent the class defaults leave None (Pawn_Reindog's audio container has no
/// VO_Jump / VO_Land / VO_Evade / VO_Death, nor its parent's) posts nothing.
pub fn sfx(w: &mut World, f: FighterId, ev: Option<Name>) {
    let Some(ev) = ev.filter(|e| !e.is_none()) else { return };
    sound(w, f, ev, None);
}

// ---- vo

/// `selectVO`: Comp_Actor_VO.pfgPlayVO's line search (@312..3266). Rows whose Alias equals the
/// alias (case-insensitive; the _mature variants need the mature language setting, off) qualify when untagged, or
/// when every '|' tag is in the tag set (Array_Find on FString: FStrProperty Identical 1415a7a60 ignores the case of
/// ASCII letters); only the highest Priority is kept. Array_Random picks a line, re-rolled up to twice more while it
/// equals MostRecentVOLineIndex. The row's index, -1 when no row qualifies.
pub fn select_vo(
    rows: &[VoRow],
    alias: &str,
    tags: &[&str],
    recent: Real,
    mut rand_int: impl FnMut(Real) -> Real,
) -> i32 {
    let mut best = 0.0;
    let mut valid: Vec<usize> = Vec::new();
    for (i, (al, tg, pr, _, _)) in rows.iter().enumerate() {
        if !lower_eq(al, alias) {
            continue;
        }
        if !tg.is_empty()
            && !tg.split('|').filter(|t| !t.is_empty()).all(|t| tags.iter().any(|s| s.eq_ignore_ascii_case(t)))
        {
            continue;
        }
        if *pr > best {
            best = *pr;
            valid.clear();
        }
        if *pr == best && !valid.contains(&i) {
            valid.push(i);
        }
    }
    if valid.is_empty() {
        return -1;
    }
    let len = valid.len() as Real;
    let at = |r: Real| valid[index(r).expect("a pick within the rows")];
    let mut pick = at(rand_int(len));
    let mut k = 1;
    while k < 3 && pick as Real == recent {
        pick = at(rand_int(len));
        k += 1;
    }
    i32::try_from(pick).expect("a row index")
}

// ---- skin audio

/// `skinAudio`: a character's skin audio (bound from the build at the import:
/// `CharData::skin_audio`); `None` for a key with no table (a data-only key).
// The tables are not entered per key as a character loads; they are the
// bound data's, so there is nothing to enter.
pub fn skin_audio(w: &World, key: Name) -> Option<&SkinAudio> {
    w.data.chars.get(w.names.str(key)).and_then(|c| c.skin_audio.as_ref())
}

/// `appliedSkinAudio`: the applied skin's entry of a character: the picked skin
/// (MatchPlayer.skin), else the port's default (`FighterData.skin.name`). `None` for a key with no table or a skin
/// the table lacks (warned: no default for an unknown name; the default skin's audio is used then). An asset name is
/// an FName, compared without case: LeBron's skin data names its default c016, the asset is C016.
pub fn applied_skin_audio<'a>(
    w: Option<&World>,
    key: &'a CharData,
    data: &CharData,
    skin: Option<&str>,
) -> Option<&'a mvs_data::tables::SkinAudioSkin> {
    let t = key.skin_audio.as_ref()?;
    let name = skin.filter(|s| !s.is_empty()).unwrap_or(&data.fighter.skin.name);
    let s = t.skins.get(name).or_else(|| t.skins.iter().find(|(k, _)| lower_eq(k, name)).map(|(_, v)| v));
    if s.is_none() {
        let msg = format!("skin audio: {} has no skin {name}", key.key);
        match w {
            Some(w) => common::warn_text(w, &msg),
            // Outside a match (a preview actor): no World to keep the warned set.
            None => eprintln!("{msg}"),
        }
    }
    s
}

/// `replaceIgnoreCase`: FString::Replace with SearchCase 1: every occurrence of `from` in
/// `src`, left to right without overlap, letters compared without case, `to` written as given; an empty `from` (or
/// `src`) gives `src`.
pub fn replace_ignore_case(src: &str, from: &str, to: &str) -> String {
    if from.is_empty() || src.is_empty() {
        return src.to_owned();
    }
    let s = src.to_lowercase();
    let fl = from.to_lowercase();
    // A lower-case copy keeps the byte offsets of an ASCII source, which every asset and event name is.
    if s.len() != src.len() {
        return src.to_owned();
    }
    let mut out = String::new();
    let mut at = 0;
    while let Some(i) = s[at..].find(&fl).map(|i| i + at) {
        out.push_str(&src[at..i]);
        out.push_str(to);
        at = i + fl.len();
    }
    if at == 0 {
        return src.to_owned();
    }
    out.push_str(&src[at..]);
    out
}

/// `swapSkinEvent`: PF_Skin_Manager for a fighter's post
/// (BPI_GetDefaultAndAppliedAudioSkin, BaseFighter @13151: the default skin's AudioName and the applied skin's;
/// Conv_ObjectToString gives the event's name), then the post by that name, which Wwise answers with 0 when the
/// name's event is not loaded, and the caller then posts the event itself (PF_Post_Event @577-625,
/// Post_VO_On_AkComponent @351-399): `loaded(name)` says whether the renamed event would post; the original name
/// otherwise. A name the swap leaves as it is, or changes only in case (Tom and Jerry's TomandJerry / TomAndJerry:
/// Wwise lower-cases the name for its id), is the original.
pub fn swap_skin_event(ev: &str, default_name: &str, applied: &str, loaded: impl Fn(&str) -> bool) -> String {
    let r = replace_ignore_case(ev, default_name, applied);
    if r == ev {
        return r;
    }
    let low = r.to_lowercase();
    if low != ev.to_lowercase() && loaded(&low) { r } else { ev.to_owned() }
}

/// The VO data of a fighter (InitVOData): the applied skin's table and tags.
#[derive(Clone, Copy, Debug)]
pub struct SkinVo<'a> {
    pub rows: Option<&'a [VoRow]>,
    pub ally: &'a str,
    pub enemy: &'a str,
}

/// `voOfSkin`: a character's VO data in a skin (`applied_skin_audio`'s pick); `None`: no
/// table, or a skin the table lacks.
pub(super) fn vo_of_skin<'a>(
    w: Option<&World>,
    key: &'a CharData,
    data: &'a CharData,
    skin: Option<&str>,
) -> Option<SkinVo<'a>> {
    let s = applied_skin_audio(w, key, data, skin)?;
    let t = key.skin_audio.as_ref()?;
    let rows = t.vo.get(&s.vo).map(Vec::as_slice).or(data.fighter.vo.as_deref());
    Some(SkinVo { rows, ally: &s.ally, enemy: &s.enemy })
}

/// `skinVO`: the VO data of fighter `f` from its player's skin; a minion (no player of the
/// set-up) and a fighter of a key with no skin audio keep the character's.
pub(super) fn skin_vo_in<'a>(data: &'a GameData, w: &World, f: FighterId) -> Option<SkinVo<'a>> {
    let id = usize::try_from(w.fighter(f).id).ok()?;
    if id >= w.players.len() {
        return None;
    }
    let own = data.chars.get(w.names.str(w.fighter(f).ch))?;
    let Some(cast) = crate::world::reset::loadout(w, f) else {
        return vo_of_skin(Some(w), own, own, None);
    };
    let p = w.setup.players.get(cast)?;
    let key = data.chars.get(p.character.as_deref().unwrap_or(crate::world::DEFAULT_CHARACTER))?;
    vo_of_skin(Some(w), key, own, p.skin.as_deref())
}

/// `skinVoData`: the VO data of a character in a skin outside a match (a preview actor's
/// InitVOData from the applied skin, Comp_Pawn_SkinManager @3199: the pre-match voices, the podium, the results
/// screen's victory line): the skin's table and tags, else the character's. `skin`: its SkinData name, `None` or
/// empty the port's default.
pub fn skin_vo_data<'a>(key: &'a CharData, data: &'a CharData, skin: Option<&str>) -> SkinVo<'a> {
    let v = vo_of_skin(None, key, data, skin);
    SkinVo {
        rows: Some(v.and_then(|v| v.rows).or(data.fighter.vo.as_deref()).unwrap_or(&[])),
        ally: v.map_or(&data.fighter.vo_tags.ally, |v| v.ally),
        enemy: v.map_or(&data.fighter.vo_tags.enemy, |v| v.enemy),
    }
}

/// `voRows`.
pub(super) fn vo_rows_in<'a>(data: &'a GameData, w: &World, f: FighterId) -> Option<&'a [VoRow]> {
    match skin_vo_in(data, w, f) {
        Some(v) => v.rows,
        None => data.chars.get(w.names.str(w.fighter(f).ch))?.fighter.vo.as_deref(),
    }
}

/// `voRows`: the rows of fighter `f`'s VO table.
pub fn vo_rows(w: &World, f: FighterId) -> Option<&[VoRow]> {
    vo_rows_in(&w.data, w, f)
}

/// `voTagAlly`.
pub fn vo_tag_ally(w: &World, f: FighterId) -> &str {
    vo_tag_in(&w.data, w, f, true)
}

/// `voTagEnemy`.
pub fn vo_tag_enemy(w: &World, f: FighterId) -> &str {
    vo_tag_in(&w.data, w, f, false)
}

/// `voTagAlly` (`ally`) or `voTagEnemy` over the shared data, so the tag outlives a borrow of the World.
pub(super) fn vo_tag_in<'a>(data: &'a GameData, w: &World, f: FighterId, ally: bool) -> &'a str {
    if let Some(v) = skin_vo_in(data, w, f) {
        return if ally { v.ally } else { v.enemy };
    }
    let d = &data.chars.get(w.names.str(w.fighter(f).ch)).expect("the fighter's character data").def;
    if ally { &d.vo_tag_ally } else { &d.vo_tag_enemy }
}
