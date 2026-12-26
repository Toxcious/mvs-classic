//! Replay projectile and pulse contacts through the normal match loop.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World,
    package::{Definition, Profile},
    setup::MatchPlayer,
    state::hash_of,
    world::blast,
};
const ID: &str = "mod.example.flint";
const FLINT: &str = include_str!("../../../examples/lab-fighters/flint.toml");
const FOES: [Option<&str>; 4] = [None, Some(ID), Some("shaggy"), Some("rick")];

fn definition(script: &str) -> Result<Definition, String> {
    Definition::new(ID, Profile::default())?.with_moves(script)
}
fn build(foe: Option<&str>, script: &str, friendly_fire: bool) -> World {
    roster(foe.as_slice(), script, friendly_fire)
}

fn roster(foes: &[&str], script: &str, friendly_fire: bool) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let native: Vec<_> = foes.iter().copied().filter(|k| *k != ID).collect();
    let mut data = mvs_data::GameData::load(&store, &native, "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    assert_eq!(data.buff_defaults.as_ref().unwrap().len(), data.buff_supers.len());
    let players = std::iter::once(ID)
        .chain(foes.iter().copied())
        .map(|id| MatchPlayer { character: Some(id.into()), ..Default::default() })
        .collect();
    let setup = MatchSetup { players, friendly_fire, ..Default::default() };
    let mut w = mvs_sim::package::lab_world(data, 7, &setup, &[definition(script).unwrap()]).unwrap();
    settle(&mut w);
    for (i, f) in w.players.clone().into_iter().enumerate() {
        let body = &mut w.fighter_mut(f).body;
        body.x = if i == 0 { 0. } else { 280. };
        body.prev_x = body.x;
        body.facing_dir = if i == 0 { 1. } else { -1. };
    }
    w
}
fn replay(w: &mut World, act: impl Fn(&mut World)) {
    let mut restored = w.clone();
    act(w);
    act(&mut restored);
    assert_eq!(hash_of(w), hash_of(&restored));
}
fn step(w: &mut World, button: &str) {
    let mut inputs = vec![InputState::default(); w.players.len()];
    inputs[0].attack = button == "attack";
    inputs[0].special = button == "special";
    replay(w, |w| w.step(&inputs));
}
fn settle(w: &mut World) {
    let idle = vec![InputState::default(); w.players.len()];
    for _ in 0..90 {
        w.step(&idle);
    }
}
fn ko(w: &mut World) {
    let f = w.players[0];
    w.fighter_mut(f).body.x = 100000.;
    blast::check_blast(w, f);
    assert_ne!(w.fighter(f).life.dead, 0.);
}

fn count(w: &World) -> usize {
    w.actors.projectiles.iter().filter(|(_, p)| !p.dead).count()
}
fn cast(w: &mut World, key: &str) {
    step(w, key);
    for _ in 0..3 {
        step(w, "");
    }
    assert_eq!(count(w), 1);
    let p = w.actors.projectiles.iter().next().unwrap().1;
    assert_eq!(p.owner, Some(w.players[0]));
}
#[test]
#[ignore = "needs MVS_STORE"]
fn stone() {
    for foe in FOES {
        let mut w = build(foe, FLINT, false);
        cast(&mut w, "attack");
        let mut lost = w.clone();
        replay(&mut lost, ko);
        assert_eq!(count(&lost), 0);
        for _ in 0..20 {
            step(&mut w, "");
        }
        assert_eq!(count(&w), usize::from(foe.is_none()), "{foe:?}");
        if foe.is_some() {
            // Seven from the shot and one from the bounce.
            assert_eq!(w.fighter(w.players[1]).stats.damage, 8.);
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn wave() {
    for foe in FOES {
        let mut w = build(foe, FLINT, false);
        cast(&mut w, "special");
        let mut stopped = w.clone();
        replay(&mut stopped, |w| w.fighter_mut(w.players[0]).montages.montage = None);
        step(&mut stopped, "");
        assert_eq!(count(&stopped), 0);
        let mut pulses = vec![];
        for _ in 0..35 {
            step(&mut w, "");
            for (_, p) in w.actors.projectiles.iter() {
                if p.hit_on {
                    pulses.push(p.x);
                    assert_eq!(f64::from(p.y - p.hit_radius), w.stage.ground.top);
                }
            }
        }
        assert_eq!(pulses, [100., 190., 280., 370.]);
        assert_eq!(count(&w), 0);
        if foe.is_some() {
            assert!(w.fighter(w.players[1]).stats.damage >= 4.);
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn teams() {
    for foe in FOES.into_iter().flatten() {
        for friendly in [false, true] {
            let mut w = build(Some(foe), FLINT, friendly);
            let (a, b) = (w.players[0], w.players[1]);
            w.fighter_mut(b).team.team = w.fighter(a).team.team;
            w.fighter_mut(b).stats.damage = 20.;
            cast(&mut w, "attack");
            for _ in 0..21 {
                step(&mut w, "");
            }
            let dmg = w.fighter(b).stats.damage;
            if friendly {
                assert!(dmg > 20., "{foe} {dmg}");
            } else {
                assert_eq!(dmg, 17., "{foe}");
            }
            assert_eq!(w.fighter(a).stats.damage, 0.);
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn smoke_block() {
    let mut w = build(Some("batman"), FLINT, false);
    let b = w.players[1];
    let cls = w.names.get("Buff_SmokeGrenadeProjectileBlock_C").unwrap();
    mvs_sim::combat::buffs::spawn_buff(&mut w, b, cls, 6., Some(0), Some(b), true, None).unwrap();
    cast(&mut w, "attack");
    for _ in 0..21 {
        step(&mut w, "");
    }
    assert_eq!(w.fighter(b).stats.damage, 0.);
    assert_eq!(count(&w), 1);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn gravity_and_lifetime() {
    let script = FLINT
        .replace("gravity = 0", "gravity = 100")
        .replace("frames = 90", "frames = 8")
        .replace("stock_loss = true", "stock_loss = false");
    let mut w = build(None, &script, false);
    w.fighter_mut(w.players[0]).body.facing_dir = -1.;
    cast(&mut w, "attack");
    let p = w.actors.projectiles.iter().next().unwrap().1;
    assert!(p.vx < 0. && p.vy < 0.);
    let age = p.age;
    replay(&mut w, ko);
    assert_eq!(count(&w), 1);
    for _ in age..8 {
        step(&mut w, "");
        assert_eq!(count(&w), 1);
    }
    step(&mut w, "");
    assert_eq!(count(&w), 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn surfaces() {
    for foe in FOES {
        let mut w = build(foe, FLINT, false);
        cast(&mut w, "attack");
        for wall in [false, true] {
            let mut w = w.clone();
            let id = w.actors.projectiles.nth(0).unwrap();
            let p = w.actors.projectiles.get_mut(id).unwrap();
            if wall {
                w.stage.ground.left = f64::from(p.x) + 36.;
                w.stage.ground.top = f64::from(p.y) + 150.;
            } else {
                p.vy = -1200.;
                p.vx = 0.;
            }
            for _ in 0..7 {
                step(&mut w, "");
            }
            assert_eq!(count(&w), 0, "{foe:?} wall {wall}");
        }
    }
}

#[test]
fn rejects_bad_actors() {
    for (from, to, field) in [
        ("at = 2", "at = 22", "at"),
        ("interval = 9", "interval = 0", "motion"),
        ("delay = 4", "delay = 32", "delay"),
        ("gravity = 0", "gravity = 501", "motion"),
        ("radius = 28", "radius = 181", "radius"),
        ("damage = 7", "damage = 101", "damage"),
        ("clank = true", "class = \"foreign\"", "class"),
    ] {
        let why = definition(&FLINT.replace(from, to)).unwrap_err();
        assert!(why.contains(field), "{why}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn clank() {
    let mut w = build(Some(ID), FLINT, false);
    replay(&mut w, |w| w.step(&[InputState { attack: true, ..Default::default() }; 2]));
    for _ in 0..3 {
        step(&mut w, "");
    }
    assert_eq!(count(&w), 2);
    for _ in 0..8 {
        step(&mut w, "");
    }
    assert_eq!(count(&w), 0);
    for &f in &w.players {
        assert_eq!(w.fighter(f).stats.damage, 0.);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn ally_burst() {
    let script = FLINT
        .replace("socket = \"feet\"", "socket = \"ally\"\nspend_rage = true")
        .replace("offset = [100, 25]", "offset = [0, 0]")
        .replace("kind = \"wave\", interval = 9, stride = 90", "kind = \"burst\"");
    for foe in FOES {
        let mut w = build(foe, &script, false);
        let a = w.players[0];
        if foe.is_some() {
            w.fighter_mut(w.players[1]).team.team = w.fighter(a).team.team;
        }
        w.fighter_mut(a).rage.rage_enabled = true;
        step(&mut w, "special");
        for _ in 0..3 {
            step(&mut w, "");
        }
        assert_eq!(w.fighter(a).rage.rage_enabled, foe.is_none());
        if foe.is_none() {
            assert_eq!(count(&w), 0);
            continue;
        }
        let p = w.actors.projectiles.iter().next().unwrap().1;
        assert!(!p.hit_on);
        assert_eq!(p.x, w.fighter(w.players[1]).body.x);
        for _ in 0..4 {
            step(&mut w, "");
        }
        assert!(w.actors.projectiles.iter().next().unwrap().1.hit_on);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn two_targets_after_restore() {
    let script = FLINT.replace("hit = true", "hit = false");
    let mut w = roster(&["shaggy", "rick"], &script, false);
    for (i, f) in w.players.clone().into_iter().enumerate() {
        w.fighter_mut(f).team.team = if i == 0 { 0 } else { 1 };
    }
    let b = w.players[2];
    let body = &mut w.fighter_mut(b).body;
    body.x = 460.;
    body.prev_x = body.x;
    cast(&mut w, "attack");
    let saved = w.clone();
    let idle = [InputState::default(); 3];
    let mut hashes = Vec::new();
    let mut first = [None; 2];
    for tick in 0..32 {
        w.step(&idle);
        for (i, f) in [w.players[1], b].into_iter().enumerate() {
            let damage = w.fighter(f).stats.damage;
            if damage > 0. && first[i].is_none() {
                // Read the shot before the floor bounce adds one point.
                assert_eq!(damage, 7.);
                first[i] = Some(tick);
            }
        }
        hashes.push(hash_of(&w));
    }
    assert!(matches!(first,[Some(a),Some(b)] if a<b));
    w = saved;
    for hash in hashes {
        w.step(&idle);
        assert_eq!(hash_of(&w), hash);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn wave_ends_at_a_gap() {
    let mut w = build(None, FLINT, false);
    cast(&mut w, "special");
    w.stage.ground.right = 140.;
    let mut pulses = Vec::new();
    for _ in 0..18 {
        step(&mut w, "");
        for (_, p) in w.actors.projectiles.iter() {
            if p.hit_on {
                pulses.push(p.x);
            }
        }
    }
    assert_eq!(pulses, [100.]);
    assert_eq!(count(&w), 0);
}

/// The cast's own hit pause stretches it past its frame count: a stop there still ends the wave, and a cast that
/// plays out leaves the wave alive.
#[test]
#[ignore = "needs MVS_STORE"]
fn interruption_in_a_paused_cast() {
    let (stone, fault) = FLINT.split_at(FLINT.find("name = \"Fault\"").unwrap());
    let fault = fault.replace("frames = 32", "frames = 70").replace(
        "windows = {}",
        "windows = { palm = [3, 8] }\n[[moves.hits]]\nwindow = \"palm\"\nspheres = [[200, 40, 180]]\n\
         damage = 5\nbase = 10\nscaling = 0\nlaunch = [1, 1]\npause = 20\n",
    );
    let script = format!("{stone}{fault}");
    let mut w = build(Some("shaggy"), &script, false);
    cast(&mut w, "special");
    for _ in 0..42 {
        step(&mut w, "");
    }
    // Past the 40 frames of the move, still casting.
    assert!(w.fighter(w.players[0]).montages.montage.is_some());
    let mut stopped = w.clone();
    replay(&mut stopped, |w| w.fighter_mut(w.players[0]).montages.montage = None);
    step(&mut stopped, "");
    assert_eq!(count(&stopped), 0);
    for _ in 0..18 {
        step(&mut w, "");
    }
    assert!(w.fighter(w.players[0]).montages.montage.is_none());
    assert_eq!(count(&w), 1);
}
