//! The recording checks the native world. Its inputs drive an independent package
//! world from setup, with another run rewinding twelve ticks at a time.
use super::{Book, CASES, Case, Frame, Native, Store, World, diff_frames, frame_of};
use mvs_fighter_format::{author, check_names};
use mvs_sim::{
    actors::{ProjectileClass as Shot, WorldActorClass as Body},
    chars::CharState,
    fighter::{anim::SlotBlend, common::latent_frames},
    package::{Definition, companion_guest, companion_header, companion_source, lab_world, script},
    state::hash_of,
};
use mvs_trace::{
    CharRecord, Difference, Field, Obj, RefRecord, SlotBlendRecord, SlotPoseRecord, TomAndJerryRecord, Value,
    field::general_path,
};
use std::{collections::BTreeSet, fs, path::PathBuf};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        for name in ["fighter.toml", "fighter.wasm", "simulation.json", "samples.bin"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

pub(super) fn candidate(d: &mvs_data::CharData) -> Definition {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.scratch").join({
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        format!("companion-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
    });
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::create_dir(&path).unwrap();
    let folder = Folder(path);
    let path = folder.0.join("fighter.toml");
    let (json, samples) = companion_source(d).unwrap();
    fs::write(&path, companion_header()).unwrap();
    fs::write(folder.0.join("fighter.wasm"), companion_guest()).unwrap();
    fs::write(folder.0.join("simulation.json"), json).unwrap();
    fs::write(folder.0.join("samples.bin"), samples).unwrap();
    let (bytes, short) = author::load(&path).unwrap();
    let header: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(header["simulation"], 1);
    assert!(short.is_empty());
    let (json, samples) = author::simulation(&path).unwrap();
    let code = author::script(&path).unwrap();
    check_names(&path, &code, &serde_json::from_value(header["bindings"].clone()).unwrap()).unwrap();
    let def = Definition::new(header["id"].as_str().unwrap(), Default::default())
        .unwrap()
        .with_simulation(&json, &samples)
        .unwrap()
        .with_script(serde_json::from_value(header["script"].clone()).unwrap(), &code)
        .unwrap();
    assert_eq!(def.track_bytes(), samples.len());
    def
}

fn new_world(native: &Native, case: &Case, store: &Store, def: &Definition) -> World {
    let mut setup = mvs_sim_trace::setup_of(&native.trace.header.setup).unwrap();
    for &(slot, _, _) in case.players {
        let player = &mut setup.players[slot];
        player.character = Some(def.data().key.clone());
        for perk in &mut player.perks {
            assert!(def.has_perk(perk), "{} slot {slot}: missing perk {perk}", case.name);
            *perk = format!("{}#{perk}", def.data().key);
        }
    }
    assert!(setup.players.iter().all(|p| p.character.as_deref() != Some("tomandjerry")));
    let mut data = (*native.world.data).clone();
    // No original in this cast. In particular Book must never pick up the
    // original notify identities for the package's same-named montages.
    data.chars.shift_remove("tomandjerry").unwrap();
    data.buff_defaults = Some(mvs_data::shared(store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    lab_world(data, case.seed, &setup, std::slice::from_ref(def)).unwrap()
}

const ROLES: [&str; 14] = [
    Shot::JerryCork.name(),
    Shot::JerryRocket.name(),
    Shot::TomAndJerryTennisBall.name(),
    Shot::TomAndJerryTennisBallReflected.name(),
    Shot::JerryKickedRocket.name(),
    Shot::TomAimRocket1.name(),
    Shot::FishingLure.name(),
    Shot::DynamiteSpawnedActor.name(),
    Shot::CantSplitDynamiteSpawnedActor.name(),
    Body::TomAndJerryNoJerrySlingShotAim.name(),
    Body::JerrySpawnedActor.name(),
    Body::JerrySpawnedActorTempInvincibility.name(),
    Body::TomAndJerrySlingShotAim02.name(),
    Body::MouseTrapSpawnedActor.name(),
];

fn class(role: usize, id: &str) -> String {
    let kind = if role < 9 { "shot" } else { "body" };
    format!("@{kind}:{role}#{id}")
}

// Exact pairs on class-bearing fields. For example, an event's sound name
// or a second actor's role cannot pass just because it contains an alias.
fn alias(d: &Difference, id: &str) -> bool {
    let quoted = |s: &str| s.strip_prefix('"')?.strip_suffix('"').map(str::to_owned);
    let (Some(native), Some(local)) = (quoted(&d.expected), quoted(&d.actual)) else { return false };
    match general_path(&d.path).as_str() {
        "world.events[]<hitVfx>.override" => native == "PS_HitImpact_Big" && local == "@hit.PS_HitImpact_Big",
        "world.fighters[].buffs[].class" | "world.fighters[].rest.buffDecays[].cls" => {
            let role = match native.as_str() {
                "Buff_TomAndJerry_Bait_C" => "pull",
                "Buff_TomAndJerry_DynamiteSplit_C" => "split",
                "Buff_Cheese_C" => "follow_hit",
                _ => return false,
            };
            local == format!("@status.{id}.#{role}")
        }
        "world.events[]<uiState>.op.add.id" | "world.events[]<uiState>.op.remove" => {
            native == "CheeseStack" && local == format!("@status.{id}.#follow_hit")
        }
        "world.fighters[].rest.aimer.p.ActorClass" => native == ROLES[6] && local == class(6, id),
        "world.actors[].class"
        | "world.projectiles[].class"
        | "world.fighters[].rest.spawnRequests[].cls"
        | "world.fighters[].rest.despawnRequests[].cls"
        | "world.fighters[].attack_decay[]"
        | "world.fighters[].combo_res_map[].key"
        | "world.events[]<projectileDeath>.cls"
        | "world.events[]<shockwaveVfx>.cls" => {
            ROLES.iter().position(|&s| s == native).is_some_and(|role| local == class(role, id))
        }
        _ => false,
    }
}

fn blend(b: Option<&SlotBlend>) -> SlotBlendRecord {
    let Some(b) = b else { return SlotBlendRecord::default() };
    let wide = |v: &[f32]| v.iter().copied().map(f64::from).collect();
    SlotBlendRecord {
        last: b.last.iter().copied().map(f64::from).collect(),
        w: wide(&b.w),
        from: wide(&b.from),
        rem: wide(&b.rem),
        time: wide(&b.time),
    }
}

pub(super) fn check<T: Field>(expected: &T, actual: &T, at: &str, field: &str) {
    let mut out = vec![];
    T::diff(expected, actual, &mut field.to_owned(), &mut out);
    assert!(out.is_empty(), "{at}: {out:#?}");
}

// The package carries no pointer widget or bottle UI. Their native private
// variables have no counterpart. Ability timers, movements, hits, events
// and actor lifetimes stay in the ordinary frame comparison.
const PRIVATE_PAWN: &str = "pawn.pointer_visible pawn.hide_done pawn.gate_open pawn.spawned_jerry visible_cooldown \
    follow.follow_y follow.rel_y follow.rel_z follow.is_crouching \
    champagne.widget_visible champagne.bottle_anim champagne.bottle_tick champagne.pop_tick";

fn integer(v: &Value) -> i32 {
    let Value::Num(n) = v else { panic!("expected an integer, got {v:?}") };
    let word = mvs_sim::math::dbl::to_int32(*n);
    assert_eq!(f64::from(word).to_bits(), n.to_bits(), "invalid integer");
    word
}

fn list(v: &Value) -> &[Value] {
    let Value::List(items) = v else { panic!("expected a list, got {v:?}") };
    items
}

fn bits(word: &Value) -> f32 {
    f32::from_bits(integer(word).cast_unsigned())
}

fn flag(word: &Value) -> bool {
    let n = integer(word);
    assert!(matches!(n, 0 | 1), "expected a flag, got {n}");
    n == 1
}

// The native fighter retains the last body's fields after it disappears.
// The package carries them on that body, so only compare them while live.
fn supply(s: &TomAndJerryRecord, body: &mvs_trace::ActorRecord, at: &str) {
    let c = &s.champagne;
    assert_eq!(c.actor_id, body.id, "{at}: champagne owner");
    let words = list(body.rest.key("words").expect("body words"));
    let ammo = integer(&words[9]);
    let remaining = integer(&words[10]);
    let side = integer(&words[11]);
    assert!((0..=1024).contains(&ammo) && remaining >= -1 && (-1..=1).contains(&side), "{at}: supply");
    check(&s.cork_ammo, &f64::from(ammo), at, "cork_ammo");
    check(&c.gate_left, &f64::from(remaining.max(0)), at, "gate_left");
    assert_eq!(c.gate, remaining == 0, "{at}: champagne gate");
    assert_eq!(c.queued_facing, side < 0, "{at}: queued side");
    check(&c.start_time, &f64::from(bits(&words[12])), at, "champagne.start_time");
}

fn fighter(s: &TomAndJerryRecord, package: &Frame, w: &World, slot: usize, at: &str) -> [i32; 16] {
    let f = w.players[slot];
    let actor = w.fighter(f);
    let id = w.names.str(actor.ch);
    let CharState::Package(v) = &actor.cs else { panic!("{at}: missing package state") };
    let (mix, overlay, alternate) = v.companion_pose();
    let poses = mix
        .into_iter()
        .flat_map(|m| &m.slot_mix)
        .map(|p| SlotPoseRecord { anim: w.names.str(p.anim).to_owned(), time: f64::from(p.time), w: f64::from(p.w) })
        .collect();
    check(&s.pawn.slot_mix, &poses, at, "slot_mix");
    check(&s.pawn.slot_blend, &blend(mix.and_then(|m| m.slot_blend.as_ref())), at, "slot_blend");
    check(&s.anim.arms, &blend(overlay), at, "arms");
    assert_eq!(s.anim.with_jerry, !alternate, "{at}: with_jerry");
    let owner = f64::from(actor.id);
    let body = |roles: &[usize]| {
        let mut found = package
            .world
            .actors
            .iter()
            .filter(|a| !a.dead && a.owner == owner && roles.iter().any(|&r| a.class == class(r, id)));
        let first = found.next().map(|a| RefRecord { family: a.family.clone(), id: a.id });
        assert!(found.next().is_none(), "{at}: duplicate body {roles:?}");
        first
    };
    let companion = body(&[10, 11]);
    check(&s.jerry_actor, &companion, at, "jerry_actor");
    check(&s.sling_aimer, &body(&[12]), at, "sling_aimer");
    check(&s.no_jerry_aimer, &body(&[9]), at, "no_jerry_aimer");
    let balls = package
        .world
        .projectiles
        .iter()
        .filter(|p| {
            !p.dead
                && (p.class == class(2, id) || p.class == class(3, id))
                && p.rest.key("creator").and_then(|v| v.key("id")) == Some(&Value::Num(owner))
        })
        .map(|p| RefRecord { family: "projectile".into(), id: p.id })
        .collect();
    check(&s.tennis_balls, &balls, at, "tennis_balls");
    if let Some(r) = companion {
        let a = package.world.actors.iter().find(|a| a.family == r.family && a.id == r.id).unwrap();
        supply(s, a, at);
        // The native pawn remembers the last pickup, even after that
        // companion was removed. Its listeners only run for that sequence
        // (follower::rec). A new companion starts with no listeners.
        let bound = s.follow.bound && s.follow.jerry_id == a.id;
        assert_eq!(bound, a.rest.key("carrier").is_some(), "{at}: follow.bound");
        if bound {
            for (key, value) in [
                ("followZ", s.follow.follow_z),
                ("crouchHeight", s.follow.crouch_height),
                ("followDelay", s.follow.delay),
            ] {
                check(&Value::Num(value), a.rest.key(key).expect("follow state"), at, key);
            }
        }
    }
    if s.follow.bound && s.jerry_actor.as_ref().is_none_or(|a| a.id != s.follow.jerry_id) {
        assert!(
            !package.world.actors.iter().any(|a| a.id == s.follow.jerry_id && !a.dead),
            "{at}: previous carrier still has a live companion"
        );
    }

    // Compare every package slot, including unused zero words and all flag
    // bits, without using the candidate as its own expected value.
    let mut slots = [0; 16];
    let anim = &s.anim;
    check(&s.pawn.jerry_offset_alpha, &anim.wall_alpha, at, "wall_alpha");
    for (i, x) in [anim.aim_direction, anim.wall_alpha, anim.turn_alpha, anim.jerry_wall_offset].into_iter().enumerate()
    {
        let y = mvs_sim::math::narrow(x);
        check(&x, &f64::from(y), at, "animation scalar");
        slots[9 + i] = y.to_bits().cast_signed();
    }
    for (bit, flag) in [
        anim.old_facing_left,
        anim.ignore_wall_offset,
        s.jerry_offset_override_trace,
        anim.override_mirror,
        s.jerry_attached,
        anim.rocket_control,
        anim.mirror_override,
    ]
    .into_iter()
    .enumerate()
    {
        slots[13] |= i32::from(flag) << bit;
    }
    slots[14] = mvs_sim::math::dbl::to_int32(s.fishing.montage_ends);
    check(&s.fishing.montage_ends, &f64::from(slots[14]), at, "fishing.montage_ends");
    assert_eq!(slots, **v, "{at}: package slots");
    slots
}

// Exact extension keys with no counterpart. A key on both sides always
// compares, even when it appears here. Never exempt a parent record, a
// shared projectile field, a movement component or an event.
fn native_private(role: usize) -> &'static str {
    match role {
        0 => "bounceLeft popTick reflectFx reflected trail",
        1 => "selfHitDone",
        2 | 3 => "aimZ endBound killOnHit maxBounce particleVisible",
        4 | 5 => "",
        6 => "cableX cableY jerryMesh lureMesh noRope ribbon jerryLeft jerryAttached showImpact grabBound",
        7 | 8 => "alwaysShow hidden showFx",
        9 => "jerry wait",
        10 | 11 => {
            "bounceGate bounciness champagne chargeUp falling fastFall flying friction gravScale hitR \
            ignorePlatforms is2D isAttacking jumpNumber jumping moving openBounce \
            prevHitTime rocket rotPitch rotYaw trail wallSliding"
        }
        12 => "aimMax aimMin aimSpeed aimType checkLeft",
        13 => "hurtR triggerR",
        _ => unreachable!(),
    }
}

fn package_private(role: usize) -> &'static str {
    match role {
        0..=8 => {
            "ageLocal conditions words refs anim damageLocal endedLocal origin homeTarget homeOffset homeMag \
            homeOn child spread blasted"
        }
        9 | 12 => {
            "ageLocal conditions words refs anim damageLocal endedLocal attackId facing lifetime \
            destroyOnExit blastAt blastBounds grounded bounces tethered hit followZ crouchHeight followDelay \
            followInside followBounced followReturn followRung"
        }
        10 | 11 => {
            "conditions words refs damageLocal lifetime destroyOnExit grounded tethered followZ \
            crouchHeight followDelay followInside"
        }
        13 => {
            "conditions words refs anim damageLocal lifetime destroyOnExit grounded bounces tethered followZ \
            crouchHeight followDelay followInside followBounced followReturn followRung"
        }
        _ => unreachable!(),
    }
}

// Steering stores f32 bits in entity words 16..=23. The trace widens the
// signed word itself to f64. Check both conversions before comparing.
fn steering(role: usize, words: &Value, paused: bool, mut add: impl FnMut(&str, &Value)) {
    let read = |i: usize| bits(&list(words)[i]);
    match role {
        4 => {
            // The arc command retains its first out-of-range clock as a
            // stopped marker. The native timeline stores the last sample.
            let clock = read(22);
            assert!((0.0..=0.9 + mvs_sim::consts::DELTA_SECONDS).contains(&clock));
            add("arcPos", &Value::Num(f64::from(clock.min(0.9))));
            add("arcOn", &Value::Bool(!paused && clock <= 0.9));
            add("facingLeft", &Value::Bool(read(20) < 0.));
        }
        9 => {
            add("aimDirection", &Value::Num(f64::from(read(18))));
            add("aimX", &Value::Num(f64::from(read(20))));
            add("aimY", &Value::Num(f64::from(read(21))));
        }
        12 => {
            // The native vectors are in UE Y/Z, the package in simulation X/Y.
            for (name, value) in [
                ("ay", -read(16)),
                ("az", read(17)),
                ("aimDirection", read(18)),
                ("sy", -read(20)),
                ("sz", read(21)),
                ("traceAlpha", read(23)),
            ] {
                add(name, &Value::Num(f64::from(value)));
            }
        }
        _ => unreachable!(),
    }
}

fn state<'a>(data: &'a Obj, key: &str, fields: &str, at: &str) -> &'a Obj {
    let Some(Value::Obj(nested)) = data.get(key) else { panic!("{at}: missing {key}") };
    for (field, _) in nested.entries() {
        assert!(fields.split_whitespace().any(|f| f == field), "{at}: unexpected {key}.{field}");
    }
    nested
}

fn get<'a>(data: &'a Obj, key: &str) -> &'a Value {
    data.get(key).unwrap_or_else(|| panic!("missing {key}"))
}

fn reference(v: &Value, family: &str) -> Value {
    assert_eq!(v.key("ref"), Some(&Value::Str(family.into())));
    v.key("id").expect("reference id").clone()
}

fn companion_body(
    data: &Obj,
    at: &str,
    seen: &mut BTreeSet<(usize, String)>,
    role: usize,
    mut add: impl FnMut(&str, &Value),
) {
    let life = state(data, "lifeState", "hp invulnerable reaction elapsed flash", at);
    for (from, to) in [
        ("hp", "hp"),
        ("invulnerable", "dmgWait"),
        ("reaction", "hitReact"),
        ("elapsed", "hitShakeT"),
        ("flash", "colorWait"),
    ] {
        add(to, get(life, from));
    }
    add("damageDisabled", &Value::Bool(integer(get(life, "invulnerable")) > 0));
    add("colorMap", &Value::Num(if integer(get(life, "flash")) > 0 { 1. } else { 0. }));
    let strike = state(
        data,
        "strikeState",
        "active aiming falling parentVelocity sustainBounces stopSpeed bouncePending landPending hitSet over once",
        at,
    );
    for (from, to) in [("active", "hitOn"), ("aiming", "aimDown"), ("falling", "kbOnce"), ("hitSet", "hitSet")] {
        add(to, get(strike, from));
    }
    let velocity = list(get(strike, "parentVelocity"));
    assert_eq!(velocity.len(), 2, "{at}: parent velocity");
    add("parentVx", &velocity[0]);
    add("parentVy", &velocity[1]);
    for pending in ["bouncePending", "landPending"] {
        assert_eq!(get(strike, pending), &Value::Bool(false), "{at}: unresolved {pending}");
    }
    assert_eq!(get(strike, "stopSpeed"), &Value::Num(900.), "{at}: stop speed");
    for key in ["sustainBounces", "over", "once"] {
        // The native actor trace contains only fighter contacts and the
        // live bounce count. Package rewinds still compare all three.
        get(strike, key);
        seen.insert((role, format!("package.strikeState.{key}")));
    }
    let age = integer(get(data, "ageLocal"));
    let delay = mvs_sim::math::to_int32(latent_frames(0.5));
    let dir = mvs_sim::math::to_int32(latent_frames(0.033));
    add("dirWait", &Value::Num(f64::from((dir - age).max(0))));
    let motion = get(data, "motion");
    let limit = Value::Num(if role == 10 { 3500. } else { 0. });
    add("maxSpeed", motion.key("speed").unwrap_or(&limit));
    add("onCamera", &Value::Bool(true));
    add("pickUpGate", &Value::Bool(age >= delay));
    add("pickWait", &Value::Num(f64::from((delay - age).max(0))));
    let inside = list(get(data, "followInside")).iter().map(|v| reference(v, "fighter")).collect();
    add("inside", &Value::obj(vec![("set".into(), Value::List(inside))]));
    let hidden = get(data, "followHidden");
    assert!(matches!(hidden, Value::Bool(_)));
    add("meshVis", &Value::Str(if *hidden == Value::Bool(true) { "hidden" } else { "all" }.into()));
    add("tennisBall", get(data, "serve"));
}

fn pilot(data: &Obj, age: f64, at: &str, mut add: impl FnMut(&str, &Value)) {
    let pilot = state(data, "pilotState", "sphereAt expiresAt ownerOver reflected hit blocker packet", at);
    for (from, to) in [
        ("expiresAt", "endAge"),
        ("ownerOver", "ownerOver"),
        ("reflected", "hasBeenReflected"),
        ("packet", "boxDamage"),
    ] {
        add(to, get(pilot, from));
    }
    for (from, to) in [("hit", "hitActor"), ("blocker", "blockingActor")] {
        add(to, pilot.get(from).unwrap_or(&Value::Null));
    }
    let sphere = get(pilot, "sphereAt");
    check(&Value::Num(f64::from(latent_frames(0.1))), sphere, at, "sphere delay");
    for (key, t) in [("overlapOn", 0.1), ("accelGate", 0.4), ("hitSelfGate", 1.)] {
        add(key, &Value::Bool(age >= f64::from(latent_frames(t))));
    }
    add("shouldSpawnJerry", &Value::Bool(true));
    add("endPlayed", get(data, "endedLocal"));
    add("jerrySpawned", get(data, "endedLocal"));
}

fn volley(data: &Obj, at: &str, mut add: impl FnMut(&str, &Value)) {
    let volley = state(data, "volleyState", "receiver reflected returning bounces hitScale overlaps", at);
    add("jerry", volley.get("receiver").unwrap_or(&Value::Null));
    for (from, to) in [
        ("reflected", "isReflected"),
        ("returning", "doOnceClosed"),
        ("bounces", "bounceNumber"),
        ("hitScale", "hitRel"),
    ] {
        add(to, get(volley, from));
    }
    let ids = list(get(volley, "overlaps")).iter().map(|v| reference(v, "actors")).collect();
    add("overJerry", &Value::List(ids));
}

// The guest counts remaining allowed bounces, the native class counts
// completed ones. Its two closed deadlines use -1 instead of zero.
fn flight(data: &Obj, role: usize, at: &str, mut add: impl FnMut(&str, &Value)) {
    let words = list(get(data, "words"));
    let left = integer(&words[7]);
    let limit = integer(&words[24]);
    assert!(limit > 0 && (0..=limit).contains(&left), "{at}: invalid flight bounce count");
    add("bounceGate", &Value::Bool(flag(&words[6])));
    add("bounces", &Value::Num(f64::from(limit - left)));
    add("reflected", &Value::Bool(flag(&words[8])));
    add("lifeOnce", &Value::Bool(flag(&words[29])));
    for (name, i, scale) in [("gateAt", 25, 6.), ("gravAt", 27, 4.)] {
        let t = integer(&words[i]);
        assert!(t >= 0, "{at}: negative flight deadline");
        if t > 0 {
            assert_eq!(bits(&words[i + 1]), scale, "{at}: pending gravity");
        }
        add(name, &Value::Num(f64::from(if t == 0 { -1 } else { t })));
    }
    let spread = get(data, "spread");
    assert_eq!(get(data, "child"), &Value::Bool(role == 8), "{at}: split child");
    assert!(role != 8 || *spread == Value::Bool(false), "{at}: recursive split");
    add("hasSplit", &Value::Bool(role == 8 || *spread == Value::Bool(true)));
    add("stopDetonateOnDeath", spread);
    add("blocking", &list(get(data, "refs"))[3]);
    add("endDone", get(data, "endedLocal"));
}

fn relay(data: &Obj, role: usize, at: &str, seen: &mut BTreeSet<(usize, String)>, mut add: impl FnMut(&str, &Value)) {
    let relay = state(data, "relayState", "expiry pause reflectSound aimDown handler charged over hit missing", at);
    add("lifeSpanAt", get(relay, "expiry"));
    add("exploded", get(data, "blasted"));
    add("reflected", &Value::Bool(flag(&list(get(data, "words"))[30])));
    add("blockingActor", &list(get(data, "refs"))[3]);
    if role == 4 {
        add("arcResume", get(relay, "pause"));
        add("shouldSpawnJerry", &Value::Bool(true));
        for key in ["aimDown", "handler", "missing", "hit", "reflectSound"] {
            seen.insert((role, format!("package.relayState.{key}")));
        }
        assert!(relay.get("charged").is_none() && list(get(relay, "over")).is_empty(), "{at}: unexpected charged shot");
        return;
    }
    assert_eq!(get(relay, "pause"), &Value::Num(0.), "{at}: unexpected arc pause");
    for (from, to) in
        [("aimDown", "aimDown"), ("handler", "handlerHit"), ("missing", "noJerry"), ("reflectSound", "reflectSound")]
    {
        add(to, get(relay, from));
    }
    add("hitActor", relay.get("hit").unwrap_or(&Value::Null));
    add("jerry", data.get("homeTarget").unwrap_or(&Value::Null));
    add("varHit", relay.get("charged").unwrap_or(&Value::Null));
    add("bigHit", &Value::Bool(relay.get("charged").is_some()));
    let over = list(get(relay, "over"))
        .iter()
        .map(|pair| {
            let [seq, index] = list(pair) else { panic!("{at}: invalid component key") };
            let index = integer(index);
            assert!(matches!(index, 0 | 1), "{at}: unknown component {index}");
            Value::Num(f64::from(integer(seq)) * 2. + f64::from(index))
        })
        .collect();
    add("overJerry", &Value::List(over));
}

// Rename the exact private keys that have a simulator equivalent. Check for
// collisions before adding each one. The native actor id, order, owner,
// motion, age, hits and the world's spawn sequence are compared by the frame.
fn normalize(
    native: &Value,
    local: &mut Value,
    role: usize,
    owner: f64,
    shot_age: Option<f64>,
    seen: &mut BTreeSet<(usize, String)>,
    at: &str,
) -> Value {
    let Value::Obj(data) = local else { panic!("{at}: missing actor rest") };
    let Value::Obj(original) = native else { panic!("{at}: missing native actor rest") };
    assert_eq!(data.get("role"), Some(&Value::Num(f64::from(u8::try_from(role).unwrap()))), "{at}: role");
    let creator = Value::obj(vec![("ref".into(), Value::Str("fighter".into())), ("id".into(), Value::Num(owner))]);
    // Reflection can transfer ownership. Check the original spawner and the
    // current owner independently wherever the native record carries both.
    let creator_key = match role {
        0 => Some("tom"),
        1 | 4 => Some("spawnOwner"),
        2 | 3 => Some("instigatingTom"),
        _ => None,
    };
    if creator_key.is_none() {
        check(&creator, get(data, "creator"), at, "creator");
    }
    let mut keys = mvs_trace::Obj::default();
    let mut add = |name: &str, value: &Value| {
        assert!(keys.get(name).is_none(), "{at}: duplicate {name}");
        keys.insert(name.to_owned(), value.clone());
    };
    if let Some(key) = creator_key {
        add(key, get(data, "creator"));
    }
    match role {
        0 => {
            let words = list(get(data, "words"));
            assert!(flag(&words[9]), "{at}: cork not armed");
            add("popped", &Value::Bool(flag(&words[10])));
            assert_eq!(integer(&words[11]), 0, "{at}: unconsumed return lifetime");
        }
        1 => pilot(data, shot_age.expect("projectile age"), at, &mut add),
        2 | 3 => volley(data, at, &mut add),
        4 | 5 => relay(data, role, at, seen, &mut add),
        7 | 8 => flight(data, role, at, &mut add),
        10 | 11 => companion_body(data, at, seen, role, &mut add),
        _ => {}
    }
    for (name, value) in data.entries() {
        let name = match (role, name.as_str()) {
            (_, "role" | "creator") => continue,
            (1, "pilotState" | "endedLocal")
            | (2 | 3, "volleyState")
            | (4 | 5, "relayState" | "blasted")
            | (7 | 8, "child" | "spread" | "endedLocal")
            | (10 | 11, "strikeState" | "lifeState" | "serve" | "followHidden" | "followInside") => continue,
            (9 | 12 | 13, "serve" | "racket" | "followHidden") => {
                assert_eq!(value, &Value::Bool(false), "{at}: unexpected {name} on role {role}");
                continue;
            }
            (4 | 9 | 12, "words") => {
                let paused = role == 4 && integer(get(data, "relayState").key("pause").expect("pause")) > 0;
                steering(role, value, paused, &mut add);
                seen.insert((role, "package.words (non-steering)".into()));
                continue;
            }
            (6 | 10 | 11, "conditions") => {
                let Value::List(flags) = value else { panic!("{at}: actor conditions") };
                let n = if role == 6 { 2 } else { 5 };
                assert_eq!(flags.len(), 8);
                assert!(flags[n..].iter().all(|v| *v == Value::Bool(false)), "{at}: unbound condition");
                add("conds", &Value::List(flags[..n].to_vec()));
                continue;
            }
            // The trap has its own double clock. The body's idle
            // clock is deliberately never advanced for hazards.
            (13, "blastAt") => {
                check(&Value::Num(f64::from(0.1_f32)), value, at, "unused body blast clock");
                continue;
            }
            (10..=13, "ageLocal") => "age",
            (10 | 11 | 13, "endedLocal") => "ended",
            (10 | 11, "carrier") => "following",
            (10 | 11, "bounces") => "bounceCount",
            (10 | 11, "followBounced") => "allyPickUpGate",
            (10 | 11, "followReturn") => "resetJerry",
            (10 | 11, "followRung") => "wasRungOut",
            (_, "motion" | "hazardState" | "tetherState") => {
                let Value::Obj(nested) = value else { panic!("{at}: missing {name}") };
                for (field, v) in nested.entries() {
                    let dest = match (role, name.as_str(), field.as_str()) {
                        (10 | 11, "motion", "prevNx" | "prevNy" | "sliding") => field.as_str(),
                        (10 | 11, "motion", "speed") => continue,
                        (10 | 11, "motion", "prevHit") => {
                            // Only the predicate prevHitTime < 1 is used by the next sweep.
                            let Value::Num(t) = get(original, "prevHitTime") else {
                                panic!("{at}: malformed previous hit")
                            };
                            assert_eq!(v, &Value::Bool(*t < 1.), "{at}: previous sweep");
                            continue;
                        }
                        (
                            9..=13,
                            "motion",
                            "speed" | "sliding" | "prevNx" | "prevNy" | "prevHit" | "platform" | "anchor",
                        ) => {
                            seen.insert((role, format!("package.motion.{field}")));
                            continue;
                        }
                        (6, "tetherState", "pull") => "bait",
                        (6, "tetherState", "bounced") => "hasBounced",
                        (6, "tetherState", "hp") => "lureHp",
                        (6, "tetherState", "refresh") => "refreshJerry",
                        (6, "tetherState", "activated") => "activateClosed",
                        (6, "tetherState", "gravityAt") => "gravAt",
                        (6, "tetherState", "mv") => "move",
                        (6, "tetherState", "cargo") => "pullingJerry",
                        (13, "hazardState", "lifetimePaused") => {
                            seen.insert((role, "package.hazardState.lifetimePaused".into()));
                            continue;
                        }
                        (13, "hazardState", "attached" | "noCollision") if *v == Value::Bool(false) => continue,
                        (13, "hazardState", "baitVisible") => "cheese",
                        (13, "hazardState", "armAt" | "timeoutAt") => {
                            let Some(Value::Num(age)) = data.get("ageLocal") else { panic!("{at}: hazard age") };
                            let Value::Num(due) = v else { panic!("{at}: hazard delay") };
                            let arm = field == "armAt";
                            if arm {
                                add("triggerGate", &Value::Bool(age >= due));
                            }
                            add(
                                if arm { "gateAt" } else { "lifeAt" },
                                &Value::Num(if age >= due { -1. } else { *due }),
                            );
                            continue;
                        }
                        (13, "hazardState", "gated") => {
                            add("hasHit", v);
                            "hitOnce"
                        }
                        (13, "hazardState", "baited") => {
                            let Value::Bool(bait) = v else { panic!("{at}: hazard bait") };
                            add("bait", &Value::Num(f64::from(u8::from(*bait))));
                            continue;
                        }
                        (13, "hazardState", "active") => "hitOn",
                        (13, "hazardState", "detonate") => "detonateAt",
                        (13, "hazardState", "off") => "hitOffAt",
                        (13, "hazardState", "destroy") => "destroyAt",
                        (13, "hazardState", "hitRadius") => "hitR",
                        (13, "hazardState", "over" | "once" | "hitTypes") => {
                            seen.insert((role, format!("package.hazardState.{field}")));
                            continue;
                        }
                        _ => field.as_str(),
                    };
                    add(dest, v);
                }
                if role == 6 && name == "tetherState" {
                    for (field, dest) in [("mv", "move"), ("cargo", "pullingJerry")] {
                        if nested.get(field).is_none() {
                            add(dest, &Value::Null);
                        }
                    }
                }
                if role == 13 && name == "hazardState" {
                    if nested.get("floor").is_none() {
                        add("floor", &Value::Null);
                    }
                    for (field, dest) in [("off", "hitOffAt"), ("destroy", "destroyAt"), ("detonate", "detonateAt")] {
                        if nested.get(field).is_none() {
                            add(dest, &Value::Num(-1.));
                        }
                    }
                }
                continue;
            }
            (_, key) => key,
        };
        if original.get(name).is_none() && package_private(role).split_whitespace().any(|key| key == name) {
            seen.insert((role, format!("package.{name}")));
        } else {
            add(name, value);
        }
    }
    if role >= 9 {
        add("p", &Value::obj(vec![("static".into(), Value::Str("object".into()))]));
    }
    if matches!(role, 10 | 11) && data.get("carrier").is_none() {
        add("following", &Value::Null);
    }
    if matches!(role, 2 | 3 | 5) && data.get("homeTarget").is_none() {
        add("homeTarget", &Value::Null);
    }
    let expected = original
        .entries()
        .iter()
        .filter(|(name, _)| {
            if keys.get(name).is_none() && native_private(role).split_whitespace().any(|key| key == name) {
                seen.insert((role, format!("native.{name}")));
                false
            } else {
                true
            }
        })
        .cloned()
        .collect();
    *local = Value::Obj(keys);
    Value::obj(expected)
}

// A graph's first property write copies its entire class defaults into p.
// Compare every shared key, including unchanged defaults. A key unique to
// either class must still match its own immutable declaration bit for bit.
fn setting(value: &mvs_data::Value) -> Value {
    use mvs_data::Value as Data;
    match value {
        Data::Null => Value::Null,
        Data::Bool(b) => Value::Bool(*b),
        Data::Num(n) => Value::Num(*n),
        Data::Str(s) => Value::Str(s.clone()),
        Data::Arr(a) => Value::List(a.iter().map(setting).collect()),
        Data::Obj(o) => Value::obj(o.iter().map(|(k, v)| (k.clone(), setting(v))).collect()),
        Data::F32s(a) => Value::List(a.iter().map(|&v| Value::Num(f64::from(v))).collect()),
    }
}

fn instance(
    role: usize,
    native: &mut Value,
    local: &mut Value,
    source: &mvs_data::Props,
    authored: &mvs_data::Props,
    seen: &mut BTreeSet<(usize, String)>,
    at: &str,
) {
    let (Value::Obj(a), Value::Obj(b)) = (native, local) else { panic!("{at}: malformed shot") };
    let (Value::Obj(p), Value::Obj(q)) = (get(a, "p"), get(b, "p")) else { panic!("{at}: malformed shot settings") };
    let static_p = |o: &Obj| o.len() == 1 && o.get("static") == Some(&Value::Str("object".into()));
    let both_static = static_p(p) && static_p(q);
    let aim = "AimDownProjectileMovement";
    let cork = role == 0;
    let aim_down = cork.then(|| {
        assert!(b.get("aimDown").is_none(), "{at}: duplicate aimDown");
        if static_p(q) { setting(&authored[aim]) } else { get(q, aim).clone() }
    });
    if !both_static {
        assert!(matches!(role, 0 | 6..=8), "{at}: unexpected property write for shot {role}");
        let left = if cork && static_p(p) {
            // The native cork stores this live flag separately. The package
            // writes the movement setting itself. No other change is implied.
            let mut props = Obj::new(source.iter().map(|(k, v)| (k.clone(), setting(v))).collect());
            props.insert(aim.into(), get(a, "aimDown").clone());
            props
        } else {
            p.clone()
        };
        assert!(!static_p(&left) && !static_p(q), "{at}: unmatched instance write");
        for key in source.keys() {
            assert!(left.get(key).is_some(), "{at}: native p.{key} removed");
        }
        for key in authored.keys() {
            assert!(q.get(key).is_some(), "{at}: package p.{key} removed");
        }
        let mut right = Obj::default();
        for (key, value) in q.entries() {
            if left.get(key).is_none() {
                let allowed = match role {
                    0 => "@supply_hit @supply_impact @supply_return @supply_reflected",
                    6 => "@tether_close_audio @tether_impact_audio @tether_end_audio @tether_shock_fx @tether_end_fx",
                    7 | 8 => {
                        "@blasts @fuse_loop @fuse_bounce @fuse_impact @fuse_fx @fuse_scale @fuse_reflect_scale @spread_child @spread_launches"
                    }
                    _ => unreachable!(),
                };
                assert!(allowed.split_whitespace().any(|k| k == key), "{at}: unexpected package p.{key}");
                check(&setting(&authored[key]), value, at, key);
                seen.insert((role, format!("package.p.{key}")));
            } else {
                right.insert(key.clone(), value.clone());
            }
        }
        let mut shared = Obj::default();
        for (key, value) in left.entries() {
            if q.get(key).is_none() {
                // A missing dynamic setting cannot be explained by omitted
                // native graph defaults, even before its value changes.
                assert!(
                    !matches!(key.as_str(), "CanAimReflect" | "DestroyOnExitedArena?" | "AimDownProjectileMovement"),
                    "{at}: missing package p.{key}"
                );
                let default = source.get(key).unwrap_or_else(|| panic!("{at}: missing native p.{key} override"));
                check(&setting(default), value, at, key);
                seen.insert((role, format!("native.p.{key}")));
            } else {
                shared.insert(key.clone(), value.clone());
            }
        }
        a.insert("p".into(), Value::Obj(shared));
        b.insert("p".into(), Value::Obj(right));
    }
    if let Some(flag) = aim_down {
        b.insert("aimDown".into(), flag);
    }
}

// A reference to a body that left the arena becomes actors::actor_whole.
// Its flat record includes the class, owner reference, id and movement.
// Match only a complete body of the corresponding role and package. Reuse
// the live body's comparison; a plain reference on either side stays a diff.
fn nested(a: &Value, b: &Value, id: &str, seen: &mut BTreeSet<(usize, String)>, at: &str) -> Option<(Value, Value)> {
    match (a, b) {
        (Value::Obj(left), Value::Obj(right)) => {
            if let Some(Value::Str(cls)) = left.get("cls")
                && let Some(role) = ROLES.iter().position(|&s| s == cls)
                && role >= 9
                && left.get("ref").is_none()
                && matches!(left.get("dead"), Some(Value::Bool(_)))
                && matches!(left.get("id"), Some(Value::Num(_)))
                && let Some(owner) = left.get("owner")
            {
                let name = Value::Str(class(role, id));
                assert_eq!(right.get("cls"), Some(&name), "{at}: nested body {cls}");
                let Value::Num(owner) = reference(owner, "fighter") else { panic!("{at}: nested body owner") };
                let mut local = b.clone();
                let Value::Obj(mut expected) = normalize(a, &mut local, role, owner, None, seen, at) else {
                    unreachable!()
                };
                expected.insert("cls".into(), name);
                if matches!(role, 9 | 12) {
                    for key in ["vx", "vy"] {
                        assert!(expected.get(key).is_none());
                        expected.insert(key.into(), Value::Num(0.));
                    }
                }
                let expected = Value::Obj(expected);
                // Revisit matched fields after renaming, e.g. an inner hit set.
                return Some(nested(&expected, &local, id, seen, at).unwrap_or((expected, local)));
            }
            let mut out = None;
            for (key, x) in left.entries() {
                if let Some(y) = right.get(key)
                    && let Some((u, v)) = nested(x, y, id, seen, at)
                {
                    let (l, r) = out.get_or_insert_with(|| (left.clone(), right.clone()));
                    l.insert(key.clone(), u);
                    r.insert(key.clone(), v);
                }
            }
            out.map(|(l, r)| (Value::Obj(l), Value::Obj(r)))
        }
        (Value::List(left), Value::List(right)) => {
            let mut out = None;
            for (i, (x, y)) in left.iter().zip(right).enumerate() {
                if let Some((u, v)) = nested(x, y, id, seen, at) {
                    let (l, r) = out.get_or_insert_with(|| (left.clone(), right.clone()));
                    l[i] = u;
                    r[i] = v;
                }
            }
            out.map(|(l, r)| (Value::List(l), Value::List(r)))
        }
        _ => None,
    }
}

fn gone_bodies(left: &mut Frame, right: &mut Frame, id: &str, seen: &mut BTreeSet<(usize, String)>, at: &str) {
    let mut visit = |a: &mut Value, b: &mut Value| {
        if let Some((u, v)) = nested(a, b, id, seen, at) {
            *a = u;
            *b = v;
        }
    };
    let (a, b) = (&mut left.world, &mut right.world);
    for (x, y) in a.actors.iter_mut().zip(&mut b.actors) {
        visit(&mut x.rest, &mut y.rest);
        for (u, v) in x.hit_actors.iter_mut().zip(&mut y.hit_actors) {
            visit(u, v);
        }
    }
    for (x, y) in a.projectiles.iter_mut().zip(&mut b.projectiles) {
        visit(&mut x.rest, &mut y.rest);
        for (u, v) in x.hit_actors.iter_mut().zip(&mut y.hit_actors) {
            visit(u, v);
        }
    }
    for (x, y) in a.fighters.iter_mut().zip(&mut b.fighters) {
        visit(&mut x.rest, &mut y.rest);
    }
    for (x, y) in a.frame_hits.iter_mut().zip(&mut b.frame_hits) {
        visit(x, y);
    }
    visit(&mut a.rest, &mut b.rest);
}

pub(super) fn compare(
    case: &Case,
    (id, source): (&str, &mvs_data::CharData),
    native: &Frame,
    local: &Frame,
    w: &World,
    seen: &mut BTreeSet<(usize, String)>,
    at: &str,
) {
    assert_eq!(source.key, "tomandjerry");
    let mut left = native.clone();
    let mut right = local.clone();
    for &(slot, _, _) in case.players {
        let at = format!("{at} slot {slot}");
        let expected = &mut left.world.fighters[slot];
        let actual = &right.world.fighters[slot];
        assert_eq!(expected.character, "tomandjerry", "{at}");
        assert_eq!(actual.character, id, "{at}");
        expected.character = id.into();
        let CharRecord::TomAndJerry(s) = std::mem::take(&mut expected.state) else { panic!("{at}: native state") };
        let slots = fighter(&s, local, w, slot, &at);
        let Value::Obj(rest) = &mut expected.rest else { panic!("{at}: fighter rest") };
        assert!(rest.get("packageSlots").is_none());
        rest.insert("packageSlots".into(), Value::List(slots.into_iter().map(|n| Value::Num(f64::from(n))).collect()));
    }
    // The local grant also remembers who gave it. The recordings have
    // exactly one possible partner, so assert that extra reference too.
    for (slot, f) in left.world.fighters.iter_mut().enumerate() {
        for b in &mut f.buffs {
            if b.class != "Buff_Cheese_C" {
                continue;
            }
            let mut teammates =
                case.players.iter().map(|p| p.0).filter(|&i| i != slot && native.world.fighters[i].team == f.team);
            let owner = teammates.next().expect("ally who granted the bonus");
            assert!(teammates.next().is_none(), "{at}: ambiguous sender");
            let Value::Obj(ext) = &mut b.ext else { panic!("{at}: ally grant") };
            assert!(ext.get("sender").is_none());
            ext.insert(
                "sender".into(),
                Value::Obj(Obj::new(vec![
                    ("id".into(), Value::Num(owner as f64)),
                    ("ref".into(), Value::Str("fighter".into())),
                ])),
            );
        }
    }
    for ev in &mut left.world.events {
        if ev.kind == "popText" && ev.fields.get("kind") == Some(&Value::Str("tjCheese".into())) {
            // The HUD selects a queued label by stack count on the native
            // path. Reconstruct the exact parameters it would have displayed.
            let key = match ev.fields.get("stacks") {
                Some(Value::Num(0.)) => "07DD8CEB405E51012D83F59BCC90C331",
                Some(Value::Num(2.)) => "32E15E3246812A63326477BE9959BC7B",
                other => panic!("{at}: unexpected ally label {other:?}"),
            };
            assert!(ev.fields.get("params").is_none());
            ev.fields.insert("kind".into(), Value::Str("notifyText".into()));
            ev.fields.insert("stacks".into(), Value::Num(0.));
            ev.fields.insert(
                "params".into(),
                Value::obj(vec![
                    ("Color".into(), Value::obj(["A", "B", "G", "R"].map(|k| (k.into(), Value::Num(1.))).into())),
                    ("Delay".into(), Value::Num(0.)),
                    ("Justification".into(), Value::Num(1.)),
                    ("Lifetime".into(), Value::Num(0.5)),
                    (
                        "Location".into(),
                        Value::obj(vec![
                            ("X".into(), Value::Num(0.)),
                            ("Y".into(), Value::Num(0.)),
                            ("Z".into(), Value::Num(200.)),
                        ]),
                    ),
                    ("Queued".into(), Value::Bool(true)),
                    ("Scale".into(), Value::Num(1.)),
                    ("Space".into(), Value::Num(3.)),
                    ("Text".into(), Value::obj(vec![("Key".into(), Value::Str(key.into()))])),
                ]),
            );
        }
        if ev.kind == "tjPoof" {
            // The cooldown's visual uses a shared death event on the package.
            // Compare the same cue in the same position in the event stream.
            ev.kind = "projectileDeath".into();
            ev.fields.insert("cls".into(), Value::Str("jerrymesh".into()));
            ev.fields.insert("vfx".into(), Value::Str("PS_TomJerryPoof00".into()));
            ev.fields.insert("ox".into(), Value::Num(0.));
            ev.fields.insert("rot".into(), Value::List(vec![Value::Num(0.); 3]));
        }
    }
    for (a, b) in left.world.actors.iter_mut().zip(&mut right.world.actors) {
        if let Some(role) = ROLES.iter().position(|&s| a.class == s) {
            assert!(role >= 9, "{at}: shot in world actors");
            assert_eq!(b.class, class(role, id), "{at}: body {}", a.id);
            if matches!(role, 9 | 12) {
                // Native aiming guides have no velocity. A moving guide still fails.
                assert!(a.vx.is_none() && a.vy.is_none());
                (a.vx, a.vy) = (Some(0.), Some(0.));
            }
            a.rest = normalize(&a.rest, &mut b.rest, role, a.owner, None, seen, at);
        }
    }
    for (a, b) in left.world.projectiles.iter_mut().zip(&mut right.world.projectiles) {
        if let Some(role) = ROLES.iter().position(|&s| a.class == s) {
            assert!(role < 9, "{at}: body in projectiles");
            assert_eq!(b.class, class(role, id), "{at}: shot {}", a.id);
            let defaults = &source.fighter.actors.as_ref().unwrap()[&a.class].p;
            let authored = &w.data.chars[id].fighter.actors.as_ref().unwrap()[&b.class].p;
            instance(role, &mut a.rest, &mut b.rest, defaults, authored, seen, at);
            a.rest = normalize(&a.rest, &mut b.rest, role, a.owner, Some(b.age), seen, at);
        }
    }
    if !w.actors.gone_actors.is_empty() {
        gone_bodies(&mut left, &mut right, id, seen, at);
    }
    let failures: Vec<_> = diff_frames(&left, &right).into_iter().filter(|d| !alias(d, id)).take(12).collect();
    assert!(failures.is_empty(), "{at}: {failures:#?}\nUnsupported actor fields so far: {seen:?}");
}

#[test]
#[should_panic(expected = "nested body")]
fn equal_native_class_is_not_a_package_body() {
    let v = Value::List(vec![Value::obj(vec![
        ("cls".into(), Value::Str(ROLES[10].into())),
        ("dead".into(), Value::Bool(true)),
        ("id".into(), Value::Num(44.)),
        ("owner".into(), Value::Null),
    ])]);
    let _ = nested(&v, &v, "mod.test.companion", &mut BTreeSet::new(), "gone");
}

#[test]
fn nested_gone_body_preserves_motion_and_hit_order() {
    let id = "mod.test.companion";
    let owner = Value::obj(vec![("ref".into(), Value::Str("fighter".into())), ("id".into(), Value::Num(0.))]);
    let row = |name: String| {
        Obj::new(vec![
            ("cls".into(), Value::Str(name)),
            ("owner".into(), owner.clone()),
            ("id".into(), Value::Num(18.)),
            ("dead".into(), Value::Bool(true)),
            ("x".into(), Value::Num(5.)),
            ("y".into(), Value::Num(9.)),
        ])
    };
    let mut a = row(ROLES[9].into());
    let mut b = row(class(9, id));
    a.insert("p".into(), Value::obj(vec![("static".into(), Value::Str("object".into()))]));
    for key in ["aimDirection", "aimX", "aimY"] {
        a.insert(key.into(), Value::Num(0.));
    }
    b.insert("creator".into(), owner.clone());
    b.insert("role".into(), Value::Num(9.));
    b.insert("words".into(), Value::List(vec![Value::Num(0.); 32]));
    b.insert("vx".into(), Value::Num(0.));
    b.insert("vy".into(), Value::Num(7.));
    let hits = |body| Value::obj(vec![("hits".into(), Value::List(vec![owner.clone(), Value::Obj(body)]))]);
    let (x, y) = nested(&hits(a), &hits(b), id, &mut BTreeSet::new(), "gone").unwrap();
    let mut diffs = vec![];
    Value::diff(&x, &y, &mut String::new(), &mut diffs);
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].path, "hits[1].vy");
}

#[test]
fn own_properties_keep_shared_changes_and_only_drop_unchanged_private_defaults() {
    let source =
        [("CanAimReflect".into(), mvs_data::Value::Bool(true)), ("AttackID".into(), mvs_data::Value::Num(-1.))].into();
    let authored: mvs_data::Props = [
        ("CanAimReflect".into(), mvs_data::Value::Bool(true)),
        ("@fuse_loop".into(), mvs_data::Value::Str("cue".into())),
    ]
    .into();
    let mut a = Value::obj(vec![(
        "p".into(),
        Value::obj(vec![("CanAimReflect".into(), Value::Bool(false)), ("AttackID".into(), Value::Num(-1.))]),
    )]);
    let mut b = Value::obj(vec![("p".into(), setting(&mvs_data::Value::Obj(authored.clone())))]);
    let mut seen = BTreeSet::new();
    instance(7, &mut a, &mut b, &source, &authored, &mut seen, "properties");
    let mut diffs = vec![];
    Value::diff(&a, &b, &mut String::new(), &mut diffs);
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].path, "p.CanAimReflect");
    assert_eq!(seen, BTreeSet::from([(7, "native.p.AttackID".into()), (7, "package.p.@fuse_loop".into())]));
}

#[test]
#[should_panic(expected = "AttackID")]
fn private_property_must_match_its_declaration() {
    let mut a = Value::obj(vec![("p".into(), Value::obj(vec![("AttackID".into(), Value::Num(2.))]))]);
    let mut b = Value::obj(vec![("p".into(), Value::Obj(Obj::default()))]);
    let source = [("AttackID".into(), mvs_data::Value::Num(-1.))].into();
    instance(7, &mut a, &mut b, &source, &Default::default(), &mut BTreeSet::new(), "properties");
}

#[test]
fn cork_aim_is_compared_when_the_package_owns_the_effective_property() {
    let base: mvs_data::Props = [("AimDownProjectileMovement".into(), mvs_data::Value::Bool(true))].into();
    let mut a = Value::obj(vec![
        ("p".into(), Value::obj(vec![("static".into(), Value::Str("object".into()))])),
        ("aimDown".into(), Value::Bool(false)),
    ]);
    let mut b =
        Value::obj(vec![("p".into(), Value::obj(vec![("AimDownProjectileMovement".into(), Value::Bool(false))]))]);
    instance(0, &mut a, &mut b, &base, &base, &mut BTreeSet::new(), "properties");
    assert_eq!(a, b);
}

#[test]
fn aliases_require_the_exact_role_owner_and_field() {
    let id = "mod.test.companion";
    let mut d = Difference {
        path: "world.actors[3].class".into(),
        expected: ROLES[10].to_owned().show(),
        actual: class(10, id).show(),
    };
    assert!(alias(&d, id));
    assert!(!alias(&d, "mod.test.another"));
    d.actual = class(11, id).show();
    assert!(!alias(&d, id));
    d.actual = class(10, id).show();
    d.path = "world.actors[3].rest.hit.class".into();
    assert!(!alias(&d, id));
    d.path = "world.fighters[0].rest.aimer.p.ActorClass".into();
    assert!(!alias(&d, id));
    d.expected = ROLES[6].to_owned().show();
    d.actual = class(6, id).show();
    assert!(alias(&d, id));
    assert!(!alias(&d, "mod.test.another"));
}

#[test]
fn actor_clock_unknown_keys_and_shared_private_keys_still_compare() {
    let mut words = vec![Value::Num(0.); 32];
    words[20] = Value::Num(f64::from(1f32.to_bits().cast_signed()));
    words[22] = Value::Num(f64::from(0.125f32.to_bits().cast_signed()));
    let mut local = Value::obj(vec![
        ("role".into(), Value::Num(4.)),
        (
            "creator".into(),
            Value::obj(vec![("ref".into(), Value::Str("fighter".into())), ("id".into(), Value::Num(0.))]),
        ),
        ("words".into(), Value::List(words)),
        ("refs".into(), Value::List(vec![Value::Null; 4])),
        (
            "relayState".into(),
            Value::obj(vec![
                ("expiry".into(), Value::Num(88.)),
                ("pause".into(), Value::Num(0.)),
                ("over".into(), Value::List(vec![])),
            ]),
        ),
        ("blasted".into(), Value::Bool(false)),
        ("origin".into(), Value::Bool(true)),
    ]);
    let native = Value::obj(vec![
        (
            "spawnOwner".into(),
            Value::obj(vec![("ref".into(), Value::Str("fighter".into())), ("id".into(), Value::Num(0.))]),
        ),
        ("lifeSpanAt".into(), Value::Num(88.)),
        ("reflected".into(), Value::Bool(false)),
        ("shouldSpawnJerry".into(), Value::Bool(true)),
        ("arcResume".into(), Value::Num(0.)),
        ("blockingActor".into(), Value::Null),
        ("arcPos".into(), Value::Num(0.25)),
        ("arcOn".into(), Value::Bool(true)),
        ("facingLeft".into(), Value::Bool(false)),
        ("exploded".into(), Value::Bool(true)),
        ("unexpected".into(), Value::Num(1.)),
        ("origin".into(), Value::Bool(false)),
    ]);
    let left = normalize(&native, &mut local, 4, 0., Some(1.), &mut BTreeSet::new(), "shot");
    let mut diffs = Vec::new();
    Value::diff(&left, &local, &mut String::new(), &mut diffs);
    assert_eq!(
        diffs.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(),
        ["arcPos", "exploded", "origin", "unexpected"]
    );
}

#[test]
fn live_body_ammo_and_delayed_launch_compare_in_native_units() {
    let mut native = TomAndJerryRecord { cork_ammo: 2., ..Default::default() };
    native.champagne.actor_id = 5.;
    native.champagne.gate_left = 6.;
    native.champagne.queued_facing = true;
    native.champagne.start_time = 0.125;
    let mut words = vec![Value::Num(0.); 32];
    words[9] = Value::Num(2.);
    words[10] = Value::Num(6.);
    words[11] = Value::Num(-1.);
    words[12] = Value::Num(f64::from(0.125f32.to_bits().cast_signed()));
    let body = mvs_trace::ActorRecord {
        id: 5.,
        rest: Value::obj(vec![("words".into(), Value::List(words))]),
        ..Default::default()
    };
    supply(&native, &body, "live");
}

#[test]
fn remaining_bounces_and_both_gravity_deadlines_compare() {
    let mut words = vec![Value::Num(0.); 32];
    for (i, n) in [(6, 1), (7, 2), (8, 1), (24, 3), (27, 45), (28, 4f32.to_bits().cast_signed()), (29, 1)] {
        words[i] = Value::Num(f64::from(n));
    }
    let Value::Obj(data) = Value::obj(vec![
        ("words".into(), Value::List(words)),
        ("refs".into(), Value::List(vec![Value::Null; 4])),
        ("child".into(), Value::Bool(true)),
        ("spread".into(), Value::Bool(false)),
        ("endedLocal".into(), Value::Bool(false)),
    ]) else {
        unreachable!()
    };
    let mut out = Obj::default();
    flight(&data, 8, "flight", |k, v| out.insert(k.to_owned(), v.clone()));
    for (key, n) in [("bounces", 1.), ("gateAt", -1.), ("gravAt", 45.)] {
        assert_eq!(get(&out, key), &Value::Num(n));
    }
    for key in ["bounceGate", "reflected", "lifeOnce", "hasSplit"] {
        assert_eq!(get(&out, key), &Value::Bool(true));
    }
    for key in ["endDone", "stopDetonateOnDeath"] {
        assert_eq!(get(&out, key), &Value::Bool(false));
    }
}

#[test]
#[ignore = "requires the developer store and three native Tom and Jerry recordings"]
fn recorded_companion_shaggy() {
    replay_case(&CASES[0]);
}

#[test]
#[ignore = "requires the developer store and native Tom and Jerry recordings"]
fn recorded_companion_combat() {
    replay_case(&CASES[1]);
}

#[test]
#[ignore = "requires the developer store and native Tom and Jerry recordings"]
fn recorded_companion_teams() {
    replay_case(&CASES[2]);
}

fn replay_case(case: &Case) {
    const WINDOW: usize = 12;
    let store = Store::open(mvs_store::dev_store_dir()).expect("developer store");
    let source = mvs_data::char_data(&store, "tomandjerry").unwrap();
    let def = candidate(&source);
    let id = &def.data().key;
    eprintln!("Native private fields with no package equivalent: {PRIVATE_PAWN}");
    {
        let name = case.name;
        let mut native = Native::open(&store, case);
        let mut w = new_world(&native, case, &store, &def);
        let book = Book::new(&w.data);
        let rewind_book = Book::new(&w.data);
        let mut seen = BTreeSet::new();
        let left = frame_of(&native.world, &native.book, &[], &native.world.events);
        let right = frame_of(&w, &book, &[], &w.events);
        for r in [&left, &right, &frame_of(&w, &rewind_book, &[], &w.events)] {
            assert!(
                r.unmapped.is_empty() && r.unrecorded.is_empty(),
                "{name} setup: {:?} {:?}",
                r.unmapped,
                r.unrecorded
            );
        }
        compare(case, (id, &source), &left.frame, &right.frame, &w, &mut seen, &format!("{name} setup"));
        let mut rewind = w.clone();
        let mut saved = Vec::with_capacity(WINDOW);
        let mut calls = vec![[0_i32; 2]; w.players.len()];
        native.replay(|tick, _, inputs, verified| {
            let at = format!("{name} tick {tick}");
            w.step(inputs);
            let written = frame_of(&w, &book, inputs, &w.events);
            super::assert_mapping(name, tick, verified, &written);
            for &(slot, _, _) in case.players {
                let f = w.players[slot];
                let s = script::inspect(&w, f).expect("live guest");
                assert!(!s.disabled && s.strikes == 0 && s.notice.is_none(), "{at} slot {slot}: {:?}", s.notice);
                assert_eq!(script::clock(&w, f), [-1, 0, 0, 0], "{at} slot {slot}: unexpected script clock");
                for (i, n) in calls[slot].iter_mut().enumerate() {
                    *n = (*n).max(s.words[i]);
                }
            }
            compare(case, (id, &source), verified, &written.frame, &w, &mut seen, &at);
            saved.push((inputs.to_vec(), hash_of(&w), written.frame));
            w.events.clear();
            if saved.len() == WINDOW || tick + 1 == case.ticks {
                let start = tick + 1 - saved.len();
                for (offset, (inputs, hash, frame)) in saved.drain(..).enumerate() {
                    let i = start + offset;
                    rewind.step(&inputs);
                    assert_eq!(hash, hash_of(&rewind), "{name} rewind tick {i}: state");
                    let replayed = frame_of(&rewind, &rewind_book, &inputs, &rewind.events);
                    super::assert_mapping(name, i, &frame, &replayed);
                    check(&frame, &replayed.frame, &format!("{name} rewind tick {i}"), "frame");
                    rewind.events.clear();
                }
                rewind.clone_from(&w);
            }
        });
        for &(slot, _, _) in case.players {
            assert!(
                calls[slot].iter().all(|&n| n > 0),
                "{name} slot {slot}: missing control or actor callback {calls:?}"
            );
        }
        eprintln!(
            "{name}: {} ticks and rewind, callback maxima {calls:?}, unsupported actor fields {seen:?}",
            case.ticks
        );
    }
}
