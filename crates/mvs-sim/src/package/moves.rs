//! Compile bounded Lab scripts into the ordinary pawn, montage and box tables.
//! Compiled notifies drive contact, effects and cancels. The attack flag owns the action lock.
#[path = "aim.rs"]
pub(crate) mod aim;
#[path = "air.rs"]
pub(crate) mod air;
#[path = "numbers.rs"]
pub(crate) mod numbers;

mod exports;
#[path = "movement.rs"]
pub(crate) mod movement;
#[path = "sections.rs"]
pub(crate) mod sections;

use super::{Definition, actors, effects, guards};
use mvs_data::{
    CharData, Props, Value,
    boxes::BoxKind,
    fighter::{AttackEntry, Branch, Montage, Notify, NotifyTick, Segment, Slot, SlotGraphNode, SlotHoldNode},
};
use numbers::Mark;
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    #[serde(default)]
    intro_frames: u16,
    #[serde(default)]
    taunt_frames: Vec<u16>,
    #[serde(default)]
    timelines: Vec<super::script::time::Track>,
    #[serde(default)]
    helpers: Vec<super::script::helpers::Template>,
    moves: Vec<Move>,
    air_specials: Option<air::Capacity>,
    #[serde(default)]
    effects: effects::Rules,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    export: Option<i32>,
    #[serde(default)]
    script_only: bool,
    #[serde(default)]
    branch_only: bool,
    #[serde(default)]
    both_sides: bool,
    #[serde(default)]
    allow_from_spot_dodge: bool,
    #[serde(default)]
    allow_air_control: bool,
    #[serde(default)]
    allow_ground_control: bool,
    #[serde(default)]
    attack_windows: Vec<AttackWindow>,
    name: String,
    air: bool,
    needs_use: Option<bool>,
    spend_use: Option<bool>,
    #[serde(default)]
    spend_on_end: bool,
    #[serde(default)]
    refund_use: bool,
    air_cooldown: Option<u16>,
    cooldown: Option<String>,
    uses: Option<String>,
    cycle: Option<String>,
    button: String,
    direction: String,
    slot: String,
    frames: u16,
    #[serde(default)]
    movement: Vec<movement::Rule>,
    on_leave: Option<String>,
    on_land: Option<String>,
    #[serde(default)]
    sections: Vec<sections::Section>,
    #[serde(default)]
    jumps: Vec<sections::Jump>,
    hold: Option<sections::Hold>,
    #[serde(default)]
    guards: Vec<String>,
    windows: BTreeMap<String, [Mark; 2]>,
    #[serde(default)]
    hits: Vec<Hit>,
    // One vertical capsule per frame, local forward, up, radius, half height in cm.
    hurt_track: Option<Vec<[i16; 4]>>,
    #[serde(default)]
    actors: Vec<actors::Spawn>,
    teleport: Option<Transfer>,
    #[serde(default)]
    stop_on_solid_landing: bool,
    #[serde(default)]
    points: BTreeMap<String, Mark>,
    #[serde(default)]
    actions: BTreeMap<String, Vec<effects::Action>>,
    charge: Option<String>,
    throw: Option<u16>,
    held_throw: Option<[i16; 2]>,
    pickup: Option<u16>,
    #[serde(default)]
    cancels: Vec<Cancel>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hit {
    on_hit: Option<bool>,
    window: String,
    #[serde(flatten)]
    normal: Region,
    sweet: Option<Region>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Region {
    #[serde(default)]
    mirror: bool,
    // Each sphere is [forward, up, radius] in simulation units.
    #[serde(default)]
    spheres: Vec<[i16; 3]>,
    // Two segment endpoints in the same local plane, then the radius.
    #[serde(default)]
    capsules: Vec<[i16; 5]>,
    capsule_tracks: Option<Vec<Vec<[i16; 4]>>>,
    // Optional baked bone origin in forward/up cm, one sample per tick.
    // The visual rig is never consulted while simulating a move.
    #[serde(default)]
    track: Option<Vec<[i16; 2]>>,
    scale_track: Option<Vec<u16>>,
    sphere_tracks: Option<Vec<Vec<[i16; 2]>>>,
    #[serde(default = "one", deserialize_with = "numbers::scalar")]
    stun_mult: f64,
    #[serde(default = "one", deserialize_with = "numbers::scalar")]
    kbi_mult: f64,
    vacuum: Option<Vacuum>,
    reaction: Option<u8>,
    #[serde(deserialize_with = "numbers::scalar")]
    damage: f64,
    #[serde(deserialize_with = "numbers::scalar")]
    base: f64,
    #[serde(deserialize_with = "numbers::scalar")]
    scaling: f64,
    #[serde(deserialize_with = "numbers::pair")]
    launch: [f64; 2],
    pause: u16,
    attacker_pause: Option<u16>,
    #[serde(default)]
    ignore_hitstun: bool,
    #[serde(default)]
    contact: Vec<super::contact::Contact>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Vacuum {
    offset: [i16; 2],
    duration_ms: u16,
    #[serde(deserialize_with = "numbers::scalar")]
    strength: f64,
}

fn one() -> f64 {
    1.
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttackWindow {
    window: String,
    lock: Option<bool>,
    #[serde(default)]
    allow_air_control: bool,
    #[serde(default)]
    allow_ground_control: bool,
    #[serde(default)]
    allow_rotation_change: bool,
    #[serde(default)]
    allow_wall_sliding: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    priority: Option<i32>,
    from_air: Option<bool>,
    turn: Option<bool>,
    button: Option<String>,
    #[serde(default)]
    immediate: bool,
    direction: Option<String>,
    on_hit: Option<bool>,
    window: String,
    target: String,
    #[serde(default)]
    guards: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Transfer {
    at: u16,
    range: u16,
    travel_ms: u16,
    offset: [i16; 2],
}

impl Transfer {
    pub(super) fn install(&self, d: &mut CharData, frames: u16) -> Result<Notify, String> {
        // Zero duration would divide by zero during travel.
        if self.at >= frames || self.range == 0 || self.travel_ms == 0 {
            return Err("teleport requires at before end, positive range and travel_ms".into());
        }
        let p = row(&serde_json::json!({"DashDistance":self.range,"MoveToTime":f64::from(self.travel_ms)/1000.,
            "TeleportOffset":{"Y":self.offset[0],"Z":self.offset[1]}}));
        let key = "Comp_Pawn_TeleportToAlly_GEN_VARIABLE";
        let pawn = &mut d.fighter.components.pawn;
        if pawn.get(key).is_some_and(|c| c.p != p) {
            return Err("teleport settings must match across moves".into());
        }
        pawn.insert(
            key.into(),
            mvs_data::fighter::Component { ty: "Comp_Pawn_TeleportToAlly_C".into(), p, socket: None },
        );
        Ok(state("AnimNotify_ActivateTeleportToAlly_C", [self.at, self.at + 1], Props::new(), frames))
    }
}

fn seconds(t: u16) -> f64 {
    f64::from(t) / 60.
}

fn row<T: serde::Serialize>(r: &T) -> Value {
    // Match the native property bag representation, including integer fields.
    serde_json::from_value(serde_json::to_value(r).expect("finite row")).expect("property bag")
}

fn state(cls: &str, [start, end]: [u16; 2], p: Props, frames: u16) -> Notify {
    // The input step advances from 0 to 1/60 inclusive. A mark at 4/60
    // would fire on tick 3. Place each edge inside its tick, away from
    // floating-point step boundaries. Clip the last edge to montage end.
    let at = |t: u16| if t == frames { seconds(t) } else { (f64::from(t) + 0.5) / 60. };

    timed(cls, [at(start), at(end)], p)
}
fn timed(cls: &str, [start, end]: [f64; 2], p: Props) -> Notify {
    Notify {
        cls: cls.into(),
        inst: None,
        t: start,
        dur: end - start,
        state: true,
        tick: NotifyTick::BranchingPoint,
        track: 0,
        p,
        seq: None,
        slot: None,
    }
}

fn checks(d: &CharData, keys: &[String]) -> Result<Vec<Option<String>>, String> {
    if keys.len() > 8 {
        return Err("guards exceeds 8".into());
    }
    keys.iter()
        .map(|name| {
            let key = format!("@guard.{name}");
            if !d.fighter.pawn.contains_key(&key) {
                return Err(format!("guards unknown {name}"));
            }
            Ok(Some(key))
        })
        .collect()
}

// These native actions have no destination attack row. Authored names cannot contain @.
const JUMP: &str = "@jump";
const DODGE: &str = "@dodge";

pub(super) const DIRECTIONS: [&str; 5] = ["Up", "Down", "Forward", "Back", "Neutral"];

impl Move {
    fn window(&self, key: &str) -> Result<[f64; 2], String> {
        self.windows.get(key).map(|w| w.map(|t| t.at(self.frames))).ok_or_else(|| format!("window unknown {key}"))
    }

    fn input(&self) -> Result<(i32, i32), String> {
        let b = match self.button.as_str() {
            "attack" => 0,
            "special" => 1,
            _ => return Err("button expected attack or special".into()),
        };
        let dir = DIRECTIONS.iter().position(|v| v.eq_ignore_ascii_case(&self.direction)).ok_or("direction unknown")?;
        Ok((b, i32::try_from(dir).expect("five directions")))
    }

    // Keep baked tracks in the same order as the shape table.
    fn regions(&self) -> impl Iterator<Item = &Region> {
        self.hits.iter().flat_map(|h| std::iter::once(&h.normal).chain(h.sweet.as_ref()))
    }

    fn tracked(&self) -> bool {
        self.hurt_track.is_some()
            || self.regions().any(|h| {
                h.track.is_some() || h.scale_track.is_some() || h.sphere_tracks.is_some() || h.capsule_tracks.is_some()
            })
    }

    fn records(&self) -> usize {
        self.movement.len()
            + self.attack_windows.len()
            + self.sections.len()
            + self.jumps.len()
            + self.windows.len()
            + self.regions().count()
            + self.actions.len()
            + self.points.len()
            + self.cancels.len()
            + self.actors.len()
    }

    fn validate(&self) -> Result<(), String> {
        if let Some(v) = self.held_throw
            && (!self.branch_only
                || self.throw.is_none()
                || self.button != "attack"
                || !self.guards.is_empty()
                || v.iter().any(|n| n.unsigned_abs() > 1000))
        {
            return Err(
                "held_throw requires an unguarded branch_only attack with throw and components within +/-1000".into()
            );
        }
        if self.allow_from_spot_dodge && (self.air || self.script_only || self.branch_only || self.pickup.is_some()) {
            return Err("allow_from_spot_dodge requires a regular ground move".into());
        }
        if self.branch_only && (self.script_only || self.pickup.is_some()) {
            return Err("branch_only conflicts with script_only or pickup".into());
        }
        if self.both_sides && (self.branch_only || self.script_only || !self.direction.eq_ignore_ascii_case("forward"))
        {
            return Err("both_sides requires a forward start".into());
        }
        if self.button == "item" {
            if self.pickup.is_none() || !self.guards.is_empty() || !self.direction.eq_ignore_ascii_case("neutral") {
                return Err("item requires pickup frame, neutral direction and no guards".into());
            }
        } else {
            self.input()?;
            if self.pickup.is_some() {
                return Err("pickup requires item button".into());
            }
        }
        if !guards::identifier(&self.name) {
            return Err("name invalid".into());
        }
        if self.slot != "FullBody" {
            return Err("slot expected FullBody".into());
        }
        if self.frames == 0 {
            return Err("frames must be positive".into());
        }
        // Limit the work in a single active cast, including guard checks and simultaneous spawns.
        if self.records() > 1024 {
            return Err(format!("{} records exceeds the per-move work budget of 1024", self.records()));
        }
        for (name, &[a, b]) in &self.windows {
            if !guards::identifier(name)
                || a.at(self.frames) >= b.at(self.frames)
                || b.at(self.frames) > seconds(self.frames)
                || std::mem::discriminant(&a) != std::mem::discriminant(&b)
            {
                return Err(format!("windows.{name} expected 0 <= start < end <= frames"));
            }
        }
        if self.movement.is_empty()
            && self.hold.is_none()
            && self.jumps.is_empty()
            && self.sections.is_empty()
            && self.actors.is_empty()
            && self.teleport.is_none()
            && self.hits.is_empty()
            && self.actions.is_empty()
            && self.points.is_empty()
            && self.charge.is_none()
            && self.throw.is_none()
            && self.pickup.is_none()
        {
            return Err("hits or a move effect required".into());
        }
        Ok(())
    }

    // Compile shorthand to the same guards and frame-zero writes used by explicit moves.
    fn costs(&mut self, d: &mut CharData) -> Result<(), String> {
        use super::{Guard, Literal, slots};
        let mut writes = Vec::new();
        for (kind, key) in [("cooldown", &self.cooldown), ("uses", &self.uses), ("counter", &self.cycle)] {
            let Some(name) = key else { continue };
            let field = slots::find(d, name)?;
            if field["kind"].as_str() != Some(kind) || kind != "counter" && slots::int(field, "min") != 0 {
                return Err(format!("expected {kind} slot {name}"));
            }
            let max = slots::int(field, "max");
            if kind != "counter" {
                let key = format!("_ready_{}", slots::index(field));
                if !d.fighter.pawn.contains_key(&format!("@guard.{key}")) {
                    guards::compile(
                        d,
                        vec![Guard::Compare {
                            name: key.clone(),
                            slot: name.clone(),
                            op: if kind == "uses" { "gt" } else { "eq" }.into(),
                            value: Literal::Integer(0),
                        }],
                    )?;
                } else if !d.fighter.pawn.contains_key(&format!("@cost.{key}")) {
                    return Err(format!("reserved state guard {key}"));
                }
                d.fighter.pawn.insert(format!("@cost.{key}"), Value::Bool(true));
                self.guards.push(key);
            }
            writes.push(match kind {
                "cooldown" => effects::Action::cost(name, "start", None, Some(max)),
                "uses" => effects::Action::cost(name, "add", Some(-1), None),
                _ => effects::Action::cost(name, "cycle", None, None),
            });
        }
        if !writes.is_empty() {
            self.actions.entry("0".into()).or_default().extend(writes);
        }
        Ok(())
    }
    fn entry(&self, d: &CharData) -> Result<AttackEntry, String> {
        let (button, dir) = self.input()?;
        Ok(AttackEntry {
            required_button_input: button,
            required_direction_input: dir,
            attack_montage: self.name.clone(),
            ability_slot: None,
            display_name: None,
            conditions: self.entry_checks(d)?,
            allow_pre_attack_rotation: true,
        })
    }
    // Multiple overlapping flags share the native active attack count. The
    // earliest also carries the air-use and landing policy for the whole move.
    fn attack_flags(&self) -> Result<Vec<Notify>, String> {
        let class = "AnimNotify_isAttackingFlag_C";
        let mut flags = Vec::new();
        if self.attack_windows.is_empty() {
            flags.push(state(
                class,
                [0, self.frames],
                [("NotifyBranchManager".into(), Value::Bool(true))].into(),
                self.frames,
            ));
        }
        for (i, phase) in self.attack_windows.iter().enumerate() {
            let span = self.window(&phase.window).map_err(|why| format!("attack_windows[{i}].{why}"))?;
            let mut props = Props::new();
            props.insert("NotifyBranchManager".into(), Value::Bool(phase.lock.unwrap_or(true)));
            for (field, enabled) in [
                ("AllowAirControl", phase.allow_air_control),
                ("AllowGroundControl", phase.allow_ground_control),
                ("AllowRotationChange", phase.allow_rotation_change),
                ("AllowWallSliding", phase.allow_wall_sliding),
            ] {
                if enabled {
                    props.insert(field.into(), Value::Bool(true));
                }
            }
            flags.push(timed(class, span, props));
        }
        for n in &mut flags {
            if self.allow_air_control {
                n.p.insert("AllowAirControl".into(), Value::Bool(true));
            }
            if self.allow_ground_control {
                n.p.insert("AllowGroundControl".into(), Value::Bool(true));
            }
            if self.stop_on_solid_landing {
                n.p.insert("StopOnSolidLanding".into(), Value::Bool(true));
            }
        }
        flags.sort_by(|a, b| a.t.total_cmp(&b.t));
        Ok(flags)
    }

    fn install_cancels(&self, d: &CharData, all: &[Move], events: &mut Vec<Notify>) -> Result<(), String> {
        // Priority is resolved among branches of a single native window.
        // Keep adjacent choices together only if they have the same gates.
        let mut start = 0;
        for edges in self.cancels.chunk_by(|a, b| {
            a.window == b.window && a.immediate == b.immediate && a.on_hit == b.on_hit && a.guards == b.guards
        }) {
            let edge = &edges[0];
            let mut props = Props::new();
            let mut conditions = checks(d, &edge.guards)?;
            if let Some(landed) = edge.on_hit {
                let key = if landed { "CurrentAttackHitCondition_C" } else { "CurrentAttackNotHitCondition_C" };
                conditions.push(Some(key.into()));
            }
            props.insert("BranchWindowConditions".into(), row(&conditions));
            if edge.immediate {
                props.insert("Immediate".into(), Value::Bool(true));
            }
            let mut branches = Vec::new();
            for (i, edge) in (start..).zip(edges) {
                if matches!(edge.target.as_str(), DODGE | JUMP) {
                    if edge.from_air.is_some() || edge.priority.is_some() {
                        return Err(format!("cancels[{i}] from_air and priority require an attack target"));
                    }
                    if edge.button.is_some() {
                        return Err(format!("cancels[{i}].button requires an attack target"));
                    }
                    if edge.direction.is_some() {
                        return Err(format!("cancels[{i}].direction requires an attack target"));
                    }
                    let flag = if edge.target == JUMP { "CanBranchToJump" } else { "CanBranchToEvade" };
                    props.insert(flag.into(), Value::Bool(true));
                    continue;
                }
                let dest = all
                    .iter()
                    .find(|m| m.name == edge.target)
                    .ok_or_else(|| format!("cancels[{i}].target unknown {}", edge.target))?;
                if dest.pickup.is_some() {
                    return Err(format!("cancels[{i}].target cannot bypass item reach"));
                }
                let input = edge.direction.as_ref().unwrap_or(&dest.direction);
                let direction = DIRECTIONS
                    .into_iter()
                    .chain(["ForwardUp", "ForwardDown", "BackUp", "BackDown"])
                    .find(|v| v.eq_ignore_ascii_case(input))
                    .ok_or_else(|| format!("cancels[{i}].direction unknown {input}"))?;
                let mut conditions = dest.entry_checks(d)?;
                if let Some(air) = edge.from_air.or(dest.branch_only.then_some(dest.air)) {
                    conditions
                        .push(Some(if air { "PlayerInAirCondition_C" } else { "PlayerOnGroundCondition_C" }.into()));
                }
                let button = match edge.button.as_deref().unwrap_or(&dest.button) {
                    "attack" => "HeavyAttack",
                    "special" => "SpecialAttack",
                    _ => return Err(format!("cancels[{i}].button expected attack or special")),
                };
                let br = Branch {
                    attack: dest.name.clone(),
                    button: format!("EActionButton::AB_{button}"),
                    direction: format!("EActionDirection::AD_{direction}"),
                    conditions,
                    priority: edge.priority.unwrap_or(1),
                    ability_slot: None,
                    allow_pre_attack_rotation: edge.turn.unwrap_or(!dest.branch_only),
                    display_name: None,
                    unique_id: format!("{}_{i}", self.name),
                };
                let Value::Obj(mut branch) = row(&br) else { unreachable!("branch") };
                // The notify reads UniqueID, whereas serde PascalCase yields UniqueId.
                branch.shift_remove("UniqueId");
                branch.insert("UniqueID".into(), Value::Str(br.unique_id));
                branches.push(Value::Obj(branch));
            }
            start += edges.len();
            if !branches.is_empty() {
                props.insert("Branches".into(), Value::Arr(branches));
                props.insert("CanBranchToSameAttack".into(), Value::Bool(true));
            }
            events.push(timed("AnimNotify_BranchWindow_C", self.window(&edge.window)?, props));
        }
        Ok(())
    }

    fn install(&self, d: &mut CharData, all: &[Move], action: i32, frame: &mut Vec<f32>) -> Result<(), String> {
        if self.pickup.is_none() && !self.script_only && !self.branch_only {
            let entry = self.entry(d)?;
            if self.allow_from_spot_dodge {
                super::evade::add_cancel(d, &entry, self.both_sides);
            }
            let button = entry.required_button_input;
            let table = match (button, self.air) {
                (0, false) => "AttacksNormalGround",
                (0, true) => "AttacksNormalAir",
                (_, false) => "AttacksSpecialGround",
                (_, true) => "AttacksSpecialAir",
            };
            let Some(Value::Arr(rows)) = d.fighter.pawn.get_mut(table) else { unreachable!("package pawn") };
            rows.push(row(&entry));
            if self.both_sides {
                rows.push(row(&AttackEntry { required_direction_input: 3, ..entry }));
            }
        }

        let mut events = self.attack_flags()?;
        air::install(self, d, &mut events)?;
        // The item manager selects this montage only while an item is in reach.
        if let Some(t) = self.pickup {
            if t >= self.frames {
                return Err("pickup must precede montage end".into());
            }
            let slot = if self.air { &mut d.def.pickup_air } else { &mut d.def.pickup_ground };
            if !slot.is_empty() {
                return Err("duplicate pickup for the same ground or air state".into());
            }
            slot.clone_from(&self.name);
            events.push(state("AnimNotify_ItemPickUp_C", [t, t + 1], Props::new(), self.frames));
        }
        if let Some(window) = &self.charge {
            d.fighter.components.pawn.entry(crate::combat::defense::RAGE_COMP.into()).or_insert_with(|| {
                mvs_data::fighter::Component {
                    ty: "Comp_Pawn_Rage_C".into(),
                    p: Value::Obj(Props::new()),
                    socket: None,
                }
            });
            events.push(timed("AnimNotify_RageCharge_C", self.window(window)?, Props::new()));
        }
        if let Some(t) = self.throw {
            if t >= self.frames {
                return Err("throw must precede montage end".into());
            }
            let mut props = Props::new();
            if let Some([x, y]) = self.held_throw {
                let (_, dir) = self.input()?;
                for direction in [dir, 3].into_iter().take(if dir == 2 { 2 } else { 1 }) {
                    if d.def.nav.hold.iter().any(|e| e.air == self.air && e.dir == direction) {
                        return Err("duplicate held_throw direction".into());
                    }
                    d.def.nav.hold.push(mvs_data::def::HoldOverride {
                        air: self.air,
                        dir: direction,
                        montage: Some(self.name.clone()),
                    });
                }
                props.insert("x".into(), Value::Num(f64::from(x) / 1000.));
                props.insert("y".into(), Value::Num(f64::from(y) / 1000.));
            }
            events.push(state(effects::LAUNCH, [t, t + 1], props, self.frames));
        }
        for (name, point) in &self.points {
            let span = point.pulse(self.frames);
            if !guards::identifier(name) || span[0] >= span[1] {
                return Err(format!("points.{name} invalid or beyond end"));
            }
            events.push(timed(effects::NOTIFY, span, [("point".into(), Value::Str(name.clone()))].into()));
        }
        let mut action_marks = std::collections::BTreeSet::new();
        for (key, actions) in &self.actions {
            let at = if key.ends_with("ms") {
                Mark::milliseconds(key).map_err(|why| format!("actions.{key} {why}"))?
            } else {
                Mark::Frame(
                    key.parse::<u16>()
                        .ok()
                        .filter(|t| t.to_string() == *key)
                        .ok_or_else(|| format!("actions.{key} expected a frame before montage end"))?,
                )
            };
            let span = at.pulse(self.frames);
            if span[0] >= span[1] || !action_marks.insert(span[0].to_bits()) {
                return Err(format!("actions.{key} duplicate or beyond end"));
            }
            let rows = effects::compile(d, actions).map_err(|why| format!("actions.{key}{why}"))?;
            events.push(timed(effects::NOTIFY, span, [("actions".into(), rows)].into()));
        }
        if let Some(t) = &self.teleport {
            events.push(t.install(d, self.frames)?);
        }
        for (i, actor) in self.actors.iter().enumerate() {
            let [at, pulse_end] = actor.at.pulse(self.frames);
            if at >= pulse_end {
                return Err(format!(
                    "actors[{i}].at {:?} must precede montage end at {} frames",
                    actor.at, self.frames
                ));
            }
            let kind = if actor.item() {
                "item"
            } else if actor.heal_ally > 0 {
                "heal"
            } else {
                "hit"
            };
            let key = format!("@actor.{kind}.{}.{i}", self.name);
            actor.install(d, &key, &self.name, Some((action, i))).map_err(|why| format!("actors[{i}].{why}"))?;
            let mut props = Props::new();
            props.insert("class".into(), Value::Str(key.clone()));
            let end = if let Some((activate, detach)) = actor.attachment() {
                if detach > self.frames {
                    return Err(format!("actors[{i}].motion.detach exceeds montage length"));
                }
                let mut activation = Props::new();
                activation.insert("SpawnedActorClass".into(), Value::Str(key.clone()));
                activation.insert("ActivateAllObjects".into(), Value::Bool(true));
                activation.insert("UpdateCharge".into(), Value::Bool(true));
                events.push(state("AnimNotify_ActivateSpawned_C", [activate, activate + 1], activation, self.frames));
                props.insert("ActorClass".into(), Value::Str(key.clone()));
                props.insert("DestroyAllActorsOnNotifyEnd".into(), Value::Bool(true));
                Mark::Frame(detach).at(self.frames)
            } else {
                pulse_end
            };
            events.push(timed(actors::SPAWN, [at, end], props));
        }
        for (i, h) in self.hits.iter().enumerate() {
            let mut props = h.normal.compile(self, d, frame).map_err(|why| format!("hits[{i}].{why}"))?;
            actors::stamp(&mut props, action, i);
            let mut class = "AnimNotify_Hitframe_C";
            if let Some(landed) = h.on_hit {
                if h.sweet.is_some() {
                    return Err(format!("hits[{i}].on_hit cannot gate a sweet spot"));
                }
                // The native conditional notify disables the box when its condition succeeds.
                class = "AnimNotify_Hitframe_Conditional_C";
                let skip = if landed { "CurrentAttackNotHitCondition_C" } else { "CurrentAttackHitCondition_C" };
                props.insert("Conditions".into(), row(&[skip]));
                props.insert("ConditionalHitboxDisableOverride".into(), Value::Bool(true));
            }
            if let Some(region) = &h.sweet {
                // Both regions share one native hit set and one guest contact index.
                class = "AnimNotify_SweetSpotHitframe_C";
                let mut sweet = region.compile(self, d, frame).map_err(|why| format!("hits[{i}].sweet.{why}"))?;
                actors::stamp(&mut sweet, action, i);
                for (key, value) in sweet {
                    let suffix = if key == "HitBoxTags" { "Tags" } else { &key };
                    props.insert(format!("SweetSpot_{suffix}"), value);
                }
            }
            events.push(timed(class, self.window(&h.window)?, props));
        }
        self.install_cancels(d, all, &mut events)?;
        movement::install(self, &mut events)?;
        let sections = sections::install(self, d, &mut events)?;
        // Notify keys partition each montage into KEY_STRIDE entries. Reserve the sentinel.
        if events.len() >= 4096 || (events.len() >= 2048 && self.hits.iter().any(|h| h.sweet.is_some())) {
            return Err(format!("{} compiled notifies exceeds the key space", events.len()));
        }
        events.sort_by(|a, b| a.t.total_cmp(&b.t));
        d.fighter.montages.insert(self.name.clone(), montage(self.name.clone(), self.frames, sections, events));
        Ok(())
    }
}

fn montage(name: String, frames: u16, sections: Vec<mvs_data::fighter::Section>, events: Vec<Notify>) -> Montage {
    let length = seconds(frames);
    let segment = Segment {
        anim: "PackageBody".into(),
        anim_type: "AnimSequence".into(),
        start: 0.,
        a0: 0.,
        a1: 1.,
        rate: 1. / length,
        loops: 1.,
    };
    Montage {
        name,
        length,
        blend_in: 0.,
        blend_out: 0.,
        auto_blend_out: true,
        blend_out_trigger_time: -1.,
        blend_out_option: None,
        rate_scale: 1.,
        sections,
        slots: vec![Slot { slot: "FullBody".into(), segments: vec![segment], empty_segments: None, additive: None }],
        notifies: events,
        group: None,
        holds_source: None,
        keeps_nav: None,
        skin_slot_notifies: Vec::new(),
    }
}

// Use ordinary taunt branches and the separate intro slot. Clip metadata
// must never determine how long a fighter is locked in a taunt.
fn presentation(d: &mut CharData, intro: u16, taunts: &[u16]) -> Result<(), String> {
    if taunts.len() > 4 {
        return Err("taunt_frames accepts up to four slots".into());
    }
    for (i, &frames) in std::iter::once(&intro).chain(taunts).enumerate() {
        if frames == 0 {
            continue;
        }
        let clip = ["intro", "taunt", "taunt2", "taunt3", "taunt4"][i];
        let name = format!("@{}.{clip}", d.key);
        if d.fighter.montages.keys().any(|k| k.eq_ignore_ascii_case(&name)) {
            return Err(format!("{clip} conflicts with a move name"));
        }
        let mut events = vec![];
        if i == 0 {
            d.fighter.skin.intro_montage = Some(name.clone());
        } else {
            let table = d.fighter.taunt_table.get_or_insert_with(Default::default);
            table.insert(
                name.clone(),
                mvs_data::fighter::TauntEntry {
                    slug: clip.into(),
                    montage: Some(name.clone()),
                    conds: vec![],
                    priority: 0.,
                    sticker: None,
                },
            );
            events.push(state(
                "AnimNotify_isAttackingFlag_C",
                [0, frames],
                [("NotifyBranchManager".into(), Value::Bool(true))].into(),
                frames,
            ));
        }
        let sections = vec![mvs_data::fighter::Section { name: "Default".into(), next: None, t: 0. }];
        d.fighter.montages.insert(name.clone(), montage(name, frames, sections, events));
    }
    Ok(())
}

const HURT_TRACKS: &str = "@package.hurt_tracks";

// Two root coordinates, then the body's two endpoints and its radius multiplier.
// The regular box sampler applies actor scaling and facing after this step.
fn capsule(frame: &mut [f32], base_radius: f64, [forward, up, radius, half]: [i16; 4]) {
    let (x, y) = (f32::from(forward), f32::from(up));
    let extent = f32::from(half) - f32::from(radius);
    let scale = crate::math::narrow(f64::from(radius) / base_radius);
    frame[2..9].copy_from_slice(&[x, y - extent, 0., x, y + extent, 0., scale]);
}

pub(crate) fn form_hurt(w: &crate::World, f: crate::fighter::FighterId, anim: &str, frame: &mut [f32]) {
    let Some(shape) = super::script::hurt(w, f) else { return };
    let d = w.char_data(f);
    if d.fighter.pawn.get(HURT_TRACKS).and_then(Value::as_obj).is_some_and(|clips| clips.contains_key(anim)) {
        return;
    }
    capsule(frame, d.boxes.shapes[0].radius, shape);
}

/// Only tracked moves need their own clip. Box samples contain every
/// shape, so cap the expanded float count before allocating each clip.
fn bake_tracks(d: &mut CharData, moves: &[Move], base: &[f32], mut offset: usize) -> Result<(), String> {
    let mut hurt_clips = Props::new();
    for m in moves {
        let start = offset;
        offset += m.regions().map(|h| 4 * h.spheres.len() + 7 * h.capsules.len()).sum::<usize>();
        if !m.tracked() {
            continue;
        }
        let n = usize::from(m.frames);
        if d.box_data.0.len() + (n + 1) * base.len() > 4_194_304 {
            return Err("baked hit tracks exceed 16 MiB".into());
        }
        if let Some(track) = &m.hurt_track {
            if track.len() != n {
                return Err(format!("{} hurt_track requires {n} samples", m.name));
            }
            if track.iter().any(|&[_, _, radius, half]| radius < 1 || half < radius) {
                return Err(format!("{} hurt_track needs 1 <= radius <= half height", m.name));
            }
            hurt_clips.insert(m.name.clone(), Value::Bool(true));
        }
        for h in m.regions() {
            if h.track.as_ref().is_some_and(|track| track.len() != n) {
                return Err(format!("{} hit track requires {n} samples", m.name));
            }
            if let Some(tracks) = &h.sphere_tracks {
                if h.track.is_some() {
                    return Err(format!("{} cannot combine track and sphere_tracks", m.name));
                }
                if tracks.len() != h.spheres.len() || tracks.iter().any(|t| t.len() != n) {
                    return Err(format!("{} sphere_tracks requires {n} samples per sphere", m.name));
                }
            }
            if let Some(tracks) = &h.capsule_tracks {
                if h.track.is_some() {
                    return Err(format!("{} cannot combine track and capsule_tracks", m.name));
                }
                if tracks.len() != h.capsules.len() || tracks.iter().any(|t| t.len() != n) {
                    return Err(format!("{} capsule_tracks requires {n} samples per capsule", m.name));
                }
            }
            if let Some(scales) = &h.scale_track
                && (scales.len() != n || scales.iter().any(|v| !(1..=1000).contains(v)))
            {
                return Err(format!("{} scale_track requires {n} percentages in 1..=1000", m.name));
            }
        }
        let first = d.box_data.0.len();
        d.box_data.0.reserve_exact(base.len() * (n + 1));
        for frame in 0..=n {
            // Time zero and the first local advance both sample frame zero.
            let i = frame.saturating_sub(1);
            let end = d.box_data.0.len();
            d.box_data.0.extend_from_slice(base);
            let pose = &mut d.box_data.0[end..];
            if let Some(track) = &m.hurt_track {
                capsule(pose, d.boxes.shapes[0].radius, track[i]);
            }
            let mut at = start;
            for h in m.regions() {
                let shared = h.track.as_ref().map_or([0, 0], |v| v[i]);
                let scale = h.scale_track.as_ref().map_or(1., |v| f32::from(v[i]) / 100.);
                for sphere in 0..h.spheres.len() {
                    let [forward, up] = h.sphere_tracks.as_ref().map_or(shared, |tracks| tracks[sphere][i]);
                    pose[at] += f32::from(forward);
                    pose[at + 1] += f32::from(up);
                    pose[at + 3] = scale;
                    at += 4;
                }
                for index in 0..h.capsules.len() {
                    let [x, y] = shared;
                    let delta = h.capsule_tracks.as_ref().map_or([x, y, x, y], |tracks| tracks[index][i]);
                    for (axis, value) in [0, 1, 3, 4].into_iter().zip(delta) {
                        pose[at + axis] += f32::from(value);
                    }
                    pose[at + 6] = scale;
                    at += 7;
                }
            }
        }
        let length = seconds(m.frames);
        d.boxes.anims.insert(
            m.name.clone(),
            mvs_data::boxes::BoxAnim {
                num_frames: u32::from(m.frames) + 1,
                length,
                rate_scale: 1.,
                root_motion: false,
                offset: u32::try_from(first).expect("bounded box data"),
                step: None,
            },
        );
        let seg = &mut d.fighter.montages.get_mut(&m.name).expect("installed move").slots[0].segments[0];
        seg.anim.clone_from(&m.name);
        seg.a1 = length;
        seg.rate = 1.;
    }
    if !hurt_clips.is_empty() {
        d.fighter.pawn.insert(HURT_TRACKS.into(), Value::Obj(hurt_clips));
    }
    Ok(())
}

impl Region {
    fn compile(&self, m: &Move, d: &mut CharData, frame: &mut Vec<f32>) -> Result<Props, String> {
        let mut props = Power {
            damage: self.damage,
            base: self.base,
            scaling: self.scaling,
            launch: self.launch,
            pause_ms: None,
            dealer_pause: None,
            armor_pierce: false,
            directional: false,
            line_of_sight: false,
            reaction: self.reaction,
            pause: self.pause,
        }
        .packet(&m.name, false)?;
        if let Some(ticks) = self.attacker_pause {
            props.insert("@attacker_pause".into(), Value::Num(seconds(ticks)));
        }
        for (field, value) in [("HitStunMult", self.stun_mult), ("KBI_Multiplier", self.kbi_mult)] {
            if !(0.0..=65535.).contains(&value) {
                return Err(format!("{field} outside 0..65535"));
            }
            props.insert(field.into(), Value::Num(value));
        }
        if let Some(v) = &self.vacuum {
            if v.duration_ms == 0 || !(0.0..=1.).contains(&v.strength) {
                return Err("vacuum needs positive duration_ms and strength in 0..=1".into());
            }
            // No target socket means the attacking fighter's center, independent of the visual rig.
            props.insert(
                "VacuumInfo".into(),
                row(&serde_json::json!({
                    "UseVacuumKnockBack":true, "VacuumTowardsInstigatingFighter":true,
                    "VacuumStrengthAlpha":v.strength, "VacuumDuration":f64::from(v.duration_ms)/1000.,
                    "VacuumSocketOffset":{"X":v.offset[0],"Y":v.offset[1]}
                })),
            );
        }
        // Every fighter copy carries the complete box frame, including inactive shapes.
        let count = self.spheres.len() + self.capsules.len();
        if count == 0 || d.boxes.shapes.len() + count > 1025 {
            return Err("spheres or capsules expected, at least one per hit and at most 1024 total".into());
        }
        let tag = format!("Contact{}", d.boxes.shapes.len());
        let spheres = self.spheres.iter().map(|&[x, y, r]| ([x, y], None, r));
        let capsules = self.capsules.iter().map(|&[x, y, u, v, r]| ([x, y], Some([u, v]), r));
        for ([u, v], end, r) in spheres.chain(capsules) {
            let kind = if end.is_some() { "Capsule" } else { "Sphere" };
            if r < 1 {
                return Err(format!("{}s radius {r} must be positive", kind.to_ascii_lowercase()));
            }
            let mut tags = vec![format!("{tag}2D")];
            if self.ignore_hitstun {
                tags.push("IgnoreHitStun".into());
            }
            let shape = mvs_data::boxes::BoxShape {
                name: format!("{kind}{}", d.boxes.shapes.len()),
                kind: BoxKind::Hit,
                tags,
                capsule: end.is_some(),
                radius: f64::from(r),
                half_height: 0.,
                ..d.boxes.shapes[0].clone()
            };
            d.boxes.shapes.push(shape);
            frame.extend([f32::from(u), f32::from(v), 0.]);
            if let Some([x, y]) = end {
                frame.extend([f32::from(x), f32::from(y), 0.]);
            }
            frame.push(1.);
        }
        super::contact::compile(d, &self.contact, false, &mut props)?;
        props.insert("HitBoxTags".into(), Value::Arr(vec![Value::Str(tag)]));
        if self.mirror {
            props.insert("KnockBackMirror".into(), Value::Bool(true));
        }
        Ok(props)
    }
}

/// Preserve the author's window names only for a developer recording.
pub(super) fn describe(source: &str) -> Result<super::debug::Moves, String> {
    let script: Script = toml::from_str(source).map_err(|e| e.to_string())?;
    Ok(script.moves.iter().map(|m| (m.name.clone(), details(m, &script.moves))).collect())
}

fn details(m: &Move, all: &[Move]) -> super::debug::Move {
    let mut cancels = Vec::new();
    for edge in &m.cancels {
        if matches!(edge.target.as_str(), DODGE | JUMP) {
            cancels.push(super::debug::Cancel {
                window: edge.window.clone(),
                target: edge.target.clone(),
                button: edge.target[1..].into(),
                direction: "any".into(),
                guards: edge.guards.clone(),
            });
            continue;
        }
        let Some(dest) = all.iter().find(|d| d.name == edge.target) else { continue };
        cancels.push(super::debug::Cancel {
            window: edge.window.clone(),
            target: edge.target.clone(),
            button: edge.button.clone().unwrap_or_else(|| dest.button.clone()),
            direction: edge.direction.clone().unwrap_or_else(|| dest.direction.clone()),
            guards: edge.guards.iter().chain(&dest.guards).cloned().collect(),
        });
    }
    super::debug::Move {
        frames: m.frames,
        windows: m.windows.iter().map(|(k, span)| (k.clone(), span.map(|t| t.at(m.frames)))).collect(),
        cancels,
    }
}

#[derive(Clone, Debug)]
pub(super) struct Library {
    source: Option<Arc<str>>,
    records: usize,
}

pub(super) fn link(defs: &[Definition], setup: &crate::MatchSetup) -> Result<Vec<Definition>, String> {
    exports::link(defs, setup)
}

impl Definition {
    pub fn with_moves(mut self, source: &str) -> Result<Self, String> {
        if source.len() > 1_048_576 {
            return Err("moves file exceeds 1 MiB".into());
        }
        let mut script: Script = toml::from_str(source).map_err(|e| format!("moves: {e}"))?;
        // Limit table scans during input selection and total definitions held in memory.
        if !(1..=512).contains(&script.moves.len()) {
            return Err("moves expected 1..512".into());
        }
        if script.moves.iter().map(Move::records).sum::<usize>() > 8192 {
            return Err("moves exceed the script budget of 8192 records".into());
        }
        self.2 = exports::library(&script.moves, source, self.1.as_ref().is_some_and(|b| b.program.reads_borrow()))?;
        let d = Arc::make_mut(&mut self.0);
        if !d.fighter.montages.is_empty() {
            return Err("moves already loaded".into());
        }
        air::configure(d, script.air_specials.as_ref())?;
        script.effects.install(d)?;
        if !script.timelines.is_empty() {
            let binding = self.1.as_mut().ok_or("timelines require a script")?;
            super::script::time::validate(&script.timelines)?;
            Arc::make_mut(binding).timelines = script.timelines;
        }
        if !script.helpers.is_empty() {
            let binding = self.1.as_mut().ok_or("helpers require a script")?;
            super::script::helpers::install(d, Arc::make_mut(binding), script.helpers)?;
        }
        for (i, m) in script.moves.iter().enumerate() {
            if m.script_only && (self.1.is_none() || m.pickup.is_some()) {
                return Err(format!("moves[{i}].script_only requires a script and a non-item move ({})", m.name));
            }
            m.validate().map_err(|e| format!("moves[{i}].{e} (move {})", m.name))?;
            if script.moves[..i].iter().any(|a| a.name.eq_ignore_ascii_case(&m.name)) {
                return Err(format!("moves[{i}].name duplicate {}", m.name));
            }
        }
        // Qualify internal montage and decay names so a local name cannot
        // select special handling for a built-in asset.
        for m in &mut script.moves {
            m.costs(d).map_err(|why| format!("{}: {why}", m.name))?;
            m.name = format!("@{}.{}", d.key, m.name);
            for edge in &mut m.cancels {
                if !matches!(edge.target.as_str(), DODGE | JUMP) {
                    edge.target = format!("@{}.{}", d.key, edge.target);
                }
            }
        }
        let mut frame = d.box_data.0[..9].to_vec();
        for (i, m) in script.moves.iter().enumerate() {
            if let Some(binding) = self.1.as_mut() {
                let entry = if m.pickup.is_some() || m.branch_only {
                    None
                } else {
                    Some(super::script::Move { air: m.air, script_only: m.script_only, row: m.entry(d)? })
                };
                let binding = Arc::make_mut(binding);
                binding.moves.push(entry);
                binding.names.push(m.name.clone());
            }
            m.install(d, &script.moves, i32::try_from(i).expect("bounded moves"), &mut frame)
                .map_err(|why| format!("moves[{i}].{why} (move {})", m.name))?;
        }
        presentation(d, script.intro_frames, &script.taunt_frames)?;
        d.boxes.stride = u32::try_from(frame.len()).expect("bounded shape count");
        d.box_data.0 = frame.repeat(2);
        bake_tracks(d, &script.moves, &frame, 9)?;
        let h = &mut d.fighter.slot_holds;
        h.nodes.push(SlotHoldNode { node: "Action".into(), slot: "FullBody".into(), always: true });
        h.graph.nodes.push(SlotGraphNode::Slot { node: "Action".into(), slot: "FullBody".into(), src: 0 });
        h.graph.root = 1;
        Ok(self)
    }

    /// The catalog also bounds the expanded samples across packages.
    pub fn track_bytes(&self) -> usize {
        if super::full::active(&self.0) {
            return self.0.box_data.0.len() * size_of::<f32>();
        }
        self.0.box_data.0.len().saturating_sub(2 * self.0.boxes.stride as usize) * size_of::<f32>()
    }
}

/// The same damage and launch limits for direct and spawned hits.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Power {
    #[serde(deserialize_with = "numbers::scalar")]
    damage: f64,
    #[serde(deserialize_with = "numbers::scalar")]
    base: f64,
    #[serde(deserialize_with = "numbers::scalar")]
    scaling: f64,
    #[serde(deserialize_with = "numbers::pair")]
    launch: [f64; 2],
    pause: u16,
    pause_ms: Option<u16>,
    dealer_pause: Option<bool>,
    #[serde(default)]
    armor_pierce: bool,
    #[serde(default)]
    directional: bool,
    #[serde(default)]
    line_of_sight: bool,
    reaction: Option<u8>,
}
impl Power {
    pub(super) fn actor_packet(&self, name: &str) -> Result<Props, String> {
        let mut p = self.packet(name, true)?;
        let dir = p.shift_remove("KnockBackDirection").expect("compiled direction");
        p.insert("KnockBackDirectionVector".into(), dir);
        if let Some(ms) = self.pause_ms {
            if self.pause != 0 {
                return Err("pause_ms requires pause = 0".into());
            }
            p.insert("HitPauseTime".into(), Value::Num(f64::from(ms) / 1000.));
        }
        p.insert("ApplyHitPauseToDamageDealer".into(), Value::Bool(self.dealer_pause.unwrap_or(true)));
        p.insert("ArmorPierce".into(), Value::Bool(self.armor_pierce));
        p.insert("DirectionalKnockback".into(), Value::Bool(self.directional));
        p.insert("DoLOSCheck".into(), Value::Bool(self.line_of_sight));
        Ok(p)
    }

    fn packet(&self, name: &str, _actor: bool) -> Result<Props, String> {
        // Match the unsigned integer power fields. The actor path also accepts fractional
        // scaling and direction, so reject non-finite or overflowing values before narrowing.
        for (field, v) in [("damage", self.damage), ("base", self.base)] {
            if !(0.0..=65535.).contains(&v) {
                return Err(format!("{field} {v} outside 0..65535"));
            }
        }
        if !(0.0..=65535.).contains(&self.scaling) {
            return Err(format!("scaling {} outside 0..65535", self.scaling));
        }
        let [x, y] = self.launch;
        if (!self.directional && [x, y] == [0., 0.]) || ![x, y].into_iter().all(|v| (-65535.0..=65535.).contains(&v)) {
            return Err(format!("launch [{x},{y}] expected nonzero direction within 65535"));
        }
        let p = serde_json::json!({
            "Damage":self.damage,"BaseKnockBack":self.base,"KnockBackScaling":self.scaling,
            "KnockBackDirection":{"X":x,"Y":y},"HitPauseTime":seconds(self.pause),"HitStunMult":1,"KBI_Multiplier":1,
            "ApplyHitPauseToDamageDealer":true,"HitEachActorOnlyOnce":true,"AttackDecayName":name
        });
        let Value::Obj(mut p) = row(&p) else { unreachable!("hit") };
        if let Some(r) = self.reaction {
            if r > 6 {
                return Err("reaction exceeds 6".into());
            }
            p.insert("HitReaction".into(), Value::Num(f64::from(r)));
        }
        Ok(p)
    }
}

#[test]
fn attack_lock_can_end_before_recovery_cancels() {
    let source = r#"
[[moves]]
name = "Palm"
air = false
button = "attack"
direction = "neutral"
slot = "FullBody"
frames = 26
windows = { startup = [0, 4], busy = [0, 8], recovery = [8, 26] }
points = { flash = 4 }
attack_windows = [{window = "startup", allow_rotation_change = true}, {window = "busy"}]
cancels = [
    {window = "recovery", target = "Palm", immediate = true, from_air = false, priority = 2},
    {window = "recovery", target = "Palm", immediate = true, from_air = true},
    {window = "recovery", target = "@jump", immediate = true},
    {window = "recovery", target = "@dodge", immediate = true, on_hit = true},
]
"#;
    let def = Definition::new("mod.test.palm", Default::default()).unwrap().with_moves(source).unwrap();
    let events = &def.0.fighter.montages["@mod.test.palm.Palm"].notifies;
    let mut flags = events.iter().filter(|e| e.cls == "AnimNotify_isAttackingFlag_C");
    assert!(matches!(flags.next().unwrap().p["AllowRotationChange"], Value::Bool(true)));
    let lock = flags.next().unwrap();
    assert!(flags.next().is_none());
    let mut windows = events.iter().filter(|e| e.cls == "AnimNotify_BranchWindow_C");
    let free = windows.next().unwrap();
    assert!((lock.t + lock.dur - free.t).abs() < 1e-9);
    assert!(matches!(free.p["CanBranchToJump"], Value::Bool(true)));
    let choices = free.p["Branches"].as_arr().unwrap();
    assert_eq!(choices.len(), 2);
    let first = choices[0].as_obj().unwrap();
    assert_eq!(first["Priority"].as_f64(), Some(2.));
    assert_eq!(first["Conditions"].as_arr().unwrap()[0].as_str(), Some("PlayerOnGroundCondition_C"));
    assert!(matches!(windows.next().unwrap().p["CanBranchToEvade"], Value::Bool(true)));
    assert!(windows.next().is_none());
}
