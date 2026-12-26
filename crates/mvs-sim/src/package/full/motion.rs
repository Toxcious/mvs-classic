//! Motion inputs for the shared movement and animation machines. Clip names resolve against
//! the package's sampled poses. The navigation links resolve once its moves have been installed.

use crate::{
    Real, World,
    chars::CharState,
    fighter::{
        FighterId,
        anim::{SetRef, anim_set_switched},
    },
};
use mvs_data::{
    CharData, Value,
    boxes::BoxKind,
    def::{AbilityDef, AnimSet, AnimSetBlend, CrouchRun, EdgeIdle, NavSet, SetExtra},
    fighter::{Map, Taunt},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Motion {
    walk: f64,
    crouch_walk: f64,
    custom_speed: f64,
    fly_speed: f64,
    hover_speed: Option<f64>,
    hover_multiplier: f64,
    jump: f64,
    jumps: f64,
    jump_height: f64,
    double_jump_height: f64,
    wall_jump_height: f64,
    fast_fall: f64,
    terminal: f64,
    radius: f64,
    half_height: f64,
    crouched_half: f64,
    inner_radius: f64,
    inner_half: f64,
    rest_gap: f64,
    mesh_x: f64,
    use_2d: bool,
    crouch_evade_recharge: Option<f64>,
    knock_back_shapes: Vec<String>,
    sub_meshes: Vec<String>,
    sub_hidden: Vec<String>,
    pickup_ground: String,
    pickup_air: String,
    throw_speed: f64,
    taunts: Vec<Taunt>,
    abilities: Vec<AbilityDef>,
    nav: NavSet,
    #[serde(default)]
    nav_sets: Map<NavSet>,
    anim: AnimSet,
    timing: Timing,
    #[serde(skip_serializing_if = "Option::is_none")]
    alternate: Option<Alternate>,
    anim_sets: Option<Map<AnimSet>>,
    timings: Option<Map<Timing>>,
    blend: Option<AnimSetBlend>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Alternate {
    visible_tag: String,
    hidden_set: String,
}

const TAG: &str = "@anim_set_visible_tag";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Timing {
    alt_idle_delay: Option<f64>,
    crouch_run: Option<CrouchRun>,
    edge_idle: Option<EdgeIdle>,
    run_rate_land: bool,
}

impl Timing {
    #[cfg(any(test, feature = "package-parity"))]
    fn project(x: &SetExtra) -> Self {
        Self {
            alt_idle_delay: (x.alt_idle_delay != f64::INFINITY).then_some(x.alt_idle_delay),
            crouch_run: x.crouch_run.clone(),
            edge_idle: x.edge_idle.clone(),
            run_rate_land: x.run_rate_land,
        }
    }

    fn into_extra(self) -> SetExtra {
        SetExtra {
            alt_idle_delay: self.alt_idle_delay.unwrap_or(f64::INFINITY),
            crouch_run: self.crouch_run,
            edge_idle: self.edge_idle,
            run_rate_land: self.run_rate_land,
        }
    }
}

const MAX: f64 = 65535.;

fn range(field: &str, value: f64, low: f64, high: f64) -> Result<(), String> {
    if !(low..=high).contains(&value) {
        return Err(format!("{field} must be within {low}..={high}, got {value}"));
    }
    Ok(())
}

fn name(field: &str, s: &str) -> Result<(), String> {
    if s.trim().is_empty() || s.len() > 256 || s.chars().any(char::is_control) {
        return Err(format!("{field} needs a nonempty name of at most 256 bytes"));
    }
    Ok(())
}

fn names<'a>(field: &str, rows: &'a [String]) -> Result<BTreeSet<&'a str>, String> {
    if rows.len() > 256 {
        return Err(format!("{field} exceeds 256 entries"));
    }
    let mut keys = BTreeSet::new();
    for key in rows {
        name(field, key)?;
        if !keys.insert(key.as_str()) {
            return Err(format!("duplicate {field} entry {key}"));
        }
    }
    Ok(keys)
}

impl Motion {
    #[cfg(any(test, feature = "package-parity"))]
    pub(super) fn project(d: &CharData) -> Self {
        let c = &d.def;
        let x = &d.def_extra;
        assert_eq!(c.mesh_scale, d.boxes.mesh_scale);
        Self {
            walk: c.max_walk,
            crouch_walk: c.max_walk_crouched,
            custom_speed: c.max_custom_speed,
            fly_speed: c.max_fly_speed,
            hover_speed: c.max_hover_speed,
            hover_multiplier: c.hover_speed_mult,
            jump: c.jump_velocity,
            jumps: c.max_jumps,
            jump_height: c.max_jump_height,
            double_jump_height: c.max_double_jump_height,
            wall_jump_height: c.max_wall_jump_height,
            fast_fall: c.fast_fall_speed,
            terminal: x.default_terminal,
            radius: c.cap_radius,
            half_height: c.cap_half,
            crouched_half: c.crouched_half,
            inner_radius: c.inner_cap_radius,
            inner_half: c.inner_cap_half,
            rest_gap: c.rest_gap,
            mesh_x: c.mesh_x,
            use_2d: c.use_2d,
            crouch_evade_recharge: c.crouch_evade_recharge,
            knock_back_shapes: x.knock_back_shapes.clone(),
            sub_meshes: c.sub_meshes.clone(),
            sub_hidden: c.sub_hidden.clone(),
            pickup_ground: c.pickup_ground.clone(),
            pickup_air: c.pickup_air.clone(),
            throw_speed: c.throw_speed,
            taunts: c.taunts.clone(),
            abilities: c.abilities.clone(),
            nav: c.nav.clone(),
            nav_sets: c.nav_sets.clone(),
            anim: c.anim.clone(),
            timing: Timing::project(&x.anim),
            alternate: None,
            anim_sets: c.anim_sets.clone(),
            timings: x
                .anim_sets
                .as_ref()
                .map(|sets| sets.iter().map(|(k, t)| (k.clone(), Timing::project(t))).collect()),
            blend: c.anim_set_blend.clone(),
        }
    }

    #[cfg(feature = "package-parity")]
    pub(super) fn project_with_alternate(d: &CharData, tag: &str, set: &str) -> Self {
        Self { alternate: Some(Alternate { visible_tag: tag.into(), hidden_set: set.into() }), ..Self::project(d) }
    }

    fn body(&self, d: &CharData) -> Result<(), String> {
        for (field, v, lo, hi) in [
            ("walk", self.walk, 1., MAX),
            ("crouch_walk", self.crouch_walk, 0., MAX),
            ("custom_speed", self.custom_speed, 0., MAX),
            ("fly_speed", self.fly_speed, 0., MAX),
            ("hover_speed", self.hover_speed.unwrap_or(0.), 0., MAX),
            ("hover_multiplier", self.hover_multiplier, 0., MAX),
            ("jump", self.jump, 0., MAX),
            ("jumps", self.jumps, 0., 255.),
            ("jump_height", self.jump_height, 1., MAX),
            ("double_jump_height", self.double_jump_height, 1., MAX),
            ("wall_jump_height", self.wall_jump_height, 1., MAX),
            ("fast_fall", self.fast_fall, 1., MAX),
            ("terminal", self.terminal, 1., MAX),
            ("radius", self.radius, 1., MAX),
            ("half_height", self.half_height, self.radius, MAX),
            // The body clamps to radius at use. Preserve the actual crouched value for other reads.
            ("crouched_half", self.crouched_half, 1., self.half_height),
            ("inner_radius", self.inner_radius, 1., self.radius),
            ("inner_half", self.inner_half, self.inner_radius, self.half_height),
            ("rest_gap", self.rest_gap, 0., MAX),
            ("mesh_x", self.mesh_x, -MAX, MAX),
            ("crouch_evade_recharge", self.crouch_evade_recharge.unwrap_or(0.), 0., MAX),
            ("throw_speed", self.throw_speed, 0., MAX),
        ] {
            range(field, v, lo, hi)?;
        }
        if self.jumps.trunc() != self.jumps {
            return Err("jumps must be an integer".into());
        }
        let meshes = names("sub_meshes", &self.sub_meshes)?;
        for key in names("sub_hidden", &self.sub_hidden)? {
            if !meshes.contains(key) {
                return Err(format!("sub_hidden names unknown sub_meshes entry {key}"));
            }
        }
        for key in names("knock_back_shapes", &self.knock_back_shapes)? {
            if !d.boxes.shapes.iter().any(|s| s.name == key && s.kind != BoxKind::Socket) {
                return Err(format!("knock_back_shapes names unknown shape {key}"));
            }
        }
        if self.abilities.len() > 64 {
            return Err("abilities exceeds 64 slots".into());
        }
        for (i, a) in self.abilities.iter().enumerate() {
            ability(a).map_err(|why| format!("abilities[{i}].{why}"))?;
        }
        Ok(())
    }

    fn sets(&self, d: &CharData) -> Result<(), String> {
        if !self.nav_sets.is_empty() {
            return Err("motion.nav_sets is unsupported because navigation uses only the base set".into());
        }
        if let Some(alt) = &self.alternate {
            let tag = &alt.visible_tag;
            if tag.to_lowercase() != *tag || !self.sub_meshes.contains(tag) {
                return Err(format!("motion.alternate.visible_tag needs a declared lowercase submesh, got {tag}"));
            }
            let set = alt.hidden_set.as_str();
            name("motion.alternate.hidden_set", set)?;
            if set == "base" {
                return Err("motion.alternate.hidden_set must differ from base".into());
            }
            let anim = self
                .anim_sets
                .as_ref()
                .filter(|m| m.len() == 1)
                .and_then(|m| m.get(set))
                .ok_or_else(|| format!("motion.anim_sets must contain only {set}"))?;
            let timing = self
                .timings
                .as_ref()
                .filter(|m| m.len() == 1)
                .and_then(|m| m.get(set))
                .ok_or_else(|| format!("motion.timings must contain only {set}"))?;
            animation(anim, timing, d).map_err(|why| format!("motion.anim_sets.{set}.{why}"))?;
            let blend = self.blend.as_ref().ok_or("motion.alternate needs motion.blend")?;
            if blend.on_true != "base" || blend.on_false != set {
                return Err(format!("motion.blend needs onTrue base and onFalse {set}"));
            }
            if blend.blend_type != "Linear" || blend.reset_child_on_activation {
                return Err("motion.blend needs blendType Linear and resetChildOnActivation false".into());
            }
            if blend.blend_time.len() != 2 {
                return Err(format!("motion.blend.blendTime needs exactly base and {set}"));
            }
            for key in ["base", set] {
                let path = format!("motion.blend.blendTime.{key}");
                let t = *blend.blend_time.get(key).ok_or_else(|| format!("missing {path}"))?;
                range(&path, t, 0., MAX)?;
            }
        } else {
            for (field, declared) in [
                ("anim_sets", self.anim_sets.is_some()),
                ("timings", self.timings.is_some()),
                ("blend", self.blend.is_some()),
            ] {
                if declared {
                    return Err(format!("motion.{field} requires motion.alternate"));
                }
            }
        }
        animation(&self.anim, &self.timing, d).map_err(|why| format!("anim.{why}"))
    }

    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        self.body(d)?;
        self.sets(d)?;
        let c = &mut d.def;
        c.max_walk = self.walk;
        c.max_walk_crouched = self.crouch_walk;
        c.max_custom_speed = self.custom_speed;
        c.max_fly_speed = self.fly_speed;
        c.max_hover_speed = self.hover_speed;
        c.hover_speed_mult = self.hover_multiplier;
        c.jump_velocity = self.jump;
        c.max_jumps = self.jumps;
        c.max_jump_height = self.jump_height;
        c.max_double_jump_height = self.double_jump_height;
        c.max_wall_jump_height = self.wall_jump_height;
        c.fast_fall_speed = self.fast_fall;
        c.cap_radius = self.radius;
        c.cap_half = self.half_height;
        c.crouched_half = self.crouched_half;
        c.inner_cap_radius = self.inner_radius;
        c.inner_cap_half = self.inner_half;
        c.rest_gap = self.rest_gap;
        c.mesh_scale = d.boxes.mesh_scale;
        c.mesh_x = self.mesh_x;
        c.use_2d = self.use_2d;
        c.crouch_evade_recharge = self.crouch_evade_recharge;
        c.sub_meshes = self.sub_meshes;
        c.sub_hidden = self.sub_hidden;
        c.pickup_ground = self.pickup_ground;
        c.pickup_air = self.pickup_air;
        c.throw_speed = self.throw_speed;
        c.taunts = self.taunts;
        c.abilities = self.abilities;
        c.nav = self.nav;
        c.anim = self.anim;
        if let Some(alt) = self.alternate {
            d.fighter.pawn.insert(TAG.into(), Value::Str(alt.visible_tag));
            c.anim_sets = self.anim_sets;
            c.anim_set_blend = self.blend;
            d.def_extra.anim_sets = self.timings.map(|m| m.into_iter().map(|(k, t)| (k, t.into_extra())).collect());
        }
        d.def_extra.default_terminal = self.terminal;
        d.def_extra.knock_back_shapes = self.knock_back_shapes;
        d.def_extra.anim = self.timing.into_extra();
        Ok(())
    }
}

fn tag_of(w: &World, f: FighterId) -> Option<&str> {
    let d = w.char_data(f);
    d.def.anim_set_blend.as_ref()?;
    d.fighter.pawn.get(TAG)?.as_str()
}

fn shown(w: &World, f: FighterId, tag: &str) -> bool {
    let Some(tag) = w.names.get(tag) else { return false };
    let fi = w.fighter(f);
    !fi.pose.sub_hidden.contains(&tag)
        && (!fi.vis.invisible || fi.vis.invis_shown.as_ref().is_some_and(|s| s.contains(&tag)))
}

/// A graph input controlling the set reads the same sample as the locomotion player,
/// even if a montage notify has since changed the submesh.
pub(super) fn visible(w: &World, f: FighterId, tag: &str) -> bool {
    if tag_of(w, f) == Some(tag)
        && let CharState::Package(v) = &w.fighter(f).cs
    {
        return !v.alternate;
    }
    shown(w, f, tag)
}

pub(super) fn anim_set(w: &World, f: FighterId) -> SetRef {
    if let CharState::Package(v) = &w.fighter(f).cs
        && v.alternate
        && let Some(blend) = &w.char_data(f).def.anim_set_blend
    {
        return SetRef::Named(w.lit(&blend.on_false));
    }
    SetRef::Base
}

/// BlendListByBool starts on the base layer. Sample before montage advance and
/// restart the locomotion machine only when the selected layer changes.
pub(super) fn anim_update(w: &mut World, f: FighterId, _dilation: Real, pre: bool) {
    if !pre {
        return;
    }
    super::equipment::anim_update(w, f, _dilation);
    let Some(tag) = tag_of(w, f) else { return };
    let alternate = !shown(w, f, tag);
    let from = anim_set(w, f);
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { return };
    if v.alternate != alternate {
        v.alternate = alternate;
        anim_set_switched(w, f, from);
    }
}

fn ability(a: &AbilityDef) -> Result<(), String> {
    if let Some(icon) = &a.icon {
        name("Icon", icon)?;
    }
    // The ability container uses -1 for a cooldown with no running timer.
    // An explicit completion or an alternate cooldown releases the slot.
    if a.cooldown != -1. {
        range("Cooldown", a.cooldown, 0., MAX)?;
    }
    range("CountCooldown", a.count_cooldown, 0., MAX)?;
    for (field, count, hi) in [
        ("MaxCount", a.max_count, MAX),
        ("StartCount", a.start_count, a.max_count),
        ("CountSpentPerTrigger", a.count_spent_per_trigger, MAX),
        ("CountRefreshedPerCooldown", a.count_refreshed_per_cooldown, MAX),
    ] {
        range(field, count, 0., hi)?;
        if count.trunc() != count {
            return Err(format!("{field} must be an integer"));
        }
    }
    if let Some(times) = &a.alternate_cooldowns {
        if times.len() > 256 {
            return Err("AlternateCooldowns exceeds 256 entries".into());
        }
        for (i, time) in times.iter().enumerate() {
            range(&format!("AlternateCooldowns[{i}]"), *time, 0., MAX)?;
        }
    }
    Ok(())
}

fn animation(a: &AnimSet, x: &Timing, d: &CharData) -> Result<(), String> {
    if a.wall_spaces.is_some() || a.fall_space.is_some() {
        // These players need a persistent character slot mix for their additional samples.
        return Err("wallSpaces and fallSpace need a slot mix and are unsupported".into());
    }
    range("runBaseSpeed", a.run_base_speed, 1., MAX)?;
    range("runStopBlendTime", a.run_stop_blend_time, 0., MAX)?;
    range("flyBackOrient", a.fly_back_orient, -MAX, MAX)?;
    range("flyForwardOrient", a.fly_forward_orient, -MAX, MAX)?;
    range("fallLeanAmount", a.fall_lean_amount, -MAX, MAX)?;
    range("fallLeanSpeed", a.fall_lean_speed, 0., MAX)?;

    // loco_clip resolves just one level, with no gaps or overlaps between segments.
    let clips = &d.boxes.anims;
    for (key, rows) in &a.composites {
        name("composites", key)?;
        if clips.contains_key(key) || rows.is_empty() || rows.len() > 256 {
            return Err(format!("composites.{key} needs a distinct name and 1..=256 segments"));
        }
        let mut end = 0.;
        for (i, s) in rows.iter().enumerate() {
            let path = format!("composites.{key}[{i}]");
            let clip = clips.get(&s.anim).ok_or_else(|| format!("{path}.anim missing clip {}", s.anim))?;
            if crate::math::narrow(s.start) != end {
                return Err(format!("{path}.start must follow the previous segment at {end}"));
            }
            range(&format!("{path}.len"), s.len, 0.000001, clip.length)?;
            let next = end + crate::math::narrow(s.len);
            if next <= end {
                return Err(format!("{path}.len is too small to advance the clip"));
            }
            end = next;
        }
    }
    let clip = |field: &str, key: &str| {
        if clips.contains_key(key) || a.composites.contains_key(key) {
            Ok(())
        } else {
            Err(format!("{field} missing clip {key}"))
        }
    };
    for (field, key) in [
        ("idle", &a.idle),
        ("idleLand", &a.idle_land),
        ("crouch", &a.crouch),
        ("crouchLand", &a.crouch_land),
        ("run", &a.run),
        ("runStop", &a.run_stop),
        ("runLand", &a.run_land),
        ("wallEnter", &a.wall_enter),
        ("wallIdle", &a.wall_idle),
        ("fall", &a.fall),
        ("fastFall", &a.fast_fall),
        ("jump1", &a.jump1),
        ("jump2", &a.jump2),
        ("hrFront", &a.hr_front),
        ("hrBack", &a.hr_back),
        ("recover", &a.recover),
        ("flyBack", &a.fly_back),
        ("flyForward", &a.fly_forward),
        ("wallBounceBack", &a.wall_bounce_back),
        ("wallBounceFront", &a.wall_bounce_front),
        ("floorBounceBack", &a.floor_bounce_back),
        ("floorBounceFront", &a.floor_bounce_front),
    ] {
        clip(field, key.as_deref().ok_or_else(|| format!("{field} needs a clip"))?)?;
    }
    if a.hr_n.len() != 4 {
        return Err("hrN needs four neutral hit reactions".into());
    }
    for (i, key) in a.hr_n.iter().enumerate() {
        clip(&format!("hrN[{i}]"), key.as_deref().ok_or_else(|| format!("hrN[{i}] needs a clip"))?)?;
    }
    if x.alt_idle_delay.is_some() != a.alt_enter.is_some() || a.alt_enter.is_some() != a.alt_loop.is_some() {
        return Err("altEnter, altLoop and timing.alt_idle_delay must be declared together".into());
    }
    if let Some(delay) = x.alt_idle_delay {
        range("timing.alt_idle_delay", delay, 0., MAX)?;
    }
    if a.crouch_override && (a.crouch_in.is_none() || a.crouch_out.is_none()) {
        return Err("crouchOverride requires crouchIn and crouchOut".into());
    }
    for (field, key) in [
        ("altEnter", &a.alt_enter),
        ("altLoop", &a.alt_loop),
        ("runStop2", &a.run_stop2),
        ("crouchIn", &a.crouch_in),
        ("crouchOut", &a.crouch_out),
        ("flyBackIntro", &a.fly_back_intro),
        ("flyForwardIntro", &a.fly_forward_intro),
    ] {
        if let Some(key) = key {
            clip(field, key)?;
        }
    }
    for key in a.looping.iter().flatten() {
        clip("looping", key)?;
    }
    if let Some(h) = &a.hover {
        clip("hover.in", &h.enter)?;
        clip("hover.loop", &h.looping)?;
    }
    if let Some(c) = &x.crouch_run {
        range("timing.crouch_run.baseSpeed", c.base_speed, 1., MAX)?;
        clip("timing.crouch_run.anim", &c.anim)?;
        if let Some(key) = &c.into {
            clip("timing.crouch_run.into", key)?;
        }
        if let Some(key) = &c.out_of {
            clip("timing.crouch_run.outOf", key)?;
        }
    }
    if let Some(e) = &x.edge_idle {
        clip("timing.edge_idle.idle", &e.idle)?;
        clip("timing.edge_idle.crouch", &e.crouch)?;
        clip("timing.edge_idle.land", &e.land)?;
    }
    Ok(())
}

pub(super) fn validate_links(d: &CharData) -> Result<(), String> {
    let c = &d.def;
    let montage = |field: &str, key: &str| {
        if d.fighter.montages.contains_key(key) { Ok(()) } else { Err(format!("{field} missing montage {key}")) }
    };
    for (field, key) in [("pickup_ground", &c.pickup_ground), ("pickup_air", &c.pickup_air)] {
        if !key.is_empty() {
            montage(field, key)?;
        }
    }
    for (i, row) in c.taunts.iter().enumerate() {
        montage(&format!("taunts[{i}].montage"), &row.montage)?;
        for cond in &row.conds {
            if !super::condition(cond) {
                return Err(format!("taunts[{i}].conds unknown condition {cond}"));
            }
        }
    }
    let nav = &c.nav;
    for (field, key) in [
        ("dash", &nav.dash),
        ("dashTurn", &nav.dash_turn),
        ("fwdEvade", &nav.fwd_evade),
        ("spotDodge", &nav.spot_dodge),
        ("wallJump", &nav.wall_jump),
    ] {
        if let Some(key) = key {
            montage(&format!("nav.{field}"), key)?;
        }
    }
    let evades = nav.evades.as_deref().unwrap_or_default();
    if evades.len() > 256 || nav.hold.len() > 256 {
        return Err("nav.evades and hold each allow up to 256 rows".into());
    }
    for (i, row) in evades.iter().enumerate() {
        let prefix = format!("nav.evades[{i}]");
        if row.required_button_input != 3 {
            return Err(format!("{prefix}.RequiredButtonInput must be dodge (3)"));
        }
        if !(0..=9).contains(&row.required_direction_input) {
            return Err(format!("{prefix}.RequiredDirectionInput must be within 0..=9"));
        }
        if let Some(slot) = row.ability_slot
            && slot != -1
            && usize::try_from(slot).ok().is_none_or(|s| s >= c.abilities.len())
        {
            return Err(format!("{prefix}.AbilitySlot unknown slot {slot}"));
        }
        montage(&format!("{prefix}.AttackMontage"), &row.attack_montage)?;
        for cond in row.conditions.iter().flatten() {
            if !super::condition(cond) {
                return Err(format!("{prefix}.Conditions unknown condition {cond}"));
            }
        }
    }
    for (i, row) in nav.hold.iter().enumerate() {
        if !(0..=9).contains(&row.dir) {
            return Err(format!("nav.hold[{i}].dir must be within 0..=9"));
        }
        if let Some(key) = &row.montage {
            montage(&format!("nav.hold[{i}].montage"), key)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "motion/alternate_tests.rs"]
mod alternate_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn body() -> CharData {
        crate::package::body("mod.test.motion", Default::default())
    }

    fn held_slot() -> AbilityDef {
        AbilityDef {
            cooldown: -1.,
            icon: None,
            max_count: 0.,
            start_count: 0.,
            count_cooldown: 0.,
            count_spent_per_trigger: 0.,
            count_refreshed_per_cooldown: 0.,
            cooldown_always_visible: false,
            ally_cooldown_visible: false,
            foe_cooldown_visible: false,
            alternate_cooldowns: Some(vec![0.1]),
            static_ability_cooldown: false,
            static_ammo_cooldown: false,
            refresh_cooldown_on_respawn: true,
        }
    }

    #[test]
    fn only_the_base_cooldown_accepts_the_no_timer_value() {
        let mut d = body();
        let mut m = Motion::project(&d);
        m.abilities.push(held_slot());
        m.install(&mut d).unwrap();
        assert_eq!(d.def.abilities[0].cooldown, -1.);
        for value in [-2., -0.5, 65536.] {
            assert!(ability(&AbilityDef { cooldown: value, ..held_slot() }).unwrap_err().contains("Cooldown"));
        }
        assert!(ability(&AbilityDef { count_cooldown: -1., ..held_slot() }).unwrap_err().contains("CountCooldown"));
        let bad = AbilityDef { alternate_cooldowns: Some(vec![-1.]), ..held_slot() };
        assert!(ability(&bad).unwrap_err().contains("AlternateCooldowns[0]"));
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn triggered_ability_waits_for_an_alternate_timer_and_rewinds() {
        use crate::{
            MatchSetup,
            fighter::control::{begin_alternate_cooldown, has_ability_resources, tick_abilities, use_ability},
            package::{Definition, lab_world},
            setup::MatchPlayer,
            snapshot::SnapshotRing,
            state::hash_of,
        };
        const ID: &str = "mod.test.cooldown";
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
        let mut def = Definition::new(ID, Default::default()).unwrap();
        let d = std::sync::Arc::make_mut(&mut def.0);
        let mut m = Motion::project(d);
        m.abilities.push(held_slot());
        m.install(d).unwrap();
        let players = vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2];
        let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
        let (f, other) = (w.players[0], w.players[1]);
        use_ability(&mut w, f, 0);
        for _ in 0..120 {
            tick_abilities(&mut w, f);
        }
        assert!(!has_ability_resources(&w, f, 0));
        assert!(has_ability_resources(&w, other, 0));
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(0, &w);
        let release = |w: &mut World| {
            begin_alternate_cooldown(w, f, 0, 0, false);
            assert!(!has_ability_resources(w, f, 0));
            for _ in 0..12 {
                tick_abilities(w, f);
            }
            assert!(has_ability_resources(w, f, 0));
            assert_eq!(w.fighter(f).abilities.abilities[0].active_cd, -1.);
            hash_of(w)
        };
        let hash = release(&mut w);
        assert!(ring.load(0, &mut w));
        assert!(!has_ability_resources(&w, f, 0));
        assert_eq!(release(&mut w), hash);
    }

    #[test]
    fn preserves_short_crouch_and_disabled_alternate_idle() {
        let mut d = body();
        let mut m = Motion::project(&d);
        m.crouched_half = 0.5 * m.radius;
        let encoded = serde_json::to_string(&m).unwrap();
        let decoded: Motion = serde_json::from_str(&encoded).unwrap();
        decoded.install(&mut d).unwrap();
        assert_eq!(d.def.crouched_half, 0.5 * d.def.cap_radius);
        assert_eq!(d.def_extra.anim.alt_idle_delay, f64::INFINITY);
        validate_links(&d).unwrap();
    }

    #[test]
    fn alternate_sets_without_a_selector_are_rejected() {
        let mut d = body();
        let mut m = Motion::project(&d);
        m.nav_sets.insert("carrying".into(), m.nav.clone());
        assert!(m.install(&mut d).unwrap_err().contains("motion.nav_sets"));

        // Even a complete set with matching timing and a linear blend is unreachable.
        let mut m = Motion::project(&d);
        m.anim_sets = Some([("carrying".into(), m.anim.clone())].into());
        m.timings = Some([("carrying".into(), Timing::project(&d.def_extra.anim))].into());
        m.blend = Some(AnimSetBlend {
            on_true: "carrying".into(),
            on_false: "base".into(),
            blend_time: [("base".into(), 0.1), ("carrying".into(), 0.1)].into(),
            blend_type: "Linear".into(),
            reset_child_on_activation: false,
        });
        assert!(m.sets(&d).unwrap_err().contains("motion.anim_sets"));
        m.anim_sets = None;
        assert!(m.sets(&d).unwrap_err().contains("motion.timings"));
        m.timings = None;
        assert!(m.install(&mut d).unwrap_err().contains("motion.blend"));
    }

    #[test]
    fn motion_checks_shape_dimensions_and_links_before_play() {
        let mut d = body();
        let mut m = Motion::project(&d);
        m.inner_half = m.inner_radius - 1.;
        assert!(m.install(&mut d).unwrap_err().contains("inner_half"));
        let mut m = Motion::project(&d);
        m.anim.run_base_speed = 0.;
        assert!(m.install(&mut d).unwrap_err().contains("runBaseSpeed"));
        let mut m = Motion::project(&d);
        m.anim.composites.insert("missing".into(), Vec::new());
        assert!(m.install(&mut d).unwrap_err().contains("composites.missing"));
        let mut m = Motion::project(&d);
        m.anim.hr_n[2] = Some("missing".into());
        assert!(m.install(&mut d).unwrap_err().contains("hrN[2]"));
        d.def.nav.spot_dodge = Some("missing".into());
        assert!(validate_links(&d).unwrap_err().contains("nav.spotDodge"));
    }
}
