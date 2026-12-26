//! A package draws its own actor roles from its validated draw and clip tables.
//! Reflection, pickup and release can change the owner without changing those tables.

use super::{ActorHost, ActorMesh, ActorPlace, ActorViews, View};
use crate::actor_view::{SkinnedActor, Xform};
use crate::anim::{Clips, Rig};
use crate::frame::{ActorPose, FighterPose, MeshPose};
use crate::pose::{MeshMap, Rec};
use crate::skins::FighterDraws;
use mvs_sim::World;
use mvs_sim::actors::classes::{registered_role, scripted_class, scripted_role};
use mvs_sim::actors::ground_wave::{Delays, Then};
use mvs_sim::actors::item::Item;
use mvs_sim::actors::{ActorRef, ProjectileId, WorldActorState};
use mvs_sim::fighter::match_side::hold_socket;
use mvs_sim::names::Name;
use mvs_sim::world::{GONE_MOTION_TICKS, GoneMotion};
use mvs_vfx::math::{rotation_rows, rotator_rows};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Actors(BTreeMap<String, Binding>);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum RotationSpace {
    #[default]
    Actor,
    World,
    Facing,
}

impl RotationSpace {
    fn is_actor(&self) -> bool {
        *self == Self::Actor
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    draw: String,
    #[serde(default)]
    location: [f64; 3],
    #[serde(default)]
    rotation: [f64; 3],
    #[serde(default, skip_serializing_if = "RotationSpace::is_actor")]
    rotation_space: RotationSpace,
    #[serde(default = "unit")]
    scale: [f64; 3],
    clip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attached_clip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    linger_ticks: Option<u8>,
}

fn unit() -> [f64; 3] {
    [1.; 3]
}

// Creator-only items use the item registry's qualified class rather than
// the role of the shot that dropped them.
const ITEMS: [&str; 8] = ["@item:0", "@item:1", "@item:2", "@item:3", "@item:4", "@item:5", "@item:6", "@item:7"];

fn local_class(role: &str, source: &str) -> Option<String> {
    if let Some(index) = ITEMS.iter().position(|key| *key == role) {
        return Some(format!("@actor.item.{index}#{source}"));
    }
    (role == "@satchel" || scripted_role(role).is_some()).then(|| format!("{role}#{source}"))
}

impl Actors {
    /// Whether this presentation binds a model for the given actor role.
    pub fn contains_role(&self, role: &str) -> bool {
        self.0.contains_key(role)
    }

    pub fn validate(&self) -> Result<(), String> {
        let name = |s: &str| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control);
        for (role, b) in &self.0 {
            if !matches!(
                role.as_str(),
                "@throw" | "@heavy" | "@wave" | "@pickup" | "@burst" | "@drop" | "@held" | "@satchel"
            ) && scripted_role(role).is_none()
                && !ITEMS.contains(&role.as_str())
            {
                return Err(format!("actors.{role}: unknown role"));
            }
            if !name(&b.draw) || b.clip.iter().chain(&b.attached_clip).any(|s| !name(s)) {
                return Err(format!("actors.{role}: invalid draw or clip name"));
            }
            if role != "@satchel" && b.attached_clip.is_some() {
                return Err(format!("actors.{role}.attached_clip requires @satchel"));
            }
            if role == "@satchel" && (b.rotation != [0.; 3] || !b.rotation_space.is_actor()) {
                return Err("actors.@satchel.rotation is fixed by the attachment".into());
            }
            if (b.rotation_space == RotationSpace::Facing || b.linger_ticks.is_some())
                && !matches!(role.as_str(), "@throw" | "@heavy" | "@burst")
                && !matches!(scripted_role(role), Some(("@shot", _)))
            {
                return Err(format!("actors.{role}: facing and linger_ticks require a projectile"));
            }
            if b.linger_ticks.is_some_and(|n| !(1..=GONE_MOTION_TICKS).contains(&i32::from(n))) {
                return Err(format!("actors.{role}.linger_ticks must be 1..={GONE_MOTION_TICKS}"));
            }
            if b.location.iter().chain(&b.rotation).any(|x| !(-100_000.0..=100_000.0).contains(x))
                || b.scale.iter().any(|x| !(0.0001..=1000.0).contains(x))
            {
                return Err(format!("actors.{role}: invalid location, rotation or scale"));
            }
        }
        if self.0.contains_key("@held") && !self.0.contains_key("@drop") {
            return Err("actors.@held requires @drop".into());
        }
        Ok(())
    }

    pub(crate) fn check_links(&self, d: &mvs_data::CharData) -> Result<(), String> {
        for role in self.0.keys() {
            if let Some(class) = local_class(role, &d.key)
                && !d.fighter.actors.as_ref().is_some_and(|actors| actors.contains_key(&class))
            {
                return Err(format!("actors.{role}: no matching simulation actor in {}", d.key));
            }
        }
        Ok(())
    }

    pub(crate) fn validate_loaded(&self, draws: &FighterDraws, meshes: &MeshMap, clips: &Clips) -> Result<(), String> {
        for (role, b) in &self.0 {
            let (path, slots) =
                draws.actor(&b.draw, None).ok_or_else(|| format!("actors.{role}.draw: unknown draw {}", b.draw))?;
            let mesh = meshes.get(&path).ok_or_else(|| format!("actors.{role}.draw: missing mesh {path}"))?;
            if !mesh.sections.iter().any(|s| !s.disabled && slots.get(s.slot).is_some_and(Option::is_some)) {
                return Err(format!("actors.{role}.draw: no visible material on {path}"));
            }
            for (field, name) in [("clip", &b.clip), ("attached_clip", &b.attached_clip)] {
                let Some(name) = name else { continue };
                let i = clips.get(name).ok_or_else(|| format!("actors.{role}.{field}: unknown clip {name}"))?;
                let c = &clips.clips[i];
                if mesh.skeleton.is_none()
                    || c.additive
                    || Rig::bind(clips, mesh.bones().to_vec()).tracked(i).is_empty()
                {
                    return Err(format!("actors.{role}.{field}: {name} cannot animate {path}"));
                }
            }
        }
        Ok(())
    }
}

/// Qualified class to (role, source package). Never infer a package from
/// the current owner, which could be another package with the same role.
pub(super) fn role(class: &str) -> Option<(&str, &str)> {
    let (key, source) = class.split_once('#')?;
    (registered_role(class) == key || scripted_class(class).is_some()).then_some((key, source))
}

fn item_role<'a>(class: &'a str, drop_source: &'a str) -> Option<(&'a str, &'a str)> {
    if let Some(local) = class.strip_prefix("@actor.item.") {
        let (index, source) = local.split_once('#')?;
        let [digit @ b'0'..=b'7'] = index.as_bytes() else { return None };
        let key = ITEMS[usize::from(*digit - b'0')];
        return mvs_data::is_package_key(source).then_some((key, source));
    }
    role(drop_source).map(|(_, source)| ("@drop", source))
}

impl ActorViews {
    pub(crate) fn install_bindings(&mut self, key: &str, bindings: &Actors) {
        self.bindings.insert(key.to_owned(), bindings.clone());
    }

    /// The item's own view also supplies its held mesh. Hide the shared prop.
    pub(crate) fn presents_item(&self, w: &World, item: &Item) -> bool {
        item_role(w.names.str(item.cls), w.names.str(item.drop_source.0))
            .is_some_and(|(key, source)| self.bindings.get(source).is_some_and(|a| a.0.contains_key(key)))
    }

    /// A package item keeps its own model and animation, but while held it draws
    /// as a prop of the current holder. Resolve that holder afresh after a rewind.
    pub(crate) fn route_held(
        &self,
        w: &World,
        recs: &[Rec],
        fighters: &mut [FighterPose],
        actors: &mut Vec<ActorPose>,
    ) {
        if self.bindings.is_empty() {
            return;
        }
        actors.retain_mut(|actor| {
            let Some(ActorRef::Item(id)) = actor.actor else { return true };
            let Some(item) = w.actors.items.get(id) else { return true };
            if item.holder < 0 || !self.presents_item(w, item) {
                return true;
            }
            let Some(holder) = w.by_id(item.holder) else { return true };
            if w.fighter(holder).items.item_holstered {
                return true;
            }
            if let Some(r) = recs.iter().find(|r| r.fid == holder && r.id == item.holder) {
                attach_held(fighters, r.id as u32, r.view.parts_only, &mut actor.meshes);
            }
            false
        });
    }

    pub(super) fn package_view(&self, host: &ActorHost<'_>, w: &World, actor: ActorRef, cls: Name) -> Option<View> {
        let (key, source) = match actor {
            ActorRef::Item(id) => {
                let item = w.actors.items.get(id)?;
                item_role(w.names.str(item.cls), w.names.str(item.drop_source.0))?
            }
            _ => role(w.names.str(cls))?,
        };
        let bindings = self.bindings.get(source)?;
        let Some(binding) = bindings.0.get(key) else {
            // A package can leave a role to effects only. A shared item with
            // no local draw still has its ordinary model and holder prop.
            return (key != "@drop").then_some(View::Empty);
        };
        // Numbered pickups are consumed on contact. Their owner's team
        // material stays with them until that point.
        let variant = match actor {
            ActorRef::Item(id) if ITEMS.contains(&key) => w.actors.items.get(id)?.owner.map(|f| host.variant(w, f)),
            _ => None,
        };
        let primary = Part::new(host, source, binding, variant)?;
        if key == "@satchel" {
            return satchel(host, w, actor, source, primary);
        }
        let held =
            if key == "@drop" { bindings.0.get("@held").and_then(|b| Part::new(host, source, b, None)) } else { None };
        Some(View::Rule(Box::new(Model { actor, source: source.into(), primary, held, holding: false })))
    }
}

fn satchel(host: &ActorHost<'_>, w: &World, actor: ActorRef, source: &str, part: Part) -> Option<View> {
    let ActorRef::Actor(id) = actor else { return None };
    let a = w.actors.actors.get(id)?;
    let from = mvs_sim::fighter::common::actor_def_owner(w, a.owner, a.cls);
    if w.names.str(w.fighter(from).ch) != source {
        return Some(View::Empty);
    }
    let Part { binding, mut mesh, clip } = part;
    if let Some(Some(m)) = mesh.mats.first_mut() {
        crate::pose::set_scalar(m, "Team", host.colour(w, a.owner).team);
    }
    let attached = binding.attached_clip.as_ref().and_then(|name| host.clips.get(source)?.get(name));
    Some(View::Rule(crate::chars::harley::bomb_model(
        id,
        from,
        mesh,
        [clip, attached],
        binding.location,
        binding.scale,
    )))
}

/// Match meshes_into's HeldItem. Fighter meshes follow visibility and Ghosts,
/// receive no decals and share the body's stencil, even when outlines are off.
fn attach_held(fighters: &mut [FighterPose], holder: u32, parts_only: bool, meshes: &mut Vec<MeshPose>) {
    if parts_only {
        return;
    }
    let Some(fighter) = fighters.iter_mut().find(|f| f.fighter == holder) else { return };
    let Some(body) = fighter.meshes.first() else { return };
    for mesh in &mut *meshes {
        mesh.capture_skip = true;
        mesh.custom_stencil = body.custom_stencil;
    }
    fighter.meshes.append(meshes);
}

#[derive(Debug)]
struct Part {
    binding: Binding,
    mesh: SkinnedActor,
    clip: Option<usize>,
}

impl Part {
    fn new(host: &ActorHost<'_>, source: &str, b: &Binding, variant: Option<&str>) -> Option<Self> {
        let draws = host.draws.get(source)?;
        let (path, slots) = draws.actor(&b.draw, variant)?;
        let mut mesh = SkinnedActor::new(host.mesh(&path)?, &slots);
        for mat in mesh.mats.iter_mut().flatten() {
            *mat = draws.material(&mat.path);
        }
        let clip = b.clip.as_deref().and_then(|name| host.clips.get(source)?.get(name));
        Some(Self { binding: b.clone(), mesh, clip })
    }
}

#[derive(Debug)]
struct Model {
    actor: ActorRef,
    source: String,
    primary: Part,
    held: Option<Part>,
    holding: bool,
}

// Only retain a pose while the sim still records that exact removal. A
// rewind or Lab reset can reuse the same projectile id for another shot.
#[derive(Debug, Default)]
pub(super) struct Lingering(Vec<LastPose>);

#[derive(Debug)]
struct LastPose {
    id: ProjectileId,
    seq: i32,
    tick: i32,
    ticks: u8,
    mesh: MeshPose,
}

impl Lingering {
    pub(super) fn retain(&mut self, now: i32, gone: &[GoneMotion]) {
        self.0.retain(|p| {
            (0..i32::from(p.ticks)).contains(&now.saturating_sub(p.tick))
                && gone.iter().any(|g| g.id == p.id && g.seq == p.seq && g.tick == p.tick)
        });
    }

    pub(super) fn keep(&mut self, w: &World, id: ProjectileId, seq: i32, ticks: u8, mesh: MeshPose) {
        if let Some(g) = w.actors.gone_motion.iter().rev().find(|g| g.id == id && g.seq == seq)
            && (0..i32::from(ticks)).contains(&w.flow.tick.saturating_sub(g.tick))
        {
            self.insert(LastPose { id, seq, tick: g.tick, ticks, mesh });
        }
    }

    fn insert(&mut self, pose: LastPose) {
        // Keep the newest poses, with a stable order for simultaneous removals.
        const LIMIT: usize = 16;
        let key = |p: &LastPose| (p.tick, p.seq, p.id.index, p.id.generation);
        match self.0.binary_search_by_key(&key(&pose), key) {
            Ok(i) => self.0[i] = pose,
            Err(i) => self.0.insert(i, pose),
        }
        if self.0.len() > LIMIT {
            self.0.remove(0);
        }
    }

    pub(super) fn draw(&self, out: &mut Vec<ActorPose>) {
        // No live actor or effect sockets remain.
        out.extend(self.0.iter().map(|p| ActorPose { meshes: vec![p.mesh.clone()], ..ActorPose::default() }));
    }
}

fn component(root: Xform, b: &Binding, enlarged: bool, free_turn: Option<[f64; 4]>, facing: f32) -> Xform {
    // The offset always follows the actor. Keep loose items and thrown
    // projectiles on the shared static model's quaternion path.
    let offset = std::array::from_fn(|k| root.scale[k] * b.location[k]);
    let (loc, rot) = if let Some(q) = free_turn {
        let m = super::static_matrix(-root.loc[1], root.loc[2], q, offset, 1.);
        ([m[12], m[13], m[14]], std::array::from_fn(|i| m[4 * (i / 3) + i % 3]))
    } else {
        let [x, y, z] = offset;
        (std::array::from_fn(|k| root.loc[k] + x * root.rot[k] + y * root.rot[3 + k] + z * root.rot[6 + k]), root.rot)
    };
    let rot = match b.rotation_space {
        RotationSpace::Actor => rotator_rows(b.rotation, Some(&rot)),
        RotationSpace::World => rotator_rows(b.rotation, None),
        RotationSpace::Facing => {
            let h = std::f64::consts::FRAC_PI_2;
            let yaw = if facing > 0. { -h } else { h };
            rotator_rows(b.rotation, Some(&rotation_rows(0., yaw, 0.)))
        }
    };
    Xform {
        loc,
        rot,
        // A shared item's SetVisualSize sets the released mesh's world scale.
        scale: if enlarged { [2.; 3] } else { std::array::from_fn(|k| root.scale[k] * b.scale[k]) },
    }
}

impl ActorMesh for Model {
    fn place(
        &mut self,
        host: &mut ActorHost<'_>,
        w: &World,
        at: &ActorPlace,
        alpha: f64,
        shown: bool,
        out: &mut Vec<MeshPose>,
    ) {
        let (x, y) = at.at(alpha);
        let mut root = Xform { loc: [0., -x, y], rot: at.rot, scale: [at.scale; 3] };
        let mut enlarged = false;
        let mut free_turn = None;
        let mut facing = 0.;
        let age = match self.actor {
            ActorRef::Projectile(id) => {
                let Some(p) = w.actors.projectiles.get(id) else { return };
                facing = p.facing;
                if matches!(registered_role(w.names.str(p.cls)), "@throw" | "@heavy") {
                    let direction = if p.vx == 0. || p.vx.is_nan() { p.facing } else { p.vx };
                    let fwd = if direction > 0. {
                        1.
                    } else if direction < 0. {
                        -1.
                    } else {
                        0.
                    };
                    free_turn =
                        Some(super::yaw_pitch(fwd * std::f64::consts::FRAC_PI_2, f64::from(p.pitch).to_radians()));
                }
                f64::from(p.age)
            }
            ActorRef::Item(id) => {
                let Some(item) = w.actors.items.get(id) else { return };
                if let Some(f) = at.holder {
                    let origin = Xform { loc: [0.; 3], rot: crate::actor_view::IDENT, scale: unit() };
                    if let Some(hold) = host.socket_follow(w, f, &hold_socket(w, f), &origin) {
                        root = hold;
                        // Match CharView::add_prop for a held item's absolute
                        // scale. The socket position still follows the skeleton.
                        let capsule = item.def(&w.data).components.get("Capsule").and_then(mvs_data::Value::as_obj);
                        if capsule.and_then(|c| c.get("bAbsoluteScale")).and_then(mvs_data::Value::as_bool)
                            == Some(true)
                        {
                            root.scale = root.scale.map(|s| s / w.char_data(f).boxes.mesh_scale);
                        }
                    } else if let Some(mesh) = host.mesh_origin(w, f) {
                        root = mesh;
                    }
                } else {
                    enlarged = item.big_geo;
                    free_turn = Some(super::yaw_pitch(
                        f64::from(item.facing) * std::f64::consts::FRAC_PI_2,
                        f64::from(item.pitch).to_radians(),
                    ));
                }
                f64::from(item.age)
            }
            ActorRef::Actor(id) => {
                let Some(a) = w.actors.actors.get(id) else { return };
                root.scale = [f64::from(a.size_scale.unwrap_or(1.)); 3];
                match &a.state {
                    WorldActorState::ScriptedBody(body) => {
                        if body.follow_hidden {
                            return;
                        }
                        root.rot = rotation_rows(0., -f64::from(body.facing) * std::f64::consts::FRAC_PI_2, 0.);
                        f64::from(body.entity.age)
                    }
                    WorldActorState::SnackBox(s) => {
                        root.rot = rotator_rows([0., 0., f64::from(s.spin)], None);
                        f64::from(s.age)
                    }
                    WorldActorState::Shockwave(s) => {
                        root.rot = rotation_rows(0., -f64::from(s.facing) * std::f64::consts::FRAC_PI_2, 0.);
                        // Recover the clock from ground_wave::fire's current
                        // delay, so a rewind never restarts the clip.
                        let Some(def) = super::class_def(w, self.actor) else { return };
                        let frames = |key| def.p.get(key).and_then(mvs_data::Value::as_f64).unwrap_or_default();
                        let end = if s.then == Some(Then::Destroy) {
                            frames("@linger") + if s.decal_t >= 0. { f64::from(Delays::of_build().decal) } else { 0. }
                        } else {
                            0.
                        };
                        f64::from(s.stage) * frames("@interval") + end - f64::from(s.wait)
                    }
                    _ => return,
                }
            }
            _ => return,
        };
        self.holding = at.holder.is_some();
        let part = if self.holding { self.held.as_mut().unwrap_or(&mut self.primary) } else { &mut self.primary };
        if let Some(i) = part.clip
            && let Some(clips) = host.clips.get_mut(&self.source)
        {
            let t = (age - 1. + alpha).max(0.) * f64::from(mvs_sim::consts::DELTA_SECONDS);
            part.mesh.play(clips, i, t, true);
        }
        let xf = component(root, &part.binding, enlarged, free_turn, facing);
        part.mesh.set(&xf);
        part.mesh.visible = shown;
        part.mesh.draw(out);
    }

    fn final_pose(&self) -> Option<(u8, MeshPose)> {
        let ticks = self.primary.binding.linger_ticks?;
        let mut meshes = Vec::new();
        self.primary.mesh.draw(&mut meshes);
        Some((ticks, meshes.pop()?))
    }

    fn bones(&self, out: &mut Vec<(Arc<str>, Xform)>) {
        let part = if self.holding { self.held.as_ref().unwrap_or(&self.primary) } else { &self.primary };
        part.mesh.bones_world(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn no_actor_lookup_through_a_foreign_or_unqualified_name() {
        assert_eq!(role("@throw#mod.test.first"), Some(("@throw", "mod.test.first")));
        assert_eq!(role("@throw#mod.test.second"), Some(("@throw", "mod.test.second")));
        for class in ["@throw", "@throw#native", "other#mod.test.first", "@throw#mod.test.first#mod.test.second"] {
            assert_eq!(role(class), None);
        }
    }

    #[test]
    fn scoped_draws_keep_the_declared_role_and_creation_package() {
        let package = "mod.test.first";
        for key in ["@shot:0", "@body:3", "@shot:10", "@satchel"] {
            let class = local_class(key, package).unwrap();
            assert_eq!(role(&class), Some((key, package)));
            assert_eq!(role(key), None);
        }
        let other = "@shot:1#mod.test.second";
        assert_eq!(item_role("shared", other), Some(("@drop", "mod.test.second")));
        for key in ITEMS {
            let class = local_class(key, package).unwrap();
            assert_eq!(item_role(&class, other), Some((key, package)));
        }
        for class in ["@actor.item.00#mod.test.first", "@actor.item.8#mod.test.first", "@actor.item.0#native"] {
            assert_eq!(item_role(class, other), None);
        }
    }

    #[test]
    fn declared_simulation_actors_must_belong_to_this_package() {
        let rows: Actors = serde_json::from_value(json!({
            "@item:3":{"draw":"fruit"},
            "@shot:0":{"draw":"stone"}
        }))
        .unwrap();
        let def = mvs_sim::package::Definition::new("mod.test.first", Default::default()).unwrap();
        let mut d = (**def.data()).clone();
        let actor: mvs_data::fighter::ActorDef = serde_json::from_value(json!({"p":{}})).unwrap();
        d.fighter.actors = Some(
            [("@actor.item.3#mod.test.first".into(), actor.clone()), ("@shot:0#mod.test.second".into(), actor.clone())]
                .into(),
        );
        assert!(rows.check_links(&d).unwrap_err().contains("@shot:0"));
        d.fighter.actors.as_mut().unwrap().insert("@shot:0#mod.test.first".into(), actor);
        rows.check_links(&d).unwrap();
    }

    #[test]
    fn numbered_draws_and_satchel_clips_are_local_and_canonical() {
        let check = |rows| serde_json::from_value::<Actors>(rows).unwrap().validate();
        check(json!({
            "@shot:2":{"draw":"shot","clip":"spin","rotation_space":"facing","linger_ticks":90},
            "@body:1":{"draw":"flag"},
            "@item:7":{"draw":"fruit","rotation_space":"world"},
            "@satchel":{"draw":"ball","clip":"spin","attached_clip":"blink"}
        }))
        .unwrap();
        for rows in [
            json!({"@item:8":{"draw":"fruit"}}),
            json!({"@item:00":{"draw":"fruit"}}),
            json!({"@shot":{"draw":"shot"}}),
            json!({"@body:00":{"draw":"flag"}}),
            json!({"@shot:2#mod.test.first":{"draw":"shot"}}),
            json!({"@shot:2":{"draw":"shot","attached_clip":"blink"}}),
            json!({"@satchel":{"draw":"ball","attached_clip":""}}),
            json!({"@satchel":{"draw":"ball","rotation":[1,0,0]}}),
            json!({"@satchel":{"draw":"ball","rotation_space":"world"}}),
            json!({"@item:0":{"draw":"fruit","rotation_space":"facing"}}),
            json!({"@body:0":{"draw":"flag","rotation_space":"facing"}}),
            json!({"@item:0":{"draw":"fruit","linger_ticks":1}}),
            json!({"@shot:0":{"draw":"stone","linger_ticks":0}}),
            json!({"@shot:0":{"draw":"stone","linger_ticks":91}}),
        ] {
            assert!(check(rows).is_err());
        }
    }

    #[test]
    fn actors_are_local_draws_with_bounded_transforms() {
        let valid: Actors = serde_json::from_value(json!({
            "@throw":{"draw":"shot","clip":"spin"},
            "@held":{"draw":"carried"},
            "@drop":{"draw":"loose"}
        }))
        .unwrap();
        valid.validate().unwrap();
        for row in [
            json!({"@drop":{"draw":"loose","scale":[0,1,1]}}),
            json!({"@held":{"draw":"carried"}}),
            json!({"@wave":{"draw":"wave","clip":""}}),
            json!({"@throw#mod.other.user":{"draw":"shot"}}),
        ] {
            assert!(serde_json::from_value::<Actors>(row).unwrap().validate().is_err());
        }
        assert!(serde_json::from_value::<Actors>(json!({"@throw":{"draw":"shot","materail":"bad"}})).is_err());
    }

    #[test]
    fn actor_mesh_uses_root_transform_and_released_size() {
        let root = Xform { loc: [0., 10., 20.], rot: rotator_rows([0., -90., 0.], None), scale: [2.; 3] };
        let binding = serde_json::from_value(json!({
            "draw":"prop", "location":[1,2,3], "rotation":[0,90,0], "scale":[2,3,4]
        }))
        .unwrap();
        let pose = component(root, &binding, false, None, 1.);
        assert_eq!(pose.scale, [4., 6., 8.]);
        assert_eq!(pose.loc.map(f64::round), [4., 8., 26.]);
        assert_eq!(pose.rot.map(f64::round), crate::actor_view::IDENT);
        let thrown = component(root, &binding, true, None, 1.);
        assert_eq!(thrown.loc, pose.loc);
        assert_eq!(thrown.scale, [2.; 3]);
    }

    #[test]
    fn a_last_pose_has_no_actor_and_expires_on_time_or_rewind() {
        let id = ProjectileId::new(0, 3);
        let gone = [GoneMotion { id, seq: 4, tick: 20, x: 0., y: 0., vx: 0., vy: 0. }];
        let pose = || LastPose { id, seq: 4, tick: 20, ticks: 60, mesh: MeshPose::default() };
        let mut saved = Lingering::default();
        saved.insert(pose());
        saved.insert(pose());
        saved.retain(79, &gone);
        let mut out = Vec::new();
        saved.draw(&mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].meshes.len(), 1);
        assert!(out[0].actor.is_none() && out[0].bones.is_empty());
        saved.retain(80, &gone);
        assert!(saved.0.is_empty());
        saved.insert(pose());
        saved.retain(19, &gone);
        assert!(saved.0.is_empty());
        saved.insert(LastPose { seq: 5, ..pose() });
        saved.retain(20, &gone);
        assert!(saved.0.is_empty());
        saved.insert(pose());
        saved.retain(20, &[]);
        assert!(saved.0.is_empty());
    }

    #[test]
    fn simultaneous_removals_retain_the_newest_sixteen_meshes() {
        let mut saved = Lingering::default();
        for seq in (0..20).rev() {
            saved.insert(LastPose {
                id: ProjectileId::new(seq, 1),
                seq: seq as i32,
                tick: 20,
                ticks: 10,
                mesh: MeshPose::default(),
            });
        }
        assert!(saved.0.iter().map(|p| p.seq).eq(4..20));
    }

    #[test]
    fn loose_item_world_rotation_preserves_the_turned_offset_and_scale() {
        let root = Xform { loc: [0., 10., 20.], rot: crate::actor_view::IDENT, scale: [0.5; 3] };
        let mut b: Binding = serde_json::from_value(json!({
            "draw":"prop", "location":[3,4,5], "rotation":[-35,40,5], "scale":[2,2,2]
        }))
        .unwrap();
        assert!(serde_json::to_value(&b).unwrap().get("rotation_space").is_none());
        for side in [-1., 1.] {
            let turn = Some(super::super::yaw_pitch(side * std::f64::consts::FRAC_PI_2, 0.3));
            b.rotation_space = RotationSpace::Actor;
            let turned = component(root, &b, false, turn, 0.);
            b.rotation_space = RotationSpace::World;
            let fixed = component(root, &b, false, turn, 0.);
            assert_ne!(fixed.rot, turned.rot);
            assert_eq!(fixed.rot, rotator_rows(b.rotation, None));
            assert_eq!(fixed.loc, turned.loc);
            assert_eq!(fixed.scale, [1.; 3]);
        }
    }

    #[test]
    fn a_facing_shot_keeps_its_side_at_rest_and_ignores_pitch() {
        let mut root = Xform { loc: [0.; 3], rot: crate::actor_view::IDENT, scale: [1.; 3] };
        let b = serde_json::from_value(json!({
            "draw":"prop","rotation":[0,90,0],"rotation_space":"facing"
        }))
        .unwrap();
        for pitch in [0., 35., -90.] {
            root.rot = rotator_rows([pitch, 0., 0.], None);
            let right = component(root, &b, false, None, 1.);
            let left = component(root, &b, false, None, -1.);
            assert_eq!(right.rot.map(f64::round), crate::actor_view::IDENT);
            assert_eq!(left.rot.map(f64::round), [-1., 0., 0., 0., -1., 0., 0., 0., 1.]);
        }
    }

    #[test]
    fn held_mesh_inherits_the_current_holders_outline_and_visibility() {
        let mesh = |stencil| MeshPose { custom_stencil: stencil, ..MeshPose::default() };
        for (hidden, outline, stencil) in [(false, false, 0), (true, false, 2), (true, true, 7)] {
            let mut fighters = [
                FighterPose { fighter: 0, meshes: vec![mesh(1)], ..FighterPose::default() },
                FighterPose {
                    fighter: 9,
                    meshes: vec![mesh(stencil)],
                    priority: Some(1),
                    hidden,
                    outline,
                    ..FighterPose::default()
                },
            ];
            let mut prop = vec![mesh(4)];
            attach_held(&mut fighters, 9, false, &mut prop);
            assert!(prop.is_empty());
            assert_eq!(fighters[0].meshes.len(), 1);
            let holder = &fighters[1];
            assert_eq!((holder.hidden, holder.outline, holder.priority), (hidden, outline, Some(1)));
            assert_eq!(holder.meshes[1].custom_stencil, stencil);
            assert!(holder.meshes[1].capture_skip);
        }
    }

    #[test]
    fn held_mesh_follows_the_main_mesh_when_only_parts_are_visible() {
        let mut fighters = [FighterPose { fighter: 3, meshes: vec![MeshPose::default()], ..FighterPose::default() }];
        let mut prop = vec![MeshPose::default()];
        attach_held(&mut fighters, 3, true, &mut prop);
        assert_eq!(fighters[0].meshes.len(), 1);
        attach_held(&mut fighters, 1, false, &mut prop);
        assert_eq!(fighters[0].meshes.len(), 1);
    }
}
