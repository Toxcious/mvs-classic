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
const FLINT: &str = include_str!("../../../examples/lab-fighters/flint/moves/main.toml");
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
    let mut def = definition(script).unwrap();
    if def.needs_contacts() {
        def.resolve_contacts(&data, &mvs_data::ContactSources::read(&store).unwrap()).unwrap();
    }
    let mut w = mvs_sim::package::lab_world(data, 7, &setup, &[def]).unwrap();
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
            assert_eq!(w.fighter(w.players[1]).stats.damage, 7.);
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn projectile_pause_is_independent_of_owner_pause() {
    for (setting, expected) in [("", 0.), ("owner_pause = 8", 8.)] {
        let source = FLINT.replacen("pause = 0", "pause = 4", 1).replacen("at = 2", &format!("at = 2\n{setting}"), 1);
        let mut w = build(Some(ID), &source, false);
        cast(&mut w, "attack");
        let victim = w.players[1];
        for _ in 0..20 {
            step(&mut w, "");
            if w.fighter(victim).stats.damage > 0. {
                break;
            }
        }
        assert_eq!(w.fighter(victim).stats.damage, 7.);
        assert_eq!(w.fighter(victim).hit.hitpause, 4.);
        assert_eq!(w.fighter(w.players[0]).hit.hitpause, expected);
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
        ("at = 2", "at = 23", "at"),
        ("interval = 9", "interval = 0", "motion"),
        ("delay = 4", "delay = 32", "delay"),
        ("gravity = 0", "gravity = -1", "gravity"),
        ("radius = 28", "radius = 0", "radius"),
        ("damage = 7", "damage = -1", "damage"),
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

#[test]
#[ignore = "needs MVS_STORE"]
fn scaled_shot() {
    let script = FLINT.replace(
        "gravity = 0",
        "gravity = 100, gravity_delay_ms = 200, max_speed = 900, size_percent = 150, capsule = [12, 24]",
    );
    for foe in FOES {
        let mut w = build(foe, &script, false);
        let f = w.players[0];
        let cls = w.names.get("Buff_Perk_ProjectileSpeed_Small_C").unwrap();
        mvs_sim::combat::perks::give_perk_stack(&mut w, f, cls, 1).unwrap();
        let launch = mvs_sim::fighter::moves::projectile_speed_buffed(&mut w, f, 900.);
        assert!(launch > 900.);
        if foe.is_some() {
            let b = w.players[1];
            w.fighter_mut(b).body.x = -500.;
        }
        cast(&mut w, "attack");
        let p = w.actors.projectiles.iter().next().unwrap().1;
        assert_eq!((p.hit_radius, p.cap_r, p.cap_h), (42., 12., 24.));
        assert_eq!((p.vx, p.max_speed, p.vy), (launch, launch, 0.));
        for _ in 0..15 {
            step(&mut w, "");
        }
        let p = w.actors.projectiles.iter().next().unwrap().1;
        assert!(p.vy < 0. && p.vx < launch);
    }
}
#[test]
fn rejects_bad_flight() {
    for field in ["gravity_delay_ms = -1", "max_speed = -1", "size_percent = 0", "capsule = [30, 20]"] {
        let why = definition(&FLINT.replace("gravity = 0", &format!("gravity = 0, {field}"))).unwrap_err();
        assert!(why.contains(field.split_whitespace().next().unwrap()), "{why}");
    }
}

const BROOK: &str = include_str!("../../../examples/lab-fighters/brook/moves/main.toml");
#[test]
#[ignore = "needs MVS_STORE"]
fn contact_effects() {
    for foe in FOES {
        let base = build(foe, BROOK, false);
        for mode in ["ally", "enemy", "strike"] {
            let mut w = base.clone();
            let a = w.players[0];
            if foe.is_some() {
                let b = w.players[1];
                if mode == "ally" {
                    w.fighter_mut(b).team.team = w.fighter(a).team.team;
                    w.fighter_mut(b).stats.damage = 30.;
                }
                if mode == "strike" {
                    let body = &mut w.fighter_mut(b).body;
                    body.x = 105.;
                    body.prev_x = body.x;
                }
            }
            step(&mut w, if mode == "strike" { "special" } else { "attack" });
            for _ in 0..22 {
                step(&mut w, "");
            }
            if foe.is_none() {
                continue;
            }
            let b = w.players[1];
            let class = match mode {
                "ally" => "Buff_HealOverTime_C",
                "enemy" => "Buff_SlowDown_C",
                _ => "Buff_Weakened_C",
            };
            let effect = w
                .fighter(b)
                .buffs
                .buffs
                .iter()
                .find(|e| w.names.str(e.cls) == class)
                .unwrap_or_else(|| panic!("{foe:?} {mode}"));
            assert_eq!(effect.stacks, if mode == "strike" { 2. } else { 1. });
            assert!(effect.frames > 0.);
            if mode == "ally" {
                assert_eq!(effect.heal_amt, Some(2.));
                let p = w.actors.projectiles.iter().next().unwrap().1;
                assert_eq!(p.healed_allies.len(), 1);
                assert!(p.hit_set.is_empty());
                for _ in 0..60 {
                    step(&mut w, "");
                }
                assert!(w.fighter(b).stats.damage < 30.);
            }
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn contact_validation() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let sources = mvs_data::ContactSources::read(&store).unwrap();
    for class in ["Buff_Shaggy_ExtraHungry_C", "Buff_ScoobySnack_C", "Buff_HealOverTime_C", "Missing"] {
        let mut d = definition(&BROOK.replace("Buff_SlowDown_C", class));
        let why = match &mut d {
            Ok(d) => d.resolve_contacts(&data, &sources).unwrap_err(),
            Err(s) => s.clone(),
        };
        assert!(why.contains("class"), "{why}");
    }
    assert!(definition(BROOK).unwrap().validate_effects(&data).is_err());
    // Weakened decays by itself, a slow would stay for good.
    for (ms, field) in [("duration_ms = 1200", Some("duration_ms")), ("duration_ms = 3000", None)] {
        let mut d = definition(&BROOK.replace(ms, "duration_ms = 0")).unwrap();
        let why = d.resolve_contacts(&data, &sources).err();
        assert_eq!(why.is_some(), field.is_some(), "{why:?}");
        assert!(field.is_none_or(|f| why.as_ref().is_some_and(|w| w.contains(f))), "{why:?}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn multiple_pulse_shapes() {
    let script=FLINT.replace("kind = \"wave\", interval = 9, stride = 90",r#"kind = "pulses", interval = 9, stages = [[{offset=[-400,0],radius=45,hit={damage=3,base=0,scaling=0,launch=[1,1],pause=0}},{offset=[180,0],radius=95,hit={damage=6,base=200,scaling=60,launch=[1,2],pause=0}}]]"#).replace("delay = 4","delay = 0");
    assert!(definition(&script.replace("radius=95", "radius=0")).unwrap_err().contains("stages[0][1]"));
    let delayed = script.replace("delay = 0", "delay = 8");
    let mut w = build(Some(ID), &delayed, false);
    cast(&mut w, "special");
    assert_eq!(w.fighter(w.players[1]).stats.damage, 0.);
    for _ in 0..10 {
        step(&mut w, "");
    }
    assert_eq!(w.fighter(w.players[1]).stats.damage, 6.);
    for foe in FOES {
        let mut w = build(foe, &script, false);
        cast(&mut w, "special");
        if foe.is_some() {
            assert_eq!(w.fighter(w.players[1]).stats.damage, 6., "{foe:?}");
        }
        for _ in 0..15 {
            step(&mut w, "");
        }
        assert_eq!(count(&w), 1);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn transfer_and_burst() {
    let script = FLINT
        .replace("name = \"Fault\"", "name = \"Fault\"\nteleport = { at=1, range=600, travel_ms=180, offset=[0,80] }")
        .replace("socket = \"feet\"", "socket = \"root\"\nspend_rage = true")
        .replace("offset = [100, 25]", "offset = [0, 0]")
        .replace("delay = 4", "delay = 0")
        .replace("kind = \"wave\", interval = 9, stride = 90", "kind = \"attached\", activate=12, detach=23");
    for (field, bad) in
        [("range", "range=0"), ("travel_ms", "travel_ms=0"), ("activate", "activate=1"), ("detach", "detach=44")]
    {
        let start = script.find(&format!("{field}=")).unwrap();
        let end = script[start..].find([',', ' ']).unwrap() + start;
        let msg = definition(&script.replace(&script[start..end], bad)).unwrap_err();
        assert!(msg.contains(field), "{field}: {msg}");
    }
    for foe in FOES {
        for near in [false, true] {
            let mut w = build(foe, &script, false);
            let f = w.players[0];
            if let Some(&v) = w.players.get(1) {
                w.fighter_mut(v).team.team = w.fighter(f).team.team;
                if !near {
                    w.fighter_mut(v).body.x = 900.;
                }
            }
            w.fighter_mut(f).rage.rage_enabled = true;
            for t in 0..28 {
                step(&mut w, if t == 0 { "special" } else { "" });
                let a = w.fighter(f);
                if t == 1 {
                    assert_eq!(a.team.ally.buff > 0., near && foe.is_some());
                }
                assert_eq!(a.rage.rage_enabled, t < 2, "{t}");
                let actor = w.actors.projectiles.iter().find(|(_, p)| !p.dead).map(|(_, p)| p);
                assert_eq!(actor.is_some(), (2..23).contains(&t), "{t}");
                if let Some(p) = actor {
                    assert!(p.attached);
                    assert_eq!(p.x, a.body.x);
                    assert_eq!(p.activated, t >= 12, "{t}");
                    assert_eq!(p.hit_on, t >= 13, "{t}");
                }
            }
            assert_eq!(w.fighter(f).team.ally.reached, near && foe.is_some());
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn landing_stops_only_bound_casts() {
    for stop in [true, false] {
        let script = FLINT
            .replacen("air = false", &format!("air = true\nstop_on_solid_landing = {stop}"), 1)
            // Isolate interruption from swept surface and enemy contacts.
            .replace("hit = true, ground = true, wall = true", "interruption = true")
            .replace("velocity = [900, 0]", "velocity = [-900, 0]");
        for foe in FOES {
            let mut w = build(foe, &script, false);
            let f = w.players[0];
            mvs_sim::fighter::set_grounded(&mut w, f, false);
            w.fighter_mut(f).body.y += 12.;
            cast(&mut w, "attack");
            assert!(!w.fighter(f).body.on_floor);
            for _ in 0..3 {
                step(&mut w, "");
            }
            assert!(w.fighter(f).body.on_floor);
            assert_eq!(w.fighter(f).montages.montage.is_none(), stop, "{foe:?}");
            assert_eq!(count(&w), usize::from(!stop), "{foe:?}");
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn extreme_hit_stays_finite() {
    let source = FLINT
        .replace("damage = 7", "damage = 65535")
        .replace("base = 340", "base = 65535")
        .replace("scaling = 60", "scaling = 65535")
        .replace("launch = [1, 1]", "launch = [65535,65535]")
        .replace("heal_ally = 3", "heal_ally = 255");
    let mut w = build(Some(ID), &source, false);
    let victim = w.players[1];
    let mut connected = false;
    for tick in 0..180 {
        step(&mut w, if tick == 0 { "attack" } else { "" });
        let p = w.fighter(victim);
        connected |= p.stats.damage > 0. || p.life.dead > 0.;
        let b = &p.body;
        assert!([b.x, b.y, b.vx, b.vy, p.stats.damage].iter().all(|v| v.is_finite()));
        if p.life.dead > 0. {
            break;
        }
        assert!(b.x.abs() < 1_000_000. && b.y.abs() < 1_000_000.);
    }
    assert!(connected);
}

#[test]
fn long_moves_and_large_profiles() {
    let profile = Profile {
        speed: 65535.,
        jump: 65535.,
        jumps: 255,
        radius: 180.,
        half_height: 410.,
        crouched_half: 220.,
        ..Default::default()
    };
    let source = FLINT
        .replace("frames = 22", "frames = 65535")
        .replace("radius = 28", "radius = 300")
        .replace("velocity = [900, 0]", "velocity = [32767, -32768]")
        .replace("gravity = 0", "gravity = 65535, size_percent = 700")
        .replace("pause = 0", "pause = 65535");
    Definition::new(ID, profile).unwrap().with_moves(&source).unwrap();
    let moves = (0..100)
        .map(|i| FLINT.replace("Skip", &format!("Skip{i}")).replace("Fault", &format!("Fault{i}")))
        .collect::<Vec<_>>()
        .join("\n");
    definition(&moves).unwrap();
    let over = (0..513)
        .map(|i| {
            format!(
                r#"[[moves]]
name="N{i}"
button="attack"
direction="up"
slot="FullBody"
air=true
frames=2
windows={{}}
throw=1
"#
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(definition(&over).unwrap_err().contains("512"));
}

#[test]
fn rejects_bad_flight_curves() {
    let key = "{ age = 10, speed_percent = 50, size_percent = 200 }";
    let too_many = (1..=33).map(|i| key.replace("age = 10", &format!("age = {i}"))).collect::<Vec<_>>().join(",");
    for keys in [
        String::new(),
        too_many,
        format!("{key},{key}"),
        key.replace("10", "0"),
        key.replace("10", "90"),
        key.replace("50", "0"),
        key.replace("200", "1001"),
    ] {
        let script = FLINT.replace("gravity = 0", &format!("gravity = 0, curve = [{keys}]"));
        assert!(definition(&script).unwrap_err().contains("curve"));
    }
    for field in
        ["gravity = 1", "gravity = 0, aim = { degrees = [-30, 30], live = true }", "gravity = 0, size_percent = 1001"]
    {
        let script = FLINT.replace("gravity = 0", &format!("{field}, curve = [{key}]"));
        assert!(definition(&script).unwrap_err().contains("curve"));
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn flight_curve_scales_live_motion_and_shapes() {
    use mvs_sim::actors::projectile::{capsule_half_height, capsule_radius};
    let script = FLINT.replace("[900, 0]", "[-900, 0]").replace("gravity = 0",
        "gravity = 0, capsule = [12, 24], curve = [{ age = 4, speed_percent = 100, size_percent = 100 }, { age = 12, speed_percent = 20, size_percent = 200 }]");
    let mut w = build(None, &script, false);
    cast(&mut w, "attack");
    for _ in 0..18 {
        let p = w.actors.projectiles.iter().next().unwrap().1;
        // The parent advances age after prepare and before the movement sweep.
        let fraction = (p.age - 1 - 4).clamp(0, 8);
        let x = f32::from(u8::try_from(fraction).unwrap()) / 8.;
        let scale = 1. + x;
        assert!((p.vx + 900. - 720. * x).abs() < 0.01, "{} {}", p.age, p.vx);
        assert!((p.hit_radius - 28. * scale).abs() < 0.001);
        assert!((p.hurt_radius - 28. * scale).abs() < 0.001);
        assert_eq!(capsule_radius(p), 12. * scale);
        assert_eq!(capsule_half_height(p), 24. * scale);
        step(&mut w, "");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn growing_shot_hits_once_without_travelling() {
    let script = FLINT.replace("[900, 0]", "[0, 0]").replace("hit = true", "hit = false")
        .replace("ground = true", "ground = false")
        .replace("gravity = 0", "gravity = 0, curve = [{ age = 8, speed_percent = 100, size_percent = 100 }, { age = 20, speed_percent = 100, size_percent = 1000 }]");
    let mut w = build(Some(ID), &script, false);
    let b = w.players[1];
    cast(&mut w, "attack");
    let start = w.actors.projectiles.iter().next().unwrap().1.x;
    for _ in 0..5 {
        step(&mut w, "");
    }
    assert_eq!(w.fighter(b).stats.damage, 0.);
    let mut hit = false;
    for _ in 0..20 {
        step(&mut w, "");
        let p = w.actors.projectiles.iter().next().unwrap().1;
        assert_eq!(p.x, start);
        if w.fighter(b).stats.damage > 0. {
            if !hit {
                assert_eq!(w.fighter(b).stats.damage, 7.);
            }
            hit = true;
        }
        if hit {
            assert!(p.hit_set.contains(&w.fighter(b).id));
        }
    }
    assert!(hit);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn package_timed_status_and_elements() {
    let moves = BROOK.replace("Buff_SlowDown_C\"", "Syrup\", speed_percent=70");
    let mut w = build(Some("shaggy"), &moves, false);
    let status = |w: &World| {
        w.fighter(w.players[1]).buffs.buffs.iter().any(|e| w.names.str(e.cls) == "@status.mod.example.flint.Syrup")
    };
    step(&mut w, "attack");
    for _ in 0..22 {
        step(&mut w, "");
    }
    assert!(status(&w));
    for _ in 0..90 {
        step(&mut w, "");
    }
    assert!(!status(&w));
    for element in ["fire", "ice", "electric", "confetti"] {
        let mut w = build(Some(ID), &BROOK.replace("Buff_SlowDown_C", element), false);
        step(&mut w, "attack");
        for _ in 0..22 {
            step(&mut w, "");
        }
        assert!(w.fighter(w.players[1]).stats.damage > 0., "{element}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn arm_on_move_allows_a_same_tick_trade() {
    // The shot spawns overlapping the second player as their own swing starts.
    // Deferring the overlap to the projectile pass lets both attacks connect.
    let moves = r#"
[[moves]]
name = "Cast"
button = "attack"
air = false
direction = "neutral"
slot = "FullBody"
frames = 22
windows = {}
[[moves.actors]]
at = 4
offset = [110, 0]
frames = 20
radius = 30
motion = { kind = "shot", velocity = [600, 0], gravity = 0 }
hit = { damage = 7, base = 340, scaling = 60, launch = [1, 1], pause = 4 }
end = { hit = true }

[[moves]]
name = "Swing"
button = "special"
air = false
direction = "neutral"
slot = "FullBody"
frames = 22
windows = { strike = [4, 8] }
hits = [{ window = "strike", spheres = [[110, 0, 40]], damage = 3, base = 450, scaling = 80, launch = [1, 1], pause = 4 }]
"#;
    for (setting, taken) in [("", 0.), (", arm_on_move = true", 3.)] {
        let source = moves.replace("gravity = 0", &format!("gravity = 0{setting}"));
        let mut w = build(Some(ID), &source, false);
        let [a, b] = [w.players[0], w.players[1]];
        let body = &mut w.fighter_mut(b).body;
        body.x = 120.;
        body.prev_x = 120.;
        for i in 0..5 {
            let mut input = [InputState::default(); 2];
            input[0].attack = i == 0;
            input[1].special = i == 0;
            replay(&mut w, |w| w.step(&input));
            assert_eq!(w.fighter(a).stats.damage, if i == 4 { taken } else { 0. }, "{setting}, tick {i}");
            assert_eq!(w.fighter(b).stats.damage, if i == 4 { 7. } else { 0. }, "{setting}, tick {i}");
        }
    }
}
