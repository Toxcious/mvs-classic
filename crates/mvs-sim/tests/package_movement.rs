//! Exercise movement through actual notify dispatch in the offline Lab.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World,
    fighter::{self, anim, moves},
    package::Definition,
    setup::MatchPlayer,
    state::hash_of,
    world::{blast, reset},
};
use std::sync::Arc;
const ID: &str = "mod.test.motion";
const NAME: &str = "@mod.test.motion.Glide";
const MOVE: &str = r#"
[[moves]]
name="Glide"
air=false
button="attack"
direction="neutral"
slot="FullBody"
frames=20
windows={ run=[1,16], impulse=[1,2], end=[3,9] }
movement=[
 {kind="move",window="run",distance=[120,0],finish="keep"},
 {kind="fly",window="run"},
 {kind="gravity",window="run",scale=-1},
 {kind="friction",window="run",multiplier=2},
 {kind="edge",window="run"},
 {kind="control",window="run",value=2}
]
"#;

fn definition(script: &str) -> Result<Definition, String> {
    Definition::new(ID, Default::default())?.with_moves(script)
}
fn world(script: &str) -> World {
    world_with(definition(script).unwrap())
}
fn world_with(definition: Definition) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let p = MatchPlayer { character: Some(ID.into()), ..Default::default() };
    let setup = MatchSetup { players: vec![p.clone(), p], ..Default::default() };
    let mut w = mvs_sim::package::lab_world(data, 7, &setup, &[definition]).unwrap();
    for _ in 0..90 {
        w.step(&[InputState::default(); 2]);
    }
    w
}
fn replay(w: &mut World, act: impl Fn(&mut World)) {
    let mut copy = w.clone();
    act(w);
    act(&mut copy);
    assert_eq!(hash_of(w), hash_of(&copy));
}
fn tick(w: &mut World, attack: bool) {
    let inputs = [InputState { attack, ..Default::default() }, InputState::default()];
    replay(w, |w| w.step(&inputs));
}
fn clean(w: &World) {
    let f = w.fighter(w.players[0]);
    assert_eq!(f.moves.gravity_mod_count, 0);
    assert!(!f.platforms.no_walk_off_ledges);
    assert!(f.moves.move_cmds.is_empty());
    assert!(f.moves.friction.as_ref().is_none_or(|s| s.mods.is_empty()));
    assert_ne!(f.air.air_control, 2.);
    assert!(!f.moves.flying);
}
#[test]
fn conflicts_name_both_writers() {
    let e = definition(&MOVE.replace("kind=\"edge\"", "kind=\"fly\"")).unwrap_err();
    assert!(e.contains("movement[1]") && e.contains("movement[4]"), "{e}");
    assert!(definition(&MOVE.replace("scale=-1", "scale=-1000001")).is_err());
}
#[test]
#[ignore = "needs MVS_STORE"]
fn exits() {
    let mut w = world(MOVE);
    let f = w.players[0];
    for i in 0..4 {
        tick(&mut w, i == 0);
    }
    let a = w.fighter(f);
    assert_eq!(a.moves.gravity_mod_count, 1);
    assert!(a.platforms.no_walk_off_ledges);
    assert!(a.moves.flying);
    assert_eq!(a.moves.move_cmds.len(), 1);
    assert_eq!(a.air.air_control, 2.);
    assert_eq!(a.moves.friction.as_ref().unwrap().mods.len(), 1);
    for route in 0..6 {
        let mut x = w.clone();
        replay(&mut x, |x| match route {
            0 => anim::stop_montage(x, f, None, None),
            1 => {
                x.fighter_mut(f).hit.kb_mode = true;
                anim::stop_montage(x, f, None, None);
                assert!(x.fighter(f).hit.kb_mode);
            }
            2 => moves::wall_slide_on(x, f),
            3 => {
                x.fighter_mut(f).body.x = 100000.;
                blast::check_blast(x, f);
                assert!(x.fighter(f).life.dead > 0.);
            }
            4 => reset::reset(x),
            _ => {
                moves::land(x, f);
                anim::stop_montage(x, f, None, None);
                assert!(x.fighter(f).body.on_floor);
            }
        });
        clean(&x);
    }
    for _ in 4..23 {
        tick(&mut w, false);
    }
    clean(&w);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn stop_on_departure() {
    let mut w = world(&MOVE.replace("frames=20", "frames=20\non_leave=\"stop\""));
    for i in 0..5 {
        tick(&mut w, i == 0);
    }
    clean(&w);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn gravity_tracks_store_notify() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::char_data(&store, "shaggy").unwrap();
    let source = data
        .fighter
        .montages
        .values()
        .flat_map(|m| &m.notifies)
        .find(|n| n.cls == "AnimNotify_SetGravity_C" && n.p.contains_key("NewGravityScale"))
        .unwrap();
    let scale = source.p["NewGravityScale"].as_f64().unwrap();
    let mut w = world(&MOVE.replace("scale=-1", &format!("scale={scale}")));
    let mut native = w.clone();
    let data = Arc::make_mut(&mut native.data);
    let m = Arc::make_mut(&mut data.chars[ID]).fighter.montages.get_mut(NAME).unwrap();
    let row = m.notifies.iter_mut().find(|n| n.cls == source.cls).unwrap();
    // Same profile and timing, substitute the complete native property bag.
    row.p.clone_from(&source.p);
    for i in 0..32 {
        tick(&mut w, i == 0);
        tick(&mut native, i == 0);
        assert_eq!(hash_of(&w), hash_of(&native), "tick {i}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn launch_clamp_retain_and_distance_extremes() {
    let prefix = MOVE.split("movement=").next().unwrap();
    let script = |body: &str| format!("{prefix}movement=[{{window=\"run\",{body}}}]");
    for (body, expected) in [
        ("kind=\"launch\",velocity=[0,0]", 0.1),
        ("kind=\"launch\",velocity=[0,900]", 900.),
        ("kind=\"clamp\",min=[0,350],max=[0,400]", 350.),
    ] {
        let mut w = world(&script(body));
        tick(&mut w, true);
        tick(&mut w, false);
        let x = w.fighter(w.players[0]);
        assert_eq!(x.moves.net.as_ref().or(x.moves.impulse.as_ref()).unwrap().vy, expected);
    }
    let mut w = world(&script("kind=\"retain\",distance=[100,0]"));
    let f = w.players[0];
    tick(&mut w, true);
    let mut from_rest = w.clone();
    tick(&mut from_rest, false);
    assert!(from_rest.fighter(f).moves.move_cmds.is_empty());
    w.fighter_mut(f).body.vx = 1000.;
    tick(&mut w, false);
    assert_eq!(w.fighter(f).moves.move_cmds.len(), 1);
    replay(&mut w, |w| anim::stop_montage(w, f, None, None));
    clean(&w);
    let mut w = world(&script("kind=\"move\",distance=[1000000,1000000]").replace("run=[1,16]", "run=[1,2]"));
    for i in 0..10 {
        tick(&mut w, i == 0);
        let b = &w.fighter(w.players[0]).body;
        assert!(b.x.is_finite() && b.y.is_finite());
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn air_cancel_closes_ground_windows() {
    let script = format!(
        r#"{MOVE}
cancels=[{{window="end",target="Land"}}]
[[moves]]
name="Land"
air=true
button="attack"
direction="neutral"
slot="FullBody"
frames=22
windows={{fall=[1,2]}}
movement=[{{kind="launch",window="fall",velocity=[0,-80]}}]
"#
    );
    let mut w = world(&script);
    for i in 0..11 {
        tick(&mut w, i == 0 || i == 5);
    }
    let f = w.fighter(w.players[0]);
    let m = f.montages.montage.as_ref().unwrap();
    assert_eq!(w.names.str(m.montage.name), "@mod.test.motion.Land");
    clean(&w);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn aim_samples_and_steers() {
    for live in [true, false] {
        let mut w =
            world(&MOVE.replace("finish=\"keep\"", &format!("aim={{degrees=[-180,180],neutral=0,live={live}}}")));
        tick(&mut w, true);
        tick(&mut w, false);
        let f = w.players[0];
        let initial = w.fighter(f).moves.move_cmds[0].vx;
        assert!(initial.abs() > 100.);
        for _ in 0..3 {
            replay(&mut w, |w| w.step(&[InputState { y: 1., ..Default::default() }, InputState::default()]));
        }
        let c = &w.fighter(f).moves.move_cmds[0];
        if live {
            assert!(c.vx.abs() < 0.01 && (c.vy - initial.abs()).abs() < 0.01);
        } else {
            assert_eq!(c.vx, initial);
        }
    }
}

/// Use a real Hitframe to preempt the cast, before and after the
/// interruption's authoritative launch. Flight must not erase the hit.
#[test]
#[ignore = "needs MVS_STORE"]
fn interrupted_by_hit() {
    let script = format!(
        r#"{MOVE}
[[moves]]
name="Break"
air=false
button="special"
direction="neutral"
slot="FullBody"
frames=22
windows={{strike=[3,6]}}
hits=[{{window="strike",spheres=[[100,15,120]],damage=8,base=500,scaling=60,launch=[1,1],pause=2}}]
"#
    );
    let mut w = world(&script);
    let [a, b] = [w.players[0], w.players[1]];
    for (f, x, d) in [(a, 0., 1.), (b, 140., -1.)] {
        let body = &mut w.fighter_mut(f).body;
        body.x = x;
        body.prev_x = x;
        body.facing_dir = d;
    }
    for i in 0..12 {
        let inputs =
            [InputState { attack: i == 0, ..Default::default() }, InputState { special: i == 0, ..Default::default() }];
        replay(&mut w, |w| w.step(&inputs));
        if i == 2 {
            assert!(w.fighter(a).moves.flying);
        }
    }
    assert!(w.fighter(a).stats.damage > 0.);
    clean(&w);
    assert!(w.fighter(a).body.vy > 0.);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn landing_is_optional_after_ground_launch() {
    for policy in ["stop", "continue"] {
        let prefix = MOVE.split("movement=").next().unwrap();
        let script = format!(
            r#"{prefix}on_land="{policy}"
movement=[
 {{window="impulse",kind="launch",velocity=[0,180]}},
 {{window="run",kind="control",value=2}}
]
"#
        );
        let mut w = world(&script);
        let f = w.players[0];
        let mut left = false;
        for i in 0..15 {
            tick(&mut w, i == 0);
            let fighter = w.fighter(f);
            if !fighter.body.on_floor {
                left = true;
            } else if left {
                assert_eq!(fighter.air.air_control == 2., policy == "continue");
                break;
            }
        }
        assert!(left && w.fighter(f).body.on_floor);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn store_clamp_matches_both_facings() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::char_data(&store, "shaggy").unwrap();
    let source = data
        .fighter
        .montages
        .values()
        .flat_map(|m| &m.notifies)
        .find(|n| {
            n.cls == "AnimNotify_LaunchSelf_C"
                && matches!(n.p.get("SpeedClamp"), Some(mvs_data::Value::Bool(true)))
                && !matches!(n.p.get("LaunchOnHit"), Some(mvs_data::Value::Bool(true)))
                && n.p.contains_key("SpeedClampMin")
                && n.p.contains_key("SpeedClampMax")
        })
        .unwrap();
    let vector = |key: &str| {
        let p = source.p[key].as_obj().unwrap();
        [p["X"].as_f64().unwrap(), p["Y"].as_f64().unwrap()]
    };
    let prefix = MOVE.split("movement=").next().unwrap();
    let script = format!(
        r#"{prefix}movement=[{{kind="clamp",window="impulse",min={:?},max={:?}}}]"#,
        vector("SpeedClampMin"),
        vector("SpeedClampMax")
    );
    let mut w = world(&script);
    let mut native = w.clone();
    let data = Arc::make_mut(&mut native.data);
    let m = Arc::make_mut(&mut data.chars[ID]).fighter.montages.get_mut(NAME).unwrap();
    let row = m.notifies.iter_mut().find(|n| n.cls == source.cls).unwrap();
    row.p.clone_from(&source.p);
    for i in 0..32 {
        let input = [InputState { attack: i == 0, ..Default::default() }; 2];
        w.step(&input);
        native.step(&input);
        assert_eq!(hash_of(&w), hash_of(&native), "tick {i}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn spot_dodge_avoids_palm_and_expires() {
    let mut base = world(include_str!("../../../examples/lab-fighters/cairn/moves/main.toml"));
    let [a, b] = [base.players[0], base.players[1]];
    for (id, x, facing) in [(a, 0., 1.), (b, 105., -1.)] {
        let body = &mut base.fighter_mut(id).body;
        body.x = x;
        body.prev_x = x;
        body.facing_dir = facing;
    }
    for dodge in [false, true] {
        let mut w = base.clone();
        for frame in 0..60 {
            let input = [
                InputState { attack: frame == 0, ..Default::default() },
                InputState { dodge: dodge && frame == 2, ..Default::default() },
            ];
            replay(&mut w, |w| w.step(&input));
            if frame == 4 {
                assert!(!w.fighter(a).montages.active_hits.is_empty());
                assert_eq!(fighter::invulnerable(&w, b), dodge);
            }
        }
        assert_eq!(w.fighter(b).stats.damage, if dodge { 0. } else { 7. });
        assert!(!fighter::invulnerable(&w, b));
        assert!(!w.fighter(b).evade.evading);
    }
}

#[test]
fn spot_dodge_frames_are_bounded() {
    for frames in [0, 26, 27, 40, 120, 121, 255] {
        let profile = mvs_sim::package::Profile { spot_dodge_frames: Some(frames), ..Default::default() };
        assert_eq!(Definition::new(ID, profile).is_ok(), (27..=120).contains(&frames));
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn spot_dodge_tail_delays_repeat_without_extending_protection() {
    let profile = mvs_sim::package::Profile { spot_dodge_frames: Some(40), ..Default::default() };
    let def = Definition::new(ID, profile).unwrap().with_moves(MOVE).unwrap();
    let mut w = world_with(def);
    let mut normal = world(MOVE);
    let id = w.players[0];
    dodge_once(&mut w, 0., 0.);
    dodge_once(&mut normal, 0., 0.);
    // A direct input advances the montage immediately. A dodge buffered
    // through a branch can instead begin advancing on a later step.
    for elapsed in 1..=33 {
        tick(&mut w, false);
        tick(&mut normal, false);
        assert_eq!(fighter::invulnerable(&w, id), fighter::invulnerable(&normal, normal.players[0]));
        if elapsed == 21 || elapsed == 32 {
            let mut early = w.clone();
            dodge_once(&mut early, 0., 0.);
            assert!(!fighter::invulnerable(&early, id), "repeat at {}", elapsed + 1);
            if elapsed == 21 {
                let mut control = normal.clone();
                dodge_once(&mut control, 0., 0.);
                assert!(fighter::invulnerable(&control, control.players[0]));
            }
        }
    }
    dodge_once(&mut w, 0., 0.);
    assert!(fighter::invulnerable(&w, id));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn spot_dodge_cancel_is_opt_in() {
    for enabled in [false, true] {
        let source = format!("{MOVE}allow_from_spot_dodge={enabled}\n");
        let mut w = world(&source);
        let id = w.players[0];
        dodge_once(&mut w, 0., 0.);
        for _ in 0..4 {
            tick(&mut w, false);
        }
        tick(&mut w, true);
        let m = w.fighter(id).montages.montage.as_ref().unwrap();
        assert_eq!(w.names.str(m.montage.name) == NAME, enabled);
    }
    let air = MOVE.replace("air=false", "air=true");
    assert!(definition(&format!("{air}allow_from_spot_dodge=true\n")).is_err());
}

fn dodge_once(w: &mut World, x: f32, y: f32) {
    let input = [InputState { x, y, dodge: true, ..Default::default() }, InputState::default()];
    replay(w, |w| w.step(&input));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn ground_dodge_moves_both_ways_and_recovers() {
    let base = world(MOVE);
    let id = base.players[0];
    let start = base.fighter(id).body.x;
    for x in [-1., 1.] {
        let mut w = base.clone();
        dodge_once(&mut w, x, 0.);
        assert!(w.fighter(id).evade.evading);
        assert!(w.fighter(id).evade.evade_count > base.fighter(id).evade.evade_count);
        assert!(fighter::invulnerable(&w, id));
        for _ in 0..8 {
            tick(&mut w, false);
        }
        assert!((w.fighter(id).body.x - start) * x > 10., "direction {x}");
        for _ in 0..50 {
            tick(&mut w, false);
        }
        assert_eq!(w.fighter(id).air.air_evades, 0);
        assert!(!w.fighter(id).evade.evading);
        assert!(!fighter::invulnerable(&w, id));
        clean(&w);
        tick(&mut w, true);
        let montage = w.fighter(id).montages.montage.as_ref().unwrap();
        assert_eq!(w.names.str(montage.montage.name), NAME);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn air_dodge_directions_limit_and_landing() {
    let mut base = world(MOVE);
    let id = base.players[0];
    fighter::set_grounded(&mut base, id, false);
    let body = &mut base.fighter_mut(id).body;
    body.y += 400.;
    body.prev_y = body.y;
    let (x0, y0) = (body.x, body.y);
    // One air dodge left. A diagonal must carry the fighter along both axes.
    base.fighter_mut(id).air.air_evades = 1;
    for x in [-1., 0., 1.] {
        for y in [-1., 0., 1.] {
            let mut w = base.clone();
            dodge_once(&mut w, x, y);
            assert!(w.fighter(id).evade.evading, "air dodge ({x}, {y})");
            assert!(fighter::invulnerable(&w, id));
            assert_eq!(w.fighter(id).air.air_evades, 2);
            for _ in 0..6 {
                tick(&mut w, false);
            }
            let b = &w.fighter(id).body;
            assert!(x == 0. || (b.x - x0) * x > 0., "air dodge ({x}, {y}) x");
            assert!(y == 0. || (b.y - y0) * y > 0., "air dodge ({x}, {y}) y");
        }
    }
    base.fighter_mut(id).air.air_evades = 2;
    let spent = base.fighter(id).evade.evade_count;
    dodge_once(&mut base, 1., 0.);
    assert!(!base.fighter(id).evade.evading);
    assert!(!fighter::invulnerable(&base, id));
    assert_eq!(base.fighter(id).air.air_evades, 2);
    assert_eq!(base.fighter(id).evade.evade_count, spent);
    for _ in 0..90 {
        tick(&mut base, false);
    }
    assert!(fighter::grounded(&base, id));
    assert_eq!(base.fighter(id).air.air_evades, 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn dodge_cancel_requires_an_authored_window() {
    // Palm has an attack link on frames [12, 21). Keep the attack locked
    // without an explicit dodge link, even while the other link is open.
    let palm = include_str!("../../../examples/lab-fighters/cairn/moves/main.toml");
    let linked = palm.replace("target = \"Palm\"", "target = \"@dodge\"");
    for (script, press, allowed) in [(palm, 15, false), (linked.as_str(), 15, true), (linked.as_str(), 22, false)] {
        let mut w = world(script);
        let id = w.players[0];
        let mut evaded = false;
        for frame in 0..24 {
            let input = InputState { attack: frame == 0, dodge: frame == press, ..Default::default() };
            replay(&mut w, |w| w.step(&[input, InputState::default()]));
            if w.fighter(id).evade.evading {
                assert!(frame >= press && allowed);
                if !evaded {
                    assert!(fighter::invulnerable(&w, id));
                }
                evaded = true;
            } else if !evaded {
                let m = w.fighter(id).montages.montage.as_ref().unwrap();
                assert_eq!(w.names.str(m.montage.name), "@mod.test.motion.Palm");
            }
        }
        assert_eq!(evaded, allowed, "dodge at frame {press}");
    }
}

const ROSTER: [&str; 23] = [
    "shaggy",
    "morty",
    "irongiant",
    "wonderwoman",
    "harley",
    "superman",
    "lebron",
    "arya",
    "batman",
    "creature",
    "blackadam",
    "bugs",
    "rick",
    "taz",
    "steven",
    "garnet",
    "finn",
    "jake",
    "tomandjerry",
    "velma",
    "marvin",
    "stripe",
    "gizmo",
];

/// Match the window and body on both sides. Take the vector, scalar
/// and stop policy from the imported class on the reference side.
#[test]
#[ignore = "needs MVS_STORE"]
fn store_movement_rows() {
    use mvs_data::{Value, fighter::Notify};
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut cases = std::collections::BTreeMap::new();
    for fighter in ROSTER {
        let data = mvs_data::char_data(&store, fighter).unwrap();
        for n in data.fighter.montages.values().flat_map(|m| &m.notifies) {
            let has = |k: &str| n.p.get(k).and_then(Value::as_bool) == Some(true);
            let number = |k: &str| n.p.get(k).and_then(Value::as_f64).unwrap_or(0.);
            let mut props = n.p.clone();
            let (kind, extra) = match n.cls.as_str() {
                "AnimNotify_SetFlyingMoveMode_C" => ("fly", String::new()),
                "AnimNotify_StopWalkOffEdge_C" => ("edge", String::new()),
                "AnimNotify_SetAirControl_C" => ("control", format!(",value={}", number("NewAirControl"))),
                "AnimNotify_SetGroundFriction_C" => {
                    // Use the package's private modifier key on both pawns.
                    props.insert("Modify Name".into(), Value::Str(NAME.into()));
                    ("friction", format!(",multiplier={}", number("Friction Mult")))
                }
                "AnimNotify_MoveCommand_C" | "AnimNotify_RetainVelocityMoveCommand_C" => {
                    let Some(v) = n.p.get("MoveVector").and_then(Value::as_obj) else { continue };
                    let (Some(x), Some(y)) = (v.get("X").and_then(Value::as_f64), v.get("Y").and_then(Value::as_f64))
                    else {
                        continue;
                    };
                    if [x, y] == [0., 0.] {
                        continue;
                    }
                    let retain = n.cls == "AnimNotify_RetainVelocityMoveCommand_C";
                    let key = if retain { "Stop on End" } else { "StopOnEnd" };
                    let stop = n.p.get(key).and_then(Value::as_bool).unwrap_or(!retain);
                    let finish = if stop { "stop" } else { "keep" };
                    // Isolate translation of the command. Do not copy
                    // evasion, wall skate or fighter steering options.
                    props.retain(|k, _| k == "MoveVector" || k == key);
                    (if retain { "retain" } else { "move" }, format!(",distance=[{x},{y}],finish=\"{finish}\""))
                }
                "AnimNotify_LaunchSelf_C" if !has("SpeedClamp") && !has("LaunchOnHit") => {
                    let Some(v) = n.p.get("LaunchDirection").and_then(Value::as_obj) else { continue };
                    let (Some(y), Some(z)) = (v.get("Y").and_then(Value::as_f64), v.get("Z").and_then(Value::as_f64))
                    else {
                        continue;
                    };
                    if [y, z] == [0., 0.] || v.get("X").and_then(Value::as_f64).unwrap_or(0.) != 0. {
                        continue;
                    }
                    // Match immediate axis replacement, without fast-fall.
                    props.retain(|k, _| k == "LaunchDirection");
                    props.insert("XYOverride".into(), Value::Bool(true));
                    props.insert("ZOverride".into(), Value::Bool(true));
                    ("launch", format!(",velocity=[{y},{z}]"))
                }
                _ => continue,
            };
            cases.entry(kind).or_insert_with(|| (extra, Notify { p: props, ..n.clone() }));
        }
        if cases.len() == 7 {
            break;
        }
    }
    assert_eq!(cases.len(), 7, "store classes found {:?}", cases.keys());
    for (kind, (extra, source)) in cases {
        let prefix = MOVE.split("movement=").next().unwrap();
        let mut w = world(&format!(r#"{prefix}movement=[{{kind="{kind}",window="run"{extra}}}]"#));
        let mut native = w.clone();
        let data = Arc::make_mut(&mut native.data);
        let m = Arc::make_mut(&mut data.chars[ID]).fighter.montages.get_mut(NAME).unwrap();
        let row = m
            .notifies
            .iter_mut()
            .find(|r| r.cls == source.cls || r.cls == "@package.fly" || r.cls == "@package.retain")
            .unwrap();
        row.p = source.p;
        row.cls = source.cls;
        for i in 0..24 {
            if i == 1 && kind == "retain" {
                for sim in [&mut w, &mut native] {
                    let f = sim.players[0];
                    sim.fighter_mut(f).body.vx = 1000.;
                }
            }
            tick(&mut w, i == 0);
            tick(&mut native, i == 0);
            if kind == "retain" {
                // Native retains have no end key. Check motion during
                // the shared interval, the keyed interruption separately.
                if i == 1 {
                    assert_eq!(w.fighter(w.players[0]).moves.move_cmds.len(), 1);
                }
                if i < 16 {
                    let body = |w: &World| {
                        let b = &w.fighter(w.players[0]).body;
                        [b.x, b.y, b.vx, b.vy]
                    };
                    assert_eq!(body(&w), body(&native), "retain tick {i}");
                }
            } else {
                assert_eq!(hash_of(&w), hash_of(&native), "{kind} tick {i}");
            }
        }
        clean(&w);
    }
}
