//! Gizmo's music and piano, car launch, attacks on an ally's back and dismount.
//! Without a store the tests check nothing and say so.

use mvs_sim::actors::ActorRef;
use mvs_sim::actors::projectile::ProjectileExt;
use mvs_sim::chars::gizmo::attach::ally_attach;
use mvs_sim::chars::gizmo::gizmo;
use mvs_sim::combat::buffs::{buff, buff_of, buff_signal, spawn_buff};
use mvs_sim::events::UiStateOp;
use mvs_sim::fighter::control::pick_attack;
use mvs_sim::fighter::{FighterId, active_montage_name, in_air};
use mvs_sim::input::{Btn, Dir, InputState, NO_INPUT, Order};
use mvs_sim::name;
use mvs_sim::registry::signals::{BuffSignal, BuffSignalArg};
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

fn player(c: &str, team: u8) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), team: Some(team), bot: false, ..MatchPlayer::default() }
}

/// Gizmo (fighter 0) and Shaggy (fighter 1) on one team, ten ticks in.
fn pair() -> Option<(Harness, FighterId, FighterId)> {
    let setup = MatchSetup { players: vec![player("gizmo", 0), player("shaggy", 0)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&NONE);
    }
    let (g, s) = (h.fighter(0), h.fighter(1));
    Some((h, g, s))
}

fn ui_ids(h: &Harness, f: FighterId) -> Vec<String> {
    h.w.fighter(f)
        .controls
        .ui_state_ops
        .iter()
        .map(|o| match o {
            UiStateOp::Add(p) => format!("add {} {}", h.w.names.str(p.id), p.current_value),
            UiStateOp::Remove(n) => format!("remove {}", h.w.names.str(*n)),
        })
        .collect()
}

/// Music_Buff on an ally: its begin puts the state widget up (Count / MaxStacks), a knock-back takes a stack and the
/// last one ends it with the widget's remove.
#[test]
fn the_music_buff_shows_its_stacks_and_a_knock_back_takes_one() {
    let Some((mut h, g, s)) = pair() else { return };
    let cls = name!("C023A_Music_Buff_C");
    h.w.fighter_mut(s).controls.ui_state_ops.clear();
    spawn_buff(&mut h.w, s, cls, 0.0, Some(2), Some(g), true, Some(s));
    let b = buff_of(&h.w, s, cls).expect("the buff");
    assert_eq!(buff(&h.w, b).map(|x| x.stacks), Some(2.0));
    assert!(ui_ids(&h, s).iter().any(|o| o.starts_with("add MusicDebuff")), "{:?}", ui_ids(&h, s));
    buff_signal(&mut h.w, s, BuffSignal::KnockedBack, BuffSignalArg::default());
    assert_eq!(buff(&h.w, b).map(|x| x.stacks), Some(1.0));
    buff_signal(&mut h.w, s, BuffSignal::KnockedBack, BuffSignalArg::default());
    assert!(buff_of(&h.w, s, cls).is_none(), "the last stack ends the buff");
    assert!(ui_ids(&h, s).iter().any(|o| o == "remove MusicDebuff"));
}

/// An evade with the Music_Buff on: Gizmo's Music_Projectile is spawned attached to the ally (riding its actor
/// location, facing it) and a stack goes.
#[test]
fn an_evade_spawns_the_music_projectile_on_the_ally() {
    let Some((mut h, g, s)) = pair() else { return };
    let cls = name!("C023A_Music_Buff_C");
    spawn_buff(&mut h.w, s, cls, 0.0, Some(2), Some(g), true, Some(s));
    let b = buff_of(&h.w, s, cls).expect("the buff");
    let arg = BuffSignalArg { dir: Some(6.0), ..BuffSignalArg::default() };
    buff_signal(&mut h.w, s, BuffSignal::EvadeTriggered, arg);
    assert_eq!(buff(&h.w, b).map(|x| x.stacks), Some(1.0));
    let found = h.w.actors.projectiles.iter().find_map(|(_, p)| match &p.ext {
        ProjectileExt::MusicProjectile(m) => Some((m.ally, p.scale, p.attached)),
        _ => None,
    });
    assert_eq!(found, Some((Some(s), 4.0, true)));
    h.step(&NONE);
    let (_, p) =
        h.w.actors.projectiles.iter().find(|(_, p)| matches!(p.ext, ProjectileExt::MusicProjectile(_))).expect("alive");
    assert_eq!((p.x, p.y), (h.w.fighter(s).body.x, mvs_sim::fighter::actor_y(&h.w, s)));
}

/// Music_DeBuff at its max stacks: Silenced for 8 s on the owner and the debuff gone.
#[test]
fn the_music_debuff_at_max_stacks_silences() {
    let Some((mut h, g, s)) = pair() else { return };
    let cls = name!("C023A_Music_DeBuff_C");
    let max = 8;
    for _ in 0..max {
        spawn_buff(&mut h.w, s, cls, 0.0, Some(1), Some(g), true, Some(s));
    }
    h.step(&NONE);
    assert!(buff_of(&h.w, s, name!("C023A_Buff_Silenced_C")).is_some(), "{:?}", ui_ids(&h, s));
}

/// A pickup of Gizmo's spawned at his ally: its gate opens after 0.3 s, then the ally in PickUpCheck takes it and
/// gets one stack of the Music_Buff.
#[test]
fn a_music_pickup_gives_its_ally_a_stack() {
    let Some((mut h, g, s)) = pair() else { return };
    let cls_pickup = h.w.lit("C023A_MusicPickup_C");
    let (x, y) = (h.w.fighter(s).body.x, mvs_sim::fighter::actor_y(&h.w, s));
    let id = mvs_sim::world::spawning::comp_spawn_projectile(
        &mut h.w,
        g,
        cls_pickup,
        x,
        y,
        [Some(0.0), Some(0.0), Some(0.0)],
        0.0,
        0.0,
        None,
    )
    .expect("the pickup spawns");
    let gate = match &h.w.actors.projectiles.get(id).expect("listed").ext {
        ProjectileExt::MusicPickup(m) => (m.can_start_following, m.can_follow, m.pickup_gate, m.linger_at),
        _ => panic!("a pickup"),
    };
    assert_eq!(gate, (true, true, false, -1));
    for _ in 0..40 {
        h.step(&NONE);
    }
    let cls = name!("C023A_Music_Buff_C");
    let b = buff_of(&h.w, s, cls).expect("the ally holds the buff");
    assert_eq!(buff(&h.w, b).map(|x| x.stacks), Some(1.0));
    assert!(h.w.actors.projectiles.get(id).is_none_or(|p| p.dead), "the pickup is gone");
    let _ = ActorRef::Fighter(s);
}

/// The piano note's bubble: the hit circle grows with the timeline from the tick after the spawn.
#[test]
fn the_piano_note_bubble_grows_the_hit_circle() {
    let Some((mut h, g, _)) = pair() else { return };
    let cls_note = h.w.lit("C023A_PianoNote_C");
    let (x, y) = (h.w.fighter(g).body.x, mvs_sim::fighter::actor_y(&h.w, g));
    let id = mvs_sim::world::spawning::comp_spawn_projectile(
        &mut h.w,
        g,
        cls_note,
        x,
        y,
        [Some(0.0), Some(1.0), Some(0.0)],
        0.0,
        0.0,
        None,
    )
    .expect("the note spawns");
    let r0 = h.w.actors.projectiles.get(id).expect("listed").hit_radius;
    h.step(&NONE);
    h.step(&NONE);
    let p = h.w.actors.projectiles.get(id).expect("alive");
    let ProjectileExt::PianoNote(n) = &p.ext else { panic!("a note") };
    assert!(n.bubble > 0.0 && n.born_at >= 0);
    assert!(p.hit_radius != r0, "the circle follows the bubble");
}

/// The Dance perk: a piano note spawned while Gizmo has Buff_C023A_Dance takes DanceCount in its first On Hit Buffs
/// row (the match's seeded run loses that instance variable: the record does not hold it).
#[test]
fn the_dance_perk_swaps_the_notes_first_hit_buff_for_dance_count() {
    let Some((mut h, g, _)) = pair() else { return };
    let dance = h.w.lit("Buff_C023A_Dance_C");
    spawn_buff(&mut h.w, g, dance, 0.0, Some(1), Some(g), true, Some(g));
    let cls_note = h.w.lit("C023A_PianoNote_C");
    let (x, y) = (h.w.fighter(g).body.x, mvs_sim::fighter::actor_y(&h.w, g));
    let id = mvs_sim::world::spawning::comp_spawn_projectile(
        &mut h.w,
        g,
        cls_note,
        x,
        y,
        [Some(0.0), Some(1.0), Some(0.0)],
        0.0,
        0.0,
        None,
    )
    .expect("the note spawns");
    let p = h.w.actors.projectiles.get(id).expect("listed");
    let applied = mvs_sim::actors::projectile::class_p(&h.w, p)
        .get("On Hit Buffs")
        .and_then(|v| v.as_obj())
        .and_then(|o| o.get("OnHitBuffs"))
        .and_then(|v| v.as_arr())
        .and_then(|r| r.first())
        .and_then(|r| r.as_obj())
        .and_then(|r| r.get("AppliedBuffs"))
        .and_then(|v| v.as_str().map(str::to_owned));
    assert_eq!(applied.as_deref(), Some("C023A_DanceCount_Debuff_C"));
}

/// Gizmo on his ally's back (Attach to Actor's DisableMovement @2534, MOVE_None) reads the ground (BaseFighter
/// GetIsInAir @0-875), so the press picks the ground tables: down special the attached umbrella, down attack the
/// attached piano, never the air FlipBounce (ExecuteUbergraph @115692-116010, @118523-118887).
#[test]
fn an_attached_gizmo_takes_his_ground_attacks() {
    let Some((mut h, g, s)) = pair() else { return };
    let attach = ally_attach(&h.w, g).expect("Gizmo's attach");
    (attach.attach_to_actor)(&mut h.w, g, Some(s), true);
    assert!(ally_attach(&h.w, g).is_some_and(|a| a.is_attached), "attached");
    assert!(!in_air(&h.w, g), "MOVE_None is not in the air");
    let pick = |h: &mut Harness, b: Btn| {
        let p = pick_attack(&mut h.w, g, b, Dir::Down, Dir::Down, None).expect("a row");
        h.w.names.str(p.montage).to_owned()
    };
    assert_eq!(pick(&mut h, Btn::Special), "C023A_Special_Attached_Umbrella_Montage");
    let piano = pick(&mut h, Btn::Attack);
    assert!(piano.contains("Piano_Attached"), "{piano}");
    // The press itself plays it.
    let mut btns = [None; 5];
    btns[0] = Some(Btn::Special);
    let press = InputState {
        y: -1.0,
        special: true,
        order: Some(Order { len: 1, btns, ..Order::default() }),
        atk_dir: Some(Dir::Down),
        ..NO_INPUT
    };
    h.step(&[press, NO_INPUT]);
    for _ in 0..3 {
        h.step(&NONE);
    }
    let playing = active_montage_name(&h.w, g).map(|m| h.w.names.str(m).to_owned());
    assert_eq!(playing.as_deref(), Some("C023A_Special_Attached_Umbrella_Montage"));
}

/// Gizmo who attaches just after he jumped: EndJump's Delay is the pawn's latent action, so it ends Jumping under
/// MOVE_None too (BaseFighter @14455-14466), and from then on the press picks the ground tables. The quick fall after
/// the cut asks GetIsInAir (@17292-17315), so none is stored.
#[test]
fn a_gizmo_who_attaches_mid_jump_takes_his_ground_attacks() {
    let Some((mut h, g, s)) = pair() else { return };
    let mut btns = [None; 5];
    btns[0] = Some(Btn::Jump);
    h.step(&[InputState { jump: true, order: Some(Order { len: 1, btns, ..Order::default() }), ..NO_INPUT }, NO_INPUT]);
    for _ in 0..20 {
        if h.w.fighter(g).moves.cmd_jumped {
            break;
        }
        h.step(&[InputState { jump: true, ..NO_INPUT }, NO_INPUT]);
    }
    assert!(h.w.fighter(g).moves.cmd_jumped, "in his jump");
    let attach = ally_attach(&h.w, g).expect("Gizmo's attach");
    (attach.attach_to_actor)(&mut h.w, g, Some(s), true);
    for _ in 0..60 {
        h.step(&NONE);
    }
    assert!(ally_attach(&h.w, g).is_some_and(|a| a.is_attached), "still attached");
    assert!(!h.w.fighter(g).moves.cmd_jumped, "the jump ended on his ally's back");
    assert!(!in_air(&h.w, g), "and he reads the ground");
    assert!(
        h.w.fighter(g).moves.net.as_ref().is_none_or(|n| n.vy > 0.0),
        "no quick fall: {:?}",
        h.w.fighter(g).moves.net
    );
    let p = pick_attack(&mut h.w, g, Btn::Attack, Dir::Down, Dir::Down, None).expect("a row");
    let piano = h.w.names.str(p.montage).to_owned();
    assert!(piano.contains("Piano_Attached"), "{piano}");
}

/// Start on the first playable tick, with the regular match's spacing.
fn started(players: Vec<MatchPlayer>, seed: i32) -> Option<Harness> {
    let n = players.len();
    let team_style = if n == 4 { TeamStyle::TwoVsTwo } else { TeamStyle::OneVsOne };
    let setup = MatchSetup { players, team_style, flow: true, local_play: true, ..MatchSetup::default() };
    let mut h = harness::fresh_on(&setup, seed, "m011")?;
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 4][..n]);
    }
    Some(h)
}

fn teams(g: MatchPlayer) -> Option<Harness> {
    started(vec![g, player("velma", 1), player("garnet", 0), player("blackadam", 1)], 2_801_840)
}

/// Roll back across the input that changes an attachment, wheelie or hit list.
fn replay_step(h: &mut Harness, inputs: &[InputState]) {
    use mvs_sim::state::hash_of;

    h.w.events.clear();
    let before = h.w.clone();
    h.w.step(inputs);
    let straight = hash_of(&h.w);
    h.w.clone_from(&before);
    h.w.events.clear();
    h.step(inputs);
    assert_eq!(hash_of(&h.w), straight);
}

/// Lantern Idle's immediate attack branch does not consume the rider's later InputTriggered.
#[test]
fn a_jump_or_evade_after_an_immediate_attack_still_dismounts() {
    let Some(mut h) = teams(player("gizmo", 0)) else { return };
    let g = h.fighter(0);
    for t in 0..56 {
        let a = if t == 6 { InputState { x: -1.0, y: 1.0, special: true, ..NO_INPUT } } else { NO_INPUT };
        h.step(&[a, NO_INPUT, NO_INPUT, NO_INPUT]);
    }
    let ride = &gizmo(&h.w, g).attach;
    assert!(ride.attached && ride.input_bound && ride.collision_off);
    let before = h.w.clone();
    let attack = InputState { y: -1.0, attack: true, ..NO_INPUT };
    h.step(&[attack, NO_INPUT, NO_INPUT, NO_INPUT]);
    assert!(gizmo(&h.w, g).attach.attached);
    let piano = active_montage_name(&h.w, g).expect("an attack");
    assert_eq!(h.w.names.str(piano), "C023A_Attack_Piano_Attached_Montage");
    for exit in [Btn::Jump, Btn::Dodge] {
        for (first, second) in [(Btn::Attack, exit), (exit, Btn::Attack)] {
            h.w.clone_from(&before);
            let order = Order { len: 2, btns: [Some(first), Some(second), None, None, None], ..Order::default() };
            let both = InputState { order: Some(order), jump: exit == Btn::Jump, dodge: exit == Btn::Dodge, ..attack };
            replay_step(&mut h, &[both, NO_INPUT, NO_INPUT, NO_INPUT]);
            let ride = &gizmo(&h.w, g).attach;
            assert!(!ride.attached && !ride.input_bound && !ride.collision_off, "{first:?} then {second:?}");
            assert!(in_air(&h.w, g));
            for _ in 57..131 {
                h.step(&[NO_INPUT; 4]);
            }
            let side = InputState { x: 1.0, attack: true, ..NO_INPUT };
            h.step(&[side, NO_INPUT, NO_INPUT, NO_INPUT]);
            let follow = active_montage_name(&h.w, g).expect("landed and attacked");
            assert_eq!(h.w.names.str(follow), "C023A_Attack_Combo_01_Montage");
        }
    }
}

/// A separate Special binding can release the wheelie while Neutral Special remains held.
#[test]
fn the_car_launch_follows_the_last_special_event() {
    use mvs_sim::chars::gizmo::car::car_of;
    use mvs_sim::input::AttackBtn;

    let Some(mut h) = started(vec![player("gizmo", 0), player("finn", 1)], 2_800_230) else { return };
    let (g, finn) = (h.fighter(0), h.fighter(1));
    let held = InputState { special: true, x: 1.0, ..NO_INPUT };
    let press = Order { len: 1, btns: [Some(Btn::Special), None, None, None, None], ..Order::default() };
    for t in 0..46 {
        let a = match t {
            0 | 41..=45 => held,
            39 => InputState { x: 1.0, ..NO_INPUT },
            40 => InputState { force_dir: Some(4), force_press: Some(AttackBtn::Special), ..held },
            _ => NO_INPUT,
        };
        let approach = InputState { x: if t < 20 { -1.0 } else { 0.0 }, ..NO_INPUT };
        h.step(&[a, approach]);
    }
    let id = gizmo(&h.w, g).drives.expect("driving");
    let before = h.w.clone();
    let release = InputState { force_release: Some(AttackBtn::Special), ..held };
    let repress = Order { repressed: Some(AttackBtn::Special), ..press };
    for (down, up, flat) in [
        (Some(press), InputState { special: false, ..release }, true),
        (Some(press), release, true),
        (Some(press), held, false),
        (None, InputState { order: Some(repress), ..held }, false),
        (None, InputState { order: Some(press), ..release }, true),
    ] {
        h.w.clone_from(&before);
        h.step(&[InputState { order: down, ..held }, NO_INPUT]);
        replay_step(&mut h, &[up, NO_INPUT]);
        let car = car_of(&h.w.actors.projectiles.get(id).expect("car").ext).expect("car state");
        assert_eq!(car.poppin, !flat);
        for t in 48..=63 {
            h.step(&[InputState { jump: t == 63, special: up.special, ..held }, NO_INPUT]);
        }
        let p = h.w.actors.projectiles.get(id).expect("launched car");
        assert_eq!(p.vy.abs() < 1.0, flat);
        for _ in 64..=90 {
            h.step(&NONE);
        }
        assert_eq!(h.w.fighter(finn).stats.damage > 0.0, flat);
    }
}

/// The evade note first overlaps Velma during BPI_SetInitialMovement. Black Adam enters after
/// AfterSpawnedActor, when the perk has replaced the row. Each fighter should take only one hit.
#[test]
fn the_dodge_note_uses_music_before_the_dance_swap() {
    use mvs_sim::combat::buffs::buff_stacks;

    for dance in [false, true] {
        let mut g = player("gizmo", 0);
        if dance {
            g.perks.push("Perk_C023A_Dance".to_owned());
        }
        let Some(mut h) = teams(g) else { return };
        let (velma, garnet, adam) = (h.fighter(1), h.fighter(2), h.fighter(3));
        for t in 0..59 {
            let mut input = [NO_INPUT; 4];
            input[0].special = t < 20;
            if t < 16 {
                input[2].x = 1.0;
            }
            if t < 56 {
                input[1].x = -1.0;
            }
            input[3].x = -1.0;
            h.step(&input);
        }
        assert_eq!(buff_stacks(&h.w, garnet, "C023A_Music_Buff_C"), 1.0);
        let stacks = |h: &Harness, f| {
            (buff_stacks(&h.w, f, "C023A_Music_DeBuff_C"), buff_stacks(&h.w, f, "C023A_DanceCount_Debuff_C"))
        };
        let evade = InputState { x: 1.0, dodge: true, ..NO_INPUT };
        let left = InputState { x: -1.0, ..NO_INPUT };
        replay_step(&mut h, &[NO_INPUT, NO_INPUT, evade, left]);
        assert_eq!(buff_stacks(&h.w, garnet, "C023A_Music_Buff_C"), 0.0);
        assert_eq!(stacks(&h, velma), (1.0, 0.0));
        assert_eq!(stacks(&h, adam), (0.0, 0.0));
        for _ in 60..=65 {
            h.step(&[NO_INPUT, NO_INPUT, NO_INPUT, left]);
        }
        assert_eq!(stacks(&h, velma), (1.0, 0.0));
        assert_eq!(stacks(&h, adam), if dance { (0.0, 1.0) } else { (1.0, 0.0) });
        for f in [velma, adam] {
            assert_eq!(h.w.fighter(f).stats.damage, 2.0);
        }
    }
}
