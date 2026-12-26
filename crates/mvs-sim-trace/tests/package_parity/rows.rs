//! Each stored row has a distinct (table, button, direction, montage). Check
//! the lookup as well as the actual press, including the two directions of
//! moves that use one montage. No row or guard is removed to force a pick.
use super::{ID, candidate, compare, package_book};
use mvs_data::fighter::AttackEntry;
use mvs_sim::{
    InputState, MatchSetup, World,
    combat::{buffs::spawn_buff, defense::enable_rage},
    events::Event,
    fighter::{self, anim::stop_montage, control},
    input::{Btn, Dir, NO_INPUT},
    package::{Definition, lab_world},
    setup::{MatchPlayer, TeamStyle},
};
use mvs_sim_trace::Book;

const TABLES: [(&str, &str, usize); 4] = [
    ("NG", "AttacksNormalGround", 5),
    ("NA", "AttacksNormalAir", 5),
    ("SG", "AttacksSpecialGround", 12),
    ("SA", "AttacksSpecialAir", 12),
];

struct Row {
    code: String,
    table: &'static str,
    index: usize,
    attack: AttackEntry,
    empowered: bool,
}

impl Row {
    fn new(w: &World, group: usize, index: usize) -> Self {
        let (prefix, table, count) = TABLES[group];
        let mut rows = control::pawn_table(&w.data, w, w.players[0], table);
        assert_eq!(rows.len(), count, "{table}");
        Self { code: format!("{prefix}{}", index + 1), table, index, attack: rows.remove(index), empowered: false }
    }

    fn air(&self) -> bool {
        self.table.ends_with("Air")
    }

    fn guard(&self, class: &str) -> bool {
        self.attack.conditions.iter().flatten().any(|g| g == class)
    }

    fn direction(&self) -> Dir {
        control::dir_of(self.attack.required_direction_input).unwrap()
    }

    fn button(&self) -> Btn {
        match self.attack.required_button_input {
            0 => Btn::Attack,
            1 => Btn::Special,
            n => panic!("{} unexpected button {n}", self.code),
        }
    }

    fn builder(&self) -> bool {
        matches!(self.code.as_str(), "SG8" | "SG9" | "SA7" | "SA8")
    }

    fn equipment(&self) -> bool {
        self.code == "SG3"
    }

    fn ally(&self) -> bool {
        matches!(self.code.as_str(), "SG4" | "SA6")
    }

    fn prepare(&self, w: &mut World, package: bool) {
        let f = w.players[0];
        assert!(fighter::has_equipped(w, f, w.lit("rockmesh")), "initial equipment");
        if self.button() == Btn::Special && self.direction() == Dir::Down && !self.guard("RockEquippedCondition_C") {
            let tag = w.lit("RockMesh");
            fighter::unequip_object(w, f, tag);
        }
        if self.guard("IsExtraHungryPerk_C") {
            let perk = w.lit(if package { "@fast_charge" } else { "Buff_Shaggy_ExtraHungry_C" });
            assert!(spawn_buff(w, f, perk, 0., Some(1), Some(f), true, None).is_some());
        }
        if self.empowered || self.guard("RageCondition_C") {
            enable_rage(w, f, false);
            assert!(w.fighter(f).rage.rage_enabled);
        }
    }

    fn check_pick(&self, w: &World) {
        let f = w.players[0];
        assert_eq!(fighter::in_air(w, f), self.air(), "{}", self.code);
        let rows = control::pawn_table(&w.data, w, f, self.table);
        let matches = rows.iter().enumerate().filter(|(_, row)| {
            row.required_button_input == self.attack.required_button_input
                && row.required_direction_input == self.attack.required_direction_input
                && row.attack_montage == self.attack.attack_montage
        });
        assert!(matches.map(|(i, _)| i).eq([self.index]), "{} missing or ambiguous row", self.code);
        // The probe runs on a clone so the press still sees the initial guard state.
        let dir = self.direction();
        let picked = control::pick_attack(&mut w.clone(), f, self.button(), dir, dir, None)
            .unwrap_or_else(|| panic!("{} no eligible row", self.code));
        assert!(!picked.item);
        assert_eq!(w.names.str(picked.montage), self.attack.attack_montage, "{}", self.code);
    }

    fn check_started(&self, w: &World) {
        let a = w.fighter(w.players[0]);
        let key = w.lit(&self.attack.attack_montage);
        // Automatic branches can have already replaced the root at frame end.
        assert!(a.controls.recent_attacks.contains(&(self.button(), Some(key))), "{} failed to start", self.code);
    }

    fn inputs(&self, tick: usize, case: Case) -> [InputState; 3] {
        let mut inputs = [NO_INPUT; 3];
        let hold = if self.builder() && case == Case::Contact { 150 } else { 1 };
        if tick < hold {
            inputs[0] = InputState {
                attack: self.button() == Btn::Attack,
                special: self.button() == Btn::Special,
                atk_dir: Some(self.direction()),
                ..NO_INPUT
            };
        }
        inputs
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Case {
    Contact,
    Miss,
    Interrupt,
}

/// A spacer is chosen against the baseline alone. Both runs then receive
/// those exact starting positions, with no repositioning during playback.
#[derive(Clone, Copy, Debug)]
struct Placement {
    distance: f32,
    height: f32,
    target_height: f32,
}

impl Placement {
    fn place(self, row: &Row, w: &mut World) {
        let side = if row.direction() == Dir::Back { -1. } else { 1. };
        for (i, (x, y)) in [(0., self.height), (side * self.distance, self.target_height), (350., 0.)]
            .into_iter()
            .take(w.players.len())
            .enumerate()
        {
            let f = w.players[i];
            if y > 0. {
                fighter::set_grounded(w, f, false);
            }
            let body = &mut w.fighter_mut(f).body;
            body.x = x;
            body.prev_x = x;
            body.y += y;
            body.prev_y = body.y;
            body.facing_dir = if i == 0 { 1. } else { -side };
        }
    }
}

fn hit(w: &World) -> bool {
    w.events.iter().any(|e| matches!(e, Event::Hit { attacker: 0, victim: 1, .. }))
}

fn placement(row: &Row, case: Case, native: &World) -> Placement {
    let height = if row.air() { 260. } else { 0. };
    if case != Case::Contact || row.builder() || row.equipment() {
        return Placement { distance: if case == Case::Miss { -680. } else { 110. }, height, target_height: 0. };
    }
    let distance = if row.ally() { 400. } else { 115. };
    for (dy, other) in [(height, height), (height, 0.), (height, height + 160.), (height, height + 300.)] {
        for x in [distance, 55., 170., 240., 340., 440., 560., 680., 0., -60.] {
            let p = Placement { distance: x, height: dy, target_height: other };
            let mut probe = native.clone();
            p.place(row, &mut probe);
            for tick in 0..180 {
                probe.step(&row.inputs(tick, case)[..native.players.len()]);
                if hit(&probe) {
                    return p;
                }
                probe.events.clear();
            }
        }
    }
    panic!("{} no native hit found", row.code);
}

struct Pair {
    native: World,
    package: World,
}

impl Pair {
    fn new(data: &mvs_data::GameData, definition: &Definition, ally: bool) -> Self {
        let count = if ally { 3 } else { 2 };
        let mut setup = MatchSetup {
            players: vec![MatchPlayer { character: Some("shaggy".into()), ..Default::default() }; count],
            team_style: if ally { TeamStyle::TwoVsTwo } else { TeamStyle::OneVsOne },
            ..Default::default()
        };
        let mut native = World::new(data.clone().into(), 7, &setup).unwrap();
        setup.players[0].character = Some(ID.into());
        let mut package = lab_world(data.clone(), 7, &setup, std::slice::from_ref(definition)).unwrap();
        let books = (Book::new(&native.data), package_book(&package));
        let idle = [NO_INPUT; 3];
        let inputs = &idle[..count];
        compare(&native, &package, &books.0, &books.1, &[], "row setup");
        for _ in 0..90 {
            native.step(inputs);
            package.step(inputs);
            compare(&native, &package, &books.0, &books.1, inputs, "row warmup");
            native.events.clear();
            package.events.clear();
        }
        Self { native, package }
    }

    fn run(&self, row: &Row, case: Case) {
        let mut native = self.native.clone();
        let mut package = self.package.clone();
        let count = native.players.len();
        let label = format!("{} {:?} empowered={}", row.code, case, row.empowered);
        row.prepare(&mut native, false);
        row.prepare(&mut package, true);
        let p = placement(row, case, &native);
        for w in [&mut native, &mut package] {
            p.place(row, w);
            row.check_pick(w);
        }
        // The trace books cache references to dead actors. Never reuse them across cases.
        let books = (Book::new(&native.data), package_book(&package));
        compare(&native, &package, &books.0, &books.1, &[NO_INPUT; 3][..count], &label);
        let mut contact = false;
        let mut charged = false;
        let mut fallback = false;
        let mut actors = std::collections::BTreeSet::new();
        let mut equipped = false;
        let duration = if case == Case::Interrupt { 60 } else { 210 };
        let mut ring = mvs_sim::snapshot::SnapshotRing::new(1, &package);
        let mut window = Vec::with_capacity(12);
        let interrupt = |w: &mut World, tick: usize| {
            if tick == 1 && case == Case::Interrupt {
                let f = w.players[0];
                let uid = w.fighter(f).montages.montage.as_ref().expect("active before interrupt").montage.uid;
                stop_montage(w, f, Some(0.), None);
                assert!(w.fighter(f).montages.montage.as_ref().is_none_or(|m| m.montage.uid != uid), "{label}");
            }
        };
        for tick in 0..duration {
            let inputs = row.inputs(tick, case);
            if window.is_empty() {
                ring.save(0, &package);
            }
            for w in [&mut native, &mut package] {
                interrupt(w, tick);
                let before = w.fighter(w.players[0]).montages.play_seq;
                w.step(&inputs[..count]);
                if tick == 0 {
                    row.check_started(w);
                    assert!(w.fighter(w.players[0]).montages.play_seq > before, "{label}: no montage played");
                }
            }
            compare(&native, &package, &books.0, &books.1, &inputs[..count], &format!("{label} frame {tick}"));
            let id = native.players[0];
            contact |= hit(&native);
            for (_, pr) in package.actors.projectiles.iter() {
                actors.insert(package.names.str(pr.cls).to_owned());
            }
            for (_, a) in package.actors.actors.iter() {
                actors.insert(package.names.str(a.cls).to_owned());
            }
            if row.ally()
                && count == 2
                && let Some(m) = &native.fighter(id).montages.montage
            {
                let key = if row.air() { "AirNoAllyMontage" } else { "GroundNoAllyMontage" };
                let component = &native.char_data(id).fighter.components.pawn["Comp_Pawn_TeleportToAlly_GEN_VARIABLE"];
                fallback |= Some(native.names.str(m.montage.name)) == component.p.as_obj().unwrap()[key].as_str();
            }
            charged |= native.fighter(id).rage.rage_enabled;
            equipped |= fighter::has_equipped(&native, id, native.lit("rockmesh"));
            native.events.clear();
            package.events.clear();

            // Continue from the restored state after replaying each input window.
            // Cover active projectiles and grants even when the recording misses them.
            window.push((tick, mvs_sim::state::hash_of(&package)));
            if window.len() == 12 || tick + 1 == duration {
                assert!(ring.load(0, &mut package));
                for (frame, hash) in window.drain(..) {
                    interrupt(&mut package, frame);
                    package.step(&row.inputs(frame, case)[..count]);
                    package.events.clear();
                    assert_eq!(hash, mvs_sim::state::hash_of(&package), "{label} rewind frame {frame}");
                }
            }
        }
        if row.ally() && count == 2 {
            assert!(fallback, "{label}: expected no-ally branch");
        }
        if case == Case::Miss && matches!(row.code.as_str(), "SG1" | "SA1") {
            let class = if row.empowered { "@heavy#mod.test.parity" } else { "@throw#mod.test.parity" };
            assert!(actors.contains(class), "{label}: expected {class}, saw {actors:?}");
        }
        if matches!(row.code.as_str(), "SG2" | "SA5") {
            assert_eq!(actors.contains("@wave#mod.test.parity"), case != Case::Interrupt, "{label}");
        }
        if row.ally() {
            assert_eq!(actors.contains("@burst#mod.test.parity"), case != Case::Interrupt, "{label}");
            assert_eq!(actors.contains("@pickup#mod.test.parity"), count == 3, "{label}");
        }
        if row.builder() {
            assert_eq!(charged, case == Case::Contact, "{label}");
        } else if row.equipment() {
            assert_eq!(equipped, case != Case::Interrupt, "{label}");
        } else {
            assert_eq!(contact, case == Case::Contact, "{label} {p:?}");
        }
        eprintln!("{label} {} {p:?}, {duration} ticks {actors:?}", row.attack.attack_montage);
    }
}

fn reference() -> (mvs_data::GameData, Definition) {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    if store.kind(mvs_data::KIND).unwrap().has(mvs_data::path::BUFF_DEFAULTS) {
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    }
    let definition = candidate(&data.chars["shaggy"]);
    (data, definition)
}

fn playing(w: &World) -> Option<&mvs_sim::fighter::anim::MontageState> {
    w.fighter(w.players[0]).montages.montage.as_ref()
}

// NG4's jab has an immediate window before its attack lock ends. The hit
// opens a priority uppercut, and the second jab is available even on a miss.
fn follow_up(w: &mut World, target: &str) {
    use mvs_sim::{fighter::anim, registry::props::flag};
    let f = w.players[0];
    let root = playing(w).unwrap().montage.name;
    assert!(fighter::is_attacking(w, f));
    assert!(
        anim::open_windows(w, f, Some(0.)).iter().any(|win| {
            let notify = anim::notify_data(w, &w.data, f, win.n);
            flag(&notify.p, "Immediate")
                && !flag(&notify.p, "MakeBranchesAutomatic")
                && anim::window_options(w, f, win.n, Some(root)).iter().any(|b| b.attack == target)
        }),
        "no manual window for {target}"
    );
}

// The opponent's jab catches SG3 before its equip window. Without the jab
// the same press finishes the montage and equips the item.
fn directed(pair: &Pair, case: Case) {
    let mut native = pair.native.clone();
    let mut package = pair.package.clone();
    let opener = if case == Case::Interrupt { Row::new(&native, 2, 2) } else { Row::new(&native, 0, 3) };
    let label = format!("{} {case:?} directed", opener.code);
    opener.prepare(&mut native, false);
    opener.prepare(&mut package, true);
    let p = placement(&opener, case, &native);
    for w in [&mut native, &mut package] {
        p.place(&opener, w);
        opener.check_pick(w);
    }
    let mut control = native.clone();
    let books = (Book::new(&native.data), package_book(&package));
    compare(&native, &package, &books.0, &books.1, &[], &label);
    let mut ring = mvs_sim::snapshot::SnapshotRing::new(1, &package);
    ring.save(0, &package);
    let mut tape = Vec::new();
    let mut landed = false;
    let mut branched = false;
    let mut struck = false;
    let mut interrupted = false;
    let mut stunned = false;
    for tick in 0..90 {
        let [first, _, _] = opener.inputs(tick, Case::Contact);
        let mut inputs = [first, NO_INPUT];
        let root_active =
            playing(&native).is_some_and(|m| native.names.str(m.montage.name) == opener.attack.attack_montage);
        let mut expected = None;
        if case == Case::Interrupt {
            if tick == 2 {
                inputs[1] = InputState { attack: true, atk_dir: Some(Dir::Back), ..NO_INPUT };
            }
        } else if !branched && root_active && playing(&native).unwrap().pos >= 0.26 {
            assert_eq!(landed, case == Case::Contact, "{label}: opener before cancel");
            let (button, dir, target) = match case {
                Case::Contact => (Btn::Special, Dir::Up, "Shaggy_GroundUppercut_Montage1"),
                Case::Miss => (Btn::Attack, Dir::Fwd, "Shaggy_NeutralAttack2_Montage"),
                Case::Interrupt => unreachable!(),
            };
            for w in [&mut native, &mut package] {
                follow_up(w, target);
            }
            inputs[0] = InputState {
                attack: button == Btn::Attack,
                special: button == Btn::Special,
                atk_dir: Some(dir),
                ..NO_INPUT
            };
            expected = Some(target);
        }
        control.step(&[first, NO_INPUT]);
        for w in [&mut native, &mut package] {
            w.step(&inputs);
            if tick == 0 {
                opener.check_started(w);
            }
            if let Some(target) = expected {
                let m = playing(w).expect("manual follow-up");
                assert_eq!(m.proxy, mvs_anim::montage::PROXY_BRANCH_ATTACK, "{label}: free attack");
                assert_eq!(w.names.str(m.montage.name), target, "{label}");
            }
        }
        compare(&native, &package, &books.0, &books.1, &inputs, &format!("{label} frame {tick}"));
        landed |= hit(&native);
        if expected.is_some() {
            assert_eq!(control.names.str(playing(&control).unwrap().montage.name), opener.attack.attack_montage);
            branched = true;
        }
        if case == Case::Interrupt {
            if !struck
                && native
                    .events
                    .iter()
                    .any(|e| matches!(e, Event::Hit { attacker: 1, victim: 0, damage, .. } if *damage > 0.))
            {
                assert!(root_active, "{label}: hit outside equip montage");
                struck = true;
            }
            if struck {
                stunned |= fighter::in_hitstun(&native, native.players[0]);
                if !interrupted
                    && playing(&native).is_none_or(|m| native.names.str(m.montage.name) != opener.attack.attack_montage)
                {
                    assert_eq!(
                        control.names.str(playing(&control).unwrap().montage.name),
                        opener.attack.attack_montage
                    );
                    assert!(fighter::is_attacking(&control, control.players[0]));
                    interrupted = true;
                }
            }
        }
        for w in [&mut native, &mut package, &mut control] {
            w.events.clear();
        }
        tape.push((inputs, mvs_sim::state::hash_of(&package)));
    }
    if case == Case::Interrupt {
        assert!(struck && stunned && interrupted, "{label}: missing combat interruption");
        let equipped = |w: &World| fighter::has_equipped(w, w.players[0], w.lit("rockmesh"));
        assert!(equipped(&control), "{label}: uninterrupted equip");
        assert!(!equipped(&native) && !equipped(&package), "{label}: interrupted equip");
    } else {
        assert!(branched, "{label}: no follow-up");
    }
    assert!(ring.load(0, &mut package));
    for (tick, (inputs, hash)) in tape.into_iter().enumerate() {
        package.step(&inputs);
        package.events.clear();
        assert_eq!(hash, mvs_sim::state::hash_of(&package), "{label} rewind frame {tick}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn charged_idle_and_air_slot_rewind() {
    use mvs_sim::{package::pose_layers, snapshot::SnapshotRing, state::hash_of};

    let (data, definition) = reference();
    let Pair { mut native, mut package } = Pair::new(&data, &definition, false);
    let books = (Book::new(&native.data), package_book(&package));
    let f = package.players[0];
    let row = Row::new(&native, 3, 2);
    row.prepare(&mut native, false);
    row.prepare(&mut package, true);
    let mut ring = SnapshotRing::new(1, &package);
    let mut wrapped = false;
    let mut mixed = false;
    for tick in 0..44 {
        if tick == 36 {
            let p = placement(&row, Case::Miss, &native);
            for w in [&mut native, &mut package] {
                p.place(&row, w);
                row.check_pick(w);
            }
        }
        let inputs = if tick < 36 { [NO_INPUT; 3] } else { row.inputs(tick - 36, Case::Miss) };
        let before = pose_layers(&package, f).unwrap();
        ring.save(0, &package);
        native.step(&inputs[..2]);
        package.step(&inputs[..2]);
        if tick == 36 {
            row.check_started(&native);
            row.check_started(&package);
        }
        compare(&native, &package, &books.0, &books.1, &inputs[..2], &format!("pose frame {tick}"));
        let after = pose_layers(&package, f).unwrap();
        if tick < 36 {
            assert_eq!(after.additive, Some(after.clock), "visible charge at {tick}");
            wrapped |= after.clock < before.clock;
        } else {
            assert!(after.additive.is_none(), "covered charge at {tick}");
            mixed |= after.mix.is_some() && after.ground_weight > 0. && after.ground_weight < 1.;
        }
        native.events.clear();
        package.events.clear();
        let hash = hash_of(&package);
        assert!(ring.load(0, &mut package));
        assert_eq!(pose_layers(&package, f), Some(before), "restored frame {tick}");
        package.step(&inputs[..2]);
        package.events.clear();
        assert_eq!(pose_layers(&package, f), Some(after), "replayed frame {tick}");
        assert_eq!(hash_of(&package), hash, "replayed frame {tick}");
    }
    assert!(wrapped && mixed, "looped additive: {wrapped}, crossed tracks: {mixed}");
    assert!(pose_layers(&package, f).unwrap().mix.is_none());
}

#[test]
#[ignore = "needs MVS_STORE"]
fn manual_cancels_and_combat_interruption() {
    let (data, definition) = reference();
    let pair = Pair::new(&data, &definition, false);
    for case in [Case::Contact, Case::Miss, Case::Interrupt] {
        directed(&pair, case);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn all_attack_rows() {
    let (data, definition) = reference();
    let pair = Pair::new(&data, &definition, false);
    let mut with_ally = None;
    let first = [(0, 0), (1, 3)];
    let rest = TABLES.iter().enumerate().flat_map(|(i, t)| (0..t.2).map(move |j| (i, j)));
    let mut total = 0;
    for (group, index) in first.into_iter().chain(rest.filter(|k| !first.contains(k))) {
        let mut row = Row::new(&pair.native, group, index);
        let run: &Pair =
            if row.ally() { with_ally.get_or_insert_with(|| Pair::new(&data, &definition, true)) } else { &pair };
        for case in [Case::Contact, Case::Miss, Case::Interrupt] {
            run.run(&row, case);
        }
        if matches!(row.code.as_str(), "SG1" | "SA1") {
            row.empowered = true;
            run.run(&row, Case::Contact);
            run.run(&row, Case::Miss);
        }
        if row.ally() {
            pair.run(&row, Case::Miss);
        }
        total += 1;
    }
    assert_eq!(total, 34);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn reflected_throw_keeps_its_creators_settings() {
    use mvs_sim::{
        actors::{ActorRef, ProjectileClass, projectile},
        combat::reflect::reflect_projectile,
        fighter::moves::V2,
        package::reference_source,
    };
    const OTHER: &str = "mod.test.reflector";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    if store.kind(mvs_data::KIND).unwrap().has(mvs_data::path::BUFF_DEFAULTS) {
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    }
    let original = candidate(&data.chars["shaggy"]);
    let (source, samples) = reference_source(&data.chars["shaggy"]);
    let mut other: serde_json::Value = serde_json::from_slice(&source).unwrap();
    other["actions"]["throw"]["heal_amount"] = serde_json::json!(37.0);
    let reflector = Definition::new(OTHER, Default::default())
        .unwrap()
        .with_simulation(&serde_json::to_vec(&other).unwrap(), &samples)
        .unwrap();
    let setup = MatchSetup {
        players: [ID, OTHER]
            .into_iter()
            .enumerate()
            .map(|(i, k)| MatchPlayer {
                character: Some(k.into()),
                team: Some(u8::try_from(i).unwrap()),
                ..Default::default()
            })
            .collect(),
        team_style: TeamStyle::OneVsOne,
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[original, reflector]).unwrap();
    let (from, to) = (w.players[0], w.players[1]);
    assert_ne!(w.fighter(from).team.team, w.fighter(to).team.team);
    for _ in 0..90 {
        w.step(&[NO_INPUT; 2]);
    }
    let row = Row::new(&w, 2, 0);
    Placement { distance: 850., height: 0., target_height: 0. }.place(&row, &mut w);
    let id = (0..120)
        .find_map(|tick| {
            w.step(&row.inputs(tick, Case::Miss)[..2]);
            w.actors
                .projectiles
                .iter()
                .find_map(|(id, shot)| (!shot.dead && shot.class == ProjectileClass::HealingThrow).then_some(id))
        })
        .expect("ordinary throw");
    let check = |w: &World, owner| {
        let shot = w.actors.projectiles.get(id).unwrap();
        assert_eq!(shot.owner, Some(owner));
        assert_eq!(w.names.str(shot.cls), "@throw#mod.test.parity");
        assert_eq!(projectile::class_p(w, shot)["@heal_amount"].as_f64(), Some(2.));
        assert_eq!(projectile::class_def(w, shot).unwrap().p["@heal_amount"].as_f64(), Some(2.));
    };
    check(&w, from);
    let mut replay = w.clone();
    for run in [&mut w, &mut replay] {
        assert!(reflect_projectile(run, to, ActorRef::Projectile(id), V2 { x: 1., y: 0. }, None));
        check(run, to);
    }
    assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&replay));
}

// Compare the complete compiled tables, including entries no input in the
// recording takes. Only named local dispatch identities are translated.
#[test]
#[ignore = "needs MVS_STORE"]
fn all_records_and_samples() {
    use mvs_sim::combat::boxes::{WorldSphere, first_hurt};
    use mvs_sim::fighter::anim::box_pose::sample_boxes;
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let source = &data.chars["shaggy"];
    let pair = Pair::new(&data, &candidate(source), false);
    let dst = &pair.package.data.chars[ID];
    let (a, b) = (&source.fighter, &dst.fighter);
    assert_eq!(a.montages.len(), 102);
    assert_eq!(a.montages.values().map(|m| m.notifies.len()).sum::<usize>(), 1108);
    assert_eq!(a.seq_notifies.iter().flat_map(|m| m.values()).map(Vec::len).sum::<usize>(), 39);
    assert_eq!(a.branch_groups.len(), 6);
    assert_eq!(a.branch_groups.values().filter_map(|g| g.branches.as_ref()).map(Vec::len).sum::<usize>(), 77);
    let check = |label: &str, mut left: String, right: String| {
        for (from, to) in [
            ("ShaggySandwichProjectile_C", "@throw#mod.test.parity"),
            ("ShaggyRageSandwichProjectile_C", "@heavy#mod.test.parity"),
            ("ShaggyShockwaveActor_C", "@wave#mod.test.parity"),
            ("Shaggy_AllyTeleportBurst_C", "@burst#mod.test.parity"),
            ("Buff_ScoobySnack_C", "@status.mod.test.parity.#on_hit"),
            ("RockEquippedCondition_C", "@equipped"),
            ("IsExtraHungryPerk_C", "@accelerated"),
            ("ShaggyShirtNotEquippedCondition_C", "@hidden"),
        ] {
            left = left.replace(&format!("{from:?}"), &format!("{to:?}"));
        }
        if left != right {
            let at = left.bytes().zip(right.bytes()).take_while(|(l, r)| l == r).count();
            let around = |s: &str| {
                String::from_utf8_lossy(&s.as_bytes()[at.saturating_sub(40)..s.len().min(at + 45)]).into_owned()
            };
            panic!("{label} byte {at}: {} vs {}", around(&left), around(&right));
        }
    };
    macro_rules! same {
        ($name:expr,$left:expr,$right:expr) => {
            check($name, serde_json::to_string(&$left).unwrap(), serde_json::to_string(&$right).unwrap())
        };
    }
    for (_, table, _) in TABLES {
        same!(table, a.pawn[table], b.pawn[table]);
    }
    // Only the two imported hit templates on these hitframes acquire a
    // namespace. Compare every other field and every other occurrence as-is.
    let mut montages = a.montages.clone();
    let mut counts = [0; 2];
    for note in montages.values_mut().flat_map(|m| &mut m.notifies) {
        if note.cls != "AnimNotify_Hitframe_C" {
            continue;
        }
        let Some(mvs_data::Value::Str(effect)) = note.p.get_mut("OnHitEffectOverride") else { continue };
        match effect.as_str() {
            "PS_HitImpact_Big" => counts[0] += 1,
            "PS_ShaggyRageImpact" => counts[1] += 1,
            _ => continue,
        }
        effect.insert_str(0, "@hit.");
    }
    assert_eq!(counts, [4, 9]);
    same!("montages", montages, b.montages);

    // Check the wave's base and final overrides even if a recording misses its last hit.
    for (fighter, class, expected) in
        [(a, "ShaggyShockwaveActor_C", "PS_ShaggyRageImpact"), (b, "@wave#mod.test.parity", "@hit.PS_ShaggyRageImpact")]
    {
        let p = &fighter.actors.as_ref().unwrap()[class].p;
        assert_eq!(p["HitDamage"].as_obj().unwrap()["OnHitEffectOverride"].as_str(), Some(expected));
        assert_eq!(p["FinalHitEffectOverride"].as_str(), Some(expected));
    }
    same!("branch groups", a.branch_groups, b.branch_groups);
    same!("sequences", a.seq_notifies, b.seq_notifies);
    same!("voice", a.vo, b.vo);
    same!("geometry", source.boxes, dst.boxes);
    assert_eq!(source.box_data.0.len(), dst.box_data.0.len());
    assert!(source.box_data.0.iter().zip(&dst.box_data.0).all(|(x, y)| x.to_bits() == y.to_bits()));
    let Pair { mut native, mut package } = pair;
    let mut contacts = 0;
    for tick in 90..240 {
        native.step(&[NO_INPUT; 2]);
        package.step(&[NO_INPUT; 2]);
        let id = native.players[0];
        let (mut original, mut loaded) = (Vec::new(), Vec::new());
        assert!(sample_boxes(&native, id, &mut original));
        assert!(sample_boxes(&package, id, &mut loaded));
        assert_eq!(original.len(), loaded.len());
        assert!(original.iter().zip(&loaded).all(|(x, y)| x.to_bits() == y.to_bits()), "sample {tick}");
        let query = |world: &World, pose: &[f32], s: &WorldSphere| {
            let f = world.fighter(id);
            first_hurt(&world.fixed.samplers[&f.ch], s, pose, 0., 0., 1., None, Some(&f.hit.hurt_off))
        };
        if tick >= 120 {
            for y in -50_i16..=50 {
                for x in -40_i16..=40 {
                    let s = WorldSphere { x: f32::from(x * 5), y: f32::from(y * 5), r: 5., ..Default::default() };
                    assert_eq!(
                        query(&native, &original, &s).to_bits(),
                        query(&package, &loaded, &s).to_bits(),
                        "tick {tick}, {x} {y}"
                    );
                    contacts += 1;
                }
            }
        }
        native.events.clear();
        package.events.clear();
    }
    assert_eq!(contacts, 981720);
}
