//! Exercise the compiler against a real sampled pose without exporting it.
use super::*;
use crate::{InputState, MatchSetup, setup::MatchPlayer, state::hash_of};
use std::sync::Arc;

fn data() -> mvs_data::GameData {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap()
}
fn world(data: mvs_data::GameData) -> World {
    world_n(data, 1)
}
fn world_n(data: mvs_data::GameData, count: usize) -> World {
    let setup = MatchSetup {
        players: vec![MatchPlayer { character: Some("shaggy".into()), ..Default::default() }; count],
        ..Default::default()
    };
    let mut w = World::new(Arc::new(data), 7, &setup).unwrap();
    for _ in 0..90 {
        w.step(&vec![InputState::default(); count]);
    }
    w
}
fn throws(d: &CharData) -> Vec<(String, Props)> {
    d.fighter
        .montages
        .iter()
        .filter(|(k, _)| k.contains("RockThrow"))
        .flat_map(|(k, m)| {
            m.notifies.iter().filter(|n| n.cls == "AnimNotify_ConditionalSpawner_C").map(|n| (k.clone(), n.p.clone()))
        })
        .collect()
}
fn shot(n: &Props) -> Spawn {
    let t = n["Transforms"].as_obj().unwrap()["Translation"].as_obj().unwrap();
    let v = |k: &str| crate::math::to_int32(num(t, k));
    serde_json::from_value(serde_json::json!({
        "pose_socket":n["Socket"].as_str(),"at":1,"frames":60,"radius":10,
        "offset":[v("Y"),v("Z")],
        "hit":{"damage":1,"base":1,"scaling":1,"launch":[1,1],"pause":0},
        "motion":{"kind":"shot","velocity":[1,0],"gravity":0}
    }))
    .unwrap()
}

#[test]
#[ignore = "needs MVS_STORE"]
fn sampled_throw_sockets() {
    let mut data = data();
    let d = Arc::make_mut(data.chars.get_mut("shaggy").unwrap());
    let cases = throws(d);
    assert_eq!(cases.len(), 4);
    for (i, (name, n)) in cases.iter().enumerate() {
        shot(n).install(d, &format!("@actor.test.{i}"), name, None).unwrap();
    }
    let base = world(data);
    for (i, (name, n)) in cases.iter().enumerate() {
        for face in [-1., 1.] {
            let mut w = base.clone();
            let f = w.players[0];
            w.fighter_mut(f).body.facing_dir = face;
            if name.contains("Air") {
                let body = &mut w.fighter_mut(f).body;
                body.on_floor = false;
                body.y += 200.;
            }
            let cls = w.names.get(&format!("@actor.test.{i}")).unwrap();
            let place = crate::world::spawn_spot::spawn_place(&mut w, f, n);
            let mut saved = w.clone();
            for run in [&mut w, &mut saved] {
                spawn(run, f, cls);
                let p = run.actors.projectiles.iter().next().unwrap().1;
                assert_eq!((p.x, p.y), (place.x, place.y), "{name} {face}");
            }
            assert_eq!(hash_of(&w), hash_of(&saved));
        }
    }
}

#[test]
fn procedural_pose_refuses_unknown_socket() {
    let src = include_str!("../../../../../examples/lab-fighters/flint/moves/main.toml")
        .replace("socket = \"hand\"", "pose_socket = \"Finger\"");
    let error =
        super::super::Definition::new("mod.test.socket", Default::default()).unwrap().with_moves(&src).unwrap_err();
    assert!(error.contains("actors[0].pose_socket"), "{error}");
}

#[test]
#[ignore = "needs MVS_STORE"]
fn flight() {
    compare_flight(false);
}
#[test]
#[ignore = "needs MVS_STORE"]
fn contact_path() {
    compare_flight(true);
}

fn compare_flight(targets: bool) {
    let mut data = data();
    let d = Arc::make_mut(data.chars.get_mut("shaggy").unwrap());
    let cases = throws(d);
    let integer = |v: Real| u16::try_from(crate::math::to_int32((v + 0.5).floor())).unwrap();
    for (i, (name, n)) in cases.iter().enumerate() {
        let mut a = shot(n);
        let cls = n["ActorClass"].as_str().unwrap();
        let def = &d.fighter.actors.as_ref().unwrap()[cls];
        let p = &def.p;
        let h = p["HitBoxDamage"].as_obj().unwrap();
        let dir = h["KnockBackDirectionVector"].as_obj().unwrap();
        a.hit = serde_json::from_value(serde_json::json!({
            "damage":integer(num(h,"Damage")),"base":integer(num(h,"BaseKnockBack")),
            "scaling":num(h,"KnockBackScaling"),"launch":[num(dir,"X"),num(dir,"Y")],
            "pause":0,"pause_ms":integer(num(h,"HitPauseTime")*1000.),
            "dealer_pause":flag(h,"ApplyHitPauseToDamageDealer"),"armor_pierce":flag(h,"ArmorPierce"),
            "reaction":integer(num(h,"HitReaction"))
        }))
        .unwrap();
        a.end.hit = flag(p, "DestroyOnHitFighter");
        a.contact = serde_json::from_str(
            r#"[{"class":"Buff_HealOverTime_C","stacks":1,"duration_ms":1500,"heal_interval_amount":2}]"#,
        )
        .unwrap();
        a.frames = integer(num(p, "MaxLifetime") * 60.);
        a.radius = integer(num(def.components["HitBox2D"].as_obj().unwrap(), "CapsuleRadius"));
        let size = if cls.contains("Rage") {
            let b = &d.fighter.buffs.as_ref().unwrap()["Buff_ShaggyRageSandwichSize_C"];
            integer(crate::combat::buffs::size_mod_step(1., b, 1) * 100.)
        } else {
            100
        };
        a.motion = Motion::Shot {
            arm_on_move: false,
            velocity: [f64::from(i16::try_from(integer(num(n, "InitialSpeed"))).unwrap()), 0.],
            aim: None,
            max_speed: integer(num(n, "MaxSpeed")),
            gravity: integer(num(p, "Projectile Gravity Scale") * 100.),
            gravity_delay_ms: integer(num(p, "DurationToGravity") * 1000.),
            size_percent: Some(size),
            capsule: None,
            curve: None,
        };
        a.install(d, &format!("@actor.test.{i}"), name, None).unwrap();
    }
    let count = if targets { 3 } else { 1 };
    let base = world_n(data, count);
    for (i, (name, n)) in cases.iter().enumerate() {
        for face in [-1., 1.] {
            let mut w = base.clone();
            let f = w.players[0];
            let body = &mut w.fighter_mut(f).body;
            body.x = -face * 500.;
            body.facing_dir = face;
            if name.contains("Air") {
                body.on_floor = false;
                body.y += 200.;
            }
            if targets {
                let place = crate::world::spawn_spot::spawn_place(&mut w, f, n);
                w.fighter_mut(f).team.team = 0;
                for (i, dx) in [(1, 100.), (2, 450.)] {
                    let other = w.players[i];
                    let v = w.fighter_mut(other);
                    v.team.team = if i == 1 { 0 } else { 1 };
                    v.body.x = place.x + face * dx;
                    v.body.prev_x = v.body.x;
                    v.body.y = place.y;
                    v.stats.damage = 20.;
                }
            }
            let mut native = w.clone();
            let cls = w.names.get(&format!("@actor.test.{i}")).unwrap();
            spawn(&mut w, f, cls);
            let key = n["ActorClass"].as_str().unwrap();
            let class = if key.contains("Rage") {
                ProjectileClass::ShaggyRageSandwichProjectile
            } else {
                ProjectileClass::ShaggySandwichProjectile
            };
            let cls = native.names.get(key).unwrap();
            let p = projectile::make_projectile(&mut native, cls, class, Some(f), 0, n, None, Default::default());
            let id = native.actors.projectiles.insert(p);
            let begin = projectile::hooks_of(&native, id).unwrap().begin;
            spawning::add_projectile(&mut native, id, begin);
            let mut saved = w.clone();
            let idle = vec![InputState::default(); count];
            for tick in 0..if targets { 60 } else { 28 } {
                if targets {
                    let target = |w: &World, i: usize| {
                        let v = w.fighter(w.players[i]);
                        (
                            v.stats.damage,
                            v.body.vx,
                            v.body.vy,
                            v.hit.launch.as_ref().map(|l| (l.vx, l.vy)),
                            v.buffs.buffs.iter().map(|b| (b.cls, b.frames, b.stacks, b.heal_amt)).collect::<Vec<_>>(),
                        )
                    };
                    for i in [1, 2] {
                        assert_eq!(target(&w, i), target(&native, i), "{name} {key} {face} {tick} target {i}");
                    }
                }
                let sample = |w: &World| {
                    w.actors.projectiles.iter().next().map(|(_, p)| {
                        (
                            p.x,
                            p.y,
                            p.vx,
                            p.vy,
                            p.max_speed,
                            p.grav_scale,
                            p.hit_on,
                            p.hit_radius,
                            p.scale,
                            p.hit_set.clone(),
                            p.healed_allies.clone(),
                        )
                    })
                };
                assert_eq!(sample(&w), sample(&native), "{name} {key} {face} {tick}");
                for run in [&mut w, &mut native, &mut saved] {
                    run.step(&idle);
                }
                assert_eq!(hash_of(&w), hash_of(&saved));
            }
            if targets {
                assert!(w.fighter(w.players[1]).stats.damage < 20., "{name} ally");
                assert!(w.fighter(w.players[2]).stats.damage > 20., "{name} enemy");
            }
        }
    }
}

// The native actor and a package actor receive the same sampled pose,
// owner and victim. Only the test reads the native class and components.
#[test]
#[ignore = "needs MVS_STORE"]
fn ground_pulses() {
    use crate::{events::NotifyRef, fighter::match_side::SpawnRequest};
    let mut data = data();
    let d = Arc::make_mut(data.chars.get_mut("shaggy").unwrap());
    let name = "Shaggy_Rage_D_Montage";
    let class = "ShaggyShockwaveActor_C";
    let (index, n) = d.fighter.montages[name]
        .notifies
        .iter()
        .enumerate()
        .find(|(_, n)| n.p.get("ActorClass").and_then(Value::as_str) == Some(class))
        .unwrap();
    let t = n.p["Transforms"].as_obj().unwrap()["Translation"].as_obj().unwrap();
    let def = &d.fighter.actors.as_ref().unwrap()[class];
    let props = &def.p;
    let h = props["HitDamage"].as_obj().unwrap();
    let dir = h["KnockBackDirectionVector"].as_obj().unwrap();
    let vi = props["VacuumConfig"].as_obj().unwrap();
    let int = |v: Real| crate::math::to_int32(crate::math::round(v));
    let sphere = |key: &str| {
        let c = def.components[key].as_obj().unwrap();
        let loc = c["RelativeLocation"].as_obj().unwrap();
        [int(num(loc, "X")), 0, int(32. * num(c["RelativeScale3D"].as_obj().unwrap(), "X"))]
    };
    let mut stages = Vec::new();
    for i in 0..4 {
        let [x, y, r] = sphere(&format!("Shockwave{i}"));
        let target = props["VacuumLocations"].as_arr().unwrap()[i].as_obj().unwrap();
        let damage = props["DamageAmounts"].as_arr().unwrap()[i].as_f64().unwrap();
        let row = props["On Hit Buffs Param"].as_obj().unwrap()["OnHitBuffs"].as_arr().unwrap()[0].as_obj().unwrap();
        stages.push(serde_json::json!([{
            "offset":[x,y],"radius":r,
            "hit":{"damage":int(crate::math::narrow(damage)),"base":int(num(h,"BaseKnockBack")),"scaling":num(h,"KnockBackScaling"),
            "launch":[num(dir,"X"),num(dir,"Y")],"pause":0,"pause_ms":int(num(props,"FinalHitPauseTime")*1000.),"reaction":int(num(h,"HitReaction")),"dealer_pause":false},
            "pull":{"target":[int(num(target,"X")),int(num(target,"Y"))],"strength":int(num(vi,"VacuumStrengthAlpha")*100.),"duration_ms":int(num(vi,"VacuumDuration")*1000.),"pause_ms":int(num(props,"VacuumHitPause")*1000.)},
            "contact":[{"class":row["AppliedBuffs"].as_str(),"stacks":int(num(row,"StackCount")),"duration_ms":0}]
        }]));
    }
    let spawn_spec:Spawn=serde_json::from_value(serde_json::json!({
        "pose_socket":n.p["Socket"].as_str(),"offset":[int(num(t,"Y"))+200,int(num(t,"Z"))],"at":0,"frames":65,
        "radius":1,"hit":{"damage":0,"base":0,"launch":[1,1],"scaling":0,"pause":0},
        "motion":{"kind":"pulses","stages":stages,"interval":crate::chars::shaggy::shockwave::Delays::of_build().stage,"fallback":sphere("ShockwaveDefault")}
    })).unwrap();
    spawn_spec.install(d, "@actor.test.wave", name, None).unwrap();
    let base = world_n(data, 2);
    for face in [-1., 1.] {
        for surface in ["flat", "ledge", "platform"] {
            let ledge = surface == "ledge";
            let mut w = base.clone();
            let (f, v) = (w.players[0], w.players[1]);
            w.fighter_mut(f).body.facing_dir = face;
            w.fighter_mut(f).body.x = 0.;
            w.fighter_mut(v).body.x = face * 250.;
            w.fighter_mut(v).body.prev_x = face * 250.;
            if ledge {
                if face > 0. {
                    w.stage.ground.right = 330.;
                } else {
                    w.stage.ground.left = -330.;
                }
            }
            if surface == "platform" {
                let top = crate::math::narrow(w.stage.ground.top) + 60.;
                w.stage.stage_platforms.push(crate::fighter::StagePlatform {
                    left: if face > 0. { 350. } else { -1150. },
                    right: if face > 0. { 1150. } else { -350. },
                    top,
                    bottom: top - 10.,
                    ..Default::default()
                });
            }
            let mut native = w.clone();
            let request = SpawnRequest {
                cls: w.names.get(class).unwrap(),
                n: NotifyRef { montage: w.names.get(name).unwrap(), index: u32::try_from(index).unwrap() },
                attack_id: 0,
                foreign: Default::default(),
                copy: None,
                charge: None,
                aim: None,
                props: None,
                instigator: None,
                origin: None,
            };
            spawning::spawn_world_actor(&mut native, f, &request).unwrap();
            let key = w.names.get("@actor.test.wave").unwrap();
            spawn(&mut w, f, key);
            let mut saved = w.clone();
            for tick in 0..35 {
                let target = |w: &World| {
                    let v = w.fighter(v);
                    (
                        v.stats.damage,
                        v.body.x,
                        v.body.y,
                        v.body.vx,
                        v.body.vy,
                        v.hit.launch.as_ref().map(|l| (l.vx, l.vy)),
                        v.buffs.buffs.iter().map(|b| (b.cls, b.frames, b.stacks)).collect::<Vec<_>>(),
                    )
                };
                assert_eq!(target(&w), target(&native), "{face} {surface} {tick}");
                for run in [&mut w, &mut native, &mut saved] {
                    run.step(&[InputState::default(); 2]);
                }
                assert_eq!(hash_of(&w), hash_of(&saved));
            }
            assert!(w.fighter(v).stats.damage > 0.);
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn transfer() {
    let mut native = data();
    let key = "Comp_Pawn_TeleportToAlly_GEN_VARIABLE";
    let pawn = &mut Arc::make_mut(native.chars.get_mut("shaggy").unwrap()).fighter.components.pawn;
    let mut comp = pawn.shift_remove(key).unwrap();
    let Value::Obj(ref mut props) = comp.p else { panic!("component") };
    // Isolate the transfer from the follow-up montages. They drive their own movement.
    props.retain(|k, _| matches!(k.as_str(), "DashDistance" | "TeleportOffset" | "MoveToTime"));
    let off = props["TeleportOffset"].as_obj().unwrap();
    let int = |v: Real| crate::math::to_int32(crate::math::round(v));
    let action: super::super::moves::Transfer = serde_json::from_value(serde_json::json!({
        "at":1,"range":int(num(props,"DashDistance")),"travel_ms":int(num(props,"MoveToTime")*1000.),
        "offset":[int(num(off,"Y")),int(num(off,"Z"))]
    }))
    .unwrap();
    let mut authored = native.clone();
    Arc::make_mut(native.chars.get_mut("shaggy").unwrap()).fighter.components.pawn.insert(key.into(), comp);
    action.install(Arc::make_mut(authored.chars.get_mut("shaggy").unwrap()), 40).unwrap();
    let (a, b) = (world_n(native, 3), world_n(authored, 3));
    for face in [-1., 1.] {
        for air in [false, true] {
            let (mut original, mut package) = (a.clone(), b.clone());
            let f = original.players[0];
            for w in [&mut original, &mut package] {
                for (i, x) in [0., 700., 400.].into_iter().enumerate() {
                    let v = w.fighter_mut(w.players[i]);
                    v.team.team = 0;
                    v.body.x = x;
                    v.body.prev_x = x;
                }
                let body = &mut w.fighter_mut(f).body;
                body.facing_dir = face;
                if air {
                    body.on_floor = false;
                    body.y += 150.;
                }
                fighter::match_side::teleport_to_ally(w, f);
            }
            assert_eq!(package.fighter(f).team.ally.cast, crate::real(package.fighter(package.players[2]).id));
            let mut saved = package.clone();
            for tick in 0..24 {
                let state = |w: &World| {
                    let v = w.fighter(f);
                    (
                        v.body.x,
                        v.body.y,
                        v.body.vx,
                        v.body.vy,
                        v.team.ally.buff,
                        v.team.ally.reached,
                        v.team.ally.launch,
                    )
                };
                assert_eq!(state(&original), state(&package), "{tick}");
                for w in [&mut original, &mut package, &mut saved] {
                    w.step(&[InputState::default(); 3]);
                }
                assert_eq!(hash_of(&package), hash_of(&saved));
            }
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn attached_burst() {
    let mut data = data();
    let d = Arc::make_mut(data.chars.get_mut("shaggy").unwrap());
    let name = "Shaggy_Start_Ally_GroundNeutralSpecial_Montage";
    let notes = &d.fighter.montages[name].notifies;
    let n = notes.iter().find(|n| n.cls == "AnimNotify_Spawner_C").unwrap();
    let activate = notes.iter().find(|n| n.cls == "AnimNotify_ActivateSpawned_C").unwrap();
    let frame = |t: f64| crate::math::to_int32(crate::math::narrow(t * 60.).floor());
    let start = frame(n.t);
    let at = frame(activate.t) - start;
    let end = frame(n.t + n.dur) - start;
    let n = n.p.clone();
    let key = n["ActorClass"].as_str().unwrap();
    let def = &d.fighter.actors.as_ref().unwrap()[key];
    let h = def.p["HitBoxDamage"].as_obj().unwrap();
    let dir = h["KnockBackDirectionVector"].as_obj().unwrap();
    let row = def.p["On Hit Buffs"].as_obj().unwrap()["OnHitBuffs"].as_arr().unwrap()[0].as_obj().unwrap();
    let int = |v: Real| crate::math::to_int32(crate::math::round(v));
    let transform = n["Transforms"].as_obj().unwrap();
    let offset = transform["Translation"].as_obj().unwrap();
    let scale = transform["Scale3D"].as_obj().unwrap();
    let a: Spawn = serde_json::from_value(serde_json::json!({
        "at":0,"frames":end,"pose_socket":n["Socket"].as_str(),"offset":[int(num(offset,"Y")),int(num(offset,"Z"))],"spend_rage":true,
        "radius":int(num(def.components["HitBox2D"].as_obj().unwrap(),"CapsuleRadius")),
        "motion":{"kind":"attached","size_percent":int(num(scale,"X")*100.),"activate":at,"detach":end},
        "hit":{"damage":int(num(h,"Damage")),"base":int(num(h,"BaseKnockBack")),
            "scaling":num(h,"KnockBackScaling"),"launch":[num(dir,"X"),num(dir,"Y")],
            "pause":0,"pause_ms":int(num(h,"HitPauseTime")*1000.),"reaction":int(num(h,"HitReaction")),
            "directional":flag(h,"DirectionalKnockback"),"line_of_sight":flag(h,"DoLOSCheck")},
        "contact":[{"class":row["AppliedBuffs"].as_str(),"stacks":int(num(row,"StackCount")),"duration_ms":0}]
    }))
    .unwrap();
    a.install(d, "@actor.test.burst", name, None).unwrap();
    let base = world_n(data, 2);
    for face in [-1., 1.] {
        for air in [false, true] {
            let mut w = base.clone();
            let (f, v) = (w.players[0], w.players[1]);
            w.fighter_mut(f).rage.rage_enabled = true;
            for (id, x) in [(f, 0.), (v, face * 65.)] {
                let b = &mut w.fighter_mut(id).body;
                b.x = x;
                b.prev_x = x;
                b.facing_dir = face;
                if air {
                    b.on_floor = false;
                    b.y += 200.;
                }
            }
            let mut native = w.clone();
            let cls = w.names.get("@actor.test.burst").unwrap();
            spawn(&mut w, f, cls);
            let cls = native.names.get(key).unwrap();
            let p = projectile::make_projectile(
                &mut native,
                cls,
                ProjectileClass::ShaggyAllyTeleportBurst,
                Some(f),
                0,
                &n,
                None,
                Default::default(),
            );
            let id = native.actors.projectiles.insert(p);
            let begin = projectile::hooks_of(&native, id).unwrap().begin;
            spawning::add_projectile(&mut native, id, begin);
            let mut saved = w.clone();
            for tick in 0..end {
                let state = |w: &World| {
                    let p = w.actors.projectiles.get(id).unwrap();
                    let t = w.fighter(v);
                    (
                        (
                            p.x,
                            p.y,
                            p.vx,
                            p.vy,
                            p.hit_radius,
                            p.activated,
                            p.hit_on,
                            p.hit_set.clone(),
                            w.fighter(f).rage.rage_enabled,
                        ),
                        (
                            t.stats.damage,
                            t.body.vx,
                            t.body.vy,
                            t.hit.launch.as_ref().map(|l| (l.vx, l.vy)),
                            t.buffs.buffs.iter().map(|b| (b.cls, b.stacks, b.frames)).collect::<Vec<_>>(),
                        ),
                    )
                };
                assert_eq!(state(&w), state(&native), "{face} {air} {tick}");
                for run in [&mut w, &mut native, &mut saved] {
                    if tick == at {
                        spawning::activate_actor(run, id);
                    }
                    run.step(&[InputState::default(); 2]);
                }
                assert_eq!(hash_of(&w), hash_of(&saved));
            }
            assert!(w.fighter(v).stats.damage > 0.);
        }
    }
}
