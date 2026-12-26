//! Paths of Iron Giant's perks that the baseline matches reach only through another track's actors (the temp health
//! packs of his bolts and weapon mode): the World loaded at the frame before the match's own add, the signal sent as
//! the Comp_Armor broadcasts it, and the buff's extension compared with the trace's next frame.

use mvs_sim::combat::buffs::{BuffExt, buff_signal};
use mvs_sim::names::Name;
use mvs_sim::registry::signals::{BuffSignal, BuffSignalArg};
use mvs_sim::world::World;
use mvs_sim_trace::harness;

const MATCH: &str = "irongiant-irongiant";

/// The DamageReflect buffs that list `n` temp health types: the fighter's place in the record, the buff's in its list,
/// the types and whether it holds the Thorns.
fn reflects(w: &World, n: usize) -> Vec<(usize, usize, Vec<Name>, bool)> {
    let mut out = Vec::new();
    for (i, &f) in w.pawns.as_ref().unwrap_or(&w.players).iter().enumerate() {
        for (k, b) in w.fighter(f).buffs.buffs.iter().enumerate() {
            if let BuffExt::DamageReflect(e) = &b.ext {
                let types = e.types.clone().unwrap_or_default();
                if types.len() == n {
                    out.push((i, k, types, e.thorns.is_some()));
                }
            }
        }
    }
    out
}

/// The signals of the adds that bring a buff to `n` types, one per type the match adds in that frame, sent on the
/// frame before it: the buff's extension is the trace's next frame's.
fn add_matches(n: usize, thorns: bool) {
    let Some(h) = harness::at_baseline_where(MATCH, 0, |w| !reflects(w, n).is_empty()) else { return };
    let at = h.frame_index();
    let (i, k, types, _) = reflects(&h.w, n).remove(0);
    let packs: Vec<String> = types.iter().map(|&t| h.w.names.str(t).to_owned()).collect();

    let mut h = harness::at_baseline(MATCH, at - 1).expect("the match loaded above");
    let f = h.fighter(i);
    let had = (0..n).find(|&m| reflects(&h.w, m).iter().any(|r| (r.0, r.1) == (i, k))).expect("the buff before");
    for (m, pack) in packs.iter().enumerate().skip(had) {
        let id = h.w.names.get(pack).expect("the pack's name is in the data");
        buff_signal(&mut h.w, f, BuffSignal::TempHealthAdded, BuffSignalArg { pack: Some(id), ..Default::default() });
        let got = reflects(&h.w, m + 1);
        let want = (i, k, m == 0 || thorns);
        assert!(got.iter().any(|r| (r.0, r.1, r.3) == want), "{pack} at {at}: {got:?}");
    }
    let path = format!("world.fighters[{i}].buffs[{k}].ext");
    let d: Vec<String> = mvs_trace::diff_frames(&h.recorded(at), &h.record())
        .into_iter()
        .filter(|d| d.path.starts_with(&path))
        .map(|d| format!("{}: trace {} | test {}", d.path, d.expected, d.actual))
        .collect();
    assert!(d.is_empty(), "{packs:?} at {at}:\n{}", d.join("\n"));
}

/// TempHealthAdded of the first type on a teammate with the marker: Buff_Thorns spawned and kept (`thorns`), the type
/// listed.
#[test]
fn damage_reflect_adds() {
    add_matches(1, true);
}

/// The second type adds a stack and `thorns` goes none (the build's out parameter).
#[test]
fn damage_reflect_stacks() {
    add_matches(2, false);
}
