//! Compare the real loader's fighter against its source at setup and on every tick.
//! The recording supplies inputs and checks the native side independently.
#![cfg(feature = "package-parity")]

#[path = "package_parity/common.rs"]
mod common;
#[path = "package_parity/expiry.rs"]
mod expiry;
#[path = "package_parity/feedback.rs"]
mod feedback;
#[path = "package_parity/rows.rs"]
mod rows;
#[path = "package_parity/size.rs"]
mod size;
#[path = "package_parity/validation.rs"]
mod validation;

use common::candidate;
use mvs_sim::chars::CharState;
use mvs_sim::package::lab_world;
use mvs_sim::state::hash_of;
use mvs_sim::{InputState, World};
use mvs_sim_trace::{Book, TRACE_STAGE, Written, frame_of, input_of, load_map, run, setup_of};
use mvs_trace::{CharRecord, Difference, Frame, Trace, Value, diff_frames};
use std::sync::Arc;

const ID: &str = "mod.test.parity";

/// Book indexes owners by name. In a mirror match the first fighter in the data
/// would otherwise silently supply both fighters' notify identities and sections.
pub fn package_book(w: &World) -> Book {
    let mut data = (*w.data).clone();
    let index = data.chars.get_index_of(ID).expect("package in match");
    let original = Book::new(&data);
    data.chars.move_index(index, 0);
    let book = Book::new(&data);
    for owner in &book.char_owners[ID] {
        assert_eq!(original.notifies.get(owner), book.notifies.get(owner), "{owner}: ambiguous notify identities");
        if let Some(m) = book.montages.get(owner) {
            let other = &original.montages[owner];
            assert_eq!(m.blend_in.to_bits(), other.blend_in.to_bits(), "{owner}: ambiguous blend");
            assert_eq!(m.sections, other.sections, "{owner}: ambiguous sections");
        }
    }
    book
}

/// Exact pairs only. Trace strings include quotes. No substring replacement
/// in a key, diagnostic or compound value, and no skipped event classes.
fn local_name(d: &Difference) -> bool {
    fn quoted(s: &str) -> Option<&str> {
        s.strip_prefix('"')?.strip_suffix('"')
    }
    let (Some(native), Some(local)) = (quoted(&d.expected), quoted(&d.actual)) else { return false };
    let path = d.path.as_str();
    if path == "world.actors[0].rest.hit.OnHitEffectOverride" {
        return (native, local) == ("PS_ShaggyRageImpact", "@hit.PS_ShaggyRageImpact");
    }
    if path.starts_with("world.events[") && path.ends_with("]<hitVfx>.override") {
        return matches!(
            (native, local),
            ("PS_ShaggyRageImpact", "@hit.PS_ShaggyRageImpact") | ("PS_HitImpact_Big", "@hit.PS_HitImpact_Big")
        );
    }
    if path == "world.fighters[0].buffs[0].class" {
        return (native, local) == ("Buff_Shaggy_ExtraHungry_C", "@fast_charge");
    }
    if path == "world.projectiles[0].rest.elem.buffs[0].cls" {
        return (native, local) == ("Buff_ShaggyRageSandwichSize_C", "@size");
    }
    let actor_field = matches!(
        path,
        "world.actors[0].class"
            | "world.projectiles[0].class"
            | "world.fighters[0].rest.spawnRequests[0].cls"
            | "world.fighters[0].attack_decay[0]"
            | "world.fighters[1].combo_res_map[0].key"
    ) || (path.starts_with("world.events[")
        && (path.ends_with("]<projectileDeath>.cls") || path.ends_with("]<shockwaveVfx>.cls")));
    if !actor_field {
        return false;
    }
    matches!(
        (native, local),
        ("ShaggySandwichProjectile_C", "@throw#mod.test.parity")
            | ("ShaggyRageSandwichProjectile_C", "@heavy#mod.test.parity")
            | ("ShaggyShockwaveActor_C", "@wave#mod.test.parity")
            | ("Shaggy_AllyTeleportBurst_C", "@burst#mod.test.parity")
            | ("ScoobySnackBox_C", "@pickup#mod.test.parity")
    )
}

fn check_frames(expected: &Frame, actual: &Frame, case: &str, package: bool) {
    let differences = diff_frames(expected, actual);
    let failures: Vec<_> = differences.iter().filter(|d| !package || !local_name(d)).take(12).collect();
    assert!(failures.is_empty(), "{case}: {failures:#?}");
}

fn check_package(mut native: Written, package: Written, w: &World, case: &str) {
    assert!(native.unmapped.is_empty(), "{case}: {:?}", native.unmapped);
    assert_eq!(native.unmapped, package.unmapped, "{case}: trace writer gaps");
    assert!(native.unrecorded.is_empty(), "{case}: {:?}", native.unrecorded);
    assert_eq!(native.unrecorded, package.unrecorded, "{case}: unrecorded state");

    let expected = &mut native.frame.world.fighters[0];
    let actual = &package.frame.world.fighters[0];
    assert_eq!(expected.character, "shaggy", "{case}");
    assert_eq!(actual.character, ID, "{case}");
    expected.character = ID.to_owned();

    // Translate every native field to the package representation. Check the
    // graph's inputs directly too, including the clock while its layer is hidden.
    let CharRecord::Shaggy(mvs_trace::ShaggyRecord {
        rock,
        fighter,
        hold_pose,
        last_snack_spawn,
        rage_shirt_time,
        rage_shirt,
        kick_w,
        kick_mix,
    }) = std::mem::take(&mut expected.state)
    else {
        panic!("{case}: missing native state")
    };
    let f = w.fighter(w.players[0]);
    assert_eq!(fighter, f64::from(f.id), "{case}: state owner");
    assert_eq!(rock, f.pose.equipped.iter().any(|&n| w.names.str(n) == "rockmesh"), "{case}: equipment");
    let CharState::Package(values) = &f.cs else { panic!("{case}: missing package state") };
    let mut slots = [0_i32; 16];
    slots[0] = i32::from(hold_pose);
    if let Some(seconds) = last_snack_spawn {
        let time = f32::from_bits(values[1].cast_unsigned());
        assert_eq!(seconds.to_bits(), f64::from(time).to_bits(), "{case}: last snack spawn");
        slots[1] = values[1];
        slots[2] = 1;
    }
    let pose = mvs_sim::package::pose_layers(w, w.players[0]).expect("full simulation");
    let check = |field: &str, native: f64, value: f32| {
        assert_eq!(native.to_bits(), f64::from(value).to_bits(), "{case}: {field}");
        value.to_bits().cast_signed()
    };
    assert_eq!(pose.hold, hold_pose, "{case}: holding");
    slots[3] = check("additive clock", rage_shirt_time, pose.clock);
    check("visible additive", rage_shirt, pose.additive.unwrap_or(-1.));
    slots[4] = i32::from(rage_shirt >= 0.);
    slots[5] = check("ground weight", kick_w, pose.ground_weight);
    match (kick_mix, pose.mix) {
        (None, None) => {}
        (Some(k), Some((clip, time, weight))) => {
            assert_eq!(k.anim, w.names.str(clip), "{case}: alternate track");
            slots[6] = clip.0.cast_signed();
            slots[7] = check("alternate time", k.time, time);
            slots[8] = check("alternate weight", k.w, weight);
        }
        mix => panic!("{case}: alternate track mismatch {mix:?}"),
    }
    assert_eq!(slots, **values, "{case}: package slots");
    let Value::Obj(rest) = &mut expected.rest else { panic!("{case}: missing fighter rest") };
    assert!(rest.get("packageSlots").is_none());
    rest.insert("packageSlots".into(), Value::List(slots.into_iter().map(|n| Value::Num(f64::from(n))).collect()));
    check_frames(&native.frame, &package.frame, case, true);
}

/// Called before draining the events of each step, including the first
/// step's setup events. Each World keeps its own book for the whole case.
pub fn compare(
    native: &World,
    package: &World,
    native_book: &Book,
    package_book: &Book,
    inputs: &[InputState],
    case: &str,
) {
    check_package(
        frame_of(native, native_book, inputs, &native.events),
        frame_of(package, package_book, inputs, &package.events),
        package,
        case,
    );
}

#[test]
#[ignore = "requires the developer store and m4-flow Rust recording"]
fn recorded_match() {
    let path = run::baseline().dir.join("m4-flow.trace");
    let trace = Trace::read(&path).expect("m4-flow recording");
    let h = &trace.header;
    assert_eq!(h.name, "m4-flow");
    assert!(h.stop.contains("matchEnd") && h.stop.contains("travel") && !trace.is_empty());
    assert!(h.calls.is_empty());
    let mut setup = setup_of(&h.setup).unwrap();
    assert_eq!(setup.players.len(), 2);
    assert!(setup.players.iter().all(|p| !p.bot && p.character.as_deref() == Some("shaggy")));
    assert_eq!(h.world_seed, 5.0);
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).expect("developer store");
    let mut data = load_map(&store, &["shaggy"], h.stage.as_deref().unwrap_or(TRACE_STAGE)).unwrap();
    if store.kind(mvs_data::KIND).unwrap().has(mvs_data::path::BUFF_DEFAULTS) {
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    }
    let definition = candidate(&data.chars["shaggy"]);
    let mut native = World::new(Arc::new(data.clone()), 5, &setup).unwrap();
    setup.players[0].character = Some(ID.into());
    let mut package = lab_world(data, 5, &setup, &[definition]).unwrap();
    let nb = Book::new(&native.data);
    let pb = package_book(&package);
    let replay_book = package_book(&package);
    compare(&native, &package, &nb, &pb, &[], "m4-flow setup");
    frame_of(&package, &replay_book, &[], &package.events);

    // Rewind short stretches throughout the match. The replay book follows
    // the replay alone, so references to despawned actors survive a boundary.
    const WINDOW: usize = 12;
    for start in (0..trace.len()).step_by(WINDOW) {
        let mut replay = package.clone();
        let mut saved = Vec::with_capacity(WINDOW);
        for i in start..(start + WINDOW).min(trace.len()) {
            let case = format!("m4-flow frame {i}");
            let recorded = trace.frame(i).unwrap();
            let inputs: Vec<_> = recorded.inputs.iter().map(|r| input_of(r, &native, &nb)).collect();
            native.step(&inputs);
            package.step(&inputs);
            let left = frame_of(&native, &nb, &inputs, &native.events);
            let right = frame_of(&package, &pb, &inputs, &package.events);
            check_frames(&recorded, &left.frame, &format!("{case} native baseline"), false);
            saved.push((inputs, hash_of(&package), right.frame.clone()));
            check_package(left, right, &package, &case);
            native.events.clear();
            package.events.clear();
        }
        for (offset, (inputs, hash, frame)) in saved.into_iter().enumerate() {
            let case = format!("m4-flow rewind frame {}", start + offset);
            replay.step(&inputs);
            assert_eq!(hash, hash_of(&replay), "{case}");
            let replayed = frame_of(&replay, &replay_book, &inputs, &replay.events);
            assert!(replayed.unmapped.is_empty() && replayed.unrecorded.is_empty(), "{case}: trace writer gaps");
            check_frames(&frame, &replayed.frame, &case, false);
            replay.events.clear();
        }
    }
    assert!(native.flow.match_over && package.flow.match_over);
    eprintln!("m4-flow: {} frames through travel, including rewind", trace.len());
}
