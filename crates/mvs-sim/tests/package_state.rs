//! Replay every transition through the rollback ring, including delayed contacts.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World,
    chars::CharState,
    package::{Definition, Reading, inspect},
    setup::MatchPlayer,
    snapshot::SnapshotRing,
    state::hash_of,
    world::{blast, flow, reset},
};
use serde_json::{Value, json};
const ID: &str = "mod.example.pip";
const PIP: &str = include_str!("../../../examples/lab-fighters/pip/moves/main.toml");
fn manifest() -> Value {
    serde_json::from_slice(
        &mvs_fighter_format::author::header_text(include_str!("../../../examples/lab-fighters/pip/fighter.toml"))
            .unwrap(),
    )
    .unwrap()
}
fn compile(m: Value, moves: &str) -> Result<Definition, String> {
    Definition::new(ID, Default::default())?
        .with_state(
            serde_json::from_value(m["state"].clone()).unwrap(),
            serde_json::from_value(m["guards"].clone()).unwrap(),
        )?
        .with_moves(moves)
}
#[test]
fn action_boundary() {
    for key in ["17", r#""299.125ms""#] {
        compile(manifest(), &PIP.replace("actions.2 =", &format!("actions.{key} ="))).unwrap();
    }
    for key in ["18", "19", r#""301ms""#] {
        let why = compile(manifest(), &PIP.replace("actions.2 =", &format!("actions.{key} ="))).unwrap_err();
        assert!(why.contains("actions.") && why.contains("Draw"), "{why}");
    }
}
fn build(n: usize, m: Value, moves: &str) -> World {
    build_match(n, m, moves, Vec::new())
}
fn build_match(n: usize, m: Value, moves: &str, mutators: Vec<String>) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let setup = MatchSetup {
        players: (0..n).map(|_| MatchPlayer { character: Some(ID.into()), ..Default::default() }).collect(),
        friendly_fire: true,
        mutators,
        ..Default::default()
    };
    let mut w = mvs_sim::package::lab_world(data, 7, &setup, &[compile(m, moves).unwrap()]).unwrap();
    for _ in 0..90 {
        w.step(&vec![InputState::default(); n]);
    }
    for (i, f) in w.players.clone().into_iter().enumerate() {
        let body = &mut w.fighter_mut(f).body;
        body.x = if i == 0 { 0. } else { 600. };
        body.prev_x = body.x;
        body.facing_dir = if i == 0 { 1. } else { -1. };
        *slots(&mut w, i) = [0; 16];
        slots(&mut w, i)[4] = 60;
    }
    w
}
fn slots(w: &mut World, i: usize) -> &mut [i32; 16] {
    let f = w.players[i];
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { panic!() };
    v
}
fn replay(w: &mut World, act: impl Fn(&mut World)) {
    let mut ring = SnapshotRing::new(1, w);
    ring.save(0, w);
    act(w);
    let hash = hash_of(w);
    assert!(ring.load(0, w));
    act(w);
    assert_eq!(hash, hash_of(w));
}
fn play(w: &mut World, key: &str, ticks: usize) {
    let mut inputs = vec![InputState::default(); w.players.len()];
    for (i, input) in inputs.iter_mut().enumerate() {
        input.attack = matches!(key, "draw" | "jab");
        input.special = matches!(key, "throw" | "stance" | "cash");
        input.y = match key {
            "stance" => -1.,
            "cash" => 1.,
            _ => 0.,
        };
        if key == "jab" {
            input.x = if i == 0 { 1. } else { -1. };
        }
        if key == "jab" && i != 0 {
            *input = InputState::default();
        }
    }
    for _ in 0..ticks {
        replay(w, |w| w.step(&inputs));
        inputs.fill(InputState::default());
    }
}
fn guard(w: &World, i: usize, name: &str) -> bool {
    inspect(w, w.players[i]).contains(&Reading::Guard { name, pass: true })
}
fn shots(w: &World) -> usize {
    w.actors.projectiles.iter().filter(|(_, p)| !p.dead).count()
}

#[test]
#[ignore = "needs MVS_STORE"]
fn draw_and_spend() {
    for n in 1..=2 {
        let mut w = build(n, manifest(), PIP);
        let mut expected = w.clone();
        let cards: Vec<_> = (0..n).map(|_| if expected.random_int(4.) < 3. { 1 } else { 2 }).collect();
        play(&mut w, "draw", 4);
        assert_eq!(w.rng, expected.rng);
        for (i, &card) in cards.iter().enumerate() {
            assert_eq!(slots(&mut w, i)[0], card);
            assert!(guard(&w, i, "held"));
        }
        play(&mut w, "", 20);
        play(&mut w, "draw", 20);
        assert_eq!(w.rng, expected.rng);
        play(&mut w, "throw", 5);
        assert_eq!(shots(&w), n);
        for (i, &card) in cards.iter().enumerate() {
            let (_, p) = w.actors.projectiles.iter().find(|(_, p)| p.owner == Some(w.players[i])).unwrap();
            assert!(w.names.str(p.cls).ends_with(&format!(".Throw.{}", card - 1)));
        }
        for i in 0..n {
            assert!(guard(&w, i, "empty"));
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn same_frame_and_failed_spawns() {
    let moves = PIP.replace("when = \"arc\"", "when = \"held\"").replace("when = \"bolt\"", "when = \"held\"");
    let mut w = build(1, manifest(), &moves);
    slots(&mut w, 0)[0] = 2;
    play(&mut w, "throw", 5);
    assert_eq!(shots(&w), 1);
    assert!(guard(&w, 0, "empty"));
    let mut w = build(1, manifest(), &moves.replace("socket = \"hand\"", "socket = \"ally\""));
    slots(&mut w, 0)[0] = 2;
    play(&mut w, "throw", 5);
    assert_eq!(shots(&w), 0);
    assert!(guard(&w, 0, "held"));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn stance_meter_and_reset() {
    for n in 1..=2 {
        let mut w = build(n, manifest(), PIP);
        let before = hash_of(&w);
        slots(&mut w, 0)[1] = 59;
        assert_ne!(before, hash_of(&w));
        for i in 0..n {
            slots(&mut w, i)[1] = 59;
        }
        play(&mut w, "cash", 4);
        play(&mut w, "stance", 4);
        for i in 0..n {
            assert!(guard(&w, i, "crouched"));
            assert!(!guard(&w, i, "raise"));
            assert_eq!(slots(&mut w, i)[1], 59);
        }
        play(&mut w, "", 54);
        for i in 0..n {
            assert!(guard(&w, i, "raise"));
            assert!(guard(&w, i, "ready"));
            assert_eq!(slots(&mut w, i)[1], 64);
        }
        play(&mut w, "cash", 3);
        for i in 0..n {
            assert_eq!(slots(&mut w, i)[1], 4);
        }
        replay(&mut w, reset::reset);
        for i in 0..n {
            assert_eq!(&slots(&mut w, i)[..5], &[0, 0, 0, 0, 60]);
        }
    }
}
#[test]
#[ignore = "needs MVS_STORE"]
fn paused_and_simultaneous_expiry() {
    let mut m = manifest();
    m["state"][3]["on_end"] =
        json!([{"op":"set","target":"power","value":35,"when":"expired"},{"op":"start","target":"pulse","ticks":10}]);
    m["guards"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"expired","kind":"compare","slot":"pulse","op":"eq","value":0}));
    let mut w = build(2, m, PIP);
    for i in 0..2 {
        slots(&mut w, i)[3..5].fill(1);
    }
    let f = w.players[0];
    w.fighter_mut(f).hit.hitpause = 2.;
    assert!(inspect(&w, f).iter().any(|r| matches!(r, Reading::Slot { paused: true, .. })));
    play(&mut w, "", 1);
    assert_eq!(&slots(&mut w, 0)[1..5], &[0, 0, 1, 1]);
    assert_eq!(&slots(&mut w, 1)[1..5], &[40, 0, 0, 60]);
    play(&mut w, "", 3);
    assert_eq!(slots(&mut w, 0)[1], 40);
    assert_eq!(slots(&mut w, 1)[4], 57);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn credit() {
    for mode in ["enemy", "friend", "minion", "shot", "dead"] {
        let moves = PIP.replace(
            "[effects]",
            r#"[effects]
stock_loss = [{op="add",target="power",value=3,when="crouched"}]
respawn = [{op="add",target="power",value=1,when="free"}]"#,
        );
        let mut w = build(2, manifest(), &moves);
        let (a, b) = (w.players[0], w.players[1]);
        slots(&mut w, 0)[1] = 40;
        if matches!(mode, "dead" | "shot") {
            slots(&mut w, 0)[0] = 2;
            slots(&mut w, 0)[2] = 1;
            slots(&mut w, 0)[3] = 30;
            let input = InputState { special: true, ..Default::default() };
            replay(&mut w, |w| w.step(&[input, InputState::default()]));
            play(&mut w, "", 4);
            assert_eq!(shots(&w), 1);
            if mode == "dead" {
                replay(&mut w, |w| {
                    w.fighter_mut(a).body.x = 100000.;
                    blast::check_blast(w, a);
                });
                assert!(w.fighter(a).life.dead > 0.);
                assert_eq!(slots(&mut w, 0)[1], 43);
            }
            play(&mut w, "", 30);
        } else {
            if mode == "friend" {
                w.fighter_mut(b).team.team = w.fighter(a).team.team;
            }
            if mode == "minion" {
                w.fighter_mut(b).life.is_minion = true;
            }
            w.fighter_mut(b).body.x = 95.;
            w.fighter_mut(b).body.prev_x = 95.;
            play(&mut w, "jab", 9);
        }
        assert!(w.fighter(b).stats.damage > 0., "{mode}");
        assert_eq!(slots(&mut w, 1)[1], 5, "{mode}");
        assert_eq!(guard(&w, 0, "ready"), matches!(mode, "enemy" | "shot"), "{mode}");
        if mode == "dead" {
            assert_eq!(&slots(&mut w, 0)[1..5], &[43, 1, 25, 55]);
            replay(&mut w, |w| flow::respawn(w, a));
            assert_eq!(&slots(&mut w, 0)[1..5], &[44, 1, 0, 60]);
        }
    }
}
#[test]
fn rejects_bad_references_types_ranges_and_cycles() {
    for (field, val) in [
        ("/state/0/max", json!(-1)),
        ("/state/1/name", json!("CARD")),
        ("/state/2/initial", json!(1)),
        ("/state/3/reset", json!("never")),
        ("/state/4/max", json!(0)),
        ("/guards/0/slot", json!("absent")),
        ("/guards/6/guard", json!("lower")),
        ("/guards/8/guards/1", json!("absent")),
    ] {
        let mut m = manifest();
        *m.pointer_mut(field).unwrap() = val;
        let err = compile(m, PIP).err().unwrap();
        assert!(err.contains("state") || err.contains("guard"), "{field}: {err}");
    }
    for (a, b) in [
        ("weight = 3", "weight = 0"),
        ("when = \"arc\"", "when = \"missing\""),
        ("ticks = 30", "ticks = 31"),
        ("value = true", "value = 1"),
    ] {
        assert!(compile(manifest(), &PIP.replace(a, b)).is_err(), "{a}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn other_damage_paths() {
    use mvs_sim::{
        actors::ActorRef,
        combat::{HitPacket, buffs, defense, hit, hits},
        fighter::moves::V2,
        world::items,
    };
    let w = build(2, manifest(), PIP);
    let (a, b) = (w.players[0], w.players[1]);
    let mut armor = w.clone();
    defense::add_armor_pack(&mut armor, b, &defense::ArmorPack { amount: 50., dmg_res: 1., ..Default::default() });
    armor.fighter_mut(b).body.x = 95.;
    armor.fighter_mut(b).body.prev_x = 95.;
    play(&mut armor, "jab", 9);
    assert!(armor.fighter(b).stats.damage > 0.);
    assert_eq!(armor.fighter(b).hit.hitstun, 0.);
    assert_eq!(slots(&mut armor, 0)[1], 20);
    assert_eq!(slots(&mut armor, 1)[1], 5);
    let mut direct = w.clone();
    replay(&mut direct, |w| {
        hit::apply_direct_damage(w, b, 20., Some(a));
        buffs::apply_healing(w, b, 5.);
        let x = w.fighter_mut(b);
        x.attackers.most_recent_attacker = Some(a);
        x.hit.hitstun = 10.;
        x.hit.base_vx = 4000.;
        assert!(hit::try_bounce(w, b, -1., 0., false, 1.));
    });
    assert_eq!(slots(&mut direct, 0)[1], 0);
    assert_eq!(slots(&mut direct, 1)[1], 0);
    for mode in ["item", "unowned", "self", "reflected", "zero"] {
        let mut w = if mode == "item" {
            build_match(2, manifest(), PIP, vec!["Mutator_RandomItemSpawns".into()])
        } else {
            w.clone()
        };
        let actor = if mode == "item" {
            let class = w.names.get("Item_Rock_C").unwrap();
            let src = items::resolve_def(&w, None, "Item_Rock_C").unwrap();
            let rock = items::spawn_world_item(&mut w, class, src, 0., 90.).unwrap();
            let it = w.actors.items.get_mut(rock).unwrap();
            it.owner = Some(a);
            it.thrown = true;
            ActorRef::Item(rock)
        } else {
            slots(&mut w, 0)[0] = 2;
            play(&mut w, "throw", 5);
            let id = w.actors.projectiles.iter().find(|(_, p)| p.owner == Some(a)).unwrap().0;
            let pr = w.actors.projectiles.get_mut(id).unwrap();
            // The state at impact after a reflector transfers ownership.
            if mode == "reflected" {
                pr.owner = Some(b);
            }
            if mode == "unowned" {
                pr.owner = None;
            }
            ActorRef::Projectile(id)
        };
        let vic = if matches!(mode, "reflected" | "self") { a } else { b };
        let packet = HitPacket {
            damage: Some(if mode == "zero" { 0. } else { 6. }),
            base_knock_back: Some(100.),
            ..Default::default()
        };
        replay(&mut w, |w| {
            let dealer = hits::dealer(w, actor);
            assert_eq!(slots(w, 0)[1], 0, "before {mode}");
            if mode == "self" {
                assert_eq!(dealer.owner, Some(vic));
            }
            assert!(
                hits::apply_projectile_hit(
                    w,
                    &dealer,
                    vic,
                    &packet,
                    &[],
                    V2 { x: 0., y: 0. },
                    Some(V2 { x: 1., y: 0. }),
                    &[],
                    0.
                ),
                "{mode}"
            );
        });
        let expected = match mode {
            "item" => (20, 5),
            "unowned" => (0, 5),
            "reflected" => (5, 20),
            _ => (0, 0),
        };
        assert_eq!((slots(&mut w, 0)[1], slots(&mut w, 1)[1]), expected, "{mode}");
    }
}
#[test]
#[ignore = "needs MVS_STORE"]
fn conditional_actions_and_timer_clear() {
    let moves = PIP
        .replace(
            "actions.2 = [",
            r#"actions.2 = [{op="clear",target="pulse"},{op="add",target="power",value=2147483647},"#,
        )
        .replace("op = \"pick\"", "op = \"pick\", when = \"held\"");
    let mut w = build(1, manifest(), &moves);
    slots(&mut w, 0)[1] = 50;
    let rng = w.rng.s;
    play(&mut w, "draw", 8);
    assert_eq!(w.rng.s, rng);
    assert_eq!(&slots(&mut w, 0)[..5], &[0, 100, 0, 0, 0]);
}

#[test]
fn bound_expansion_and_count() {
    for width in [1, 8] {
        let mut m = manifest();
        let mut child = "arc".to_owned();
        for i in 0..8 {
            let parent = format!("parent{i}");
            m["guards"].as_array_mut().unwrap().push(json!({"name":parent,"kind":"all","guards":vec![child;width]}));
            child = parent;
        }
        assert!(compile(m, PIP).err().unwrap().contains("depth"));
    }
    let mut m = manifest();
    for i in 0..12 {
        let mut slot = m["state"][0].clone();
        slot["name"] = json!(format!("card{i}"));
        m["state"].as_array_mut().unwrap().push(slot);
    }
    assert!(compile(m, PIP).err().unwrap().contains("16"));
}
#[test]
#[ignore = "needs MVS_STORE"]
fn action_before_spawn_and_cap() {
    let moves =
        PIP.replace("guards = [\"held\"]", "guards = [\"held\"]\nactions.4 = [{op=\"set\",target=\"card\",value=2}]");
    let mut w = build(1, manifest(), &moves);
    slots(&mut w, 0)[0] = 1;
    play(&mut w, "throw", 5);
    assert!(guard(&w, 0, "empty"));
    let (_, p) = w.actors.projectiles.iter().next().unwrap();
    assert!(w.names.str(p.cls).ends_with(".Throw.1"));
    let (start, rest) = PIP.split_once("[[moves.actors]]").unwrap();
    let (shot, _) = rest.split_once("[[moves.actors]]").unwrap();
    let full = format!("{start}{}", format!("[[moves.actors]]{shot}").repeat(mvs_sim::package::LIVE_ACTORS)).replace(
        "on_spawn = [{ op = \"clear\", target = \"card\" }]",
        "on_spawn = [{ op = \"add\", target = \"power\", value = 1 }]",
    );
    let mut w = build(1, manifest(), &full);
    slots(&mut w, 0)[0] = 1;
    play(&mut w, "throw", 21);
    let limit = mvs_sim::package::LIVE_ACTORS;
    assert_eq!(shots(&w), limit);
    let owner = w.players[0];
    let mut drops = 0;
    for _ in 0..6 {
        let inputs = [InputState { special: true, ..Default::default() }];
        drops += mvs_sim::package::debug::step(&mut w, &inputs, owner)
            .iter()
            .filter(|e| matches!(e,mvs_sim::package::debug::Event::Dropped{limit:n,..} if *n==limit))
            .count();
    }
    assert_eq!(drops, limit);
    assert_eq!(usize::try_from(slots(&mut w, 0)[1]).unwrap(), limit);
}

#[test]
#[ignore = "needs MVS_STORE, diagnostic timing"]
fn live_actor_cost() {
    use std::time::Instant;
    let (start, rest) = PIP.split_once("[[moves.actors]]").unwrap();
    let (shot, _) = rest.split_once("[[moves.actors]]").unwrap();
    for count in [0, 8, 16, 24, mvs_sim::package::LIVE_ACTORS] {
        let source = format!("{start}{}", format!("[[moves.actors]]{shot}").repeat(count.max(1)))
            .replace("frames = 75", "frames = 600")
            .replace("[750, 350]", "[0, 0]")
            .replace("gravity = 100", "gravity = 0")
            .replace("on_spawn = [{ op = \"clear\", target = \"card\" }]", "")
            .replace("[30, 0]", "[0, 300]");
        let mut w = build(2, manifest(), &source);
        for i in 0..2 {
            slots(&mut w, i)[0] = 1;
        }
        if count > 0 {
            play(&mut w, "throw", 10);
        }
        let mut copy = w.clone();
        let now = Instant::now();
        for _ in 0..240 {
            w.step(&[InputState::default(); 2]);
        }
        let step = now.elapsed() / 240;
        let now = Instant::now();
        for _ in 0..1000 {
            copy.clone_from(&w);
            std::hint::black_box(&copy);
        }
        assert_eq!(shots(&w), count * 2);
        println!("actors={} step={step:?} snapshot={:?}", shots(&w), now.elapsed() / 1000);
    }
}

const RESOURCES: &str = r#"
[[moves]]
name="Cast"
button="attack"
direction="neutral"
slot="FullBody"
air=false
frames=12
windows={}
points={snap=2}
cooldown="rest"
uses="ammo"
cycle="step"
actions.3=[{op="add",target="meter",value=10}]
"#;
fn resources() -> Value {
    json!({"state":[
        {"name":"rest","kind":"cooldown","initial":0,"max":60,"reset":"stock_loss"},
        {"name":"ammo","kind":"uses","initial":2,"max":2,"reset":"stock_loss"},
        {"name":"step","kind":"counter","min":0,"initial":0,"max":1,"reset":"stock_loss"},
        {"name":"meter","kind":"meter","initial":0,"max":100,"reset":"stock_loss"},
    ],"guards":[{"name":"bonus","kind":"perk","perk":"Bonus"}]})
}
#[test]
fn shared_cooldown_and_points_compile_once() {
    let mut source = String::new();
    for i in 0..24 {
        source.push_str(&RESOURCES.replace("Cast", &format!("Cast{i}")));
    }
    compile(resources(), &source).unwrap();
    for bad in ["snap=13", "snap=12"] {
        assert!(compile(resources(), &RESOURCES.replace("snap=2", bad)).is_err());
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn uses_turn_and_cooldown_replay() {
    let mut w = build(1, resources(), RESOURCES);
    slots(&mut w, 0)[1] = 2;
    play(&mut w, "draw", 5);
    assert_eq!(&slots(&mut w, 0)[1..4], &[1, 1, 10]);
    play(&mut w, "", 15);
    play(&mut w, "draw", 5);
    assert_eq!(&slots(&mut w, 0)[1..4], &[1, 1, 10]);
    play(&mut w, "", 60);
    play(&mut w, "draw", 5);
    assert_eq!(&slots(&mut w, 0)[1..4], &[0, 0, 20]);
    play(&mut w, "", 60);
    play(&mut w, "draw", 5);
    assert_eq!(&slots(&mut w, 0)[1..4], &[0, 0, 20]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn package_taunts_and_intro_use_their_own_slots() {
    let moves = format!("intro_frames=90\ntaunt_frames=[25,30,40,50]\n{RESOURCES}");
    let base = build(1, resources(), &moves);
    let id = base.players[0];
    for (i, key) in ["taunt", "taunt2", "taunt3", "taunt4"].iter().enumerate() {
        let mut w = base.clone();
        let input = InputState { taunt: Some(u8::try_from(i).unwrap()), ..Default::default() };
        replay(&mut w, |w| w.step(&[input]));
        let m = w.fighter(id).montages.montage.as_ref().expect("taunt");
        assert_eq!(w.names.str(m.montage.name), format!("@{ID}.{key}"));
    }
    let mut w = base;
    mvs_sim::fighter::anim::play_intro_montage(&mut w, id);
    let m = w.fighter(id).montages.dash_montage.as_ref().expect("intro");
    assert_eq!(w.names.str(m.montage.name), format!("@{ID}.intro"));
}
