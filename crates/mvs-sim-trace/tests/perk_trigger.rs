//! Buff_C016_DistanceShot measures from its instigator and gathers BP_FighterCharacter pawns.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::World;
use mvs_sim::actors::ActorRef;
use mvs_sim::chars::steven::state::PendingSpawn;
use mvs_sim::chars::steven::{steven_of, steven_w};
use mvs_sim::combat::BuffClass;
use mvs_sim::combat::elem::elem_of;
use mvs_sim::combat::phases::{PendingHit, run_pending_hits};
use mvs_sim::events::Event;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::fighter::{FighterId, set_facing};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

fn summon(w: &mut World, owner: FighterId, at: PendingSpawn) -> FighterId {
    steven_w(w, owner).watermelon.pending_spawn = Some(at);
    (w.fighter(owner).hooks.char.timer_tick.expect("Steven's timer"))(w, owner);
    steven_of(w, owner).unwrap().pawn.watermelon_steven.expect("Watermelon Steven")
}

fn player(character: &str, team: u8) -> MatchPlayer {
    MatchPlayer { character: Some(character.into()), team: Some(team), ..MatchPlayer::default() }
}

fn shooter() -> MatchPlayer {
    let mut lebron = player("lebron", 0);
    lebron.perks.push("Perk_C016_DistanceShot".into());
    lebron
}

/// Tom's racket takes the ball. Buff_C016_DistanceShot @1406 still measures from LeBron to himself.
#[test]
fn reflected_distance_shot_returns_without_exploding_on_lebron() {
    let players = vec![shooter(), player("tomandjerry", 1)];
    let Some(mut h) = harness::fresh(&MatchSetup { players, ..Default::default() }, 5) else { return };
    let (lebron, tom) = (h.fighter(0), h.fighter(1));
    for _ in 0..45 {
        h.step(&[NO_INPUT; 2]);
    }
    for (f, side) in [(lebron, 1.0), (tom, -1.0)] {
        let body = &mut h.w.fighter_mut(f).body;
        body.x = -side * 950.0;
        body.prev_x = body.x;
        set_facing(&mut h.w, f, side);
    }
    for _ in 0..3 {
        h.step(&[NO_INPUT; 2]);
    }
    let pass = h.w.lit("C016_Special_Pass_Chest_Montage");
    let swing = h.w.lit("Tom_and_Jerry_Attack_Tennis_Montage");
    let ball = h.w.lit("BasketBallProjectile_Pass_C");
    let blast = h.w.lit("Buff_C016_DistanceShot_C");
    start_montage(&mut h.w, lebron, pass, &PROXY_NONE, None);
    let mut grant = None;
    let mut packet = None;
    for tick in 0..150 {
        if tick == 32 {
            start_montage(&mut h.w, tom, swing, &PROXY_NONE, None);
        }
        h.step(&[NO_INPUT; 2]);
        let w = &h.w;
        if packet.is_none()
            && let Some((id, p)) = w.actors.projectiles.iter().find(|(_, p)| p.cls == ball)
        {
            let perk = BuffClass::BuffC016DistanceShot;
            let buff = elem_of(w, ActorRef::Projectile(id), perk).expect("the ball carries Distance Shot");
            if p.owner == Some(lebron) {
                grant = Some((id, buff.serial));
            } else if p.owner == Some(tom) {
                assert_eq!(grant, Some((id, buff.serial)), "the original grant survived reflection");
                packet = p.hit.damage;
                let mut restored = World::new(w.data.clone(), 5, &w.setup).unwrap();
                mvs_sim_trace::load_frame(&mut restored, &h.book, &h.record());
                let (id, _) = restored.actors.projectiles.iter().find(|(_, p)| p.cls == ball).expect("restored pass");
                let saved = elem_of(&restored, ActorRef::Projectile(id), perk).expect("restored Distance Shot");
                assert_eq!(saved.ext, buff.ext, "the trace keeps the original instigator");
            }
        }
        let damage = w.fighter(lebron).stats.damage;
        if damage > 0.0 {
            assert!((w.fighter(tom).body.x - w.fighter(lebron).body.x).abs() >= 1500.0);
            assert_eq!(damage, packet.expect("Tom reflected the chest pass"));
            assert!(!w.events.iter().any(|e| matches!(e, Event::ProjectileDeath { cls, .. } if *cls == blast)));
            return;
        }
    }
    panic!("LeBron missed the return");
}

#[test]
fn distance_shot_hits_nearby_watermelons_but_skips_the_allied_player() {
    let players = vec![shooter(), player("steven", 0), player("steven", 1), player("shaggy", 1)];
    let setup = MatchSetup { players, team_style: TeamStyle::TwoVsTwo, ..MatchSetup::default() };
    for (offset, in_range) in [(200.0, true), (900.0, false)] {
        let Some(mut h) = harness::fresh(&setup, 5) else { return };
        for _ in 0..10 {
            h.step(&[NO_INPUT; 4]);
        }
        let w = &mut h.w;
        let [shooter, ally, foe, target] = [w.players[0], w.players[1], w.players[2], w.players[3]];
        let (x, y) = (600.0, w.fighter(target).body.y + 800.0);
        w.fighter_mut(shooter).body.x = x - 2000.0;
        let cls = w.lit("BasketBallProjectile_Shot_C");
        let dir = [Some(0.0), Some(-1.0), Some(0.0)];
        let pr = comp_spawn_projectile(w, shooter, cls, x, y, dir, 1500.0, 3000.0, None).expect("a shot ball");
        w.fighter_mut(target).body.x = x;
        w.fighter_mut(target).body.y = y;
        w.fighter_mut(ally).body.x = x - 200.0;
        w.fighter_mut(ally).body.y = y;
        let friendly = summon(w, ally, PendingSpawn { x: x - 200.0, y });
        let enemy = summon(w, foe, PendingSpawn { x: x + offset, y });

        // Only Shaggy takes the direct hit. The summons can only be hit by the perk's explosion.
        let hit = PendingHit::Projectile { pr, vic: target, mid_frame: false, destroy: false, bx: None };
        run_pending_hits(w, vec![hit]);
        let blast = w.lit("Buff_C016_DistanceShot_C");
        assert!(w.events.iter().any(|e| matches!(e, Event::ProjectileDeath { cls, .. } if *cls == blast)));
        assert_eq!(w.fighter(ally).stats.damage, 0.0, "the blast ignores players in GetAllies");
        assert_eq!(w.fighter(enemy).stats.damage > 0.0, in_range, "enemy Watermelon at offset {offset}");
        assert!(w.fighter(friendly).stats.damage > 0.0, "the buff deals as team -1");
    }
}
