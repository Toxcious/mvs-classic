//! Jake's perk paths no trace match runs (`chars/jake/perks.rs`): SafetyNet's AddAirSuperiorityServer gives an ally
//! Buff_AirSuperiority_C once per cooldown, and the buff's looping RefreshAirMoves timer re-arms itself. Against the
//! the oracle's code read line by line (no oracle probe of this path).
//! And the forward-air aim punch held up through Jake's own hit pause (`fighter/tick.rs` `paused_pose`): the base clip
//! and the slot mix of the pose before the pause stand still together.

use mvs_sim::actors::ActorRef;
use mvs_sim::chars::jake::perks::{AirExt, SafetyNetExt, add_air_superiority_server};
use mvs_sim::combat::buffs::{BuffExt, buff, buff_of};
use mvs_sim::fighter::FighterId;
use mvs_sim::input::InputState;
use mvs_sim::name;
use mvs_sim_trace::harness::{self, Harness};

/// An early frame of jake-jake (the 2v2 with Jake's perks).
const AT: usize = 5;

fn tick(h: &mut Harness, n: usize) {
    let idle = vec![InputState::default(); h.w.players.len()];
    for _ in 0..n {
        h.step(&idle);
    }
}

fn air_at(h: &Harness, f: FighterId) -> Option<mvs_sim::Real> {
    let b = buff_of(&h.w, f, name!("Buff_AirSuperiority_C"))?;
    match &buff(&h.w, b)?.ext {
        BuffExt::AirSuperiority(AirExt { at }) => Some(*at),
        _ => None,
    }
}

#[test]
fn safety_net_gives_an_ally_air_superiority_once_per_cooldown() {
    let Some(mut h) = harness::at("jake-jake", AT) else { return };
    let n = h.w.players.len();
    let owner = (0..n).map(|i| h.fighter(i)).find(|f| buff_of(&h.w, *f, name!("Buff_Jake_SafetyNet_C")).is_some());
    let Some(owner) = owner else {
        eprintln!("note: no SafetyNet owner");
        return;
    };
    let team = h.w.fighter(owner).team.team;
    let ally = (0..n).map(|i| h.fighter(i)).find(|f| *f != owner && h.w.fighter(*f).team.team == team);
    let Some(ally) = ally else {
        eprintln!("note: no ally");
        return;
    };
    let b = buff_of(&h.w, owner, name!("Buff_Jake_SafetyNet_C")).expect("the perk");
    let _ = ActorRef::Fighter(owner);
    add_air_superiority_server(&mut h.w, owner, b, ally);
    let first = air_at(&h, ally).expect("the ally has the buff and its timer");
    let stamps = |h: &Harness| match &buff(&h.w, b).expect("buff").ext {
        BuffExt::JakeSafetyNet(SafetyNetExt { allies }) => allies.iter().map(|a| a.t).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let t0 = stamps(&h);
    assert_eq!(t0.len(), 1);
    // inside the cooldown (14 s): no second stamp, no second spawn
    tick(&mut h, 30);
    add_air_superiority_server(&mut h.w, owner, b, ally);
    assert_eq!(stamps(&h), t0);
    // the looping timer re-arms after it fires
    tick(&mut h, 200);
    let later = air_at(&h, ally).expect("the buff lives its 8 s");
    assert!(later > first);
}

/// Jake's pose fields of the tick: his anim and anim time, and his slot mix.
type PoseOf = (mvs_sim::names::Name, mvs_sim::Real, Vec<(mvs_sim::names::Name, mvs_sim::Real, mvs_sim::Real)>);

fn pose_of(h: &Harness, j: FighterId) -> PoseOf {
    let fi = h.w.fighter(j);
    let mix = mvs_sim::chars::jake::state::jake(&h.w, j).pawn.slot_mix.slot_mix.iter().map(|m| (m.anim, m.time, m.w));
    (fi.anim.anim, fi.anim.anim_time, mix.collect())
}

/// A fresh Jake against Shaggy (a bot) standing on him: a jump, Attack + Fwd, the stick held up; the punch aimed up
/// hits Shaggy and pauses Jake. Through the pause his anim, anim time and slot mix are the update's before it (the
/// heaviest aim part, not the montage's first track AimPunchBase), and the pause's end steps them on.
#[test]
fn the_aim_punch_held_up_keeps_its_pose_through_its_hit_pause() {
    let setup = mvs_sim::setup::MatchSetup {
        players: vec![
            mvs_sim::setup::MatchPlayer { character: Some("jake".into()), ..Default::default() },
            mvs_sim::setup::MatchPlayer { character: Some("shaggy".into()), bot: true, ..Default::default() },
        ],
        ..Default::default()
    };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    tick(&mut h, 40);
    let (j, s) = (h.fighter(0), h.fighter(1));
    let jx = h.w.fighter(j).body.x;
    let b = &mut h.w.fighter_mut(s).body;
    b.x = jx;
    b.prev_x = jx;
    let none = InputState::default();
    let mut before: Option<PoseOf> = None;
    let mut paused = 0;
    let mut after = None;
    for t in 0..60 {
        let mut i = InputState { y: 1.0, ..InputState::default() };
        if t == 0 {
            i.jump = true;
        }
        if t == 3 {
            i.attack = true;
            i.x = 1.0;
            i.y = 0.0;
        }
        h.step(&[i, none]);
        let hp = h.w.fighter(j).hit.hitpause;
        if before.is_none() && hp > 0.0 {
            // (the hit's own tick ran its update before the hit: its pose is the one held)
            before = Some(pose_of(&h, j));
        } else if let Some(b) = &before {
            let p = pose_of(&h, j);
            if &p != b {
                // the first update after the pause (the tick its count reaches 0 is still a paused one)
                assert!(hp == 0.0, "tick {}: the pose moved in the pause", h.w.flow.tick);
                after = Some(p);
                break;
            }
            paused += 1;
        }
    }
    let before = before.expect("the punch hit Shaggy and paused Jake");
    assert!(paused >= 6, "a pause of {paused} ticks");
    let n = |s: &str| h.w.lit(s);
    assert_eq!(
        h.w.names.str(h.w.fighter(j).montages.montage.as_ref().expect("the punch").montage.name),
        "Jake_Air_Aim_Punch_F_Montage"
    );
    // aimed up: the base is an up part, not AimPunchBase's Jake_Air_Aim_Punch_F
    assert_ne!(before.0, n("Jake_Air_Aim_Punch_F"));
    assert!(!before.2.is_empty());
    let after = after.expect("the pause ends");
    assert_eq!(after.0, before.0);
    assert!(after.1 > before.1);
}
