use mvs_fighter_format::author;
use mvs_sim::package::{Definition, reference_source};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        for name in ["fighter.toml", "simulation.json", "samples.bin"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

pub(super) fn candidate(d: &mvs_data::CharData) -> Definition {
    static SERIAL: AtomicUsize = AtomicUsize::new(0);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.scratch").join(format!(
        "parity-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::create_dir(&path).unwrap();
    let dir = Folder(path);
    let path = dir.0.join("fighter.toml");
    let (json, samples) = reference_source(d);
    eprintln!("{} source bytes, {} sample bytes", json.len(), samples.len());
    fs::write(&path, format!("format=2\nname='Reference'\nid='{}'\nversion=1\nsimulation=1\n", super::ID)).unwrap();
    fs::write(dir.0.join("simulation.json"), json).unwrap();
    fs::write(dir.0.join("samples.bin"), samples).unwrap();
    let (bytes, short) = author::load(&path).unwrap();
    let header: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(header["simulation"], 1);
    assert!(short.is_empty());
    let (json, samples) = author::simulation(&path).unwrap();
    let def = Definition::new(header["id"].as_str().unwrap(), Default::default())
        .unwrap()
        .with_simulation(&json, &samples)
        .unwrap();
    assert_eq!(def.track_bytes(), samples.len());
    assert_eq!(def.simulation_moves().len(), 27);
    def
}
