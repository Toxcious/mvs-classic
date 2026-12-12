//! `cargo dev dump`: runs the package dumper (`tools/cue4dump`, a C# program over CUE4Parse) on the developer's own
//! paks. The dumper needs the paks' key; this reads it from the developer's own exe, as the importer does
//! (`mvs_pak::setup::key_from_exe`, the one place that knows where the key is), and hands it to the dumper in its
//! environment. It is never printed and never written to a file.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The paks folder `cargo dev setup` wrote into `content/local.json`.
fn paks(root: &Path) -> Result<PathBuf, String> {
    let file = root.join("content").join("local.json");
    let none = || format!("{} names no paks folder: run `cargo dev setup <paks dir>` first", file.display());
    let text = std::fs::read_to_string(&file).map_err(|_| none())?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    v["paks"].as_str().map(PathBuf::from).ok_or_else(none)
}

/// Runs the dumper with `args` (its own: `list <regex>`, `json <regex> <outdir>` and the rest its header lists).
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let paks = paks(root)?;
    let key = mvs_pak::setup::key_from_exe(&mvs_pak::setup::exe_beside_paks(&paks)).map_err(|e| e.to_string())?;
    let mut hex = String::from("0x");
    for b in key.0 {
        hex.push_str(&format!("{b:02X}"));
    }
    eprintln!("> dotnet run --project tools/cue4dump -c Release -- {}", args.join(" "));
    let status = Command::new("dotnet")
        .args(["run", "--project"])
        .arg(root.join("tools").join("cue4dump"))
        .args(["-c", "Release", "--"])
        .args(args)
        .env("MVS_PAKS", &paks)
        .env("MVS_PAK_KEY", hex)
        .status()
        .map_err(|e| format!("dotnet did not start ({e}): the dumper needs the .NET 10 SDK"))?;
    if status.success() { Ok(()) } else { Err("the dumper failed".into()) }
}
