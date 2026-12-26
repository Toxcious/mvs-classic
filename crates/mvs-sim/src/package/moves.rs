//! Compile bounded Lab scripts into the ordinary pawn, montage and box tables.
//! No script runs during a step. Compiled notifies drive contact, effects and cancels. The attack flag owns the action lock.
use super::{Definition, actors, effects, guards};
use mvs_data::{
    CharData, Props, Value,
    boxes::BoxKind,
    fighter::{AttackEntry, Branch, Montage, Notify, NotifyTick, Section, Segment, Slot, SlotGraphNode, SlotHoldNode},
};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    moves: Vec<Move>,
    #[serde(default)]
    effects: effects::Rules,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    name: String,
    air: bool,
    button: String,
    direction: String,
    slot: String,
    frames: u16,
    #[serde(default)]
    guards: Vec<String>,
    windows: BTreeMap<String, [u16; 2]>,
    #[serde(default)]
    hits: Vec<Hit>,
    #[serde(default)]
    actors: Vec<actors::Spawn>,
    teleport: Option<Transfer>,
    #[serde(default)]
    stop_on_solid_landing: bool,
    #[serde(default)]
    actions: BTreeMap<String, Vec<effects::Action>>,
    charge: Option<String>,
    throw: Option<u16>,
    pickup: Option<u16>,
    #[serde(default)]
    cancels: Vec<Cancel>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hit {
    window: String,
    // Each sphere is [forward, up, radius] in simulation units.
    spheres: Vec<[i16; 3]>,
    damage: u16,
    base: u16,
    scaling: u16,
    launch: [i16; 2],
    pause: u16,
    #[serde(default)]
    ignore_hitstun: bool,
    #[serde(default)]
    contact: Vec<super::contact::Contact>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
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
        if self.at >= frames
            || !(1..=5000).contains(&self.range)
            || !(17..=1500).contains(&self.travel_ms)
            || self.offset.iter().any(|n| n.unsigned_abs() > 600)
        {
            return Err(
                "teleport requires at before end, range 1..5000, travel_ms 17..1500 and offset within 600".into()
            );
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

    Notify {
        cls: cls.into(),
        inst: None,
        t: at(start),
        dur: at(end) - at(start),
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

const DIRECTIONS: [&str; 5] = ["Up", "Down", "Forward", "Back", "Neutral"];

impl Move {
    fn window(&self, key: &str) -> Result<[u16; 2], String> {
        self.windows.get(key).copied().ok_or_else(|| format!("window unknown {key}"))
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

    fn validate(&self) -> Result<(), String> {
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
        if !(2..=360).contains(&self.frames) {
            return Err("frames outside 2..360".into());
        }
        if self.windows.len() > 32 {
            return Err("windows exceeds 32".into());
        }
        for (name, &[a, b]) in &self.windows {
            if !guards::identifier(name) || a >= b || b > self.frames {
                return Err(format!("windows.{name} expected 0 <= start < end <= frames"));
            }
        }
        if self.hits.len() > 16 || self.actions.len() > 16 {
            return Err("hits and actions each allow at most 16 entries".into());
        }
        if self.actors.len() > 8 {
            return Err("actors exceeds 8".into());
        }
        if self.actors.is_empty()
            && self.teleport.is_none()
            && self.hits.is_empty()
            && self.actions.is_empty()
            && self.charge.is_none()
            && self.throw.is_none()
            && self.pickup.is_none()
        {
            return Err("hits or a move effect required".into());
        }
        if self.cancels.len() > 16 {
            return Err("cancels exceeds 16".into());
        }
        Ok(())
    }

    fn install(&self, d: &mut CharData, all: &[Move], frame: &mut Vec<f32>) -> Result<(), String> {
        if self.pickup.is_none() {
            let (button, dir) = self.input()?;
            let entry = AttackEntry {
                required_button_input: button,
                required_direction_input: dir,
                attack_montage: self.name.clone(),
                ability_slot: None,
                display_name: None,
                conditions: checks(d, &self.guards)?,
                allow_pre_attack_rotation: true,
            };
            let table = match (button, self.air) {
                (0, false) => "AttacksNormalGround",
                (0, true) => "AttacksNormalAir",
                (_, false) => "AttacksSpecialGround",
                (_, true) => "AttacksSpecialAir",
            };
            let Some(Value::Arr(rows)) = d.fighter.pawn.get_mut(table) else { unreachable!("package pawn") };
            rows.push(row(&entry));
        }

        let mut events = vec![state(
            "AnimNotify_isAttackingFlag_C",
            [0, self.frames],
            [("NotifyBranchManager".into(), Value::Bool(true))].into(),
            self.frames,
        )];
        if self.stop_on_solid_landing {
            if !self.air {
                return Err("stop_on_solid_landing requires an air move".into());
            }
            events[0].p.insert("StopOnSolidLanding".into(), Value::Bool(true));
        }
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
            events.push(state("AnimNotify_RageCharge_C", self.window(window)?, Props::new(), self.frames));
        }
        if let Some(t) = self.throw {
            if t >= self.frames {
                return Err("throw must precede montage end".into());
            }
            events.push(state(effects::LAUNCH, [t, t + 1], Props::new(), self.frames));
        }
        for (key, actions) in &self.actions {
            let t = key
                .parse::<u16>()
                .ok()
                .filter(|&t| t < self.frames && t.to_string() == *key)
                .ok_or_else(|| format!("actions.{key} expected a frame before montage end"))?;
            let rows = effects::compile(d, actions).map_err(|why| format!("actions.{key}{why}"))?;
            events.push(state(effects::NOTIFY, [t, t + 1], [("actions".into(), rows)].into(), self.frames));
        }
        if let Some(t) = &self.teleport {
            events.push(t.install(d, self.frames)?);
        }
        for (i, actor) in self.actors.iter().enumerate() {
            let at = actor.at;
            if at >= self.frames {
                return Err(format!("actors[{i}].at must precede montage end"));
            }
            let kind = if actor.heal_ally > 0 { "heal" } else { "hit" };
            let key = format!("@actor.{kind}.{}.{i}", self.name);
            actor.install(d, &key, &self.name).map_err(|why| format!("actors[{i}].{why}"))?;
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
                detach
            } else {
                at + 1
            };
            events.push(state(actors::SPAWN, [at, end], props, self.frames));
        }
        for (i, h) in self.hits.iter().enumerate() {
            events.push(h.compile(self, d, frame).map_err(|why| format!("hits[{i}].{why}"))?);
        }
        for (i, edge) in self.cancels.iter().enumerate() {
            let dest = all
                .iter()
                .find(|m| m.name == edge.target)
                .ok_or_else(|| format!("cancels[{i}].target unknown {}", edge.target))?;
            if dest.pickup.is_some() {
                return Err(format!("cancels[{i}].target cannot bypass item reach"));
            }
            if self.air != dest.air {
                return Err(format!("cancels[{i}].target must use same ground or air state"));
            }
            let br = Branch {
                attack: dest.name.clone(),
                button: format!(
                    "EActionButton::AB_{}",
                    if dest.button == "attack" { "HeavyAttack" } else { "SpecialAttack" }
                ),
                direction: format!(
                    "EActionDirection::AD_{}",
                    DIRECTIONS.iter().find(|v| v.eq_ignore_ascii_case(&dest.direction)).expect("validated direction")
                ),
                conditions: checks(d, &dest.guards)?,
                priority: 1,
                ability_slot: None,
                allow_pre_attack_rotation: true,
                display_name: None,
                unique_id: format!("{}_{i}", self.name),
            };
            let mut props = Props::new();
            let Value::Obj(mut branch) = row(&br) else { unreachable!("branch") };
            // The notify reads UniqueID, whereas serde PascalCase yields UniqueId.
            branch.shift_remove("UniqueId");
            branch.insert("UniqueID".into(), Value::Str(br.unique_id));
            props.insert("Branches".into(), Value::Arr(vec![Value::Obj(branch)]));
            props.insert("CanBranchToSameAttack".into(), Value::Bool(true));
            props.insert("BranchWindowConditions".into(), row(&checks(d, &edge.guards)?));
            events.push(state("AnimNotify_BranchWindow_C", self.window(&edge.window)?, props, self.frames));
        }
        events.sort_by(|a, b| a.t.total_cmp(&b.t));
        let length = seconds(self.frames);
        let segment = Segment {
            anim: "PackageBody".into(),
            anim_type: "AnimSequence".into(),
            start: 0.,
            a0: 0.,
            a1: 1.,
            rate: 1. / length,
            loops: 1.,
        };
        d.fighter.montages.insert(
            self.name.clone(),
            Montage {
                name: self.name.clone(),
                length,
                blend_in: 0.,
                blend_out: 0.,
                auto_blend_out: true,
                blend_out_trigger_time: -1.,
                blend_out_option: None,
                rate_scale: 1.,
                sections: vec![Section { name: "Default".into(), next: None, t: 0. }],
                slots: vec![Slot {
                    slot: self.slot.clone(),
                    segments: vec![segment],
                    empty_segments: None,
                    additive: None,
                }],
                notifies: events,
                group: None,
                holds_source: None,
                keeps_nav: None,
                skin_slot_notifies: Vec::new(),
            },
        );
        Ok(())
    }
}

impl Hit {
    fn compile(&self, m: &Move, d: &mut CharData, frame: &mut Vec<f32>) -> Result<Notify, String> {
        let window = m.window(&self.window)?;
        let mut props = Power {
            damage: self.damage,
            base: self.base,
            scaling: f64::from(self.scaling),
            launch: self.launch.map(f64::from),
            pause_ms: None,
            dealer_pause: None,
            armor_pierce: false,
            directional: false,
            line_of_sight: false,
            reaction: None,
            pause: self.pause,
        }
        .packet(&m.name, false)?;
        if !(1..=8).contains(&self.spheres.len()) || d.boxes.shapes.len() + self.spheres.len() > 65 {
            return Err("spheres expected 1..8 per hit and at most 64 total".into());
        }
        let tag = format!("Contact{}", d.boxes.shapes.len());
        for &[u, v, r] in &self.spheres {
            if u.unsigned_abs() > 600 || v.unsigned_abs() > 600 || !(1..=180).contains(&r) {
                return Err("spheres expected offsets within 600 and radius 1..180".into());
            }
            let mut tags = vec![format!("{tag}2D")];
            if self.ignore_hitstun {
                tags.push("IgnoreHitStun".into());
            }
            let shape = mvs_data::boxes::BoxShape {
                name: format!("Sphere{}", d.boxes.shapes.len()),
                kind: BoxKind::Hit,
                tags,
                capsule: false,
                radius: f64::from(r),
                half_height: 0.,
                ..d.boxes.shapes[0].clone()
            };
            d.boxes.shapes.push(shape);
            frame.extend([f32::from(u), f32::from(v), 0., 1.]);
        }
        super::contact::compile(d, &self.contact, false, &mut props)?;
        props.insert("HitBoxTags".into(), Value::Arr(vec![Value::Str(tag)]));
        Ok(state("AnimNotify_Hitframe_C", window, props, m.frames))
    }
}

/// Preserve the author's window names only for a developer recording.
pub(super) fn describe(source: &str) -> Result<super::debug::Moves, String> {
    let script: Script = toml::from_str(source).map_err(|e| e.to_string())?;
    let mut out = BTreeMap::new();
    for m in &script.moves {
        let mut cancels = Vec::new();
        for edge in &m.cancels {
            let Some(dest) = script.moves.iter().find(|d| d.name == edge.target) else { continue };
            cancels.push(super::debug::Cancel {
                window: edge.window.clone(),
                target: edge.target.clone(),
                button: dest.button.clone(),
                direction: dest.direction.clone(),
                guards: edge.guards.iter().chain(&dest.guards).cloned().collect(),
            });
        }
        out.insert(m.name.clone(), super::debug::Move { frames: m.frames, windows: m.windows.clone(), cancels });
    }
    Ok(out)
}

impl Definition {
    pub fn with_moves(mut self, source: &str) -> Result<Self, String> {
        if source.len() > 16384 {
            return Err("moves file exceeds 16 KiB".into());
        }
        let mut script: Script = toml::from_str(source).map_err(|e| format!("moves: {e}"))?;
        if !(1..=32).contains(&script.moves.len()) {
            return Err("moves expected 1..32".into());
        }
        let d = Arc::make_mut(&mut self.0);
        if !d.fighter.montages.is_empty() {
            return Err("moves already loaded".into());
        }
        script.effects.install(d)?;
        for (i, m) in script.moves.iter().enumerate() {
            m.validate().map_err(|e| format!("moves[{i}].{e}"))?;
            if script.moves[..i].iter().any(|a| a.name.eq_ignore_ascii_case(&m.name)) {
                return Err(format!("moves[{i}].name duplicate"));
            }
        }
        // Qualify internal montage and decay names so a local name cannot
        // select special handling for a built-in asset.
        for m in &mut script.moves {
            m.name = format!("@{}.{}", d.key, m.name);
            for edge in &mut m.cancels {
                edge.target = format!("@{}.{}", d.key, edge.target);
            }
        }
        let mut frame = d.box_data.0[..9].to_vec();
        for (i, m) in script.moves.iter().enumerate() {
            m.install(d, &script.moves, &mut frame).map_err(|why| format!("moves[{i}].{why}"))?;
        }
        d.boxes.stride = u32::try_from(frame.len()).expect("bounded shape count");
        d.box_data.0 = frame.repeat(2);
        let h = &mut d.fighter.slot_holds;
        h.nodes.push(SlotHoldNode { node: "Action".into(), slot: "FullBody".into(), always: true });
        h.graph.nodes.push(SlotGraphNode::Slot { node: "Action".into(), slot: "FullBody".into(), src: 0 });
        h.graph.root = 1;
        Ok(self)
    }
}

/// The same damage and launch limits for direct and spawned hits.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Power {
    damage: u16,
    base: u16,
    scaling: f64,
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
            if ms > 500 || self.pause != 0 {
                return Err("pause_ms requires pause = 0 and at most 500 ms".into());
            }
            p.insert("HitPauseTime".into(), Value::Num(f64::from(ms) / 1000.));
        }
        if let Some(r) = self.reaction {
            if r > 6 {
                return Err("reaction exceeds 6".into());
            }
            p.insert("HitReaction".into(), Value::Num(f64::from(r)));
        }
        p.insert("ApplyHitPauseToDamageDealer".into(), Value::Bool(self.dealer_pause.unwrap_or(true)));
        p.insert("ArmorPierce".into(), Value::Bool(self.armor_pierce));
        p.insert("DirectionalKnockback".into(), Value::Bool(self.directional));
        p.insert("DoLOSCheck".into(), Value::Bool(self.line_of_sight));
        Ok(p)
    }

    fn packet(&self, name: &str, actor: bool) -> Result<Props, String> {
        if self.damage > 100 {
            return Err("damage exceeds 100".into());
        }
        if self.base > 5000 {
            return Err("base exceeds 5000".into());
        }
        if !(0.0..=500.).contains(&self.scaling) {
            return Err("scaling outside 0..500".into());
        }
        if self.pause > 30 {
            return Err("pause exceeds 30".into());
        }
        let [x, y] = self.launch;
        let cap = if actor { 5000. } else { 100. };
        if (!self.directional && [x, y] == [0., 0.]) || ![x, y].into_iter().all(|v| (-cap..=cap).contains(&v)) {
            return Err(format!("launch expected nonzero direction within {cap}"));
        }
        let p = serde_json::json!({
            "Damage":self.damage,"BaseKnockBack":self.base,"KnockBackScaling":self.scaling,
            "KnockBackDirection":{"X":x,"Y":y},"HitPauseTime":seconds(self.pause),"HitStunMult":1,"KBI_Multiplier":1,
            "ApplyHitPauseToDamageDealer":true,"HitEachActorOnlyOnce":true,"AttackDecayName":name
        });
        let Value::Obj(props) = row(&p) else { unreachable!("hit") };
        Ok(props)
    }
}
