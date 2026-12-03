//! Arya's copies of Finn's neutrals (`combat::disguise`), on paths no trace match takes: the copy of
//! Finn_Base_Attack_Montage posed by Finn_AnimBP's slot graph on her own movement (GroundMovingSlot while she runs,
//! GroundStillSlot while she stands), and the copy of Finn_F_Attack_Kick_Montage spawning its FinnKickListener on her,
//! whose bind of her hits launches her while the cooldown of slot 0 (Finn's row) is ready. On a fresh World; without a
//! store it checks nothing.

use mvs_sim::combat::disguise::{copy_poses, disguise_as};
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::montages::instance_data;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::World;
use mvs_sim_trace::harness::{self, Harness};

fn fresh() -> Option<Harness> {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("arya", 0), player("finn", 1)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    Some(h)
}

/// Arya disguised as Finn, the copied neutral (`ground`: the ground one, else the air one) played at the next step.
fn disguised(h: &mut Harness, ground: bool) -> (FighterId, FighterId) {
    let (a, f) = (h.fighter(0), h.fighter(1));
    disguise_as(&mut h.w, a, f, false);
    let d = h.w.fighter_mut(a).shapes.disguise.as_mut().expect("the disguise");
    d.wait = Some((true, ground));
    (a, f)
}

/// The anim of the copy's montage track in `slot` at its position now.
fn track(w: &World, a: FighterId, slot: &str) -> String {
    let st = &w.fighter(a).shapes.disguise.as_ref().and_then(|d| d.copy.as_ref()).expect("a copy").m;
    let m = instance_data(&w.data, w, a, st.montage.uid).expect("the copy's montage");
    let (si, gi, _) = st.pose_in(m, slot).unwrap_or_else(|| panic!("{} has no {slot} track", m.name));
    m.slots[si].segments[gi].anim.clone()
}

/// The copy's heaviest pose's anim (the drawn and boxed one).
fn head(w: &World, a: FighterId) -> String {
    let mut v = Vec::new();
    assert!(copy_poses(w, a, &mut v), "the copy runs Finn_AnimBP's slot graph");
    w.names.str(v[0].anim).to_owned()
}

#[test]
fn the_copy_of_finns_ground_neutral_follows_her_run() {
    let run = InputState { x: 1.0, ..NO_INPUT };
    for moving in [false, true] {
        let Some(mut h) = fresh() else { return };
        let i = if moving { run } else { NO_INPUT };
        // (Moving: Velocity.Y != 0, BlendListByBool_1's 0.1 s blend over before the copy starts)
        for _ in 0..10 {
            h.step(&[i, NO_INPUT]);
        }
        let (a, _) = disguised(&mut h, true);
        let mut checked = 0;
        for _ in 0..20 {
            h.step(&[i, NO_INPUT]);
            if h.w.fighter(a).shapes.disguise.as_ref().and_then(|d| d.copy.as_ref()).is_none() {
                continue;
            }
            // (standing: until the copy's own MoveCommand moves her)
            if !moving && h.w.fighter(a).body.vx != 0.0 {
                break;
            }
            assert!(!moving || h.w.fighter(a).body.vx != 0.0, "she runs");
            let (still, mov) = (track(&h.w, a, "GroundStillSlot"), track(&h.w, a, "GroundMovingSlot"));
            if still == mov {
                continue;
            }
            let want = if moving { mov } else { still };
            assert_eq!(head(&h.w, a), want, "frame {}", h.frame_index());
            let prev = h.w.fighter(a).shapes.disguise.as_ref().and_then(|d| d.copy.as_ref()?.prev).expect("a pose");
            assert_eq!(h.w.names.str(prev.0), want);
            checked += 1;
        }
        assert!(checked > 0, "the copy's two ground tracks differ at some frame");
    }
}

#[test]
fn the_copy_of_finns_air_kick_rebounds_off_an_enemy() {
    let Some(mut h) = fresh() else { return };
    let (a, f) = disguised(&mut h, false);
    // Finn just in front of her
    let fa = h.w.fighter(a).body.facing_dir;
    let (ax, ay) = (h.w.fighter(a).body.x, h.w.fighter(a).body.y);
    let fb = &mut h.w.fighter_mut(f).body;
    (fb.x, fb.y) = (ax + 90.0 * fa, ay);
    let kick = h.w.lit("FinnKickListener_C");
    let listener = |w: &World| {
        w.fighter(a).items.spawned_actors.iter().any(|r| match r {
            mvs_sim::actors::ActorRef::Actor(id) => w.actors.actors.get(*id).is_some_and(|x| !x.dead && x.cls == kick),
            _ => false,
        })
    };
    let ready = |w: &mut World| mvs_sim::fighter::control::trigger_ability_check(w, a, 0);
    let d0 = h.w.fighter(f).stats.damage;
    let mut seen = false;
    let mut before = None;
    for _ in 0..30 {
        let r = ready(&mut h.w);
        h.step(&[NO_INPUT, NO_INPUT]);
        seen |= listener(&h.w);
        if h.w.fighter(f).stats.damage != d0 {
            before = Some(r);
            break;
        }
    }
    assert!(seen, "the copy's Spawner made the listener on her");
    assert_eq!(before, Some(true), "the kick hit Finn with slot 0 (Finn's Cooldowns row) ready");
    // LaunchSelf: TriggerAbilityActual(0), LaunchCharacter((0, +-1800, 1400), true, true)
    assert!(!ready(&mut h.w), "slot 0 is on its cooldown");
    let mut up = false;
    for _ in 0..20 {
        let b = &h.w.fighter(a).body;
        up |= b.vx.abs() == 1800.0 && b.vy > 1000.0;
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    assert!(up, "the hit launched her up");
}
