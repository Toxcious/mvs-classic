//! Health and hurt shapes for a spawned body. Melee and spawned attacks
//! still run DamageAndLaunch, including its team check and dealer pause.
//! The body has no fighter launch component or hit pause of its own.

use super::{decisions, entities, equipment::cue_name as valid_event, hazard, strike, supply};
use crate::{
    Real, World,
    actors::{ActorId, ActorRef, actor_montage::montage_stop, scripted::LifeState, world_actor::actor_p},
    combat::{
        boxes::ExtraHurt,
        elem::actor_buff_signal,
        hits::{DamageCall, do_damage},
        spawned_hits::comp,
    },
    consts::DELTA_SECONDS,
    events::{Event, SoundKey},
    fighter::traces::{TraceBody, body_info},
    math::{max, to_int32},
    name,
    names::Name,
    registry::{entries::HurtCapsule, props::num, signals::ActorBuffSignal},
    world::spawning::k2_destroy_actor,
};
use mvs_data::{CharData, Props, Value};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Life {
    health: Real,
    radius: Real,
    half_height: Real,
    projectile: Option<ProjectileHurt>,
    pickup_box: Option<[Real; 2]>,
    #[serde(default)]
    invulnerable_frames: u16,
    reaction: Option<Reaction>,
    defeat: Option<Defeat>,
    #[serde(default)]
    pub(super) counter_on_break: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectileHurt {
    radius: Real,
    half_height: Real,
    scale: Real,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reaction {
    choices: u8,
    seconds: Real,
    flash_frames: u16,
    effect: Option<(String, Real)>,
    sound: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Defeat {
    effect: Option<(String, Real)>,
    voice: Option<String>,
    sound: Option<String>,
}

fn token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn valid_effect((name, scale): &(String, Real), owner: &str) -> bool {
    if !(0.0001..=1000.).contains(scale) || name == "None" {
        return false;
    }
    if let Some(local) = name.strip_prefix('$') {
        return local.split_once('/').is_some_and(|(key, part)| key == owner && part.len() <= 64 && token(part));
    }
    name.len() <= 256 && token(name)
}

impl Life {
    pub(super) fn validate(&self, d: &CharData) -> Result<(), String> {
        let length = |n: Real| (0.01..=65535.).contains(&n);
        let valid = |r: Real, h: Real| length(r) && (r..=65535.).contains(&h);
        if !(0.001..=65535.).contains(&self.health) || self.invulnerable_frames > 36000 {
            return Err("life needs health in 0.001..65535 and up to 36000 invulnerable_frames".into());
        }
        if !valid(self.radius, self.half_height)
            || self.pickup_box.is_some_and(|b| !b.into_iter().all(length))
            || self.projectile.is_some_and(|p| {
                !(0.01..=64.).contains(&p.scale)
                    || !valid(p.radius, p.half_height)
                    || !valid(p.radius * p.scale, p.half_height * p.scale)
            })
        {
            return Err(
                "life needs sizes in 0.01..65535, half_height >= radius and projectile.scale in 0.01..64".into()
            );
        }
        if self.reaction.as_ref().is_some_and(|r| {
            !(1..=16).contains(&r.choices) || !(0.001..=60.).contains(&r.seconds) || r.flash_frames > 3600
        }) {
            return Err("life.reaction needs 1..16 choices, 0.001..60 seconds and up to 3600 flash_frames".into());
        }
        if let Some(r) = &self.reaction
            && (r.effect.as_ref().is_some_and(|fx| !valid_effect(fx, &d.key))
                || r.sound.as_deref().is_some_and(|s| !valid_event(s)))
        {
            return Err("life.reaction needs a local effect with bounded scale and a valid sound event".into());
        }
        if let Some(r) = &self.defeat
            && ((r.effect.is_none() && r.voice.is_none() && r.sound.is_none())
                || r.effect.as_ref().is_some_and(|fx| !valid_effect(fx, &d.key))
                || r.voice.iter().chain(&r.sound).any(|s| !valid_event(s)))
        {
            return Err("life.defeat needs at least one valid effect, voice or sound".into());
        }
        Ok(())
    }

    fn initial(&self) -> LifeState {
        LifeState {
            hp: self.health,
            invulnerable: i32::from(self.invulnerable_frames),
            reaction: -1,
            elapsed: -1.,
            flash: 0,
        }
    }

    // The overlap and trace passes read the class's channel templates.
    // Authors supply dimensions only. Profiles and channels stay fixed.
    pub(super) fn bind(&self, d: &mut CharData, role: u8) -> Result<(), String> {
        let key = format!("@body:{role}");
        let Some(actor) = d.fighter.actors.as_mut().and_then(|a| a.get_mut(&key)) else {
            return Err(format!("life {key} needs a declared body"));
        };
        let cs = &mut actor.components;
        cs.insert("Capsule".into(), capsule(self.radius, self.half_height, false));
        if let Some(p) = self.projectile {
            cs.insert("ProjectileHurtBox".into(), capsule(p.radius, p.half_height, true));
        }
        if let Some([x, y]) = self.pickup_box {
            let extent = Value::Obj([("Y".into(), number(x)), ("Z".into(), number(y))].into());
            cs.insert(
                "Box".into(),
                Value::Obj([("BoxExtent".into(), extent), ("BodyInstance".into(), overlaps(false))].into()),
            );
        }
        if self.invulnerable_frames > 0 {
            cs.insert(
                "Comp_Actor_Destructible".into(),
                Value::Obj([("DamageDisabled".into(), Value::Bool(true))].into()),
            );
        }
        Ok(())
    }
}

fn number(n: Real) -> Value {
    Value::Num(f64::from(n))
}

fn overlaps(pawn: bool) -> Value {
    let mut body: Props = [("CollisionProfileName".into(), Value::Str("Custom".into()))].into();
    let mut channels = vec!["WorldDynamic", "Pawn", "PhysicsBody", "Vehicle", "HitBox"];
    if pawn {
        body.insert("ObjectType".into(), Value::Str("ECC_Pawn".into()));
    } else {
        channels.extend(["WorldStatic", "Destructible", "WorldStaticDetection", "DamageDestructible", "Platform"]);
    }
    let rows = channels
        .into_iter()
        .map(|channel| {
            Value::Obj(
                [("Channel".into(), Value::Str(channel.into())), ("Response".into(), Value::Str("ECR_Overlap".into()))]
                    .into(),
            )
        })
        .collect();
    body.insert("CollisionResponses".into(), Value::Obj([("ResponseArray".into(), Value::Arr(rows))].into()));
    Value::Obj(body)
}

fn capsule(r: Real, h: Real, projectile: bool) -> Value {
    let profile = if projectile {
        Value::Obj([("CollisionProfileName".into(), Value::Str("ProjectileDestructible".into()))].into())
    } else {
        overlaps(true)
    };
    Value::Obj(
        [
            ("CapsuleRadius".into(), number(r)),
            ("CapsuleHalfHeight".into(), number(h)),
            ("BodyInstance".into(), profile),
        ]
        .into(),
    )
}

#[cfg(feature = "package-parity")]
pub(super) fn project(d: &CharData, temporary: bool) -> Life {
    use crate::{
        fighter::common::latent_frames,
        registry::props::{flag, obj},
    };
    let name = if temporary { "Jerry_SpawnedActor_TempInvincibility_C" } else { "Jerry_SpawnedActor_C" };
    let def = &d.fighter.actors.as_ref().unwrap()[name];
    let root = obj(&def.components, "Capsule").unwrap();
    let hurt = obj(&def.components, "ProjectileHurtBox").unwrap();
    let ext = obj(obj(&def.components, "Box").unwrap(), "BoxExtent").unwrap();
    let frames = |sec| u16::try_from(to_int32(latent_frames(sec))).unwrap();
    let proof = obj(&def.components, "Comp_Actor_Destructible").is_some_and(|c| flag(c, "DamageDisabled"));
    Life {
        health: num(&def.p, "JerryHealthHP").unwrap(),
        radius: num(root, "CapsuleRadius").unwrap(),
        half_height: num(root, "CapsuleHalfHeight").unwrap(),
        projectile: Some(ProjectileHurt {
            radius: num(hurt, "CapsuleRadius").unwrap(),
            half_height: num(hurt, "CapsuleHalfHeight").unwrap(),
            scale: obj(hurt, "RelativeScale3D").and_then(|v| num(v, "X")).unwrap_or(1.),
        }),
        pickup_box: Some([num(ext, "Y").unwrap(), num(ext, "Z").unwrap()]),
        invulnerable_frames: if proof { frames(0.2) } else { 0 },
        reaction: Some(Reaction {
            choices: 4,
            seconds: 0.4,
            flash_frames: frames(0.15),
            effect: Some(("PS_HitImpact01".into(), 0.5)),
            sound: Some("vo_tomandjerry_eff_pain_jerry".into()),
        }),
        defeat: Some(Defeat {
            effect: Some(("PS_TomJerryPoof_Ghost".into(), 1.)),
            voice: Some("vo_tomandjerry_eff_pain_jerry_death".into()),
            sound: Some("sfx_cha_tomandjerry_ghost".into()),
        }),
        counter_on_break: true,
    }
}

pub(super) fn begin(w: &mut World, id: ActorId) {
    let Some(rule) = decisions::life(w, ActorRef::Actor(id)) else { return };
    let state = rule.initial();
    if let Some(b) = entities::body_mut(w, id) {
        b.life = Some(Box::new(state));
    }
}

pub(super) fn destructible(w: &World, id: ActorId) -> Option<&Props> {
    static ENABLED: LazyLock<Props> = LazyLock::new(|| [("DamageDisabled".into(), Value::Bool(false))].into());
    let template = hazard::destructible(w, id)?;
    if entities::body(w, id)?.life.as_ref().is_some_and(|life| life.invulnerable == 0) {
        return Some(&ENABLED);
    }
    Some(template)
}

fn signal(w: &mut World, a: ActorRef, signal: ActorBuffSignal) {
    // Only roles with a follower component broadcast to attached buffs.
    if decisions::follow(w, a).is_some() {
        actor_buff_signal(w, a, signal, None);
    }
}

fn start(life: &mut LifeState, flash_frames: u16, roll: i32) {
    life.reaction = roll;
    life.elapsed = 0.;
    // The shake restarts on every hit. A running flash delay does not.
    if life.flash == 0 {
        life.flash = i32::from(flash_frames);
    }
}

fn advance(life: &mut LifeState, seconds: Option<Real>) -> bool {
    if life.invulnerable > 0 {
        life.invulnerable -= 1;
    }
    if life.flash > 0 {
        life.flash -= 1;
    }
    let Some(duration) = seconds.filter(|_| life.elapsed >= 0.) else { return false };
    life.elapsed += DELTA_SECONDS;
    if life.elapsed < duration {
        return false;
    }
    life.elapsed = -1.;
    life.reaction = -1;
    true
}

pub(super) fn tick(w: &mut World, id: ActorId) {
    let a = ActorRef::Actor(id);
    let Some(rule) = decisions::life(w, a) else { return };
    let reaction = rule.reaction.as_ref().map(|r| r.seconds);
    let Some(life) = entities::body_mut(w, id).and_then(|s| s.life.as_deref_mut()) else { return };
    if advance(life, reaction) {
        signal(w, a, ActorBuffSignal::FollowerHitReactEnd);
    }
}

// Capture the root transform before the actor is removed. Hurt sounds
// share the actor's emitter. Defeat sounds are independent one-shots.
struct Root {
    cls: Name,
    fighter: i32,
    seq: i32,
    x: Real,
    y: Real,
}

impl Root {
    fn of(w: &World, id: ActorId, event: Name) -> Option<Self> {
        let a = w.actors.actors.get(id)?;
        let body = entities::body(w, id)?;
        let fighter = entities::body_event_fighter(w, a, w.names.str(event))?;
        Some(Self { cls: a.cls, fighter, seq: a.seq, x: body.x, y: body.y })
    }

    fn effect(&self, vfx: Name, scale: Real) -> Event {
        Event::ProjectileDeath {
            cls: self.cls,
            fighter: self.fighter,
            vfx: Some(vfx),
            x: self.x,
            y: self.y,
            ox: 0.,
            rot: [0.; 3],
            scale,
            tint: None,
            to: None,
        }
    }

    fn sound(&self, ev: Name, attached: bool) -> Event {
        Event::Sound {
            fighter: self.fighter,
            ev,
            x: Some(self.x),
            y: Some(self.y),
            hit: None,
            pooled: false,
            key: attached.then_some(SoundKey { tag: name!("ak"), n: self.seq }),
        }
    }
}

fn defeat(w: &mut World, id: ActorId) {
    let Some(cues) = decisions::life(w, ActorRef::Actor(id)).and_then(|r| r.defeat.as_ref()) else { return };
    let effect = cues.effect.as_ref().and_then(|(name, scale)| {
        let vfx = w.names.get(name)?;
        Some(Root::of(w, id, vfx)?.effect(vfx, *scale))
    });
    let sounds = [&cues.voice, &cues.sound].map(|s| {
        let ev = w.names.get(s.as_deref()?)?;
        Some(Root::of(w, id, ev)?.sound(ev, false))
    });
    w.events.extend(effect);
    w.events.extend(sounds.into_iter().flatten());
}

fn hurt(w: &mut World, id: ActorId) {
    let a = ActorRef::Actor(id);
    montage_stop(w, a, None);
    if !entities::live(w, a) {
        return;
    }
    signal(w, a, ActorBuffSignal::FollowerHitReactStart);
    let Some(reaction) = decisions::life(w, a).and_then(|r| r.reaction.as_ref()) else { return };
    let (choices, flash) = (reaction.choices, reaction.flash_frames);
    let effect = reaction.effect.as_ref().and_then(|(name, scale)| Some((w.names.get(name)?, *scale)));
    let sound = reaction.sound.as_ref().and_then(|name| w.names.get(name));
    let roll = to_int32(w.random_int(Real::from(choices)));
    if let Some(life) = entities::body_mut(w, id).and_then(|s| s.life.as_deref_mut()) {
        start(life, flash, roll);
    }
    if let Some((vfx, scale)) = effect
        && let Some(at) = Root::of(w, id, vfx)
    {
        w.events.push(at.effect(vfx, scale));
    }
    supply::interrupt(w, a);
    if let Some(ev) = sound
        && let Some(at) = Root::of(w, id, ev)
    {
        w.events.push(at.sound(ev, true));
    }
}

#[derive(PartialEq, Debug)]
enum Impact {
    Ignore,
    Hurt,
    Break,
}

fn take(life: &mut LifeState, amount: Real, carried: bool, forwarded: bool) -> Impact {
    // A fatal hit can deal a counter before destruction. A reciprocal
    // counter on that stack must see the spent health immediately.
    if life.hp <= 0. || carried != forwarded || (!forwarded && life.invulnerable > 0) {
        return Impact::Ignore;
    }
    life.hp -= amount;
    if life.hp > 0. { Impact::Hurt } else { Impact::Break }
}

/// True when the component owns this damage call. A carrier forwards
/// TakeAnyDamage directly, outside the body's ordinary damage gate.
pub(super) fn damage(w: &mut World, id: ActorId, amount: Real, by: ActorRef, forwarded: bool) -> bool {
    let a = ActorRef::Actor(id);
    let Some(rule) = decisions::life(w, a) else { return false };
    let (reacts, counter) = (rule.reaction.is_some(), rule.counter_on_break);
    if !entities::live(w, a) {
        return true;
    }
    let Some(body) = entities::body_mut(w, id) else { return true };
    let Some(life) = body.life.as_deref_mut() else { return true };
    match take(life, amount, body.carrier.is_some(), forwarded) {
        Impact::Ignore => return true,
        Impact::Hurt => {
            if reacts {
                hurt(w, id);
            }
            entities::damaged(w, a, amount, by);
        }
        Impact::Break => {
            if counter
                && !forwarded
                && strike::active(w, id)
                && num(actor_p(w, by), "ProjectileAttackType") == Some(1.)
                && let Some(hit) = entities::body(w, id).map(|s| s.hit.clone())
            {
                let context =
                    DamageCall { hit_box: true, comp: Some(name!("ReflectDamageArea")), clank: false, rows: Some(&[]) };
                do_damage(w, a, by, &hit, &context);
            }
            if !forwarded {
                defeat(w, id);
            }
            entities::damaged(w, a, amount, by);
            // EndPlay in the list pass owns the return/cooldown decision.
            k2_destroy_actor(w, a);
        }
    }
    true
}

pub(super) const HURT_CAPSULES: &[HurtCapsule] = &[HurtCapsule { comp: "ProjectileHurtBox", at: projectile_body }];

fn shape(x: Real, y: Real, r: Real, half: Real, scale: Real) -> ExtraHurt {
    let r = r * scale;
    let line = max(half * scale - r, 0.);
    ExtraHurt { x, y0: y - line, y1: y + line, r }
}

fn hurt_box(w: &World, id: ActorId, projectile: bool) -> Option<ExtraHurt> {
    let role = decisions::life(w, ActorRef::Actor(id))?;
    let scale = w.actors.actors.get(id).filter(|a| !a.dead)?.size_scale.unwrap_or(1.);
    let body = entities::body(w, id)?;
    let (r, h, k) = if projectile {
        let p = role.projectile?;
        (p.radius, p.half_height, p.scale * scale)
    } else {
        (role.radius, role.half_height, scale)
    };
    Some(shape(body.x, body.y, r, h, k))
}

pub(super) fn pawn_body(w: &World, id: ActorId) -> Option<ExtraHurt> {
    hurt_box(w, id, false)
}

fn projectile_body(w: &World, id: ActorId) -> Option<ExtraHurt> {
    hurt_box(w, id, true)
}

pub(super) fn bodies(w: &World, id: ActorId, out: &mut Vec<TraceBody>) {
    let a = ActorRef::Actor(id);
    let Some(rule) = decisions::life(w, a) else { return hazard::bodies(w, id, out) };
    let Some(root) = pawn_body(w, id) else { return };
    let mut add = |key: &str, component, shape: ExtraHurt, [hx, hy]: [Real; 2]| {
        let Some(info) = body_info(comp(w, a, key), None).filter(|info| info.on) else { return };
        out.push(TraceBody {
            ax: shape.x,
            ay: shape.y0,
            bx: shape.x,
            by: shape.y1,
            hx,
            hy,
            r: shape.r,
            z: Real::NAN,
            object_type: info.kind,
            profile: info.profile,
            component,
            actor: Some(a),
            platform: -1,
            blocks: info.blocks,
            poly: None,
            floor: None,
        });
    };
    add("Capsule", name!("Capsule"), root, [0.; 2]);
    if let Some(p) = projectile_body(w, id) {
        add("ProjectileHurtBox", name!("ProjectileHurtBox"), p, [0.; 2]);
    }
    if let Some(extent) = rule.pickup_box
        && let Some(b) = entities::body(w, id)
    {
        let scale = w.actors.actors.get(id).and_then(|a| a.size_scale).unwrap_or(1.);
        add("Box", name!("Box"), shape(b.x, b.y, 0., 0., 1.), extent.map(|e| e * scale));
    }
}
