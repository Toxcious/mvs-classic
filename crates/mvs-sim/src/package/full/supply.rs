//! A follower stores ammunition and a queued direction through its attack montage.
//! The guest chooses the attack, release section and launch marker separately.
use super::{actions, decisions, entities, pilot, strike};
use crate::{
    Real, World,
    actors::{ActorRef, ProjectileExt, ProjectileId, actor_montage, classes::scripted_role, projectile},
    combat::packet::{DataEnum, DataVec},
    fighter::{FighterId, common::timer_frames, facing},
    math::{max, min, to_int32},
    world::spawning::comp_spawn_projectile_with,
};
use mvs_data::{CharData, Value};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Supply {
    shot: String,
    initial: u16,
    reload: u16,
    open: bool,
    delay: Real,
    forward: String,
    toward: String,
    release: String,
    charge_seconds: [Real; 2],
    launch_speed: [Real; 2],
    carrier_limit: Real,
    speed_range: [Real; 2],
    slope: [Real; 2],
    height: Real,
    #[serde(default)]
    sounds: Sounds,
}

#[derive(Default, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Sounds {
    hit: Option<String>,
    impact: Option<String>,
    returned: Option<String>,
    reflected: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Action {
    Forward,
    Toward,
    Release,
    Charge,
    Fire,
}

// Body words 9..11 are exposed for this component. -1 is an initially
// closed gate that only an interruption can open. START stores f32 seconds.
const AMMO: usize = 9;
const LEFT: usize = 10;
const SIDE: usize = 11;
const START: usize = 12;

const HIT: &str = "@supply_hit";
const IMPACT: &str = "@supply_impact";
const RETURN: &str = "@supply_return";
const REFLECTED: &str = "@supply_reflected";

impl Sounds {
    fn validate(&self) -> Result<(), String> {
        for (one, two) in [(&self.hit, &self.impact), (&self.returned, &self.reflected)] {
            pilot::Feedback { launch: one.clone(), impact: two.clone(), ..Default::default() }.validate()?;
        }
        Ok(())
    }

    fn bind(&self, p: &mut mvs_data::Props) -> Result<(), String> {
        // Several follower roles can launch the same shot. The class carries
        // one event per hook, independent of which actor fired or reflected it.
        for (key, event) in
            [(HIT, &self.hit), (IMPACT, &self.impact), (RETURN, &self.returned), (REFLECTED, &self.reflected)]
        {
            let Some(name) = event else { continue };
            if p.get(key).is_some_and(|old| old.as_str() != Some(name.as_str())) {
                return Err(format!("supply.sounds: conflicting shot event {key}"));
            }
            p.insert(key.into(), Value::Str(name.clone()));
        }
        Ok(())
    }
}

impl Supply {
    pub(crate) fn bind(&self, d: &mut CharData) -> Result<(), String> {
        let actor = d
            .fighter
            .actors
            .as_mut()
            .and_then(|actors| actors.get_mut(&self.shot))
            .ok_or("supply.shot: missing class")?;
        self.sounds.bind(&mut actor.p)
    }

    pub(crate) fn validate(&self, d: &CharData) -> Result<(), String> {
        if !matches!(scripted_role(&self.shot), Some(("@shot", _)))
            || !d.fighter.actors.as_ref().is_some_and(|table| table.contains_key(&self.shot))
        {
            return Err(format!("supply.shot: undeclared shot {}", self.shot));
        }
        self.sounds.validate()?;
        let montage = |key: &str| d.fighter.actor_montages.as_ref()?.get(key);
        for key in [&self.forward, &self.toward] {
            if self.release.is_empty()
                || !montage(key).is_some_and(|m| m.sections.iter().any(|s| s.name == self.release))
            {
                return Err(format!("supply: unknown actor montage or release section {key}.{}", self.release));
            }
        }
        let [lo, hi] = self.speed_range;
        let [start, end] = self.charge_seconds;
        if self.initial > 1024
            || self.reload > 1024
            || !(0.001..=60.).contains(&self.delay)
            || !(0. ..=60.).contains(&start)
            || !(0.001..=60.).contains(&end)
            || end - start < 0.001
            || !(0.001..=65535.).contains(&lo)
            || !(lo..=65535.).contains(&hi)
            || hi - lo < 0.001
            || !self.launch_speed.iter().all(|n| (lo..=hi).contains(n))
            || !(0. ..=65535.).contains(&self.carrier_limit)
            || !self.slope.iter().all(|n| (-1. ..=1.).contains(n))
            || !(-65535. ..=65535.).contains(&self.height)
        {
            return Err("supply: invalid ammo, timer, launch speed or direction".into());
        }
        Ok(())
    }

    fn launch(&self, elapsed: Real, carrier_vx: Option<Real>, side: Real) -> (Real, Real) {
        let lerp = |[a, b]: [Real; 2], t: Real| a + t * (b - a);
        let [t0, t1] = self.charge_seconds;
        let base = lerp(self.launch_speed, min(1., max(0., (elapsed - t0) / (t1 - t0))));
        let [lo, hi] = self.speed_range;
        let speed = carrier_vx.map_or(base, |v| {
            let momentum = min(self.carrier_limit, max(-self.carrier_limit, side * v));
            min(hi, max(lo, momentum + base))
        });
        (speed, lerp(self.slope, (speed - lo) / (hi - lo)))
    }

    #[cfg(feature = "package-parity")]
    pub(crate) fn project(d: &CharData) -> Self {
        let p = &d.fighter.actors.as_ref().unwrap()["Jerry_SpawnedActor_C"].p;
        let count = |k: &str| {
            let n = crate::registry::props::num(p, k).unwrap_or(0.);
            u16::try_from(to_int32(n)).expect("local ammunition")
        };
        Self {
            shot: "@shot:0".into(),
            initial: count("CorkStartingAmmo"),
            // The lead-in and launch sounds already come from the montage.
            sounds: Sounds {
                hit: Some("sfx_cha_tomandjerry_cork_hit".into()),
                impact: Some("sfx_cha_tomandjerry_cork_impact".into()),
                returned: Some("sfx_cha_tomandjerry_tennis_return".into()),
                reflected: Some("sfx_cha_tomandjerry_tennis_ball_reflected".into()),
            },
            reload: count("CorkAllyReloadAmmo"),
            open: p.get("ChampagneGate").and_then(Value::as_bool) != Some(false),
            delay: 0.5,
            forward: "Tom_and_Jerry_Champagne_F_Montage".into(),
            toward: "Tom_and_Jerry_Champagne_B_Montage".into(),
            release: "Shoot".into(),
            charge_seconds: [0.2, 1.],
            launch_speed: [1500., 3000.],
            carrier_limit: 1800.,
            speed_range: [1200., 5000.],
            slope: [0.5, 0.1],
            height: 80.,
        }
    }
}

pub(crate) fn begin(w: &mut World, a: ActorRef) {
    let Some(c) = decisions::supply(w, a) else { return };
    let (n, open) = (c.initial, c.open);
    if let Some(s) = entities::state_mut(w, a) {
        s.words[AMMO] = i32::from(n);
        s.words[LEFT] = if open { 0 } else { -1 };
    }
}

pub(crate) fn reload(w: &mut World, a: ActorRef) {
    if let Some(n) = decisions::supply(w, a).map(|c| c.reload)
        && let Some(s) = entities::state_mut(w, a)
    {
        s.words[AMMO] = i32::from(n);
    }
}

pub(crate) fn interrupt(w: &mut World, a: ActorRef) {
    if decisions::supply(w, a).is_some()
        && let Some(s) = entities::state_mut(w, a)
    {
        s.words[LEFT] = 0;
    }
}

// A reflected projectile can give its child to a different fighter's spawn
// list. The launcher still uses its creator's program, aim and pawn clock.
pub(crate) fn tick(w: &mut World, f: FighterId) {
    for index in 0..w.actors.actors.len() {
        let id = w.actors.actors.nth(index).expect("live actor slot");
        let a = ActorRef::Actor(id);
        if entities::state(w, a).is_some_and(|s| s.creator == f && !s.ended && s.words[LEFT] > 0)
            && entities::live(w, a)
            && decisions::supply(w, a).is_some()
            && let Some(s) = entities::body_mut(w, id)
        {
            s.entity.words[LEFT] -= 1;
        }
    }
}

pub(crate) fn playing(w: &World, a: ActorRef) -> bool {
    let Some(c) = decisions::supply(w, a) else { return false };
    actor_montage::montage_active(w, a).is_some_and(|m| {
        let name = w.names.str(m);
        name == c.forward || name == c.toward
    })
}

impl Action {
    pub(crate) fn accepts(self, kind: u8) -> bool {
        match self {
            Self::Forward | Self::Toward | Self::Release => kind == 3,
            Self::Charge | Self::Fire => kind == 10,
        }
    }

    pub(crate) fn apply(self, w: &mut World, a: ActorRef) {
        let ActorRef::Actor(id) = a else { return };
        let Some(c) = decisions::supply(w, a) else { return };
        let Some(b) = entities::body(w, id) else { return };
        let words = &b.entity.words;
        if words[AMMO] <= 0 || words[LEFT] != 0 {
            return;
        }
        let f = b.entity.creator;
        let Some(owner) = w.fighters.get(f) else { return };
        let toward = if owner.body.x <= b.x { -1. } else { 1. };
        let now = owner.clock.time;
        match self {
            Self::Forward | Self::Toward => {
                let (side, key) =
                    if matches!(self, Self::Forward) { (facing(w, f), &c.forward) } else { (toward, &c.toward) };
                let Some(m) = w.names.get(key) else { return };
                if let Some(b) = entities::body_mut(w, id) {
                    if let Some(h) = b.strike.as_deref_mut() {
                        strike::clear(h);
                        h.aiming = false;
                    }
                    b.facing = side;
                    b.entity.words[SIDE] = if side < 0. { -1 } else { 1 };
                }
                actor_montage::montage_play(w, a, m, 1., 0., true);
            }
            Self::Release => {
                if playing(w, a)
                    && let Some(section) = w.names.get(&c.release)
                {
                    actor_montage::montage_jump_to_section(w, a, section);
                }
            }
            Self::Charge => {
                if playing(w, a)
                    && let Some(s) = entities::state_mut(w, a)
                {
                    s.words[START] = now.to_bits().cast_signed();
                }
            }
            Self::Fire => {
                let Some(m) = actor_montage::montage_active(w, a) else { return };
                let side = if w.names.str(m) == c.toward {
                    toward
                } else if w.names.str(m) == c.forward {
                    if words[SIDE] < 0 { -1. } else { 1. }
                } else {
                    return;
                };
                let Some(cls) = w.names.get(&format!("{}#{}", c.shot, w.char_data(f).key)) else { return };
                if actions::at_limit_for(w, f, f, cls) {
                    return;
                }
                let elapsed = now - Real::from_bits(words[START].cast_unsigned());
                let carrier = b.carrier.and_then(|id| w.fighters.get(id)).map(|ally| ally.body.vx);
                let (speed, z) = c.launch(elapsed, carrier, side);
                let (x, y) = (b.x, b.y + c.height);
                let delay = to_int32(timer_frames(Some(c.delay)));
                let dir = [Some(0.), Some(side * facing(w, f)), Some(z)];
                // Reserve before BeginPlay, since contact may immediately re-enter the owner.
                let Some(s) = entities::state_mut(w, a) else { return };
                s.words[LEFT] = delay;
                s.words[AMMO] -= 1;
                if comp_spawn_projectile_with(w, f, cls, x, y, dir, speed, speed, None, |_| {}).is_none()
                    && let Some(s) = entities::state_mut(w, a)
                {
                    s.words[LEFT] = 0;
                    s.words[AMMO] += 1;
                }
            }
        }
    }
}

// A projectile can change its packet on return and become a single inert
// bounce on contact. Its private words are separate from the body's bank.
const ARMED: usize = 9;
const POPPED: usize = 10;
const RETURN_LIFE: usize = 11;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "snake_case")]
pub(crate) enum Spent {
    Arm { slope: Real },
    Pop { gravity: Real, velocity: [Real; 2], seconds: Real },
    Return { scale: Real, seconds: Real, damage: Real, base: Real, scaling: Real, slope: Real },
}

impl Spent {
    pub(crate) fn accepts(self, kind: u8) -> bool {
        match self {
            Self::Arm { .. } => kind == 1,
            Self::Pop { .. } => matches!(kind, 6 | 8),
            Self::Return { .. } => kind == 4,
        }
    }

    pub(crate) fn validate(self) -> Result<(), String> {
        let valid = match self {
            Self::Arm { slope } => (-1. ..=1.).contains(&slope),
            Self::Pop { gravity, velocity, seconds } => {
                (0. ..=100.).contains(&gravity)
                    && (0.001..=60.).contains(&seconds)
                    && velocity.iter().all(|v| (-65535. ..=65535.).contains(v))
            }
            Self::Return { scale, seconds, damage, base, scaling, slope } => {
                (0.01..=10.).contains(&scale)
                    && (0.001..=60.).contains(&seconds)
                    && (-1. ..=1.).contains(&slope)
                    && [damage, base, scaling].iter().all(|v| (0. ..=65535.).contains(v))
            }
        };
        valid.then_some(()).ok_or_else(|| "spent: invalid flight or return hit".into())
    }

    pub(crate) fn apply(self, w: &mut World, a: ActorRef) {
        let ActorRef::Projectile(id) = a else { return };
        let Some(p) = w.actors.projectiles.get_mut(id) else { return };
        let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
        let words = &mut s.entity.words;
        let aim = match self {
            Self::Arm { slope } => {
                let Some(owner) = p.owner.and_then(|id| w.fighters.get(id)) else { return };
                words[ARMED] = 1;
                p.hit.knock_back_direction_vector = Some(DataVec {
                    x: Some(if owner.body.facing_dir < 0. { 1. } else { -1. }),
                    y: Some(slope),
                    z: None,
                });
                return;
            }
            Self::Pop { gravity, velocity: [x, y], seconds } => {
                if words[ARMED] == 0 || words[POPPED] != 0 {
                    return;
                }
                words[POPPED] = 1;
                projectile::set_gravity_scale(p, gravity);
                projectile::set_hitbox(p, false);
                p.vx = if p.vx < 0. { x } else { -x };
                p.vy = y;
                let ahead = i32::from(w.overlap_mid_frame || p.age == 0);
                projectile::update_max_lifetime(p, seconds, ahead);
                false
            }
            Self::Return { scale, seconds, damage, base, scaling, slope } => {
                let Some(owner) = p.owner.and_then(|id| w.fighters.get(id)) else { return };
                let Some(creator) = w.fighters.get(s.entity.creator) else { return };
                if words[ARMED] == 0 || owner.ch != creator.ch {
                    return;
                }
                words[RETURN_LIFE] = seconds.to_bits().cast_signed();
                projectile::set_actor_scale(p, scale);
                projectile::set_gravity_scale(p, 0.);
                projectile::write_homing(p, false);
                let h = &mut p.hit;
                h.damage = Some(damage);
                h.base_knock_back = Some(base);
                h.knock_back_scaling = Some(scaling);
                h.knock_back_direction_vector = Some(DataVec { x: Some(1.), y: Some(slope), z: None });
                h.velocity_instead_of_facing = Some(false);
                h.ignore_facing = Some(true);
                h.additive_kb_mode = Some(DataEnum::Value(0));
                projectile::reflect_boxes_on(p);
                true
            }
        };
        projectile::set_instance_vars(w, id, vec![("AimDownProjectileMovement".into(), Value::Bool(aim))]);
    }
}

fn sound(w: &mut World, id: ProjectileId, key: &str) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &p.ext else { return };
    if s.entity.words[ARMED] == 0 {
        return;
    }
    let Some(ev) = projectile::class_p(w, p).get(key).and_then(Value::as_str).map(str::to_owned) else { return };
    pilot::sound(w, id, &ev);
}

pub(crate) fn enemy(w: &mut World, id: ProjectileId) {
    sound(w, id, HIT);
}

pub(crate) fn anything(w: &mut World, id: ProjectileId) {
    sound(w, id, IMPACT);
}

// Non-player impact and HitAnything are two separate broadcasts. The
// ordinary projectile handler still decides destruction for this class.
pub(crate) fn non_player(w: &mut World, id: ProjectileId) {
    sound(w, id, IMPACT);
}

pub(crate) fn pause(w: &World, a: ActorRef, by: FighterId, default: bool) -> bool {
    if let Some(s) = entities::state(w, a)
        && s.words[ARMED] != 0
    {
        return s.creator != by;
    }
    default
}

// The common reflection pass can clear lifetime while applying pause.
pub(crate) fn reflected(w: &mut World, a: ActorRef, by: FighterId, _pause: bool) {
    let ActorRef::Projectile(id) = a else { return };
    let Some(p) = w.actors.projectiles.get_mut(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
    if s.entity.words[ARMED] == 0 {
        return;
    }
    let bits = std::mem::take(&mut s.entity.words[RETURN_LIFE]);
    if bits != 0 && p.owner == Some(by) {
        projectile::update_max_lifetime(p, Real::from_bits(bits.cast_unsigned()), 1);
        sound(w, id, RETURN);
        sound(w, id, REFLECTED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn launcher_sounds_share_a_class_but_cannot_replace_each_other() {
        let mut p = mvs_data::Props::new();
        let mut sounds =
            Sounds { impact: Some("pkg_bounce".into()), hit: Some("pkg_hit".into()), ..Default::default() };
        sounds.validate().unwrap();
        sounds.bind(&mut p).unwrap();
        sounds.bind(&mut p).unwrap();
        sounds.hit = Some("pkg_other".into());
        assert!(sounds.bind(&mut p).is_err());
        assert_eq!(p[HIT].as_str(), Some("pkg_hit"));
        assert_eq!(p[IMPACT].as_str(), Some("pkg_bounce"));
        for bad in ["", "pkg_", "pkg_../event", "invalid#other", "a\nb"] {
            sounds.reflected = Some(bad.into());
            assert!(sounds.validate().is_err(), "{bad}");
        }
    }

    fn launcher() -> Supply {
        Supply {
            shot: "@shot:0".into(),
            initial: 3,
            sounds: Default::default(),
            reload: 4,
            open: true,
            delay: 0.5,
            forward: "forward".into(),
            toward: "toward".into(),
            release: "release".into(),
            charge_seconds: [0.2, 1.],
            launch_speed: [1500., 3000.],
            carrier_limit: 1800.,
            speed_range: [1200., 5000.],
            slope: [0.5, 0.1],
            height: 80.,
        }
    }

    #[test]
    fn charge_and_carrier_momentum_are_clamped_before_computing_slope() {
        let c = launcher();
        assert_eq!(c.launch(0., None, -1.).0, 1500.);
        assert_eq!(c.launch(2., None, 1.).0, 3000.);
        assert_eq!(c.launch(0., Some(2000.), -1.), (1200., 0.5));
        assert_eq!(c.launch(1., Some(-2500.), -1.).0, 4800.);
        assert_eq!(c.launch(1., Some(2500.), 1.), c.launch(1., Some(-2500.), -1.));
        assert!(c.launch(0.6, None, 1.).1 < c.launch(0., None, 1.).1);
    }

    #[test]
    fn shot_commands_have_bounded_inputs_and_specific_event_types() {
        let valid = Spent::Pop { gravity: 8., velocity: [400., 1500.], seconds: 0.35 };
        valid.validate().unwrap();
        assert!(valid.accepts(6) && valid.accepts(8) && !valid.accepts(2));
        assert!(Action::Fire.accepts(10) && !Action::Fire.accepts(3));
        assert!(Spent::Pop { gravity: 8., velocity: [400., Real::INFINITY], seconds: 0.35 }.validate().is_err());
        assert!(Spent::Arm { slope: Real::NAN }.validate().is_err());
        assert!(serde_json::from_value::<Spent>(json!({"kind":"arm","slope":1,"alias":"unbound"})).is_err());
        let d = crate::package::body("mod.test.supply", Default::default());
        let mut c = launcher();
        c.shot = "@shot:0#mod.test.supply".into();
        assert!(c.validate(&d).unwrap_err().contains("undeclared"));
    }
    #[cfg(feature = "package-parity")]
    fn launcher_world() -> World {
        use crate::{
            MatchSetup,
            input::NO_INPUT,
            package::{Definition, companion_guest, companion_source, lab_world},
            setup::MatchPlayer,
        };
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let mut data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
        if store.kind(mvs_data::KIND).unwrap().has(mvs_data::path::BUFF_DEFAULTS) {
            data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
        }
        let (json, samples) = companion_source(&data.chars["tomandjerry"]).unwrap();
        let cfg = serde_json::from_value(json!({"abi":1,"words":2,"reset":"stock"})).unwrap();
        let key = "mod.test.companion";
        let def = Definition::new(key, Default::default())
            .unwrap()
            .with_simulation(&json, &samples)
            .unwrap()
            .with_script(cfg, &companion_guest())
            .unwrap();
        let players = [0, 1]
            .map(|team| MatchPlayer { character: Some(key.into()), team: Some(team), ..Default::default() })
            .into();
        let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
        for _ in 0..120 {
            w.step(&[NO_INPUT; 2]);
            w.events.clear();
        }
        w
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn montage_launch_gate_and_projectile_sounds_survive_rewind() {
        use crate::{Event, package::full::child::Child, state::hash_of};
        let mut w = launcher_world();
        let f = w.players[0];
        Child::project("@body:10", 3500.).spawn(&mut w, f, ActorRef::Fighter(f), None);
        let a = *w.fighter(f).items.spawned_actors.last().unwrap();
        assert_eq!(entities::state(&w, a).unwrap().words[AMMO], 3);
        entities::set_condition(&mut w, a, 1, true);
        decisions::emit(&mut w, a, entities::ACTIVATE, None);
        assert!(playing(&w, a));
        let before = w.clone();
        let run = |w: &mut World| {
            for _ in 0..30 {
                actor_montage::mesh_tick(w, a);
            }
            entities::set_condition(w, a, 1, false);
            entities::set_condition(w, a, 3, true);
            decisions::emit(w, a, entities::ACTIVATE, None);
            for _ in 0..30 {
                actor_montage::mesh_tick(w, a);
            }
            let words = &entities::state(w, a).unwrap().words;
            assert_eq!(words[AMMO], 2);
            let delay = words[LEFT];
            assert_eq!(delay, to_int32(timer_frames(Some(0.5))));
            tick(w, f);
            assert_eq!(entities::state(w, a).unwrap().words[LEFT], delay - 1);
            let (id, _) =
                w.actors.projectiles.iter().find(|(_, p)| w.names.str(p.cls) == "@shot:0#mod.test.companion").unwrap();
            let sounds = |w: &World| {
                w.events
                    .iter()
                    .filter_map(
                        |e| if let Event::Sound { ev, .. } = e { Some(w.names.str(*ev).to_owned()) } else { None },
                    )
                    .collect::<Vec<_>>()
            };
            let cues = sounds(w);
            for cue in ["sfx_cha_tomandjerry_cork_leadin", "sfx_cha_tomandjerry_cork_pop"] {
                assert_eq!(cues.iter().filter(|s| s.as_str() == cue).count(), 1, "{cues:?}");
            }
            w.events.clear();
            anything(w, id);
            enemy(w, id);
            non_player(w, id);
            let shot = ActorRef::Projectile(id);
            decisions::emit(w, shot, entities::REFLECT, Some(ActorRef::Fighter(f)));
            reflected(w, shot, f, false);
            assert_eq!(
                sounds(w),
                [
                    "sfx_cha_tomandjerry_cork_impact",
                    "sfx_cha_tomandjerry_cork_hit",
                    "sfx_cha_tomandjerry_cork_impact",
                    "sfx_cha_tomandjerry_tennis_return",
                    "sfx_cha_tomandjerry_tennis_ball_reflected"
                ]
            );
            hash_of(w)
        };
        let after = run(&mut w);
        w.clone_from(&before);
        assert_eq!(run(&mut w), after);
    }
    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn reflected_child_uses_parent_activation_and_only_the_creators_clock() {
        use crate::{
            combat::reflect::reflect_projectile,
            fighter::{
                match_side::{ActivateMode, ActivateRequest},
                moves::V2,
            },
            package::full::child::Child,
            world::spawning::serve_requests,
        };
        let mut w = launcher_world();
        let [creator, receiver] = [w.players[0], w.players[1]];
        // An ordinary shot with a real ownership transfer, followed by a
        // user-defined drop that inherits ownership rather than reclaiming it.
        Child::project("@shot:0", 1200.).spawn(&mut w, creator, ActorRef::Fighter(creator), None);
        let source = *w.fighter(creator).items.spawned_actors.last().unwrap();
        assert!(reflect_projectile(&mut w, receiver, source, V2 { x: -1., y: 0. }, None));
        Child::project("@body:11", 0.).spawn(&mut w, creator, source, None);
        let a = *w.fighter(receiver).items.spawned_actors.last().unwrap();
        let s = entities::state(&w, a).unwrap();
        assert_eq!((s.creator, s.role, s.words[AMMO]), (creator, 11, 3));
        assert!(!w.fighter(creator).items.spawned_actors.contains(&a));
        let cls = w.lit("@body:10#mod.test.companion");
        let activate = |w: &mut World, forward| {
            w.fighter_mut(receiver).requests.activate_requests.push(ActivateRequest {
                cls,
                mode: ActivateMode::Last,
                conds: vec![(1, forward), (3, !forward)],
                charge: None,
                only: None,
            });
            serve_requests(w, receiver);
        };
        w.fighter_mut(creator).body.facing_dir = -1.;
        for remaining in [2, 1] {
            activate(&mut w, true);
            assert!(playing(&w, a));
            assert_eq!(entities::state(&w, a).unwrap().words[SIDE], -1);
            for _ in 0..30 {
                actor_montage::mesh_tick(&mut w, a);
            }
            activate(&mut w, false);
            for _ in 0..90 {
                actor_montage::mesh_tick(&mut w, a);
            }
            let s = entities::state(&w, a).unwrap();
            assert_eq!(s.words[AMMO], remaining);
            let delay = s.words[LEFT];
            assert!(delay > 1);
            tick(&mut w, receiver);
            assert_eq!(entities::state(&w, a).unwrap().words[LEFT], delay);
            for _ in 0..delay {
                tick(&mut w, creator);
            }
            assert_eq!(entities::state(&w, a).unwrap().words[LEFT], 0);
        }
    }
}
