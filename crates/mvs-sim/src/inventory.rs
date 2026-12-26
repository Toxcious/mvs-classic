//! Stream the local store privately to the class index generator. No extracted files.
use std::io::Write;
use std::process::{Command, Stdio};

pub(crate) type Entry = (&'static str, &'static str, &'static str);

fn sites(r: &crate::registry::Registry) -> Vec<Entry> {
    [&r.notifies.sources, &r.conditions.sources, &r.actors.sources, &r.buffs.sources, &r.stage_actors.sources]
        .into_iter()
        .flatten()
        .copied()
        // the port's own, there only with custom fighters on: the table is the same either way
        .filter(|e| ![e.0, e.1, e.2].iter().any(|s| s.starts_with("@package.")))
        .collect()
}

#[test]
#[ignore = "regenerates docs/custom-fighters-plan.md from MVS_STORE"]
fn fighter_inventory() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap().base();
    let data = store.kind("gamedata").unwrap();
    let entries = sites(crate::registry::registry());
    let mut chars = crate::registry::Registry::empty();
    crate::chars::register(&mut chars).unwrap();
    let fighters = sites(&chars);
    let mut child = Command::new("python")
        .current_dir("../..")
        .arg("tools/analysis/fighter_inventory.py")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    serde_json::to_writer(&mut pipe, &(entries, fighters)).unwrap();
    writeln!(pipe).unwrap();
    for path in data.paths() {
        let bytes = data.bytes(path).unwrap();
        let json = mvs_data::value::entry_json(&bytes).unwrap();
        let size = json.len();
        writeln!(pipe, "{path} {size}").unwrap();
        pipe.write_all(json).unwrap();
    }
    drop(pipe);
    assert!(child.wait().unwrap().success());
}
