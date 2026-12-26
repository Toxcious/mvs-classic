//! Developer fixture for a fighter with an independently moving companion.
//! Only the projection knows the imported classes. The loader gets local roles.
use super::{
    Simulation, body_motion::BodyMotion, decisions, equipment, follow, geometry, graph, hazard, life, motion, objects,
    overlay, parts, spread, status, strike, tether, timeline, voice,
};
use crate::actors::{ProjectileClass as Shot, WorldActorClass as Body};
use mvs_data::{CharData, Value};

const ACTORS: [(&str, &str); 14] = [
    (Shot::JerryCork.name(), "@shot:0"),
    (Shot::JerryRocket.name(), "@shot:1"),
    (Shot::TomAndJerryTennisBall.name(), "@shot:2"),
    (Shot::TomAndJerryTennisBallReflected.name(), "@shot:3"),
    (Shot::JerryKickedRocket.name(), "@shot:4"),
    (Shot::TomAimRocket1.name(), "@shot:5"),
    (Shot::FishingLure.name(), "@shot:6"),
    (Shot::DynamiteSpawnedActor.name(), "@shot:7"),
    (Shot::CantSplitDynamiteSpawnedActor.name(), "@shot:8"),
    (Body::TomAndJerryNoJerrySlingShotAim.name(), "@body:9"),
    (Body::JerrySpawnedActor.name(), "@body:10"),
    (Body::JerrySpawnedActorTempInvincibility.name(), "@body:11"),
    (Body::TomAndJerrySlingShotAim02.name(), "@body:12"),
    (Body::MouseTrapSpawnedActor.name(), "@body:13"),
];

const UNUSED: &str = "Cheese_SpawnedActor_C";
const SPAWNERS: [(&str, usize); 2] = [("Tom_and_Jerry_Cheese_Air_Montage", 4), ("Tom_and_Jerry_Cheese_Montage", 8)];

// The indirect link test in mvs-sim-trace checks the entire imported record
// for incoming references. Remove just those two dormant spawners and their
// unregistered actor. Keep the order of every remaining entry.
fn exclude_dormant(d: &mut CharData) -> Result<(), String> {
    let f = &mut d.fighter;
    for (name, i) in SPAWNERS {
        let m = f.montages.shift_remove(name).ok_or_else(|| format!("missing dormant montage {name}"))?;
        if !m.notifies.get(i).is_some_and(|n| {
            n.cls == "AnimNotify_Spawner_C" && n.p.get("ActorClass").and_then(Value::as_str) == Some(UNUSED)
        }) {
            return Err(format!("{name}.notifies[{i}] must spawn {UNUSED}"));
        }
    }
    let actors = f.actors.as_mut().ok_or("missing companion actors")?;
    if actors.shift_remove(UNUSED).is_none() {
        return Err(format!("missing dormant actor {UNUSED}"));
    }
    for key in actors.keys() {
        if !ACTORS.iter().any(|&(name, _)| name == key) {
            return Err(format!("unmapped actor {key}"));
        }
    }
    for (name, _) in ACTORS {
        if !actors.contains_key(name) {
            return Err(format!("missing actor {name}"));
        }
    }
    Ok(())
}

fn rules(d: &CharData) -> decisions::Rules {
    let mut launch = BodyMotion::project(d, Body::JerrySpawnedActor.name());
    // SlingShot_Aim_02 @1387 sets both speeds. The rocket drops its child
    // with zero velocity and no speed limit.
    launch.max_speed = 3500.;
    let drop = BodyMotion::project(d, Body::JerrySpawnedActorTempInvincibility.name());
    let (fan, blasts) = spread::project(d);
    decisions::Rules {
        follow: [(10, follow::project(d)), (11, follow::project(d))].into(),
        life: [(10, life::project(d, false)), (11, life::project(d, true))].into(),
        strike: [
            (10, strike::project(d, Body::JerrySpawnedActor.name())),
            (11, strike::project(d, Body::JerrySpawnedActorTempInvincibility.name())),
        ]
        .into(),
        body_motion: [(10, launch), (11, drop)].into(),
        hazard: [(13, hazard::project(d))].into(),
        tether: [(6, tether::project(d))].into(),
        spread: [("@shot:7".into(), fan)].into(),
        blasts: [("@shot:7".into(), blasts.clone()), ("@shot:8".into(), blasts)].into(),
        ..decisions::reference(d)
    }
}

/// Build the two simulation files from a local import. The caller supplies
/// the manifest and guest, and loads all four files through the normal checks.
pub fn companion_source(d: &CharData) -> Result<(Vec<u8>, Vec<u8>), String> {
    if d.key != "tomandjerry" {
        return Err(format!("unexpected companion source {}", d.key));
    }
    let mut source = d.clone();
    exclude_dormant(&mut source)?;
    let d = &source;
    let inputs = [
        ("Moving", "moving"),
        ("IsFalling", "falling"),
        ("WithJerry", "visible:jerrymesh"),
        ("AimDirection", "actor_aim"),
        ("AimDirectionInverted", "actor_aim_inverse"),
        ("AnimGraphNode_TwoWayBlend", "actor_mirror"),
        ("RocketControlBool", "actor_control"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect();
    let alt = d.def.anim_sets.as_ref().and_then(|sets| sets.get("noJerry")).ok_or("missing noJerry set")?;
    let fallback = vec![
        alt.alt_enter.clone().ok_or("missing noJerry.alt_enter")?,
        alt.alt_loop.clone().ok_or("missing noJerry.alt_loop")?,
    ];
    let simulation = Simulation {
        geometry: geometry::Geometry::project(d),
        motion: motion::Motion::project_with_alternate(d, "jerrymesh", "noJerry"),
        timeline: timeline::Timeline::project(d),
        graph: graph::Graph::project_with_slots(d, inputs),
        voice: voice::Voice::project(d),
        parts: parts::Parts::project(d),
        items: Vec::new(),
        objects: objects::Objects::project(d),
        status: status::Status::project_companion(d),
        actions: Default::default(),
        hooks: Default::default(),
        layers: Default::default(),
        overlay: Some(overlay::Overlay::project("AnimGraphNode_BlendListByBool_1", "arms", fallback)),
        attachment: Some(equipment::project(d)),
        capture: None,
        decisions: Some(rules(d)),
        travel: None,
    };
    // Replace complete string tokens, including actor table keys, without
    // sorting the original property bags or touching longer event names.
    let mut json = serde_json::to_string(&simulation).map_err(|why| why.to_string())?;
    for name in SPAWNERS.map(|(key, _)| key).into_iter().chain([UNUSED]) {
        if json.contains(&format!("{name:?}")) {
            return Err(format!("unexpected live reference to {name}"));
        }
    }
    for (from, to) in ACTORS.into_iter().chain([
        ("JerryNotOutCondition_C", "@attached"),
        ("JerryOutCondition_C", "@detached"),
        ("AnimNotify_JerryIgnoreWall_C", "@ignore_offset"),
        ("AnimNotify_JerryOffsetOverride_C", "@low_probe"),
        ("Buff_TomAndJerry_Bait_C", "@pull"),
        ("Buff_TomAndJerry_DynamiteSplit_C", "@split"),
    ]) {
        json = json.replace(&format!("{from:?}"), &format!("{to:?}"));
    }
    let samples = d.box_data.0.iter().flat_map(|x| x.to_le_bytes()).collect();
    Ok((json.into_bytes(), samples))
}
