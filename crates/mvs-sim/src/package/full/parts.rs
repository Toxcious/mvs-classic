//! Compile the settings read from a fighter's components. The caller supplies
//! values and links, never a component class, property bag or roster identity.
use mvs_data::{CharData, Props, Value, fighter::Component};
use serde::{Deserialize, Serialize};

const DAMAGE: &str = "Comp_Actor_Damage_GEN_VARIABLE";
const HIT: &str = "Comp_Pawn_HitBoxManager_GEN_VARIABLE";
const ITEM: &str = "Comp_ItemManager_GEN_VARIABLE";
const FLOOR: &str = "HurtBoxFloorBounce_GEN_VARIABLE";
const REFLECT: &str = "Comp_ReflectProjectile_GEN_VARIABLE";
const PASSIVE: &str = "Comp_Pawn_PassiveBuffManager_GEN_VARIABLE";
const TAUNT: &str = "Comp_Pawn_TauntManager_GEN_VARIABLE";
const FIREWALL: &str = "Comp_Pawn_FireWall_GEN_VARIABLE";
const RAGE: &str = crate::combat::defense::RAGE_COMP;
const HOLD: &str = "Comp_HoldCharge_GEN_VARIABLE";
const ALLY: &str = "Comp_Pawn_TeleportToAlly_GEN_VARIABLE";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Parts {
    weight: f64,
    allow_wall_play: bool,
    wall_bounce_min: f64,
    ceiling_bounce: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    bounce_multiplier: Option<f64>,
    evade_recharge: f64,
    mirror_hits: bool,
    floor_bounce: Option<FloorBounce>,
    hold_socket: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hold_charge: Option<Vec<f64>>,
    emote: Option<String>,
    max_firewalls: Option<u16>,
    passive_on_self: bool,
    reflect: Option<Reflect>,
    rage: Option<Rage>,
    teleport: Option<Teleport>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FloorBounce {
    half_height: f64,
    radius: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reflect {
    min_speed: f64,
    charge_speed: bool,
    speed_bonus: f64,
    charge_damage: bool,
    damage_scale: f64,
    charge_knockback: bool,
    knockback_scale: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rage {
    charge_rate: f64,
    last_spawn_time: f64,
    ground_success: String,
    air_success: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Teleport {
    distance: f64,
    time: f64,
    offset: [f64; 2],
    rate: f64,
    ground: String,
    air: String,
    // Both fallbacks or neither. Without them the ordinary shield plays.
    without_ally: Option<[String; 2]>,
}

fn component<const N: usize>(ty: &str, values: [(&str, Value); N]) -> Component {
    let fields = values.into_iter().map(|(key, v)| (key.to_owned(), v)).collect();
    Component { ty: ty.into(), p: Value::Obj(fields), socket: None }
}

fn number(path: &str, value: f64, min: f64, max: f64) -> Result<Value, String> {
    if !(min..=max).contains(&value) {
        return Err(format!("parts.{path} expected {min}..{max}"));
    }
    Ok(Value::Num(value))
}

fn montage(d: &CharData, path: &str, name: String) -> Result<Value, String> {
    if !d.fighter.montages.contains_key(&name) {
        return Err(format!("parts.{path} unknown montage {name}"));
    }
    Ok(Value::Str(name))
}

impl Teleport {
    fn compile(self, d: &CharData) -> Result<Component, String> {
        let [y, z] = self.offset;
        let offset: Props = [
            ("Y".into(), number("teleport.offset[0]", y, -65535., 65535.)?),
            ("Z".into(), number("teleport.offset[1]", z, -65535., 65535.)?),
        ]
        .into();
        let (ground, air) = match self.without_ally {
            Some([g, a]) => (montage(d, "teleport.without_ally[0]", g)?, montage(d, "teleport.without_ally[1]", a)?),
            None => (Value::Null, Value::Null),
        };
        Ok(component(
            "Comp_Pawn_TeleportToAlly_C",
            [
                ("DashDistance", number("teleport.distance", self.distance, 0., 65535.)?),
                ("MoveToTime", number("teleport.time", self.time, 0.001, 65535.)?),
                ("TeleportOffset", Value::Obj(offset)),
                ("Montage Play Rate", number("teleport.rate", self.rate, 0.001, 64.)?),
                ("GroundShield", montage(d, "teleport.ground", self.ground)?),
                ("AirShield", montage(d, "teleport.air", self.air)?),
                ("UseNewMontageForNoAlly", Value::Bool(!ground.is_null())),
                ("GroundNoAllyMontage", ground),
                ("AirNoAllyMontage", air),
            ],
        ))
    }
}

impl Reflect {
    fn compile(self) -> Result<Component, String> {
        Ok(component(
            "Comp_ReflectProjectile_C",
            [
                ("MinReflectSpeed", number("reflect.min_speed", self.min_speed, 0., 65535.)?),
                ("ChargeModSpeed?", Value::Bool(self.charge_speed)),
                ("ChagreSpeedMaxAddition", number("reflect.speed_bonus", self.speed_bonus, 0., 65535.)?),
                ("UseAttacksChargeDamage?", Value::Bool(self.charge_damage)),
                ("ChargeDamageMult", number("reflect.damage_scale", self.damage_scale, 0., 65535.)?),
                ("UseAttacksChargeKnockBack?", Value::Bool(self.charge_knockback)),
                ("ChargeKnockBackMult", number("reflect.knockback_scale", self.knockback_scale, 0., 65535.)?),
            ],
        ))
    }
}

// Comp_HoldCharge keeps a charge per slot across attack windows.
// Install the packs in index order and disallow writes to absent slots.
fn hold_charge(d: &CharData, times: Option<Vec<f64>>) -> Result<Option<Component>, String> {
    let count = times.as_ref().map_or(0, Vec::len);
    for (key, m) in &d.fighter.montages {
        for (i, n) in m.notifies.iter().enumerate() {
            if n.cls == "AnimNotify_HoldChargeSet_C"
                && n.p
                    .get("ChargeNumber")
                    .and_then(Value::as_f64)
                    .is_none_or(|v| usize::try_from(crate::math::dbl::to_int32(v)).map_or(true, |index| index >= count))
            {
                return Err(format!("{key}.notifies[{i}].ChargeNumber: no such parts.hold_charge slot"));
            }
        }
    }
    let Some(times) = times else { return Ok(None) };
    if !(1..=8).contains(&count) {
        return Err("parts.hold_charge expects 1..8 slot times".into());
    }
    let mut rows = Vec::with_capacity(count);
    for (i, time) in (0u8..).zip(times) {
        rows.push(Value::Obj(
            [
                ("Key".into(), Value::Num(i.into())),
                ("Value".into(), number(&format!("hold_charge[{i}]"), time, 0.001, 600.)?),
            ]
            .into(),
        ));
    }
    Ok(Some(component("Comp_HoldCharge_C", [("ChargePack", Value::Arr(rows)), ("ChargeMultiplier", Value::Num(1.0))])))
}

impl Parts {
    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        let mut components = mvs_data::fighter::Components { pawn: Default::default(), base: Default::default() };
        let pawn = &mut components.pawn;
        pawn.insert(
            DAMAGE.into(),
            component("Comp_Actor_Damage_C", [("Weight", number("weight", self.weight, 0., 65535.)?)]),
        );
        pawn.insert(
            HIT.into(),
            component("Comp_Pawn_HitBoxHandler_C", [("IsHitBoxMirroringEnabled", Value::Bool(self.mirror_hits))]),
        );
        if let Some(b) = self.floor_bounce {
            let radius = number("floor_bounce.radius", b.radius, 0.001, 65535.)?;
            let half = number("floor_bounce.half_height", b.half_height, b.radius, 65535.)?;
            components.base.insert(
                FLOOR.into(),
                component("CapsuleComponent", [("CapsuleRadius", radius), ("CapsuleHalfHeight", half)]),
            );
        }
        if let Some(charge) = hold_charge(d, self.hold_charge)? {
            pawn.insert(HOLD.into(), charge);
        }
        if let Some(slot) = self.hold_socket {
            // Same three namespaces as match_side::hold_slots.
            let sk = &d.fighter.skeleton;
            if !sk.sockets.contains_key(&slot)
                && !sk.mirror.contains_key(&slot)
                && !sk.virtual_bones.as_ref().is_some_and(|bones| bones.contains_key(&slot))
            {
                return Err(format!("parts.hold_socket unknown socket {slot}"));
            }
            pawn.insert(ITEM.into(), component("Comp_ItemManager_C", [("HoldSlotName", Value::Str(slot))]));
        }
        if let Some(name) = self.emote {
            pawn.insert(
                TAUNT.into(),
                component("Comp_Pawn_TauntManager_C", [("EmoteMontage", montage(d, "emote", name)?)]),
            );
        }
        if let Some(limit) = self.max_firewalls {
            pawn.insert(
                FIREWALL.into(),
                component("Comp_Pawn_FireWall_C", [("MaxFirewalls", Value::Num(limit.into()))]),
            );
        }
        if self.passive_on_self {
            // world::reset::has_buff_actor models the lifetime of a self passive.
            // No registered buff is spawned by this presence marker.
            let row = Value::Obj([("BuffSelf".into(), Value::Bool(true))].into());
            pawn.insert(
                PASSIVE.into(),
                component("Comp_Pawn_PassiveBuffManager_C", [("Buffs", Value::Arr(vec![row]))]),
            );
        }
        if let Some(reflect) = self.reflect {
            components.base.insert(REFLECT.into(), reflect.compile()?);
        }
        if let Some(r) = self.rage {
            pawn.insert(
                RAGE.into(),
                component(
                    "Comp_Pawn_Rage_C",
                    [
                        ("RageChargeIncrement", number("rage.charge_rate", r.charge_rate, 0., 65535.)?),
                        ("LastSnackSpawnTime", number("rage.last_spawn_time", r.last_spawn_time, -65535., 65535.)?),
                        ("RageBuilderGroundSuccessMontage", montage(d, "rage.ground_success", r.ground_success)?),
                        ("RageBuilderAirSuccessMontage", montage(d, "rage.air_success", r.air_success)?),
                    ],
                ),
            );
        }
        if let Some(teleport) = self.teleport {
            pawn.insert(ALLY.into(), teleport.compile(d)?);
        }
        d.fighter.components = components;
        d.fighter.base.insert("AllowWallPlay?".into(), Value::Bool(self.allow_wall_play));
        d.fighter.base.insert(
            "WallBounceForcedVertMinAmount".into(),
            number("wall_bounce_min", self.wall_bounce_min, 0., 65535.)?,
        );
        d.fighter
            .base
            .insert("CeilingBounceMultiplier".into(), number("ceiling_bounce", self.ceiling_bounce, 0., 65535.)?);
        if let Some(scale) = self.bounce_multiplier {
            d.fighter.pawn.insert("BounceMultiplier".into(), number("bounce_multiplier", scale, 0., 16.)?);
        }
        d.fighter.pawn.insert(
            "EvadeInvulnerabilityRechargeTime".into(),
            number("evade_recharge", self.evade_recharge, 0.001, 65535.)?,
        );
        // Disguise reads the pawn's two fallback montage names directly.
        if let Some(spot) = &d.def.nav.spot_dodge {
            d.fighter.pawn.insert("SpotDodgeAnim".into(), Value::Str(spot.clone()));
        }
        if let Some(air) = d.def.nav.evades.iter().flatten().find(|e| e.required_direction_input == 4) {
            d.fighter.pawn.insert("AirEvade".into(), Value::Str(air.attack_montage.clone()));
        }
        Ok(())
    }
}

// Movement folds normally start at one until a buff is applied. A custom
// pawn can have a different default even if it never receives a buff.
pub(super) fn start(w: &mut crate::World, f: crate::fighter::FighterId) {
    if w.char_data(f).fighter.pawn.contains_key("BounceMultiplier") {
        crate::fighter::moves::recalc_misc_movement(w, f, None);
    }
}

#[cfg(feature = "package-parity")]
impl Parts {
    pub(super) fn project(d: &CharData) -> Self {
        let f = &d.fighter;
        let pawn = &f.components.pawn;
        let base = &f.components.base;
        let flag = |p: &Props, key: &str| p[key].as_bool().unwrap();
        let num = |p: &Props, key: &str| p[key].as_f64().unwrap();
        let text = |p: &Props, key: &str| p[key].as_str().unwrap().to_owned();
        let field = |key: &str| pawn[key].p.as_obj().unwrap();
        // combat::reflect::make_cfg uses the pawn's override per property.
        let mut reflect = base[REFLECT].p.as_obj().unwrap().clone();
        if pawn.contains_key(REFLECT) {
            reflect.extend(field(REFLECT).clone());
        }
        let r = &reflect;
        let b = base[FLOOR].p.as_obj().unwrap();
        let passives = [pawn, base]
            .into_iter()
            .find_map(|m| m.get(PASSIVE)?.p.as_obj().unwrap().get("Buffs"))
            .map(|v| v.as_arr().expect("expected passive rows"))
            .unwrap_or_default();
        if !passives.is_empty() {
            let [row] = passives else { panic!("expected one passive presence row") };
            let row = row.as_obj().unwrap();
            assert!(flag(row, "BuffSelf") && !flag(row, "BuffAllies") && !flag(row, "BuffOpponents"));
            assert!(f.buffs.as_ref().is_none_or(|buffs| !buffs.contains_key(row["Buff"].as_str().unwrap())));
        }
        // folds::evade_recharge_base uses the shared constant without a pawn override.
        let recharge = "EvadeInvulnerabilityRechargeTime";
        let evade_recharge = if f.pawn.contains_key(recharge) {
            num(&f.pawn, recharge)
        } else {
            assert_eq!(f.base[recharge], Value::Num(f64::from(crate::consts::EVADE_RECHARGE_TIME)));
            num(&f.base, recharge)
        };
        // The fold readers default to one. Fail the projection for a changed
        // default instead of quietly dropping an effective multiplier.
        for key in [
            "EvadeAnimMontagePlayRateModifier",
            "AirControlMultiplier",
            "DirectionalInfluenceMultiplier",
            "FallingAccelerationMultiplier",
        ] {
            assert_eq!(f.pawn.get(key).unwrap_or(&f.base[key]), &Value::Num(1.), "{key}");
        }
        assert_eq!(f.pawn["SpotDodgeAnim"].as_str(), d.def.nav.spot_dodge.as_deref());
        let air = d.def.nav.evades.iter().flatten().find(|e| e.required_direction_input == 4).unwrap();
        assert_eq!(f.pawn["AirEvade"].as_str(), Some(air.attack_montage.as_str()));
        let bounce = f.pawn.get("BounceMultiplier").unwrap_or(&f.base["BounceMultiplier"]).as_f64().unwrap();
        Self {
            weight: num(field(DAMAGE), "Weight"),
            allow_wall_play: flag(&f.base, "AllowWallPlay?"),
            wall_bounce_min: num(&f.base, "WallBounceForcedVertMinAmount"),
            ceiling_bounce: num(&f.base, "CeilingBounceMultiplier"),
            bounce_multiplier: (bounce != 1.).then_some(bounce),
            evade_recharge,
            mirror_hits: flag(field(HIT), "IsHitBoxMirroringEnabled"),
            floor_bounce: Some(FloorBounce {
                half_height: num(b, "CapsuleHalfHeight"),
                radius: num(b, "CapsuleRadius"),
            }),
            hold_socket: Some(text(field(ITEM), "HoldSlotName")),
            emote: Some(text(field(TAUNT), "EmoteMontage")),
            max_firewalls: pawn
                .get(FIREWALL)
                .map(|c| mvs_data::value::from_value(c.p.as_obj().unwrap()["MaxFirewalls"].clone()).unwrap()),
            passive_on_self: !passives.is_empty(),
            reflect: Some(Reflect {
                min_speed: num(r, "MinReflectSpeed"),
                charge_speed: flag(r, "ChargeModSpeed?"),
                speed_bonus: num(r, "ChagreSpeedMaxAddition"),
                charge_damage: flag(r, "UseAttacksChargeDamage?"),
                damage_scale: num(r, "ChargeDamageMult"),
                charge_knockback: flag(r, "UseAttacksChargeKnockBack?"),
                knockback_scale: num(r, "ChargeKnockBackMult"),
            }),
            hold_charge: pawn.get(HOLD).map(|c| {
                let p = c.p.as_obj().unwrap();
                p["ChargePack"].as_arr().unwrap().iter().map(|r| num(r.as_obj().unwrap(), "Value")).collect()
            }),
            rage: pawn.get(RAGE).map(|c| {
                let charge = c.p.as_obj().unwrap();
                Rage {
                    charge_rate: num(charge, "RageChargeIncrement"),
                    last_spawn_time: num(charge, "LastSnackSpawnTime"),
                    ground_success: text(charge, "RageBuilderGroundSuccessMontage"),
                    air_success: text(charge, "RageBuilderAirSuccessMontage"),
                }
            }),
            teleport: pawn.get(ALLY).map(|c| {
                let a = c.p.as_obj().unwrap();
                let t = a["TeleportOffset"].as_obj().unwrap();
                Teleport {
                    distance: num(a, "DashDistance"),
                    time: num(a, "MoveToTime"),
                    offset: [num(t, "Y"), num(t, "Z")],
                    rate: num(a, "Montage Play Rate"),
                    ground: text(a, "GroundShield"),
                    air: text(a, "AirShield"),
                    without_ally: flag(a, "UseNewMontageForNoAlly")
                        .then(|| [text(a, "GroundNoAllyMontage"), text(a, "AirNoAllyMontage")]),
                }
            }),
        }
    }
}

#[cfg(all(test, feature = "package-parity"))]
mod round_trip;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charge_slots_compile_in_order_and_reject_invalid_times() {
        for times in ["[0.4]", "[0.8, 1.5]"] {
            let d = install(&format!(r#", "hold_charge": {times}"#)).unwrap();
            let p = d.fighter.components.pawn[HOLD].p.as_obj().unwrap();
            let rows = p["ChargePack"].as_arr().unwrap();
            let expected: Vec<f64> = serde_json::from_str(times).unwrap();
            assert_eq!(rows.len(), expected.len());
            for ((i, row), time) in (0u8..).zip(rows).zip(expected) {
                let row = row.as_obj().unwrap();
                assert_eq!(row["Key"].as_f64(), Some(i.into()));
                assert_eq!(row["Value"].as_f64(), Some(time));
            }
        }
        for bad in ["[]", "[0]", "[-1]", "[601]", "[1,2,3,4,5,6,7,8,9]"] {
            assert!(install(&format!(r#", "hold_charge": {bad}"#)).is_err());
        }
    }

    fn install(extra: &str) -> Result<CharData, String> {
        let mut d = crate::package::body("mod.test.parts", Default::default());
        let source = format!(
            r#"{{
            "weight": 0, "wall_bounce_min": 1, "allow_wall_play": true,
            "ceiling_bounce": 1, "evade_recharge": 1, "mirror_hits": false,
            "passive_on_self": true {extra}
        }}"#
        );
        let parts: Parts = serde_json::from_str(&source).map_err(|e| e.to_string())?;
        parts.install(&mut d)?;
        Ok(d)
    }

    #[test]
    fn only_a_declared_bounce_scale_changes_the_default() {
        assert!(!install("").unwrap().fighter.pawn.contains_key("BounceMultiplier"));
        for scale in [0., 0.5, 1.25, 16.] {
            let d = install(&format!(r#", "bounce_multiplier": {scale}"#)).unwrap();
            assert_eq!(d.fighter.pawn["BounceMultiplier"], Value::Num(scale));
        }
        for scale in [-0.125, 16.25] {
            let result = install(&format!(r#", "bounce_multiplier": {scale}"#));
            assert!(matches!(result, Err(e) if e.contains("parts.bounce_multiplier")));
        }
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn bounce_scale_applies_before_buffs_and_survives_recalculation_and_reset() {
        use crate::{
            MatchSetup,
            fighter::moves::{bounce_mult, recalc_misc_movement},
            package::{Definition, lab_world, reference_source},
            setup::MatchPlayer,
        };
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let (json, samples) = reference_source(&data.chars["shaggy"]);
        let mut source: serde_json::Value = serde_json::from_slice(&json).unwrap();
        let configs = [("mod.test.soft", 0.75), ("mod.test.hard", 1.5)];
        let defs = configs.map(|(key, scale)| {
            source["parts"]["bounce_multiplier"] = scale.into();
            Definition::new(key, Default::default())
                .unwrap()
                .with_simulation(&serde_json::to_vec(&source).unwrap(), &samples)
                .unwrap()
        });
        let players = configs.map(|(key, _)| MatchPlayer { character: Some(key.into()), ..Default::default() });
        let mut w = lab_world(data, 7, &MatchSetup { players: players.into(), ..Default::default() }, &defs).unwrap();
        let (a, b) = (w.players[0], w.players[1]);
        let values = |w: &crate::World| [bounce_mult(w, a), bounce_mult(w, b)];
        assert_eq!(values(&w), [0.75, 1.5]);
        recalc_misc_movement(&mut w, a, None);
        assert_eq!(values(&w), [0.75, 1.5]);
        crate::world::reset::reset(&mut w);
        assert_eq!(values(&w), [0.75, 1.5]);
    }

    #[test]
    fn component_links_and_settings_are_checked() {
        install("").unwrap();
        for (extra, key) in [
            (r#", "hold_socket": "missing""#, "hold_socket"),
            (r#", "emote": "unknown""#, "emote"),
            (r#", "floor_bounce": {"radius": 4, "half_height": 2}"#, "floor_bounce.half_height"),
            (r#", "rage": {"class": "other"}"#, "class"),
            (r#", "HydraCharacterData": "other""#, "HydraCharacterData"),
        ] {
            assert!(install(extra).unwrap_err().contains(key));
        }
    }
}
