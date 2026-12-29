//! A decision inserts one actor synchronously. Finish BeginPlay and its
//! contacts before the next command looks up the parent or checks capacity.
use super::{actions, entities, steering};
use crate::{
    Real, World,
    actors::{
        ActorRef, ProjectileClass, ProjectileExt, WorldActorClass, WorldActorState, classes::scripted_role, projectile,
        world_actor::actor_place,
    },
    fighter::{FighterId, actor_y, facing, match_side::SpawnRequest, moves::V2},
    math::{
        narrow,
        ue::{normal, rotate_angle_axis},
    },
    names::Name,
    registry::ActorHooks,
    world::spawning,
};
use mvs_data::{CharData, Props, Value};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Child {
    role: String,
    /// Keep a dropped body with the original creator after its source
    /// projectile changes hands. Its position still comes from the source.
    #[serde(default)]
    creator_owner: bool,
    /// A negative tag distinguishes an independent body from the fighter's
    /// current attack count.
    attack_tag: Option<i16>,
    #[serde(default)]
    at: At,
    /// Spawn through the owner's projectile constructor at this socket.
    spawn_socket: Option<String>,
    #[serde(default)]
    offset: [f64; 2],
    #[serde(default)]
    aim: Aim,
    /// Recompute stored aim from this socket to the previously sampled point.
    aim_socket: Option<String>,
    #[serde(default)]
    degrees: f64,
    #[serde(default)]
    speed: f64,
    max_speed: Option<f64>,
    replace_latest: Option<ReplaceLatest>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ReplaceLatest {
    limit: u8,
    #[serde(default)]
    also: Vec<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum At {
    #[default]
    Source,
    Owner,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Aim {
    #[default]
    Forward,
    Stick,
    Stored,
    Motion,
    Target,
}

struct Parent {
    owner: FighterId,
    position: [Real; 2],
    facing: Real,
    velocity: [Real; 2],
}

impl Parent {
    // EndPlay can still use the final transform. A stale arena key cannot.
    fn read(w: &World, f: FighterId, source: ActorRef, creator_owner: bool) -> Option<Self> {
        match source {
            ActorRef::Fighter(id) if id == f => {
                let b = &w.fighters.get(f)?.body;
                Some(Self { owner: f, position: [b.x, actor_y(w, f)], facing: b.facing_dir, velocity: [b.vx, b.vy] })
            }
            ActorRef::Actor(id) => {
                let s = entities::body(w, id)?;
                (s.entity.creator == f).then_some(Self {
                    owner: if creator_owner { f } else { w.actors.actors.get(id)?.owner },
                    position: [s.x, s.y],
                    facing: s.facing,
                    velocity: [s.vx, s.vy],
                })
            }
            ActorRef::Projectile(id) => {
                let p = w.actors.projectiles.get(id)?;
                let ProjectileExt::ScriptedShot(s) = &p.ext else { return None };
                (s.entity.creator == f).then_some(Self {
                    owner: if creator_owner { f } else { p.owner? },
                    position: [p.x, p.y],
                    facing: p.facing,
                    velocity: [p.vx, p.vy],
                })
            }
            _ => None,
        }
    }
}

fn target_position(w: &World, target: ActorRef) -> Option<[Real; 2]> {
    if let ActorRef::Fighter(f) = target {
        let fi = w.fighters.get(f)?;
        return (fi.life.dead == 0.).then(|| [fi.body.x, actor_y(w, f)]);
    }
    let (x, y, dead) = actor_place(w, target)?;
    (!dead).then_some([x, y])
}

fn direction([x, y]: [Real; 2], side: Real, degrees: Real, stored: bool) -> [Real; 2] {
    // Keep unit ArrowAimVector bits through a slingshot release, including
    // rounding from earlier turns. Never use arbitrary words as velocity.
    let len = x * x + y * y;
    let [x, y] = if !len.is_finite() || len < 1e-4 {
        [side, 0.]
    } else if stored && (len - 1.).abs() < 1e-4 {
        [x, y]
    } else {
        let [_, x, y] = normal([0., x, y], 1e-4);
        [x, y]
    };
    if degrees == 0. {
        return [x, y];
    }
    let [_, x, y] = rotate_angle_axis([0., x, y], degrees * side, [1., 0., 0.]);
    [x, y]
}

impl Child {
    /// Fighter markers can spawn directly, but have no saved aim point.
    pub(super) fn supports_source(&self, actor: bool, target: bool) -> bool {
        (actor || self.aim_socket.is_none()) && (target || !matches!(self.aim, Aim::Target))
    }

    /// A world body only integrates launch velocity when its role has movement.
    pub(crate) fn motion_role(&self) -> Option<u8> {
        let ("@body", role) = scripted_role(&self.role)? else { return None };
        (self.speed > 0. || self.max_speed.is_some_and(|speed| speed > 0.)).then_some(role)
    }

    pub(crate) fn validate(&self, d: &CharData) -> Result<(), String> {
        if scripted_role(&self.role).is_none() || !d.fighter.actors.as_ref().is_some_and(|a| a.contains_key(&self.role))
        {
            return Err(format!("child.role: expected a declared local shot or body, got {}", self.role));
        }
        let is_shot = matches!(scripted_role(&self.role), Some(("@shot", _)));
        if (is_shot && (self.creator_owner || self.attack_tag.is_some())) || self.attack_tag.is_some_and(|tag| tag >= 0)
        {
            return Err("child.creator_owner and negative attack_tag are body settings".into());
        }
        if let Some(key) = &self.spawn_socket
            && (!is_shot || !matches!(self.at, At::Owner) || !steering::socket_valid(d, key))
        {
            return Err(format!("child.spawn_socket requires an owner shot and a sampled socket: {key}"));
        }
        if let Some(key) = &self.aim_socket
            && (!matches!(self.aim, Aim::Stored) || !steering::socket_valid(d, key))
        {
            return Err(format!("child.aim_socket requires stored aim and a sampled socket: {key}"));
        }
        if let Some(pool) = &self.replace_latest {
            let mut roles = std::collections::BTreeSet::from([self.role.as_str()]);
            if !is_shot
                || !(1..=32).contains(&pool.limit)
                || pool.also.len() > 31
                || pool.also.iter().any(|name| {
                    !matches!(scripted_role(name), Some(("@shot", _)))
                        || !d.fighter.actors.as_ref().is_some_and(|table| table.contains_key(name))
                        || !roles.insert(name)
                })
            {
                return Err("child.replace_latest needs 1..32 and distinct declared shot roles".into());
            }
        }
        if !self.offset.iter().all(|v| (-65535.0..=65535.).contains(v)) || !(-360.0..=360.).contains(&self.degrees) {
            return Err("child: expected offset within ±65535 and degrees within ±360".into());
        }
        if !(0.0..=65535.).contains(&self.speed) || self.max_speed.is_some_and(|v| !(self.speed..=65535.).contains(&v))
        {
            return Err("child: expected 0 <= speed <= max_speed <= 65535".into());
        }
        Ok(())
    }

    #[cfg(feature = "package-parity")]
    pub(crate) fn project(role: &str, speed: Real) -> Self {
        // SlingShot_Aim_02 @1387 launches from the pawn, 100 above its root.
        let sling = speed > 0. && matches!(scripted_role(role), Some(("@body", _)));
        Self {
            role: role.into(),
            creator_owner: false,
            attack_tag: None,
            at: if sling { At::Owner } else { At::Source },
            spawn_socket: None,
            offset: [0., if sling { 100. } else { 0. }],
            aim: Aim::Stored,
            aim_socket: None,
            degrees: 0.,
            speed: f64::from(speed),
            max_speed: None,
            replace_latest: None,
        }
    }

    #[cfg(feature = "package-parity")]
    pub(crate) fn project_drop(role: &str) -> Self {
        Self { creator_owner: true, attack_tag: Some(-1337), ..Self::project(role, 0.) }
    }

    #[cfg(feature = "package-parity")]
    pub(crate) fn project_ball(d: &CharData, role: &str) -> Self {
        let settings = &d.fighter.actors.as_ref().unwrap()["Tom_and_Jerry_TennisBall_C"].p;
        assert!(crate::registry::props::flag(settings, "TriggerAbilityOnSpawnIndex"));
        Self {
            at: At::Owner,
            spawn_socket: Some("socket:tom_un_l_wrist".into()),
            aim_socket: Some("socket:tom_un_c_neck_a".into()),
            replace_latest: Some(ReplaceLatest { limit: 8, also: vec!["@shot:3".into()] }),
            ..Self::project(role, 4000.)
        }
    }

    /// Newest eligible member of the owner's local shot group, once full.
    /// A reflection can remove a shot from the spawner's list without killing it.
    fn replacement(&self, w: &World, f: FighterId) -> Option<crate::actors::ProjectileId> {
        let pool = self.replace_latest.as_ref()?;
        let mut count = 0usize;
        let mut last = None;
        for (id, p) in w.actors.projectiles.iter() {
            if p.owner != Some(f) || p.dead || p.reflect.as_ref().is_some_and(|r| r.unlisted) {
                continue;
            }
            let ProjectileExt::ScriptedShot(s) = &p.ext else { continue };
            if s.entity.creator != f || s.entity.ended {
                continue;
            }
            let Some((role, _)) = w.names.str(p.cls).split_once('#') else { continue };
            if role == self.role.as_str() || pool.also.iter().any(|other| other == role) {
                count += 1;
                last = Some(id);
            }
        }
        last.filter(|_| count >= usize::from(pool.limit))
    }

    pub(crate) fn spawn(&self, w: &mut World, f: FighterId, source: ActorRef, target: Option<ActorRef>) {
        if w.scratch.reset_pass || w.fighters.get(f).is_none() {
            return;
        }
        let Some(mut p) = Parent::read(w, f, source, self.creator_owner) else { return };
        let Some(owner) = w.fighters.get(p.owner) else { return };
        let Some((kind, _)) = scripted_role(&self.role) else { return };
        let Some(cls) = w.names.get(&format!("{}#{}", self.role, w.char_data(f).key)) else { return };
        if p.owner != f && (self.spawn_socket.is_some() || self.aim_socket.is_some() || self.replace_latest.is_some()) {
            return;
        }
        if matches!(self.at, At::Owner) {
            p.position = [owner.body.x, actor_y(w, p.owner)];
            p.facing = owner.body.facing_dir;
        }
        let x = p.position[0] + narrow(self.offset[0]) * p.facing;
        let y = p.position[1] + narrow(self.offset[1]);
        let raw = match self.aim {
            Aim::Forward => [p.facing, 0.],
            Aim::Motion => p.velocity,
            Aim::Stick => [owner.controls.inp.x, owner.controls.inp.y],
            Aim::Stored => {
                let entity = entities::state(w, source);
                if let Some(key) = &self.aim_socket {
                    let Some(dir) = entity.and_then(|e| steering::aim_from_socket(w, f, e, key)) else { return };
                    dir
                } else {
                    entity.map_or([p.facing, 0.], |s| {
                        [s.words[16], s.words[17]].map(|v| Real::from_bits(v.cast_unsigned()))
                    })
                }
            }
            Aim::Target => {
                let Some([tx, ty]) = target.and_then(|t| target_position(w, t)) else { return };
                let [x, y] = if let Some(key) = &self.spawn_socket {
                    let Some(at) = steering::socket_with_offset(w, f, key, self.offset.map(narrow)) else { return };
                    at
                } else {
                    [x, y]
                };
                [tx - x, ty - y]
            }
        };
        let [dx, dy] = if self.aim_socket.is_some() && self.degrees == 0. {
            // Socket aim has already been safely normalized. Coincidence is zero.
            raw
        } else {
            direction(raw, p.facing, narrow(self.degrees), matches!(self.aim, Aim::Stored))
        };
        if crate::sandbox::shots::clearing(w) {
            return;
        }
        if let Some(old) = self.replacement(w, f) {
            if source == ActorRef::Projectile(old) {
                return;
            }
            spawning::destroy_projectile(w, old, false);
        }
        if actions::at_limit_for(w, p.owner, f, cls) {
            return;
        }
        let speed = narrow(self.speed);
        let max = narrow(self.max_speed.unwrap_or(self.speed));
        if kind == "@body" {
            if w.sandbox.is_some() && !crate::sandbox::shots::reserve_actor(w, None) {
                return;
            }
            if p.owner == f {
                let data = w.data.clone();
                let Some(actor) = crate::fighter::common::actor_data(w, &data, ActorRef::Fighter(f), cls) else {
                    return;
                };
                crate::fighter::control::actor_spawn_ability(w, f, &actor.p);
            }
            let r = SpawnRequest {
                cls,
                n: crate::events::NotifyRef { montage: Name::NONE, index: 0 },
                attack_id: self.attack_tag.map_or(w.fighter(p.owner).decay.attack_count, i32::from),
                foreign: Default::default(),
                copy: None,
                charge: crate::combat::elem::instigator_charge(w, p.owner),
                aim: None,
                props: None,
                instigator: None,
                origin: Some(V2 { x, y }),
            };
            // Placement uses the creator's class data even after reflection.
            // The new actor still belongs to the source's current owner.
            let (mut state, dead) = entities::body_spawn(w, f, &r);
            let WorldActorState::ScriptedBody(s) = &mut state else { return };
            s.facing = p.facing;
            if speed > 0. {
                s.vx = dx * speed;
                s.vy = dy * speed;
            }
            if max > 0. {
                s.motion.speed = Some(max);
            }
            let a = spawning::new_world_actor(w, cls, WorldActorClass::ScriptedBody, p.owner, dead, state);
            let id = w.actors.actors.insert(a);
            // Match serve_spawn. Ground probes need the actor id and must
            // attach a live hazard before BeginPlay runs.
            if !dead {
                super::hazard::spawned(w, id);
            }
            spawning::comp_spawn_actor(w, id, r.charge, p.owner);
        } else {
            // The projectile constructor mirrors its input by owner facing.
            let dir = [Some(0.), Some(dx * facing(w, p.owner)), Some(dy)];
            let origin = if let ActorRef::Projectile(id) = source {
                w.actors.projectiles.get(id).and_then(|a| crate::package::script::attribution::origin(&a.ext)).cloned()
            } else {
                None
            };
            let initialize = |made: &mut projectile::Projectile| {
                if let ProjectileExt::ScriptedShot(s) = &mut made.ext {
                    s.entity.creator = f;
                    s.child = true;
                    s.origin = origin;
                }
            };
            if let Some(socket) = self.spawn_socket.as_deref().and_then(|s| s.strip_prefix("socket:")) {
                self.spawn_at_socket(w, f, cls, socket, [dx, dy], initialize);
            } else {
                spawning::comp_spawn_projectile_from(w, p.owner, f, cls, x, y, dir, speed, max, None, initialize);
            }
        }
    }

    /// A fighter socket uses the ordinary spawner's sampled pose, side and
    /// speed buffs. An explicit world origin skips these inputs.
    fn spawn_at_socket(
        &self,
        w: &mut World,
        f: FighterId,
        cls: Name,
        socket: &str,
        [dx, dy]: [Real; 2],
        initialize: impl FnOnce(&mut projectile::Projectile),
    ) {
        let Some(entry) = w.registry.actors.get(w.names.str(cls)) else { return };
        let ActorHooks::Projectile(hooks) = entry.hooks else { return };
        let Some(settings) = crate::fighter::common::actor_def(w, ActorRef::Fighter(f), cls).map(|d| d.p.clone())
        else {
            return;
        };
        if w.sandbox.is_some() && !crate::sandbox::shots::reserve_shot(w) {
            return;
        }
        crate::fighter::control::actor_spawn_ability(w, f, &settings);
        let vector = |y, z| {
            Value::Obj(Props::from([
                ("X".into(), Value::Num(0.)),
                ("Y".into(), Value::Num(y)),
                ("Z".into(), Value::Num(z)),
            ]))
        };
        let transform = Props::from([("Translation".into(), vector(self.offset[0], self.offset[1]))]);
        let notify = Props::from([
            ("Socket".into(), Value::Str(socket.into())),
            ("Transforms".into(), Value::Obj(transform)),
            ("InitialMovementDirection".into(), vector(f64::from(dx * facing(w, f)), f64::from(dy))),
            ("InitialSpeed".into(), Value::Num(self.speed)),
            ("MaxSpeed".into(), Value::Num(self.max_speed.unwrap_or(self.speed))),
        ]);
        let attack_id = w.fighter(f).decay.attack_count;
        let mut made = projectile::make_projectile(
            w,
            cls,
            ProjectileClass::ScriptedShot,
            Some(f),
            attack_id,
            &notify,
            None,
            Default::default(),
        );
        if let Some(construct) = hooks.construct {
            construct(w, &mut made);
        }
        initialize(&mut made);
        let id = w.actors.projectiles.insert(made);
        spawning::add_projectile(w, id, hooks.begin);
    }
}

#[cfg(all(test, feature = "package-parity"))]
mod placement;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::full::objects::{self, Objects};
    use serde_json::json;

    const ID: &str = "mod.test.children";

    fn declare(d: &mut CharData) {
        let objects = json!({"bodies":{"@body:0":{"settings":{"NumberOfActorsAllowed":1},"components":{}}}});
        serde_json::from_value::<Objects>(objects).unwrap().install(d).unwrap();
    }

    #[test]
    fn only_a_declared_local_child_and_bounded_launch_are_valid() {
        let mut d = crate::package::body(ID, Default::default());
        declare(&mut d);
        let mut child: Child = serde_json::from_value(json!({"role":"@body:0"})).unwrap();
        child.validate(&d).unwrap();
        assert_eq!(child.motion_role(), None);
        for field in [json!({"speed":5}), json!({"max_speed":10})] {
            let mut row = json!({"role":"@body:0"});
            row.as_object_mut().unwrap().extend(field.as_object().unwrap().clone());
            let moving: Child = serde_json::from_value(row).unwrap();
            assert_eq!(moving.motion_role(), Some(0));
        }
        for field in [
            json!({"role":"@body:0#mod.test.children"}),
            json!({"role":"@body:01"}),
            json!({"role":"@shot:0"}),
            json!({"role":"Native_C"}),
            json!({"degrees":361}),
            json!({"attack_tag":1}),
            json!({"offset":[-65536,0]}),
            json!({"speed":-1}),
            json!({"max_speed":65536}),
            json!({"speed":2,"max_speed":1}),
        ] {
            let mut row = json!({"role":"@body:0"});
            row.as_object_mut().unwrap().extend(field.as_object().unwrap().clone());
            child = serde_json::from_value(row).unwrap();
            assert!(child.validate(&d).is_err(), "{field}");
        }
        assert!(serde_json::from_value::<Child>(json!({"role":"@body:0","children":[]})).is_err());
        assert!(serde_json::from_value::<Child>(json!({"role":"@body:0","spawn_ability":0})).is_err());
    }

    fn declare_shots(d: &mut CharData) {
        let shot = json!({
            "settings":{"HitBoxDamage":{"Damage":1},"HitBoxOn?":true,"EnableProjectileMovement":true,"MaxLifetime":0.5},
            "components":{
                "Capsule":{"BodyInstance":{"CollisionProfileName":"ProjectileNavPlatform"}},
                "ProjectileMovement":{"ProjectileGravityScale":1},
                "HitBox":{"AttachParent":"Capsule","ComponentTags":["HitBox"],"SphereRadius":10},
                "HitBox2D":{"AttachParent":"Capsule","ComponentTags":["HitBox2D"],"CapsuleRadius":10},
                "HurtBox":{"AttachParent":"Capsule"},
                "Comp_Actor_Destructible":{"IsProjectile":true}
            }
        });
        let data =
            json!({"bodies":{"@body:0":{"settings":{},"components":{}},"@shot:1":shot,"@shot:2":shot,"@shot:3":shot}});
        serde_json::from_value::<Objects>(data).unwrap().install(d).unwrap();
    }

    #[test]
    fn socket_launch_resolves_both_sockets_and_only_local_shot_groups() {
        let mut d = crate::package::body(ID, Default::default());
        declare_shots(&mut d);
        for name in ["socket:Origin", "socket:Sight"] {
            let mut socket = d.boxes.shapes[0].clone();
            socket.kind = mvs_data::boxes::BoxKind::Socket;
            socket.name = name.into();
            d.boxes.shapes.push(socket);
        }
        let row = json!({"role":"@shot:1","at":"owner","spawn_socket":"socket:origin",
            "aim":"stored","aim_socket":"socket:sight","speed":200,
            "replace_latest":{"limit":2,"also":["@shot:2"]}});
        let launch = serde_json::from_value::<Child>(row.clone()).unwrap();
        launch.validate(&d).unwrap();
        assert!(launch.supports_source(true, false));
        assert!(!launch.supports_source(false, true));
        for invalid in [
            json!({"at":"source"}),
            json!({"spawn_socket":"socket:unknown"}),
            json!({"aim_socket":"socket:unknown"}),
            json!({"aim":"motion"}),
            json!({"creator_owner":true}),
            json!({"attack_tag":-42}),
            json!({"role":"@body:0"}),
            json!({"replace_latest":{"limit":0}}),
            json!({"replace_latest":{"limit":2,"also":["@shot:1"]}}),
            json!({"replace_latest":{"limit":2,"also":["@shot:4"]}}),
            json!({"replace_latest":{"limit":2,"also":["@body:0"]}}),
        ] {
            let mut test = row.clone();
            test.as_object_mut().unwrap().extend(invalid.as_object().unwrap().clone());
            assert!(serde_json::from_value::<Child>(test).unwrap().validate(&d).is_err(), "{invalid}");
        }
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn reflected_child_cannot_spend_the_other_players_ammo_in_a_mirror_match() {
        use crate::{
            MatchSetup,
            package::{Definition, lab_world},
            setup::MatchPlayer,
        };
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
        let mut def = Definition::new(ID, Default::default()).unwrap();
        let d = std::sync::Arc::make_mut(&mut def.0);
        d.def.abilities.push(mvs_data::def::AbilityDef {
            cooldown: 0.,
            icon: None,
            max_count: 4.,
            start_count: 4.,
            count_cooldown: 0.,
            count_spent_per_trigger: 1.,
            count_refreshed_per_cooldown: 1.,
            cooldown_always_visible: false,
            ally_cooldown_visible: false,
            foe_cooldown_visible: false,
            alternate_cooldowns: None,
            static_ability_cooldown: false,
            static_ammo_cooldown: false,
            refresh_cooldown_on_respawn: false,
        });
        declare_shots(d);
        for actor in d.fighter.actors.as_mut().unwrap().values_mut() {
            actor.p.insert("TriggerAbilityOnSpawnIndex".into(), Value::Bool(true));
        }
        let shot = &mut d.fighter.actors.as_mut().unwrap()["@shot:1"].p;
        shot.insert("HitBoxOn?".into(), Value::Bool(false));
        shot.insert("Ak Death Location".into(), Value::Str("pkg_end".into()));
        objects::scope(d).unwrap();
        let players = vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2];
        let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
        let (f, other) = (w.players[0], w.players[1]);
        let cls = w.lit(&format!("@shot:3#{ID}"));
        let mut p =
            projectile::Projectile::new(cls, ProjectileClass::ScriptedShot, Some(other), w.fighter(other).id, 0);
        p.ext = ProjectileExt::ScriptedShot(Box::new(entities::ScriptedShot::new(f, 3)));
        let reflected = ActorRef::Projectile(w.actors.projectiles.insert(p));
        let ammo = |w: &World| [f, other].map(|id| w.fighter(id).abilities.abilities[0].ammo);
        assert_eq!(ammo(&w), [4., 4.]);
        for (role, left) in [("@body:0", 3.), ("@shot:1", 2.)] {
            let child: Child = serde_json::from_value(json!({"role":role})).unwrap();
            child.spawn(&mut w, f, ActorRef::Fighter(f), None);
            assert_eq!(ammo(&w), [left, 4.]);
            let before = w.fighter(other).items.spawned_actors.len();
            child.spawn(&mut w, f, reflected, None);
            assert_eq!(w.fighter(other).items.spawned_actors.len(), before + 1);
            assert_eq!(ammo(&w), [left, 4.]);
        }
        let ActorRef::Projectile(id) = *w.fighter(other).items.spawned_actors.last().unwrap() else { panic!() };
        w.events.clear();
        spawning::destroy_projectile(&mut w, id, false);
        assert!(w.events.iter().any(|e| matches!(e, crate::events::Event::Sound { fighter, ev, .. }
            if *fighter == w.fighter(f).id && w.names.str(*ev) == "pkg_end")));
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn newest_shot_selection_skips_dead_foreign_and_unrelated_actors() {
        use crate::{
            MatchSetup,
            package::{Definition, lab_world},
            setup::MatchPlayer,
        };
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
        let mut def = Definition::new(ID, Default::default()).unwrap();
        let d = std::sync::Arc::make_mut(&mut def.0);
        declare_shots(d);
        objects::scope(d).unwrap();
        let players = vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2];
        let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
        let f = w.players[0];
        let other = w.players[1];
        let insert = |w: &mut World, role, owner, creator, dead| {
            let cls = w.lit(&format!("@shot:{role}#{ID}"));
            let mut p =
                projectile::Projectile::new(cls, ProjectileClass::ScriptedShot, Some(owner), w.fighter(owner).id, 0);
            p.ext = ProjectileExt::ScriptedShot(Box::new(entities::ScriptedShot::new(creator, role)));
            p.dead = dead;
            w.actors.projectiles.insert(p)
        };
        let child: Child =
            serde_json::from_value(json!({"role":"@shot:1", "replace_latest":{"limit":2,"also":["@shot:2"]}})).unwrap();
        insert(&mut w, 1, f, f, false);
        assert_eq!(child.replacement(&w, f), None);
        let last = insert(&mut w, 2, f, f, false);
        insert(&mut w, 3, f, f, false);
        insert(&mut w, 1, f, f, true);
        insert(&mut w, 1, f, other, false);
        let reflected = insert(&mut w, 2, other, f, false);
        assert_eq!(child.replacement(&w, f), Some(last));
        let source = ActorRef::Projectile(reflected);
        assert_eq!(Parent::read(&w, f, source, false).unwrap().owner, other);
        let drop: Child =
            serde_json::from_value(json!({"role":"@body:0", "creator_owner":true, "attack_tag":-42})).unwrap();
        drop.spawn(&mut w, f, source, None);
        let ActorRef::Actor(body) = *w.fighter(f).items.spawned_actors.last().unwrap() else { panic!() };
        assert_eq!(w.actors.actors.get(body).unwrap().owner, f);
        assert_eq!(entities::body(&w, body).unwrap().attack_id, -42);
        let retire = steering::Steering::Retire { at_age: 6, unless: vec!["Allowed".into()], include_blend_out: false };
        let actor = ActorRef::Actor(body);
        for age in [5, 7, 6] {
            entities::state_mut(&mut w, actor).unwrap().age = age;
            retire.apply(&mut w, f, actor, None);
            assert_eq!(entities::live(&w, actor), age != 6);
        }
    }

    #[test]
    fn stored_aim_cannot_supply_nonfinite_velocity_and_rotation_follows_facing() {
        for side in [-1., 1.] {
            assert_eq!(direction([Real::NAN, 1.], side, 0., true), [side, 0.]);
            assert_eq!(direction([Real::MAX, 1.], side, 0., true), [side, 0.]);
            assert_eq!(direction([0., 0.], side, 0., true), [side, 0.]);
            assert_eq!(direction([-side, 0.], side, 0., true), [-side, 0.]);
            assert!(direction([side, 0.], side, 90., false)[1] > 0.99);
        }
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn stored_launch_and_synchronous_eviction_survive_rewind() {
        use crate::{
            MatchSetup,
            package::{Definition, lab_world},
            setup::MatchPlayer,
            state::hash_of,
        };
        use std::sync::Arc;
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
        let mut def = Definition::new(ID, Default::default()).unwrap();
        let d = Arc::make_mut(&mut def.0);
        declare(d);
        objects::scope(d).unwrap();
        let players = vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2];
        let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
        let f = w.players[0];
        let shot: Child =
            serde_json::from_value(json!({"role":"@body:0", "offset":[0,100],"aim":"stored","speed":3500})).unwrap();
        shot.spawn(&mut w, f, ActorRef::Fighter(f), None);
        let ActorRef::Actor(first) = *w.fighter(f).items.spawned_actors.last().unwrap() else { panic!() };
        let s = entities::body_mut(&mut w, first).unwrap();
        s.entity.words[16] = 0;
        s.entity.words[17] = 1f32.to_bits().cast_signed();
        let y = s.y;
        let before = w.clone();
        let run = |w: &mut World| {
            shot.spawn(w, f, ActorRef::Actor(first), None);
            let ActorRef::Actor(next) = *w.fighter(f).items.spawned_actors.last().unwrap() else { panic!() };
            assert_ne!(first, next);
            assert!(w.actors.actors.get(first).is_none_or(|a| a.dead));
            let s = entities::body(w, next).unwrap();
            assert_eq!(s.entity.creator, f);
            assert_eq!((s.y, s.vx, s.vy), (y + 100., 0., 3500.));
            assert_eq!(s.motion.speed, Some(3500.));
            hash_of(w)
        };
        let after = run(&mut w);
        w.clone_from(&before);
        assert_eq!(run(&mut w), after);
    }
}
