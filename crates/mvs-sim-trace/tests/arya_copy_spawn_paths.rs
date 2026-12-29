//! Arya's copy of a victim's neutral attack (Buff_Disguise, AnimNotify_EquipFace NormalNeutral) spawns the class the
//! victim's montage spawns, with Arya as its owner: the classes whose entries are marked `foreign_owner` (their graphs
//! read the owner through the fighter casts alone). No baseline match has Arya copy these victims.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::combat::disguise::{copy_attach_at, disguise_as, victim};
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim_trace::harness::{self, Harness};

fn player(c: &str, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), bot, ..MatchPlayer::default() }
}

/// The spawned actors of class `cls` and owner `f`: projectiles and items.
fn owned(h: &Harness, f: FighterId, cls: &str) -> usize {
    let Some(c) = h.w.names.get(cls) else { return 0 };
    let p = h.w.actors.projectiles.iter().filter(|(_, p)| p.cls == c && p.owner == Some(f)).count();
    let i = h.w.actors.items.iter().filter(|(_, i)| i.cls == c && i.owner == Some(f)).count();
    p + i
}

/// The warnings of the World that name a refused spawn.
fn refused(h: &Harness) -> Vec<String> {
    h.w.warned.borrow().iter().filter(|m| m.contains("refused")).map(|m| m.to_string()).collect()
}

/// A fresh Arya against `victim`, landed, disguised as the victim; then, in the air (`air`: a jump, 6 ticks up)
/// or on the ground, the start of her copied neutral (Arya_CopyCat_Ground / _Air_montage, whose EquipFace plays the
/// victim's). Returns the harness and Arya.
fn copy(victim: &str, air: bool) -> Option<(Harness, FighterId)> {
    let setup = MatchSetup { players: vec![player("arya", false), player(victim, true)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    let none = [InputState::default(), InputState::default()];
    for _ in 0..10 {
        h.step(&none);
    }
    let (a, v) = (h.fighter(0), h.fighter(1));
    disguise_as(&mut h.w, a, v, false);
    h.step(&none);
    if air {
        h.step(&[InputState { jump: true, ..InputState::default() }, InputState::default()]);
        for _ in 0..6 {
            h.step(&none);
        }
    }
    let m = h.w.lit(if air { "Arya_CopyCat_Air_montage" } else { "Arya_CopyCat_Ground_montage" });
    start_montage(&mut h.w, a, m, &PROXY_NONE, None);
    Some((h, a))
}

/// The copy's spawn of `cls`: one at least, owned by Arya, and no refused spawn. Returns the harness and Arya.
fn spawns(victim: &str, air: bool, cls: &str) -> Option<(Harness, FighterId)> {
    let (mut h, a) = copy(victim, air)?;
    let mut seen = false;
    for _ in 0..90 {
        h.step(&[InputState::default(), InputState::default()]);
        seen |= owned(&h, a, cls) > 0;
    }
    assert!(seen, "{victim} (air {air}): no {cls} of Arya");
    assert!(refused(&h).is_empty(), "{victim} (air {air}): {:?}", refused(&h));
    Some((h, a))
}

#[test]
fn batman_ground_throws_the_batarang() {
    spawns("batman", false, "Item_BatarangV2_C");
}

#[test]
fn batman_air_throws_the_batarang() {
    spawns("batman", true, "Item_BatarangV2_C");
}

#[test]
fn velma_air_throws_the_mark() {
    spawns("velma", true, "VelmaMarkProjectile_C");
}

/// The ground copy throws the mark (NoMarkProjectileVelmaCondition: Arya has none); a second copy while it lives
/// throws the aim projectile at it (MarkProjectileVelmaCondition reads Arya's Comp_Spawner list).
#[test]
fn velma_ground_throws_the_mark_then_the_aim_projectile() {
    let Some((mut h, a)) = spawns("velma", false, "VelmaMarkProjectile_C") else { return };
    assert_eq!(owned(&h, a, "VelmaMarkProjectile_C"), 1);
    let m = h.w.lit("Arya_CopyCat_Ground_montage");
    start_montage(&mut h.w, a, m, &PROXY_NONE, None);
    let mut seen = false;
    for _ in 0..60 {
        h.step(&[InputState::default(), InputState::default()]);
        seen |= owned(&h, a, "VelmaAimProjectile_C") > 0;
    }
    assert!(seen, "no VelmaAimProjectile_C of Arya");
    assert!(refused(&h).is_empty(), "{:?}", refused(&h));
}

#[test]
fn stripe_ground_throws_the_saw() {
    spawns("stripe", false, "C023B_SawBlade_EdgeTrace_StartOnGround_C");
}

/// A copy's attached projectile of `cls` (the victim's air neutral): spawned with Arya as its owner, no refused
/// spawn, and each tick it lives attached it rides the second mesh: the victim's socket at the copy's pose
/// (`copy_attach_at`, Comp_Spawner @10581), near the wearer.
fn rides_the_copy(victim: &str, cls: &str) {
    let Some((mut h, a)) = copy(victim, true) else { return };
    let c = h.w.lit(cls);
    let mut seen = 0;
    for _ in 0..90 {
        h.step(&[InputState::default(), InputState::default()]);
        let fx = h.w.fighter(a).body.x;
        for (_, p) in h.w.actors.projectiles.iter().filter(|(_, p)| p.cls == c && p.owner == Some(a) && p.attached) {
            assert_eq!(p.on_copy, Some(h.fighter(1)), "{cls}: wrong copy");
            assert!(p.socket.is_some(), "{cls}: not on the second mesh's socket");
            let at = copy_attach_at(&h.w, a, p.socket, p.rel).expect("the disguise");
            assert_eq!((p.facing, p.x, p.y), at, "{cls}: not at the copy's socket");
            assert!((p.x - fx).abs() < 400.0, "{cls} at x {} with Arya at {fx}", p.x);
            seen += 1;
        }
    }
    assert!(seen > 0, "{victim}: no attached {cls} of Arya");
    assert!(refused(&h).is_empty(), "{victim}: {:?}", refused(&h));
}

#[test]
fn taz_air_spits_the_stew_on_the_copy() {
    rides_the_copy("taz", "C015StewSpitAir_C");
}

#[test]
fn steven_air_blows_the_bubble_on_the_copy() {
    rides_the_copy("steven", "Steven_BubbleCharge_C");
}

/// Batman rings out on the tick Taz's stew spawns. Trophy gives Arya Batman's face,
/// and her next neutral scales up the new mesh before the stew expires.
#[test]
fn the_stew_stays_at_its_last_socket_when_trophy_replaces_taz_with_batman() {
    let mut players = ["arya", "taz", "finn", "batman"].map(|name| player(name, false));
    for (p, team) in players.iter_mut().zip([0, 1, 0, 1]) {
        p.team = Some(team);
    }
    players[0].perks.push("Perk_Arya_Trophy".into());
    let setup = MatchSetup {
        players: players.into(),
        team_style: TeamStyle::TwoVsTwo,
        rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 808, "m011") else { return };
    let (a, taz, batman) = (h.fighter(0), h.fighter(1), h.fighter(3));
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 4]);
    }
    for t in 0..260 {
        let arya = InputState {
            x: if t < 58 || t == 135 { 1.0 } else { 0.0 },
            special: t == 66,
            attack: t == 135 || (232..=252).contains(&t),
            jump: t == 225,
            ..NO_INPUT
        };
        let run = InputState { x: if t >= 180 { 1.0 } else { 0.0 }, ..NO_INPUT };
        h.step(&[arya, NO_INPUT, NO_INPUT, run]);
    }
    assert_eq!(victim(&h.w, a), Some(taz));
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(260, &h.w);
    let replay = |h: &mut Harness| {
        h.step(&[NO_INPUT; 4]);
        assert!(h.w.fighter(batman).life.dead > 0.0);
        assert_eq!(victim(&h.w, a), Some(batman));
        let stew = h.w.lit("C015StewSpitAir_C");
        let (id, p) = h.w.actors.projectiles.iter().find(|(_, p)| p.cls == stew).expect("Taz's stew");
        assert!(p.attached && p.socket.is_some());
        assert_eq!(p.on_copy, Some(taz));
        let last = (p.facing, p.x, p.y);
        let mut loaded = h.w.clone();
        loaded.actors.projectiles.get_mut(id).unwrap().on_copy = Some(batman);
        assert_ne!(hash_of(&loaded), hash_of(&h.w));
        mvs_sim_trace::load_frame(&mut loaded, &h.book, &h.record());
        assert_eq!(loaded.actors.projectiles.get(id).unwrap().on_copy, Some(taz));
        for t in 261..=277 {
            h.step(&[InputState { attack: t == 271, ..NO_INPUT }, NO_INPUT, NO_INPUT, NO_INPUT]);
            let p = h.w.actors.projectiles.get(id).expect("still attached");
            assert_eq!((p.facing, p.x, p.y), last, "old socket moved at {t}");
            if t == 271 {
                let face = h.w.fighter(a).shapes.disguise.as_ref().expect("second face");
                assert!(face.scaled && face.from == batman);
                assert_eq!(copy_attach_at(&h.w, a, Some(i32::MAX), p.rel), None);
            }
        }
        h.step(&[NO_INPUT; 4]);
        assert!(h.w.actors.projectiles.get(id).is_none(), "stew expired");
        hash_of(&h.w)
    };
    let first = replay(&mut h);
    assert!(ring.load(260, &mut h.w));
    assert_eq!(replay(&mut h), first);
}
