//! Movement windows compile to the native branching-point handlers. Unlike
//! a timed fire-and-forget command, every outstanding command has an end key.
use super::*;
use crate::{
    World,
    fighter::{self, FighterId},
};
use serde_json::json;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Finish {
    #[default]
    Keep,
    Stop,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Rule {
    Move {
        window: String,
        #[serde(deserialize_with = "numbers::pair")]
        distance: [f64; 2],
        #[serde(default)]
        finish: Finish,
        aim: Option<aim::Aim>,
    },
    Retain {
        window: String,
        #[serde(deserialize_with = "numbers::pair")]
        distance: [f64; 2],
        #[serde(default)]
        finish: Finish,
    },
    Launch {
        window: String,
        #[serde(deserialize_with = "numbers::pair")]
        velocity: [f64; 2],
        on_hit: Option<bool>,
        grounded: Option<bool>,
        #[serde(default)]
        add_x: bool,
        #[serde(default)]
        add_y: bool,
    },
    Clamp {
        window: String,
        #[serde(deserialize_with = "numbers::pair")]
        min: [f64; 2],
        #[serde(deserialize_with = "numbers::pair")]
        max: [f64; 2],
        on_hit: Option<bool>,
        grounded: Option<bool>,
        #[serde(default)]
        allow_fast_fall: bool,
    },
    Gravity {
        window: String,
        #[serde(deserialize_with = "numbers::scalar")]
        scale: f64,
    },
    Friction {
        window: String,
        #[serde(deserialize_with = "numbers::scalar")]
        multiplier: f64,
    },
    Control {
        window: String,
        #[serde(deserialize_with = "numbers::scalar")]
        value: f64,
    },
    Fly {
        window: String,
    },
    Recover {
        window: String,
    },
    Edge {
        window: String,
    },
}

impl Rule {
    fn source(&self) -> (&str, &'static str) {
        match self {
            Self::Move { window, .. }
            | Self::Retain { window, .. }
            | Self::Launch { window, .. }
            | Self::Clamp { window, .. } => (window, "velocity"),
            Self::Gravity { window, .. } => (window, "gravity"),
            Self::Friction { window, .. } => (window, "friction"),
            Self::Control { window, .. } => (window, "control"),
            Self::Fly { window } => (window, "flight"),
            Self::Recover { window } => (window, "recover"),
            Self::Edge { window } => (window, "edge"),
        }
    }

    fn gates(&self) -> (Option<bool>, Option<bool>) {
        match self {
            Self::Launch { on_hit, grounded, .. } | Self::Clamp { on_hit, grounded, .. } => (*on_hit, *grounded),
            _ => (None, None),
        }
    }

    fn emit(&self, m: &Move, span: [f64; 2]) -> Result<Notify, String> {
        let (mut class, params) = match self {
            Self::Move { distance, finish, .. } | Self::Retain { distance, finish, .. } => {
                let retain = matches!(self, Self::Retain { .. });
                let stop = matches!(finish, Finish::Stop);
                let mut p = json!({"MoveVector":vector("distance",*distance)?,"XYOverride":true,"ZOverride":true});
                if retain {
                    p["Stop on End"] = json!(stop);
                    ("@package.retain", p)
                } else {
                    p["StopOnEnd"] = json!(stop);
                    ("AnimNotify_MoveCommand_C", p)
                }
            }
            Self::Launch { velocity, add_x, add_y, .. } => {
                let [y, z] = *velocity;
                vector("velocity", *velocity)?;
                // HandlePendingLaunch ignores exactly zero. Use the same
                // near-zero vertical impulse as the native clamp fallback.
                let z = if y == 0. && z == 0. { 0.1 } else { z };
                (
                    "AnimNotify_LaunchSelf_C",
                    json!({"LaunchDirection":{"X":0,"Y":y,"Z":z},"XYOverride":!*add_x,"ZOverride":!*add_y}),
                )
            }
            Self::Clamp { min, max, .. } => {
                for i in 0..2 {
                    if min[i] != 0. && max[i] != 0. && min[i] > max[i] {
                        return Err(format!("min[{i}] {} exceeds max[{i}] {}", min[i], max[i]));
                    }
                }
                (
                    "AnimNotify_LaunchSelf_C",
                    json!({"SpeedClamp":true,"SpeedClampMin":vector("min",*min)?,"SpeedClampMax":vector("max",*max)?}),
                )
            }
            Self::Gravity { scale, .. } => {
                ("AnimNotify_SetGravity_C", json!({"NewGravityScale":checked("scale",*scale)?}))
            }
            Self::Friction { multiplier, .. } => (
                "AnimNotify_SetGroundFriction_C",
                json!({"Modify Name":m.name,"Friction Mult":checked("multiplier",*multiplier)?}),
            ),
            Self::Control { value, .. } => {
                ("AnimNotify_SetAirControl_C", json!({"NewAirControl":checked("value",*value)?}))
            }
            Self::Fly { .. } => ("@package.fly", json!({})),
            Self::Recover { .. } => ("AnimNotify_MovementStopAnim_C", json!({})),
            Self::Edge { .. } => ("AnimNotify_StopWalkOffEdge_C", json!({})),
        };
        let Value::Obj(mut p) = row(&params) else { unreachable!() };
        if let Self::Move { aim: Some(aim), .. } = self {
            aim.install(&mut p)?;
        }
        if let Self::Clamp { allow_fast_fall: true, .. } = self {
            p.insert("CanFastFall".into(), Value::Bool(true));
        }
        let (on_hit, grounded) = self.gates();
        let mut conditions = Vec::new();
        if let Some(hit) = on_hit {
            conditions.push(if hit { "CurrentAttackHitCondition_C" } else { "CurrentAttackNotHitCondition_C" });
        }
        if let Some(ground) = grounded {
            conditions.push(if ground { "PlayerOnGroundCondition_C" } else { "PlayerInAirCondition_C" });
        }
        if !conditions.is_empty() {
            class = "AnimNotify_ConditionalLaunchSelf_C";
            p.insert("Conditions".into(), row(&conditions));
        }
        Ok(timed(class, span, p))
    }
}

fn checked(field: &str, n: f64) -> Result<f64, String> {
    // Keep squared speed, dot products and derived accelerations finite
    // even at the command duration floor of one microsecond.
    if n.abs() <= 1_000_000. { Ok(n) } else { Err(format!("{field} {n} outside finite movement range")) }
}

fn vector(field: &str, [x, y]: [f64; 2]) -> Result<serde_json::Value, String> {
    Ok(json!({"X":checked(field,x)?,"Y":checked(field,y)?}))
}

pub(super) fn install(m: &Move, events: &mut Vec<Notify>) -> Result<(), String> {
    let attack = events.iter_mut().find(|n| n.cls == "AnimNotify_isAttackingFlag_C").expect("attack flag");
    for (field, policy) in [("on_land", &m.on_land), ("on_leave", &m.on_leave)] {
        match policy.as_deref() {
            Some("stop") => {
                attack.p.insert(field.into(), Value::Bool(true));
            }
            Some("continue") if field == "on_land" && m.stop_on_solid_landing => {
                return Err("on_land continue conflicts with stop_on_solid_landing".into());
            }
            Some("continue") | None => {}
            Some(v) => return Err(format!("{field} expected stop or continue, got {v}")),
        }
    }
    // Disjoint hit and miss rules may share a span. An unconditional
    // rule reserves both lanes so it still conflicts with either one.
    let mut windows = [BTreeMap::new(), BTreeMap::new()];
    for (i, rule) in m.movement.iter().enumerate() {
        let (key, channel) = rule.source();
        let span = m.window(key).map_err(|why| format!("movement[{i}].window {why}"))?;
        let n = rule.emit(m, span).map_err(|why| format!("movement[{i}].{why}"))?;
        let span = span.map(f64::to_bits);
        for (hit, lane) in [false, true].into_iter().zip(&mut windows) {
            if rule.gates().0.is_some_and(|required| hit != required) {
                continue;
            }
            let map: &mut BTreeMap<u64, (u64, usize)> = lane.entry(channel).or_default();
            if let Some((_, &(end, j))) = map.range(..span[1]).next_back()
                && end > span[0]
            {
                return Err(format!(
                    "movement[{i}].window {key} conflicts with movement[{j}].window {} on {channel}",
                    m.movement[j].source().0
                ));
            }
            map.insert(span[0], (span[1], i));
        }
        events.push(n);
    }
    Ok(())
}

// Check after each pass. A stop inside a Grounded setter would re-enter
// montage dispatch while an animation player or movement base is changing.
pub(crate) fn transition(w: &mut World, f: FighterId, was_ground: bool) {
    let grounded = fighter::grounded(w, f);
    if grounded == was_ground || !mvs_data::is_package_key(w.names.str(w.fighter(f).ch)) {
        return;
    }
    crate::package::script::queue(w, f, if grounded { 3 } else { 4 }, 0);
    let Some(m) = w.fighter(f).montages.montage.as_ref() else { return };
    let field = if grounded { "on_land" } else { "on_leave" };
    if fighter::anim::montage_data(w, f, m.montage.name)
        .is_some_and(|md| md.notifies.iter().any(|n| n.p.contains_key(field)))
    {
        fighter::anim::stop_montage(w, f, None, None);
    }
}

pub(crate) fn flying(w: &World, f: FighterId) -> bool {
    let Some(m) = w.fighter(f).montages.montage.as_ref() else { return false };
    if !w.names.str(m.montage.name).starts_with("@mod.") {
        return false;
    }
    fighter::anim::montage_data(w, f, m.montage.name)
        .is_some_and(|md| m.active.iter().any(|&i| md.notifies[i].cls == "@package.fly"))
}

/// Keep the speed from the original command, including buffs sampled at
/// launch. Re-reading the current velocity here would accumulate rounding.
pub(crate) fn steer(w: &mut World, f: FighterId, i: usize) -> bool {
    let fi = w.fighter(f);
    let Some(m) = fi.montages.montage.as_ref() else { return false };
    if !w.names.str(m.montage.name).starts_with("@mod.") {
        return false;
    }
    let c = &fi.moves.move_cmds[i];
    let Ok(key) = usize::try_from(c.idx) else { return false };
    let Some(n) = fighter::anim::montage_data(w, f, m.montage.name).and_then(|md| md.notifies.get(key)) else {
        return false;
    };
    if !aim::live(&n.p) || !m.active.contains(&key) {
        return false;
    }
    let [x, y] = aim::sample(w, f, &n.p, [c.bx, c.by]);
    let x = x * fi.body.facing_dir;
    let cmd = &mut w.fighter_mut(f).moves.move_cmds[i];
    cmd.vx = x;
    cmd.vy = y;
    fighter::moves::net_impulse(w, f, x, y, true, true, 7., false, 0.);
    true
}

#[test]
fn hit_and_miss_can_share_one_rebound_window() {
    let source = r#"
[[moves]]
name = "Kick"
air = true
button = "attack"
direction = "down"
slot = "FullBody"
frames = 20
windows = { bounce = [8, 10] }
movement = [
    { window = "bounce", kind = "launch", velocity = [0, 900], on_hit = true, add_x = true },
    { window = "bounce", kind = "clamp", min = [-500, 300], max = [500, 400], on_hit = false, grounded = true },
]
"#;
    let compile = |s: &str| Definition::new("mod.test.kick", Default::default()).unwrap().with_moves(s);
    let def = compile(source).unwrap();
    let mut impulses = def.0.fighter.montages["@mod.test.kick.Kick"]
        .notifies
        .iter()
        .filter(|n| n.cls == "AnimNotify_ConditionalLaunchSelf_C");
    let hit = impulses.next().unwrap();
    assert!(matches!(hit.p["XYOverride"], Value::Bool(false)));
    let miss = impulses.next().unwrap();
    assert_eq!(miss.p["Conditions"].as_arr().unwrap().len(), 2);
    for replacement in ["", "on_hit = true,"] {
        let why = compile(&source.replace("on_hit = false,", replacement)).unwrap_err();
        assert!(why.contains("conflicts with movement"), "{why}");
    }
}
