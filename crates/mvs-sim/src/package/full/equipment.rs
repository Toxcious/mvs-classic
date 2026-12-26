//! One detachable part on a fighter. A controller chooses when to release or
//! recover it. The owner's mesh, conditions and overrides change in that call.

use crate::{
    Real, World,
    actors::ActorRef,
    chars::CharState,
    consts::DELTA_SECONDS,
    events::{Event, NotifyRef},
    fighter::{
        FighterId, actor_y,
        anim::{
            self, OverridePack, OverrideRow,
            overrides::{add_override_pack, remove_override_pack},
        },
        capsule_half,
        control::trigger_ability,
        facing,
        match_side::notify_props,
        mesh_wx, mesh_wy,
        traces::{TRACE_PROJECTILE_GROUND, TRACE_WALL_JUMP, box_trace_single, sphere_trace_single},
    },
    math::{
        max, narrow,
        ue::{finterp_to, size},
    },
    names::{Name, Names},
    package::script::Values,
    registry::{
        Registry, RegistryError,
        entries::{Condition, NotifyHandler},
    },
};
use mvs_data::{CharData, Props, Value, boxes::BoxKind, fighter::AttackEntry, value::from_value};
use serde::{Deserialize, Serialize};

#[cfg(feature = "package-parity")]
mod project;
#[cfg(feature = "package-parity")]
pub(super) use project::project;
#[cfg(test)]
mod tests;

const KEY: &str = "@attachment";
// Full simulations reserve 0..=8 for equipment, charge and slot blending.
// The attachment and its animation clocks live in the same rollback state.
const AIM: usize = 9;
const WALL: usize = 10;
const TURN: usize = 11;
const OFFSET: usize = 12;
const FLAGS: usize = 13;
const LEFT: i32 = 1;
const IGNORE: i32 = 2;
const LOW: i32 = 4;
const OVERRIDE: i32 = 8;
const ATTACHED: i32 = 16;
const CONTROL: i32 = 32;
const MIRROR: i32 = 64;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Attachment {
    tag: String,
    cooldown_slot: Option<i32>,
    taunt: Option<Taunt>,
    wall: Option<Wall>,
    cues: Option<Cues>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Taunt {
    priority: i32,
    aerial: bool,
    attack: AttackEntry,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wall {
    anchor: String,
    probe: String,
    reach: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cues {
    socket: String,
    started: String,
    complete: String,
    effect: Option<String>,
    scale: Option<Real>,
}

pub(super) fn cue_name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 192
        && !s.contains('#')
        && !s.chars().any(char::is_control)
        && (!s.starts_with("pkg_")
            || (5..=96).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
}

impl Attachment {
    pub(super) fn install(mut self, d: &mut CharData) -> Result<(), String> {
        if self.tag.to_lowercase() != self.tag || !d.def.sub_meshes.contains(&self.tag) {
            return Err(format!("attachment.tag needs a declared lower-case submesh, got {}", self.tag));
        }
        if let Some(slot) = self.cooldown_slot
            && usize::try_from(slot).map_or(true, |s| s >= d.def.abilities.len())
        {
            return Err(format!("attachment.cooldown_slot unknown slot {slot}"));
        }
        if let Some(t) = &self.taunt {
            let a = &t.attack;
            if a.required_button_input != 4
                || !(0..=9).contains(&a.required_direction_input)
                || a.ability_slot.is_some_and(|s| s != -1)
                || !a.conditions.is_empty()
                || !d.fighter.montages.contains_key(&a.attack_montage)
                || !(-65535..100).contains(&t.priority)
            {
                return Err(
                    "attachment.taunt requires a local taunt row without conditions or ability, priority -65535..99"
                        .into(),
                );
            }
        }
        let socket = |key: &str, name: &mut String| -> Result<(), String> {
            *name = name.to_lowercase();
            if !d.boxes.shapes.iter().any(|s| s.kind == BoxKind::Socket && s.name.to_lowercase() == *name) {
                return Err(format!("attachment.{key} unknown sampled socket {name}"));
            }
            Ok(())
        };
        if let Some(wall) = &mut self.wall {
            if !(41.0..=65535.).contains(&wall.reach) {
                return Err("attachment.wall.reach must be in 41..65535".into());
            }
            socket("wall.anchor", &mut wall.anchor)?;
            socket("wall.probe", &mut wall.probe)?;
        }
        if let Some(c) = &mut self.cues {
            if self.cooldown_slot.is_none()
                || !cue_name(&c.started)
                || !cue_name(&c.complete)
                || c.effect.as_deref().is_some_and(|s| !cue_name(s))
                || c.scale.is_some_and(|v| c.effect.is_none() || !(0.01..=64.).contains(&v))
            {
                return Err("attachment.cues requires a cooldown slot and two event names".into());
            }
            socket("cues.socket", &mut c.socket)?;
        }
        let data = serde_json::from_slice(&serde_json::to_vec(&self).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        d.fighter.pawn.insert(KEY.into(), data);
        Ok(())
    }
}

fn settings(d: &CharData) -> Option<&Props> {
    d.fighter.pawn.get(KEY)?.as_obj()
}

pub(crate) fn installed(d: &CharData) -> bool {
    settings(d).is_some()
}

fn cooldown(d: &CharData) -> Option<i32> {
    from_value(settings(d)?.get("cooldown_slot")?.clone()).ok()
}

pub(crate) fn has_cooldown(d: &CharData) -> bool {
    cooldown(d).is_some()
}

pub(super) fn bind(names: &mut Names, d: &CharData) {
    if !installed(d) {
        return;
    }
    let owner = names.intern(&d.key);
    for (key, test) in
        [("@attached", Condition::Fn(|w, f| attached(w, f))), ("@detached", Condition::Fn(|w, f| !attached(w, f)))]
    {
        let id = names.intern(key);
        names.conditions.insert((owner, id), test);
    }
}

fn read(w: &World, f: FighterId, index: usize) -> i32 {
    match &w.fighter(f).cs {
        CharState::Package(v) => v[index],
        _ => 0,
    }
}

fn state(w: &mut World, f: FighterId) -> Option<&mut Values> {
    let CharState::Package(v) = &mut w.fighter_mut(f).cs else { return None };
    Some(v)
}

pub(crate) fn attached(w: &World, f: FighterId) -> bool {
    read(w, f, FLAGS) & ATTACHED != 0
}

pub(crate) fn set_attached(w: &mut World, f: FighterId, on: bool) {
    let Some(tag) = settings(w.char_data(f)).and_then(|p| w.names.get(p["tag"].as_str()?)) else { return };
    flag(w, f, ATTACHED, on);
    // Set first so UpdatedSubMesh observers see the new attachment state.
    anim::set_sub_mesh(w, f, tag, on);
}

pub(crate) fn start_cooldown(w: &mut World, f: FighterId) {
    if let Some(slot) = cooldown(w.char_data(f)) {
        trigger_ability(w, f, slot);
    }
}

pub(super) fn ability_cooldown_updated(w: &mut World, f: FighterId, slot: i32, complete: bool) {
    if cooldown(w.char_data(f)) != Some(slot) {
        return;
    }
    if complete {
        set_attached(w, f, true);
    }
    cue(w, f, complete, None);
}

// EndPlay posts at the creator's capsule centre, before fighter events
// are collected. Cooldown changes instead use the sampled socket.
pub(super) fn recover(w: &mut World, f: FighterId, cls: Name) {
    set_attached(w, f, true);
    cue(w, f, true, Some(cls));
}

fn cue(w: &mut World, f: FighterId, complete: bool, body: Option<Name>) {
    let Some(p) = settings(w.char_data(f)) else { return };
    let Some(cues) = p["cues"].as_obj() else { return };
    let key = if complete { "complete" } else { "started" };
    let audio = cues[key].as_str().and_then(|s| w.names.get(s));
    let effect = cues["effect"].as_str().and_then(|s| w.names.get(s));
    let scale = cues["scale"].as_f64().map_or(1., narrow);
    let class = body.or_else(|| w.names.get(p["tag"].as_str()?));
    let root = (w.fighter(f).body.x, actor_y(w, f));
    let (x, y) = if body.is_some() {
        root
    } else {
        socket(w, f, cues["socket"].as_str().expect("checked socket")).unwrap_or(root)
    };
    let fighter = w.fighter(f).id;
    let events = if body.is_some() { &mut w.events } else { &mut w.fighter_mut(f).events };
    if complete && let (Some(cls), Some(vfx)) = (class, effect) {
        events.push(Event::ProjectileDeath {
            cls,
            fighter,
            vfx: Some(vfx),
            x,
            y,
            ox: 0.,
            rot: [0.; 3],
            scale,
            tint: None,
            to: None,
        });
    }
    if let Some(ev) = audio {
        events.push(Event::Sound { fighter, ev, x: Some(x), y: Some(y), hit: None, pooled: false, key: None });
    }
}

// A visibility notify can temporarily hide the part while it is still attached.
// Only the visibility broadcast changes the override in that case.
pub(super) fn updated_sub_mesh(w: &mut World, f: FighterId, tag: Name, visible: bool) {
    let Some(p) = settings(w.char_data(f)) else { return };
    if p["taunt"].is_null() || p["tag"].as_str() != Some(w.names.str(tag).to_lowercase().as_str()) {
        return;
    }
    let t: Taunt = from_value(p["taunt"].clone()).expect("validated attachment taunt");
    let pack = OverridePack {
        priority: narrow(f64::from(t.priority)),
        overrides: vec![OverrideRow { aerial_move: t.aerial, attack: t.attack }],
        from_data: true,
    };
    if visible {
        remove_override_pack(w, f, &pack);
    } else {
        add_override_pack(w, f, pack);
    }
}

pub(super) fn start(w: &mut World, f: FighterId) {
    let Some(v) = state(w, f) else { return };
    v[AIM..=FLAGS].fill(0);
    if !installed(w.char_data(f)) {
        return;
    }
    let Some(v) = state(w, f) else { return };
    v[FLAGS] = LEFT;
    turned(w, f);
    set_attached(w, f, true);
}

pub(super) fn death(w: &mut World, f: FighterId) {
    set_attached(w, f, true);
    super::slot_inputs::death(w, f);
}

fn flag(w: &mut World, f: FighterId, mask: i32, on: bool) {
    if !super::active(w.char_data(f)) {
        return;
    }
    if let Some(v) = state(w, f) {
        if on {
            v[FLAGS] |= mask;
        } else {
            v[FLAGS] &= !mask;
        }
    }
}

pub(super) fn set_facing_override(w: &mut World, f: FighterId, on: bool) {
    flag(w, f, OVERRIDE, on);
}

pub(crate) fn facing_override(w: &World, f: FighterId) -> bool {
    read(w, f, FLAGS) & OVERRIDE != 0
}

/// A steering actor writes the last aim sample on its owner. Animation
/// selectors can still read it after the actor leaves the world.
pub(crate) fn set_aim(w: &mut World, f: FighterId, value: Real) {
    if super::active(w.char_data(f))
        && value.is_finite()
        && let Some(v) = state(w, f)
    {
        v[AIM] = value.to_bits().cast_signed();
    }
}

pub(crate) fn set_control(w: &mut World, f: FighterId, on: bool) {
    flag(w, f, CONTROL, on);
}

pub(crate) fn set_mirror(w: &mut World, f: FighterId, on: bool) {
    flag(w, f, MIRROR, on);
}

pub(super) fn aim(w: &World, f: FighterId) -> Real {
    Real::from_bits(read(w, f, AIM).cast_unsigned())
}

pub(super) fn control(w: &World, f: FighterId) -> bool {
    read(w, f, FLAGS) & CONTROL != 0
}

pub(super) fn mirror(w: &World, f: FighterId) -> bool {
    facing_override(w, f) && read(w, f, FLAGS) & MIRROR != 0
}

fn wall(d: &CharData) -> Option<&Props> {
    settings(d)?["wall"].as_obj()
}

pub(super) fn turned(w: &mut World, f: FighterId) {
    if wall(w.char_data(f)).is_none() {
        return;
    }
    let left = facing(w, f) < 0.;
    if left != (read(w, f, FLAGS) & LEFT != 0) {
        flag(w, f, LEFT, left);
        if let Some(v) = state(w, f) {
            v[TURN] = 1.0_f32.to_bits().cast_signed();
        }
    }
}

/// The wall trace reads the last evaluated pose. The pre-montage update
/// combines this tick's trace result with the fading turn offset.
pub(super) fn anim_update(w: &mut World, f: FighterId, dilation: Real) {
    if wall(w.char_data(f)).is_none() {
        return;
    }
    if let Some(v) = state(w, f) {
        let turn = finterp_to(Real::from_bits(v[TURN].cast_unsigned()), 0., DELTA_SECONDS * dilation, 10.);
        v[TURN] = turn.to_bits().cast_signed();
        v[OFFSET] = max(turn, Real::from_bits(v[WALL].cast_unsigned())).to_bits().cast_signed();
    }
}

pub(crate) fn offset(w: &World, f: FighterId) -> Real {
    if read(w, f, FLAGS) & IGNORE != 0 { 0. } else { Real::from_bits(read(w, f, OFFSET).cast_unsigned()) }
}

fn socket(w: &World, f: FighterId, key: &str) -> Option<(Real, Real)> {
    let sampler = w.fixed.samplers.get(&w.fighter(f).ch)?;
    let index = |name: &str| {
        let i = *sampler.by_lower.get(name)?;
        usize::try_from(sampler.offsets[i as usize]).ok()
    };
    let o = index(key)?;
    let anchor = wall(w.char_data(f)).and_then(|p| index(p["anchor"].as_str()?)).unwrap_or(o);
    let a = offset(w, f);
    let pose = anim::sampled_boxes(w, f)?;
    let g = |i: usize| crate::real(pose[i]);
    let x = mesh_wx(w, f) + (g(o) - a * g(anchor)) * facing(w, f);
    let y = mesh_wy(w, f) + g(o + 1) + a * narrow(w.char_data(f).boxes.mesh_z - f64::from(g(anchor + 1)));
    anim::put_pose(w, pose);
    Some((x, y))
}

/// Pull the attachment toward the body near a wall or a ledge. The forward
/// wall probe starts 40 units out. A low probe substitutes feet + 50 for
/// the sampled socket. The ledge correction applies at low speed only.
pub(super) fn tick(w: &mut World, f: FighterId) {
    let Some(p) = wall(w.char_data(f)) else { return };
    let reach = p["reach"].as_f64().expect("checked probe reach");
    let fwd = facing(w, f);
    let (x, z) = (w.fighter(f).body.x, actor_y(w, f));
    let raw = w.fighter(f).capsule.cap_half_u;
    let half = capsule_half(w, f);
    let feet = z - if raw > 0. { half * (raw / half) } else { half };
    let y = if read(w, f, FLAGS) & LOW != 0 {
        feet + 50.
    } else {
        socket(w, f, p["probe"].as_str().expect("checked probe")).map_or(z, |at| at.1)
    };
    let me = Some(ActorRef::Fighter(f));
    let sx = x + fwd * 40.;
    let hit = box_trace_single(w, sx, y, x + fwd * narrow(reach), y, 0., 25., 0., TRACE_WALL_JUMP, &[], me);
    let mut alpha = match hit {
        Some(h) if h.blocking => 1. - size([0., h.x - sx, h.y - y]) / narrow(reach - 40.),
        _ => 0.,
    };
    let lx = x + fwd * 150.;
    let low = feet - 20.;
    if sphere_trace_single(w, lx, feet, lx, low, 0., TRACE_PROJECTILE_GROUND, &[], me).is_none() {
        let hit = sphere_trace_single(w, lx, low, x - fwd * 75., low, 0., TRACE_PROJECTILE_GROUND, &[], me);
        let b = &w.fighter(f).body;
        if let Some(h) = hit
            && h.blocking
            && size([0., b.vx, b.vy]) < 50.
        {
            alpha = max(alpha, 1. - size([0., x - h.ix, feet - h.iy]) / 150.);
        }
    }
    if let Some(v) = state(w, f) {
        v[WALL] = alpha.to_bits().cast_signed();
    }
}

pub(crate) fn register(r: &mut Registry) -> Result<(), RegistryError> {
    r.notifies.enter(
        "@ignore_offset",
        NotifyHandler {
            begin: Some(|w, f, _, _| flag(w, f, IGNORE, true)),
            end: Some(|w, f, n: NotifyRef, _| {
                if notify_props(w, f, n).get("TurnOffOnEnd?").and_then(Value::as_bool) == Some(true) {
                    flag(w, f, IGNORE, false);
                }
            }),
            ..Default::default()
        },
    )?;
    r.notifies.enter(
        "@low_probe",
        NotifyHandler {
            begin: Some(|w, f, _, _| flag(w, f, LOW, true)),
            end: Some(|w, f, _, _| flag(w, f, LOW, false)),
            ..Default::default()
        },
    )
}
