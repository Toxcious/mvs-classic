//! Finn's shop buffs, perks and BMO (`chars/finn/shop.rs`, `perks.rs`, `bmo.rs`), the paths no trace match runs: the
//! shop's Boots and ArmorBuns buffs, the fire sale, BMO and the gem boost blast. The expected values are read off the
//! oracle's source, not an oracle probe: the matches never buy at the shop. The purchase itself (the
//! wallet's FinnTreasureBuff) waits on coins.rs's `wallet_stacks`.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::InputState;
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorId, ActorRef};
use mvs_sim::chars::finn::bmo::BmoActor;
use mvs_sim::chars::finn::finn_of;
use mvs_sim::combat::buffs::{buff_of, buff_signal, end_buff, spawn_buff};
use mvs_sim::combat::elem::ElemExt;
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::name;
use mvs_sim::registry::signals::{BuffSignal, BuffSignalArg};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness::{self, Harness};

/// An early frame of finn-finn: Finn is fighter 0, the other Finn fighter 1.
const AT: usize = 5;

fn tick(h: &mut Harness, n: usize) {
    let idle = vec![InputState::default(); h.w.players.len()];
    for _ in 0..n {
        h.step(&idle);
    }
}

fn stacks(h: &Harness, f: FighterId, cls: mvs_sim::names::Name) -> Option<f64> {
    buff_of(&h.w, f, cls).and_then(|b| mvs_sim::registry::props::buff(&h.w, b)).map(|b| b.stacks).map(f64::from)
}

#[test]
fn damage_to_activate_puts_the_shop_on_sale_for_good() {
    let Some(mut h) = harness::at_baseline("finn-finn", AT) else { return };
    let f = h.fighter(0);
    let sale = name!("Buff_Finn_GoingOutOfBusiness_C");
    spawn_buff(&mut h.w, f, sale, 0.0, Some(1), Some(f), true, Some(f));
    assert!(!mvs_sim::chars::finn::perks::is_sale_active(&h.w, f));
    // under DamageToActivate (100): nothing
    h.w.fighter_mut(f).stats.damage = 50.0;
    buff_signal(&mut h.w, f, BuffSignal::HitByEnemy, BuffSignalArg::default());
    assert!(!mvs_sim::chars::finn::perks::is_sale_active(&h.w, f));
    // at it: Activated and the sale on, and a later ring-out is not looked at
    h.w.fighter_mut(f).stats.damage = 120.0;
    buff_signal(&mut h.w, f, BuffSignal::HitByEnemy, BuffSignalArg::default());
    assert!(mvs_sim::chars::finn::perks::is_sale_active(&h.w, f));
    tick(&mut h, 700); // past Duration (10 s): an activated sale does not end
    assert!(mvs_sim::chars::finn::perks::is_sale_active(&h.w, f));
}

#[test]
fn an_ally_ring_out_puts_the_shop_on_sale_for_duration() {
    let Some(mut h) = harness::at_baseline("finn-finn", AT) else { return };
    let (f, other) = (h.fighter(0), h.fighter(1));
    let sale = name!("Buff_Finn_GoingOutOfBusiness_C");
    spawn_buff(&mut h.w, f, sale, 0.0, Some(1), Some(f), true, Some(f));
    // the other fighter on Finn's team, knocked out
    let team = h.w.fighter(f).team.team;
    h.w.fighter_mut(other).team.team = team;
    h.w.fighter_mut(other).life.dead = 1.0;
    let arg = BuffSignalArg { victim: Some(other), ..BuffSignalArg::default() };
    buff_signal(&mut h.w, f, BuffSignal::PlayerKnockedOut, arg);
    tick(&mut h, 3); // Delay(0.0) resumes
    assert!(mvs_sim::chars::finn::perks::is_sale_active(&h.w, f));
    tick(&mut h, 620); // Delay(Duration 10) -> SetSale(false)
    assert!(!mvs_sim::chars::finn::perks::is_sale_active(&h.w, f));
}

#[test]
fn boots_stack_into_a_faster_speed_mod() {
    let Some(mut h) = harness::at_baseline("finn-finn", AT) else { return };
    let f = h.fighter(0);
    let boots = name!("Finn_Shop_Boots_Buff_C");
    spawn_buff(&mut h.w, f, boots, 0.0, Some(1), Some(f), true, Some(f));
    assert_eq!(stacks(&h, f, boots), Some(1.0));
    // a second purchase adds a stack: SpeedMod 1.15 (n == 2), 1.15 + 0.03 (n - 2) above
    spawn_buff(&mut h.w, f, boots, 0.0, Some(1), Some(f), true, Some(f));
    let b = buff_of(&h.w, f, boots).expect("the Boots buff");
    let d = mvs_sim::combat::buffs::inst_def_of(&h.w, b).expect("its values");
    assert_eq!(d.get("SpeedMod").and_then(|v| v.as_f64()), Some(f64::from(1.15_f32)));
    spawn_buff(&mut h.w, f, boots, 0.0, Some(1), Some(f), true, Some(f));
    let b = buff_of(&h.w, f, boots).expect("the Boots buff");
    let d = mvs_sim::combat::buffs::inst_def_of(&h.w, b).expect("its values");
    assert_eq!(d.get("SpeedMod").and_then(|v| v.as_f64()), Some(f64::from(1.15_f32 + 0.03)));
    tick(&mut h, 8); // the Delay(0.1) pop text and VO resume without a panic
}

#[test]
fn armor_buns_block_projectiles_while_charging() {
    let Some(mut h) = harness::at_baseline("finn-finn", AT) else { return };
    let f = h.fighter(0);
    let buns = name!("Finn_Shop_ArmorBuns_Buff_C");
    let block = name!("Buff_ProjectileBlock_C");
    spawn_buff(&mut h.w, f, buns, 0.0, Some(3), Some(f), true, Some(f));
    assert_eq!(stacks(&h, f, buns), Some(3.0));
    assert_eq!(stacks(&h, f, block), None);
    let n = mvs_sim::events::NotifyRef { montage: buns, index: 0 };
    let started = h.w.fighter(f).hooks.char.charge_started.expect("Finn's chargeStarted");
    let ended = h.w.fighter(f).hooks.char.charge_end.expect("Finn's chargeEnd");
    started(&mut h.w, f, n);
    tick(&mut h, 8); // Delay(StartupDelay 0.1): the owner's Buff_ProjectileBlock of the Buns' stacks
    assert_eq!(stacks(&h, f, block), Some(3.0));
    ended(&mut h.w, f, n);
    assert_eq!(stacks(&h, f, block), None, "StopProjectileArmor takes the stacks it applied back");
    assert_eq!(stacks(&h, f, buns), Some(3.0));
}

#[test]
fn bmo_follows_finn_and_ends_with_its_buff() {
    let Some(mut h) = harness::at_baseline("finn-finn", AT) else { return };
    let f = h.fighter(0);
    let chop = name!("Bmo_Chop_Buff_C");
    spawn_buff(&mut h.w, f, chop, 0.0, Some(1), Some(f), true, Some(f));
    let bmo = finn_of(&h.w, f).and_then(|s| s.bmo).expect("the BMO is Finn's");
    let ActorRef::Actor(id) = bmo else { panic!("a world actor") };
    tick(&mut h, 10); // past Delay(0.1): bound to the buff, kept
    assert!(!h.w.actors.actors.get(id).expect("listed").dead);
    let bb = buff_of(&h.w, f, chop).expect("the buff");
    end_buff(&mut h.w, f, bb);
    tick(&mut h, 1);
    assert!(h.w.actors.actors.get(id).is_none_or(|a| a.dead), "DieWithBuff");
    assert_eq!(finn_of(&h.w, f).and_then(|s| s.bmo), None);
}

// ---- BMO's body and Taz's chomp on it (fresh Worlds)

/// Finn and `other` (character, team), landed: Finn at x = -800 facing +x with BMO bought and bound, `other` at 200.
fn with_bmo(other: (&str, u8)) -> Option<(Harness, ActorId)> {
    let p = |c: &str, t| MatchPlayer { character: Some(c.to_owned()), team: Some(t), ..MatchPlayer::default() };
    let players = vec![p("finn", 0), p(other.0, other.1), p("shaggy", 2)];
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1)?;
    tick(&mut h, 40);
    for (n, x) in [(0, -800.0), (1, 200.0), (2, 900.0)] {
        let f = h.fighter(n);
        let b = &mut h.w.fighter_mut(f).body;
        (b.x, b.prev_x) = (x, x);
    }
    let f = h.fighter(0);
    h.w.fighter_mut(f).body.facing_dir = 1.0;
    tick(&mut h, 2);
    spawn_buff(&mut h.w, f, name!("Bmo_Chop_Buff_C"), 0.0, Some(1), Some(f), true, Some(f));
    let Some(ActorRef::Actor(id)) = finn_of(&h.w, f).and_then(|s| s.bmo) else { panic!("the BMO is Finn's") };
    tick(&mut h, 10);
    Some((h, id))
}

fn bmo(h: &Harness, id: ActorId) -> &BmoActor {
    match &h.w.actors.actors.get(id).expect("the BMO").state {
        WorldActorState::BmoActor(s) => s,
        _ => panic!("not a BMO"),
    }
}

/// BMO held `dx` in front of Finn at his height (its relative X along his facing; the build's follow offsets are behind
/// him and lower).
fn hold_bmo(h: &mut Harness, id: ActorId, dx: mvs_sim::Real) {
    if let WorldActorState::BmoActor(s) = &mut h.w.actors.actors.get_mut(id).expect("the BMO").state {
        (s.follow_x, s.rel_x, s.follow_z, s.rel_z) = (dx, dx, 0.0, 0.0);
    }
}

/// An attacker's jab whose box overlaps BMO and not Finn: another team's gives the attacker his hit pause and leaves
/// BMO as it was; Finn's team mate's passes it. Finn stands 600 off BMO.
fn jab_on_bmo(team: u8) -> Option<(bool, bool)> {
    let (mut h, id) = with_bmo(("shaggy", team))?;
    let (finn, att) = (h.fighter(0), h.fighter(1));
    hold_bmo(&mut h, id, 600.0);
    tick(&mut h, 1);
    let x = bmo(&h, id).x - 180.0;
    let b = &mut h.w.fighter_mut(att).body;
    (b.x, b.prev_x, b.facing_dir) = (x, x, 1.0);
    tick(&mut h, 1);
    let damage = h.w.fighter(finn).stats.damage;
    let m = h.w.lit("Shaggy_NeutralAttack1_Montage");
    start_montage(&mut h.w, att, m, &PROXY_NONE, None);
    let mut paused = false;
    for _ in 0..30 {
        tick(&mut h, 1);
        paused |= h.w.fighter(att).hit.hitpause > 0.0;
    }
    assert_eq!(h.w.fighter(finn).stats.damage, damage, "the jab met Finn");
    let live = h.w.actors.actors.get(id).is_some_and(|a| !a.dead);
    Some((paused, live))
}

#[test]
fn an_enemy_jab_on_bmo_gives_its_hit_pause_and_leaves_it() {
    let Some((paused, live)) = jab_on_bmo(1) else { return };
    assert!(paused && live, "hit pause {paused}, BMO there {live}");
}

#[test]
fn a_team_mates_jab_passes_bmo() {
    let Some((paused, live)) = jab_on_bmo(0) else { return };
    assert!(!paused && live, "hit pause {paused}, BMO there {live}");
}

/// ParentProjectilePhysics HitNonPlayer @263-777. The spit ends on a Normal spawned actor and the rage
/// sandwich flies through. Spawn at the same spot with BMO in the path or behind Finn.
#[test]
fn bmo_stops_enemy_spit_but_allows_allied_spit_and_the_rage_sandwich() {
    for (fighter, team, shot, blocked) in [
        ("creature", 1, "CreatureSpit_C", true),
        ("creature", 0, "CreatureSpit_C", false),
        ("shaggy", 1, "ShaggyRageSandwichProjectile_C", false),
    ] {
        let Some((mut h, id)) = with_bmo((fighter, team)) else { return };
        let (finn, owner) = (h.fighter(0), h.fighter(1));
        h.w.fighter_mut(owner).body.facing_dir = -1.0;
        let start = h.w.clone();
        for in_path in [false, true] {
            h.w = start.clone();
            if in_path {
                hold_bmo(&mut h, id, 480.0);
            }
            tick(&mut h, 1);
            let cls = h.w.lit(shot);
            let x = h.w.fighter(finn).body.x + 480.0;
            let y = mvs_sim::fighter::actor_y(&h.w, finn);
            let dir = [Some(0.0), Some(1.0), Some(0.0)];
            let pr = comp_spawn_projectile(&mut h.w, owner, cls, x, y, dir, 3600.0, 3600.0, None).expect("shot");
            let p = h.w.actors.projectiles.get(pr).expect("shot before the sweep");
            assert_eq!(p.overlapping.contains(&ActorRef::Actor(id)), in_path, "{shot} met BMO");
            let stopped = in_path && blocked;
            assert_eq!(p.dead, stopped, "{shot} team {team} at BMO");
            assert_eq!(h.w.fighter(finn).stats.damage, 0.0);
            tick(&mut h, 30);
            assert_eq!(h.w.fighter(finn).stats.damage > 0.0, team != 0 && !stopped, "{shot} hit Finn");
            assert!(h.w.actors.actors.get(id).is_some_and(|a| !a.dead));
        }
    }
}

/// Taz's chomp montage 150 in front of BMO: a Hitframe of it meets BMO's capsule and gives it the eat buff.
#[test]
fn tazs_chomp_meets_bmo() {
    let Some((mut h, id)) = with_bmo(("taz", 1)) else { return };
    let taz = h.fighter(1);
    hold_bmo(&mut h, id, 600.0);
    tick(&mut h, 1);
    let x = bmo(&h, id).x + 150.0;
    let b = &mut h.w.fighter_mut(taz).body;
    (b.x, b.prev_x, b.facing_dir) = (x, x, -1.0);
    let m = h.w.lit("C015_Eat_Ground_Montage2");
    start_montage(&mut h.w, taz, m, &PROXY_NONE, None);
    let eaten = (0..70).any(|_| {
        tick(&mut h, 1);
        h.w.actors.actors.get(id).and_then(|a| a.elem.as_ref()).is_some_and(|e| {
            e.buffs.iter().any(|b| matches!(b.ext, ElemExt::C015HitProjectile(x) if x.act == Some(true)))
        })
    });
    assert!(eaten);
}

/// Taz's eat on BMO: it shrinks toward Taz, Finn's follow does not take it back, it is gone at the timeline's end and
/// Finn keeps Bmo_Chop_Buff.
#[test]
fn tazs_eat_takes_bmo_and_finn_keeps_the_buff() {
    let Some((mut h, id)) = with_bmo(("taz", 1)) else { return };
    let (finn, taz) = (h.fighter(0), h.fighter(1));
    hold_bmo(&mut h, id, 600.0);
    tick(&mut h, 1);
    let x = bmo(&h, id).x + 150.0;
    let b = &mut h.w.fighter_mut(taz).body;
    (b.x, b.prev_x, b.facing_dir) = (x, x, -1.0);
    tick(&mut h, 1);
    let cls = h.w.lit("Buff_C015HitProjectile_C");
    mvs_sim::combat::elem::spawn_actor_buff(&mut h.w, ActorRef::Actor(id), cls, 0, 0.0, true, Some(taz));
    assert!(bmo(&h, id).no_collision);
    let mut d = (bmo(&h, id).x - h.w.fighter(taz).body.x).abs();
    let mut gone = None;
    for n in 1..=20 {
        tick(&mut h, 1);
        if h.w.actors.actors.get(id).is_none_or(|a| a.dead) {
            gone = Some(n);
            break;
        }
        let dn = (bmo(&h, id).x - h.w.fighter(taz).body.x).abs();
        assert!(dn < d, "tick {n}: {dn} from Taz after {d}");
        d = dn;
    }
    assert!(gone.is_some_and(|n| (10..=13).contains(&n)), "{gone:?}");
    assert_eq!(finn_of(&h.w, finn).and_then(|s| s.bmo), None);
    assert!(buff_of(&h.w, finn, name!("Bmo_Chop_Buff_C")).is_some(), "Bmo_Chop_Buff stays");
}
