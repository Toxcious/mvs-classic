//! A creator-only pickup dropped by a package shot. The item manager owns
//! its physics, reach, pickup order, lifetime and removal.
use crate::{
    World,
    actors::{ItemId, item::num},
    fighter::FighterId,
};
use mvs_data::{CharData, Props, Value, fighter::ActorDef};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pickup {
    life: f64,
    radius: f64,
    damping: f64,
    gravity: f64,
    reach: f64,
    offset: f64,
    limit: u8,
    /// Replaces this pickup's own temporary health pack.
    armor: Option<[f64; 2]>,
    /// Restore one charge and restart this ability's ammo timer.
    refill: Option<u8>,
    #[serde(default)]
    velocity_buffs: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    launch_speed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reverse_after_pause: Option<f64>,
    expire_sound: Option<String>,
}

fn class(d: &CharData, index: usize) -> String {
    format!("@actor.item.{index}#{}", d.key)
}

pub(super) fn resolve(d: &CharData, key: &str) -> Result<String, String> {
    let bad = || format!("undeclared pickup {key}");
    let index = key.strip_prefix("@item:").and_then(|v| v.parse::<usize>().ok()).ok_or_else(bad)?;
    let name = class(d, index);
    if key != format!("@item:{index}") || !d.fighter.actors.as_ref().is_some_and(|a| a.contains_key(&name)) {
        return Err(bad());
    }
    Ok(name)
}

pub(super) fn install(d: &mut CharData, rows: Vec<Pickup>) -> Result<(), String> {
    if rows.len() > 8 {
        return Err("items: at most 8 pickup classes".into());
    }
    for (index, row) in rows.into_iter().enumerate() {
        let name = class(d, index);
        let def = row.compile(d).map_err(|why| format!("items[{index}]: {why}"))?;
        d.fighter.actors.get_or_insert_with(Default::default).insert(name, def);
    }
    Ok(())
}

impl Pickup {
    fn compile(self, d: &CharData) -> Result<ActorDef, &'static str> {
        use Value::{Bool, Num, Obj, Str};
        if !(3.01..=60.).contains(&self.life)
            || !(1.0..=500.).contains(&self.radius)
            || !(0.0..=50.).contains(&self.damping)
            || !(0.0..=10.).contains(&self.gravity)
            || !(1.0..=600.).contains(&self.reach)
            || !(-600.0..=600.).contains(&self.offset)
            || !(1..=32).contains(&self.limit)
        {
            return Err("invalid pickup lifetime, shape, physics or count");
        }
        let mut p: Props = [
            ("ItemIdleLife".into(), Num(self.life)),
            ("IdlePickUpRadius".into(), Num(self.reach)),
            ("NumberOfActorsAllowed".into(), Num(self.limit.into())),
            ("CanEnemyDestroy".into(), Bool(false)),
        ]
        .into();
        for key in [
            "@consumable",
            "RestrictedToTeam",
            "CanBePickedUp",
            "CanBePickedUpByOwner",
            "UseOnPickup",
            "DestroyOnExitedArena?",
            "ForceSpawnPositionInsideBlastBox",
            "Die With Instigator",
            "ReceiveChargeValuesFromInstigator",
        ] {
            p.insert(key.into(), Bool(true));
        }
        if let Some([amount, seconds]) = self.armor {
            if !(0.001..=100.0).contains(&amount) || !(0.001..=60.0).contains(&seconds) {
                return Err("armor needs 0.001..100 points and 0.001..60 seconds");
            }
            p.insert("@amount".into(), Num(amount));
            p.insert("@duration".into(), Num(seconds));
        }
        if let Some(slot) = self.refill {
            if usize::from(slot) >= d.def.abilities.len() {
                return Err("refill needs an ability slot");
            }
            p.insert("@refill".into(), Num(slot.into()));
        }
        if let Some(s) = self.expire_sound {
            if s.is_empty()
                || s.len() > 255
                || !s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
            {
                return Err("invalid expire_sound");
            }
            p.insert("SFX_Destroy".into(), Str(s));
        }
        let body =
            Obj([("CollisionProfileName".into(), Str("Item".into())), ("LinearDamping".into(), Num(self.damping))]
                .into());
        let capsule = Obj([
            ("BodyInstance".into(), body),
            ("CapsuleRadius".into(), Num(self.radius)),
            ("CapsuleHalfHeight".into(), Num(self.radius)),
        ]
        .into());
        let location = Obj([("Z".into(), Num(self.offset))].into());
        let pickup = Obj([("SphereRadius".into(), Num(self.reach)), ("RelativeLocation".into(), location)].into());
        let mut components: Props = [
            ("Capsule".into(), capsule),
            ("PickupArea".into(), pickup),
            ("ProjectileMovement".into(), Obj([("ProjectileGravityScale".into(), Num(self.gravity))].into())),
            ("Comp_Actor_Destructible".into(), Obj([("IsProjectile".into(), Bool(false))].into())),
        ]
        .into();
        if let Some(speed) = self.launch_speed {
            if !self.velocity_buffs || !(0.0..=65535.).contains(&speed) {
                return Err("launch_speed needs velocity_buffs and 0..65535 cm/s");
            }
            p.insert("@launch_speed".into(), Obj([("NewSpeed".into(), Num(speed))].into()));
        }
        if let Some(seconds) = self.reverse_after_pause {
            if !self.velocity_buffs || !(0.001..=60.).contains(&seconds) {
                return Err("reverse_after_pause needs velocity_buffs and 0.001..60 seconds");
            }
            // The passive manager reads the actor's own launch phase. A
            // pickup and the shot that dropped it can have different clocks.
            p.insert("@launch_reverse".into(), Obj([("DurationOfPause".into(), Num(seconds))].into()));
        }
        if self.velocity_buffs {
            let rows = ["Buff_AlterProjectileSpeed_C", "Buff_C018ReverseProjectile_C"].map(|key| {
                Obj([
                    ("Buff".into(), Str(key.into())),
                    ("BuffSelf".into(), Bool(true)),
                    ("StartingStacks".into(), Num(1.)),
                    ("Duration".into(), Num(0.)),
                ]
                .into())
            });
            components
                .insert("Comp_Pawn_PassiveBuffManager".into(), Obj([("Buffs".into(), Value::Arr(rows.into()))].into()));
        }
        Ok(ActorDef {
            p,
            components,
            supers: Some("ItemActorParent_C SpawnedActorParent_C Actor".into()),
            ifaces: Some(
                "BPI_Items_C BPI_Projectiles_C BPI_SpawnedActor_C BPI_ElementalSystem_C BPI_Attacker_C".into(),
            ),
        })
    }
}

pub(crate) fn consume(w: &mut World, id: ItemId, f: FighterId) -> bool {
    let Some(it) = w.actors.items.get(id) else { return false };
    if it.spawner != Some(f) || it.dead {
        return false;
    }
    let p = it.def(&w.data).p;
    if !p.contains_key("@consumable") {
        return false;
    }
    let kind = it.cls;
    let refill = num(p, "@refill").map(crate::math::to_int32);
    if let Some((amount, time)) = num(p, "@amount").zip(num(p, "@duration")) {
        crate::combat::defense::add_temp_health_pack(w, f, kind, amount, true, time);
    }
    if let Some(slot) = refill {
        crate::fighter::control::update_ability_ammo(w, f, slot, 1., true);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> serde_json::Value {
        serde_json::json!({"life":12,"radius":24,"damping":4,"gravity":0.2,"reach":250,"offset":0,"limit":1,"armor":[3,2]})
    }

    #[test]
    fn pickup_roles_are_local_and_bounded() {
        let mut d = crate::package::body("mod.test.crop", Default::default());
        let row = || serde_json::from_value(example()).unwrap();
        install(&mut d, vec![row()]).unwrap();
        assert_eq!(resolve(&d, "@item:0").unwrap(), "@actor.item.0#mod.test.crop");
        for key in ["@item:1", "@item:00", "@item:0#mod.test.crop", "@shot:0"] {
            assert!(resolve(&d, key).is_err());
        }
        for (key, value) in [("radius", -1), ("reach", 700), ("life", 0), ("refill", 255), ("limit", 0)] {
            let mut bad = example();
            bad[key] = value.into();
            assert!(install(&mut d, vec![serde_json::from_value(bad).unwrap()]).is_err(), "{key}");
        }
    }

    #[test]
    fn pickup_speed_is_local_and_distinguishes_zero_from_the_default() {
        let d = crate::package::body("mod.test.crop", Default::default());
        let compile = |enabled, speed| {
            let mut row = example();
            row["velocity_buffs"] = serde_json::json!(enabled);
            row["launch_speed"] = serde_json::json!(speed);
            serde_json::from_value::<Pickup>(row).unwrap().compile(&d)
        };
        assert!(compile(false, Some(0.)).is_err());
        assert!(compile(true, Some(-1.)).is_err());
        assert!(compile(true, Some(65536.)).is_err());
        assert!(!compile(true, None).unwrap().p.contains_key("@launch_speed"));
        for speed in [0., 120., 65535.] {
            let item = compile(true, Some(speed)).unwrap();
            assert_eq!(item.p["@launch_speed"].as_obj().unwrap()["NewSpeed"], Value::Num(speed));
        }
    }

    #[test]
    fn pickup_pause_belongs_to_the_pickup_and_requires_the_passive() {
        let d = crate::package::body("mod.test.crop", Default::default());
        let compile = |enabled, seconds| {
            let mut row = example();
            row["velocity_buffs"] = serde_json::json!(enabled);
            row["reverse_after_pause"] = serde_json::json!(seconds);
            serde_json::from_value::<Pickup>(row).unwrap().compile(&d)
        };
        assert!(compile(false, 1.6).is_err());
        assert!(compile(true, 0.).is_err());
        assert!(compile(true, 61.).is_err());
        let item = compile(true, 1.6).unwrap();
        assert_eq!(item.p["@launch_reverse"].as_obj().unwrap()["DurationOfPause"], Value::Num(1.6));
    }

    #[cfg(feature = "package-parity")]
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn only_creator_collects_the_drop_after_rollback() {
        use crate::{
            MatchSetup,
            package::{Definition, lab_world, reference_source},
            setup::MatchPlayer,
            snapshot::SnapshotRing,
            state::hash_of,
            world::items,
        };
        const ID: &str = "mod.test.drop";
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let (json, samples) = reference_source(&data.chars["shaggy"]);
        let mut source: serde_json::Value = serde_json::from_slice(&json).unwrap();
        source["items"] = serde_json::json!([example()]);
        source["items"][0]["velocity_buffs"] = true.into();
        source["items"][0]["launch_speed"] = 0.into();
        source["items"][0]["reverse_after_pause"] = 1.6.into();
        let def = Definition::new(ID, Default::default())
            .unwrap()
            .with_simulation(&serde_json::to_vec(&source).unwrap(), &samples)
            .unwrap();
        let players = [0, 0, 1]
            .map(|team| MatchPlayer { character: Some(ID.into()), team: Some(team), ..Default::default() })
            .to_vec();
        let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
        let (owner, ally, enemy) = (w.players[0], w.players[1], w.players[2]);
        for f in [owner, ally, enemy] {
            let b = &mut w.fighter_mut(f).body;
            b.x = 0.;
            b.y = 600.;
        }
        let cls = w.lit("@actor.item.0#mod.test.drop");
        let id = items::spawn_item(&mut w, cls, owner, 0., 600., 0., 200., false, None).unwrap();
        assert_eq!(w.actors.items.get(id).unwrap().vy, 0.);
        assert!(w.actors.items.get(id).unwrap().mobility.is_some());
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(0, &w);
        let grab = |w: &mut World| {
            items::update_item_reach(w, None);
            let it = w.actors.items.get(id).unwrap();
            assert!(it.reach.contains(&owner));
            assert!(!it.reach.contains(&ally) && !it.reach.contains(&enemy));
            items::pick_up_closest_item(w, owner);
            assert!(w.actors.items.get(id).is_none_or(|i| i.dead));
            assert!(w.fighter(owner).items.held_item.is_none());
            assert!(w.fighter(owner).stats.temp_health.iter().any(|pk| pk.kind == cls && pk.amount == 3.));
            hash_of(w)
        };
        let after = grab(&mut w);
        assert!(ring.load(0, &mut w));
        assert_eq!(grab(&mut w), after);
    }
}
