//! Graph sequences queue one begin and end. Montage states can also poll a
//! condition every tick. Observe both before the application routes the events.
use mvs_anim::montage::PROXY_NONE;
use mvs_sim::{
    Event, MatchSetup, World,
    fighter::anim::{advance_montage, seq_base, seq_fire, seq_states_tick, start_montage},
    package::{Definition, lab_world, reference_source},
    setup::MatchPlayer,
    snapshot::SnapshotRing,
};
use serde_json::{Value, json};

const CLIP: &str = "Shaggy_HR_Wall_Stick";
const MOVE: &str = "Shaggy_Heavy_D_Montage";
const WEAK: &str = "SmallForceFeedbackRumbleEffect";
const STRONG: &str = "HeavyForceFeedbackRumbleEffect";

fn note(class: &str, state: bool, p: Value) -> Value {
    json!({"cls":class,"state":state,"tick":"Queued","track":0,"p":p,
           "t":0.01,"dur":if state {0.1} else {0.}})
}

fn sequence() -> Value {
    let sound = |cue, guard| note("Ak_OneShotWithCondition_C", false, json!({"AkEvent":cue,"Condition":guard}));
    json!([
        sound("FloorTap", "PlayerOnGroundCondition_C"),
        sound("AirTap", "PlayerInAirCondition_C"),
        note("AnimNotify_CameraShake_C", true, json!({"CameraShake":"CameraShakeLight_C"})),
        note("AnimNotify_ControllerRumble_C", true, json!({"ControllerRumble":WEAK,"Kill On Notify End":true}))
    ])
}

fn exercise(w: &mut World, grounded: bool, bot: bool) {
    let f = w.players[0];
    let id = w.fighter(f).id;
    w.fighter_mut(f).body.on_floor = grounded;
    w.fighter_mut(f).moves.move_none = false;
    w.fighter_mut(f).controls.bot_controlled = bot;
    w.fighter_mut(f).events.clear();
    let clip = w.lit(CLIP);
    let base = seq_base(w, f, clip);
    let mut list = Vec::new();
    seq_fire(w, f, clip, 0., 0.02, false, 1., base, &mut list);
    seq_states_tick(w, f, &list);
    let events = &w.fighter(f).events;
    let cue = if grounded { "FloorTap" } else { "AirTap" };
    assert_eq!(events.len(), if bot { 2 } else { 3 });
    assert!(matches!(events[0], Event::Sound { fighter, ev, .. } if fighter == id && w.names.str(ev) == cue));
    assert!(matches!(events[1], Event::CameraShake { cls } if w.names.str(cls) == "CameraShakeLight_C"));
    if !bot {
        assert!(matches!(events[2], Event::Rumble { fighter, name, looping: false, play_while_paused: false, .. }
            if fighter == id && w.names.str(name) == WEAK));
        assert!(w.data.rumble(WEAK).is_some());
    }

    w.fighter_mut(f).events.clear();
    seq_states_tick(w, f, &list);
    assert!(w.fighter(f).events.is_empty());
    seq_states_tick(w, f, &[]);
    let end = &w.fighter(f).events;
    if bot {
        assert!(end.is_empty());
    } else {
        assert!(matches!(end.as_slice(), [Event::RumbleStop { fighter, name: Some(name), .. }]
            if *fighter == id && w.names.str(*name) == WEAK));
    }
}

fn world() -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    if store.kind(mvs_data::KIND).unwrap().has(mvs_data::path::BUFF_DEFAULTS) {
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    }
    let (source, samples) = reference_source(&data.chars["shaggy"]);
    let mut source: Value = serde_json::from_slice(&source).unwrap();
    source["timeline"]["sequences"][CLIP] = sequence();
    source["timeline"]["montages"][MOVE]["notifies"] = json!([note(
        "AnimNotify_ConditionalControllerRumble_C",
        true,
        json!({"ControllerRumble":STRONG,"Kill On Notify End":true,"Conditions":["PlayerInAirCondition_C"]})
    )]);
    let def = Definition::new(super::ID, Default::default())
        .unwrap()
        .with_simulation(&serde_json::to_vec(&source).unwrap(), &samples)
        .unwrap();
    let setup = MatchSetup {
        players: [super::ID, "shaggy"]
            .map(|id| MatchPlayer { character: Some(id.into()), ..Default::default() })
            .into(),
        ..Default::default()
    };
    lab_world(data, 7, &setup, &[def]).unwrap()
}

#[test]
#[ignore = "needs MVS_STORE"]
fn queued_feedback_obeys_guards_and_bot_control_after_restore() {
    let mut w = world();
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    for (grounded, bot) in [(true, false), (false, false), (true, true), (true, false)] {
        assert!(ring.load(0, &mut w));
        exercise(&mut w, grounded, bot);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn montage_polls_a_guard_that_was_false_at_begin() {
    let mut w = world();
    let f = w.players[0];
    let id = w.fighter(f).id;
    let name = w.lit(MOVE);
    w.fighter_mut(f).body.on_floor = true;
    w.fighter_mut(f).moves.move_none = false;
    start_montage(&mut w, f, name, &PROXY_NONE, None);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    for bot in [false, true, false] {
        assert!(ring.load(0, &mut w));
        w.fighter_mut(f).controls.bot_controlled = bot;
        // Enter on the floor, leave it, land and leave it again during the
        // same state. The montage polls once per active tick after Begin.
        for airborne in [false, false, true, true, false, true] {
            w.fighter_mut(f).body.on_floor = !airborne;
            w.fighter_mut(f).events.clear();
            advance_montage(&mut w, f, 0, 1.);
            let plays = w.fighter(f).events.iter().filter(|e| {
                matches!(e, Event::Rumble { fighter, name, .. } if *fighter == id && w.names.str(*name) == STRONG)
            }).count();
            assert_eq!(plays, usize::from(airborne && !bot));
        }
        w.fighter_mut(f).events.clear();
        for _ in 0..4 {
            advance_montage(&mut w, f, 0, 1.);
        }
        let stops = w
            .fighter(f)
            .events
            .iter()
            .filter(|e| {
                matches!(e, Event::RumbleStop { fighter, name: Some(name), .. }
                if *fighter == id && w.names.str(*name) == STRONG)
            })
            .count();
        assert_eq!(stops, usize::from(!bot));
    }
}
