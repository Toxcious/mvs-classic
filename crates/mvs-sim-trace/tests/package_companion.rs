//! Native reference, replay and directed checks through the package loader.
//! Each replay starts at the recording's setup, never at a saved frame.
#![cfg(feature = "package-parity")]

#[path = "package_companion/attacks.rs"]
mod attacks;
#[path = "package_companion/comparison.rs"]
mod comparison;
#[path = "package_companion/coverage.rs"]
mod coverage;
#[path = "package_companion/indirect.rs"]
mod indirect;

use mvs_sim::{InputState, World};
use mvs_sim_trace::{Book, frame_of, input_of, run, world_for};
use mvs_store::Store;
use mvs_trace::{Field, Frame, Trace, diff_frames};

struct Case {
    name: &'static str,
    ticks: usize,
    seed: i32,
    // Slot, Bait, DynamiteSplit.
    players: &'static [(usize, bool, bool)],
}

const CASES: &[Case] = &[
    Case { name: "tomandjerry-shaggy", ticks: 3600, seed: 155, players: &[(0, false, false)] },
    Case { name: "tomandjerry-combat", ticks: 18000, seed: 159, players: &[(0, true, true)] },
    Case { name: "tomandjerry-tomandjerry", ticks: 7200, seed: 157, players: &[(0, true, false), (2, false, true)] },
];

struct Native {
    trace: Trace,
    world: World,
    book: Book,
    bytes: Vec<u8>,
}

impl Native {
    fn open(store: &Store, case: &Case) -> Self {
        let path = run::baseline().dir.join(format!("{}.trace", case.name));
        let trace = Trace::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let h = &trace.header;
        assert_eq!(h.name, case.name);
        assert_eq!(h.world_seed, f64::from(case.seed));
        assert_eq!(trace.len(), case.ticks);
        assert_eq!(h.stop, "ticks");
        assert!(h.calls.is_empty());
        let (world, book) = world_for(h, store).unwrap();
        assert!(!world.setup.flow && world.setup.players.iter().all(|p| !p.bot));
        assert_eq!(world.players.len(), 2 * case.players.len());
        let setup = mvs_sim_trace::setup_of(&h.setup).unwrap();
        for &(slot, bait, split) in case.players {
            let p = &setup.players[slot];
            assert_eq!(p.character.as_deref(), Some("tomandjerry"));
            assert_eq!(p.perks.iter().any(|s| s == "Perk_TomAndJerry_Bait"), bait);
            assert_eq!(p.perks.iter().any(|s| s == "Perk_TomAndJerry_DynamiteSplit"), split);
            assert_eq!(p.perks.len(), usize::from(bait) + usize::from(split));
        }
        Self { trace, world, book, bytes: Vec::new() }
    }

    /// Run in order with the same Book, including across actor deaths. Give a
    /// second runner only the inputs and verified result, never a state seed.
    fn replay(&mut self, mut observe: impl FnMut(usize, &World, &[InputState], &Frame)) {
        let name = &self.trace.header.name;
        for tick in 0..self.trace.len() {
            let recorded = self.trace.frame(tick).unwrap();
            let inputs: Vec<_> = recorded.inputs.iter().map(|r| input_of(r, &self.world, &self.book)).collect();
            assert_eq!(inputs.len(), self.world.players.len(), "{name} tick {tick}");
            self.world.step(&inputs);
            let written = frame_of(&self.world, &self.book, &inputs, &self.world.events);
            assert_mapping(name, tick, &recorded, &written);
            self.bytes.clear();
            written.frame.put(&mut self.bytes);
            if self.bytes != self.trace.frame_bytes(tick) {
                let diffs = diff_frames(&recorded, &written.frame);
                panic!("{name} tick {tick}: native bytes differ: {:#?}", &diffs[..diffs.len().min(12)]);
            }
            observe(tick, &self.world, &inputs, &written.frame);
            self.world.events.clear();
        }
    }
}

// fighter::rage_input_put emits only the name once a charge outlives its main
// montage. The Rust recordings contain exactly these three name-only records.
// Check the diagnostic separately. The byte comparison still includes every field.
fn assert_mapping(name: &str, tick: usize, recorded: &Frame, written: &mvs_sim_trace::Written) {
    assert!(written.unrecorded.is_empty(), "{name} tick {tick}: {:?}", written.unrecorded);
    let (slot, montage) = match (name, tick) {
        ("tomandjerry-combat", 12429) => (1, "Shaggy_RageBuilder_Montage"),
        ("tomandjerry-tomandjerry", 2736) => (3, "Shaggy_RageBuilder_Montage"),
        ("tomandjerry-tomandjerry", 6604) => (3, "Shaggy_Air_RageBuilder_Montage"),
        _ => {
            assert!(written.unmapped.is_empty(), "{name} tick {tick}: {:?}", written.unmapped);
            return;
        }
    };
    let rage = mvs_trace::MontageRecord { name: montage.into(), ..Default::default() };
    for frame in [recorded, &written.frame] {
        let fighter = &frame.world.fighters[slot];
        assert_eq!(fighter.character, "shaggy", "{name} tick {tick} slot {slot}");
        assert_eq!(fighter.rage_input.as_ref(), Some(&rage), "{name} tick {tick} slot {slot}");
    }
    assert_eq!(
        written.unmapped,
        ["rageInput past its main instance (the record holds the main instance only)"],
        "{name} tick {tick}"
    );
}

#[test]
#[ignore = "requires the developer store and three native Tom and Jerry recordings"]
fn native_companion_recordings() {
    let store = Store::open(mvs_store::dev_store_dir()).expect("developer store");
    for case in CASES {
        let mut native = Native::open(&store, case);
        let mut seen = coverage::Coverage::default();
        native.replay(|_, world, inputs, _| seen.observe(case, world, inputs));
        let kos = &native.world.flow.team_knockouts;
        assert!(kos.len() == 2 && kos.iter().all(|&n| n > 0.), "{}: missing ring-outs {kos:?}", case.name);
        seen.check(case);
    }
}
