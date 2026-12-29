//! One Cargo invocation for the guest runtime and sim. Use the executables
//! Cargo just reported, since target/ can contain several older builds.
use super::{Res, root};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

const HELP: &str = "cargo dev fighters [--packages] [--source]
Runs runtime, native callback and scripted combat tests. --packages adds
the roster and rollback tests. Set MVS_ROLLBACK_FIGHTER to include a local
fighter folder. --source rebuilds the scripted examples with wasm32v1-none.
Timings and vanilla traces run separately.";

const LOCAL: &str = "package_rollback::local_package";
const SOURCE: &str = "package_script::committed_spark_matches_source";

fn artifact(line: &[u8]) -> Option<(String, PathBuf)> {
    let v: serde_json::Value = serde_json::from_slice(line).ok()?;
    if v["reason"] != "compiler-artifact" || v["profile"]["test"] != true {
        return None;
    }
    Some((v["target"]["name"].as_str()?.into(), v["executable"].as_str()?.into()))
}

fn build() -> Res<BTreeMap<String, PathBuf>> {
    let args = [
        "test",
        "--profile",
        "trace",
        "-p",
        "mvs-script",
        "-p",
        "mvs-sim",
        "--features",
        "mvs-sim/custom-fighters",
        "--lib",
        "--test",
        "all",
        "--no-run",
        "--message-format=json-render-diagnostics",
    ];
    eprintln!("> cargo {}", args.join(" "));
    let out = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(args)
        .current_dir(root())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("fighter test build failed".into());
    }
    Ok(out.stdout.split(|&b| b == b'\n').filter_map(artifact).collect())
}

fn filters(name: &str, wide: bool, source: bool, local: bool) -> Vec<&'static str> {
    match name {
        "mvs_sim" => vec!["--include-ignored", if wide { "package::" } else { "package::script::" }],
        "mvs_script" => vec![],
        _ => {
            // The modules of the sim's one test program, `tests/all.rs`.
            let tests = if wide { "package_" } else { "package_script::" };
            let mut args = vec!["--include-ignored", tests, "--skip", "rollback_cost", "--skip", "live_actor_cost"];
            if !source {
                args.extend(["--skip", SOURCE]);
            }
            if wide && !local {
                args.extend(["--skip", LOCAL]);
            }
            args
        }
    }
}

fn suite(store: &Path, wide: bool, source: bool) -> Res<()> {
    let local = wide && std::env::var_os("MVS_ROLLBACK_FIGHTER").is_some_and(|p| !p.is_empty());
    if wide && !local {
        println!("Omitting {LOCAL} (set MVS_ROLLBACK_FIGHTER to a fighter folder to include it).");
    }
    let start = Instant::now();
    let bins = build()?;
    let built = start.elapsed();
    let mut failed = Vec::new();
    let mut passed = 0;
    for name in ["mvs_script", "mvs_sim", "all"] {
        let path = bins.get(name).ok_or_else(|| format!("Cargo did not report {name}"))?;
        let args = filters(name, wide, source, local);
        let dir = if name == "mvs_script" { "crates/mvs-script" } else { "crates/mvs-sim" };
        println!("> {name} {}", args.join(" "));
        let out = Command::new(path)
            .args(args)
            .arg("--show-output")
            .env_remove("RUST_TEST_NOCAPTURE")
            .current_dir(root().join(dir))
            .env("MVS_STORE", store)
            .env("CONTENT_STORE", store)
            .stderr(Stdio::inherit())
            .output()
            .map_err(|e| format!("{name}: {e}"))?;
        let count = super::test_run::checked(&out.stdout, true);
        if let Some(n) = count.filter(|_| out.status.success()) {
            passed += n;
        } else {
            failed.push(name);
            continue;
        }
        if name == "all" {
            // A broad filter can still pass if a requested test was renamed or left out of tests/all.rs.
            let output = String::from_utf8_lossy(&out.stdout);
            for (requested, test) in [(source, SOURCE), (local, LOCAL)] {
                if requested && !output.lines().any(|line| line.trim() == test) {
                    return Err(format!("missing {test} in the test harness's list of successes"));
                }
            }
        }
    }
    println!("Fighters built in {:.2?}, tested in {:.2?}", built, start.elapsed() - built);
    if !failed.is_empty() {
        return Err(format!("failed, incomplete or empty suites: {}", failed.join(", ")));
    }
    println!("{passed} fighter checks passed.");
    Ok(())
}

pub fn run(args: &[String]) -> Res<()> {
    let (mut wide, mut source) = (false, false);
    for arg in args {
        match arg.as_str() {
            "--packages" => wide = true,
            "--source" => source = true,
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            _ => return Err(format!("unknown argument {arg}\n{HELP}")),
        }
    }
    let store = std::env::var_os("MVS_STORE").map(PathBuf::from).unwrap_or_else(mvs_store::dev_store_dir);
    mvs_store::Store::open(&store)
        .map_err(|e| format!("set MVS_STORE to the imported store ({}: {e})", store.display()))?;
    suite(&std::path::absolute(store).map_err(|e| e.to_string())?, wide, source)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_test_executables() {
        let test = br#"{"reason":"compiler-artifact","profile":{"test":true},
                         "target":{"name":"mvs_script"},"executable":"path with spaces"}"#;
        let old = br#"{"reason":"compiler-artifact","profile":{"test":false},
                        "target":{"name":"other"},"executable":"old"}"#;
        assert_eq!(artifact(test), Some(("mvs_script".into(), "path with spaces".into())));
        assert!(artifact(old).is_none());
    }

    #[test]
    fn only_opt_in_to_the_requested_work() {
        assert!(filters("all", false, false, false).contains(&"package_script::"));
        assert!(filters("mvs_sim", false, false, false).contains(&"package::script::"));
        let default = filters("all", true, false, false);
        assert!(default.contains(&"package_"));
        assert!(default.windows(2).any(|a| a == ["--skip", SOURCE]));
        assert!(default.windows(2).any(|a| a == ["--skip", LOCAL]));
        let args = filters("all", true, true, true);
        assert!(!args.contains(&SOURCE));
        assert!(!args.contains(&LOCAL));
        assert!(args.contains(&"rollback_cost"));
        assert!(run(&["--typo".into()]).is_err());
    }
}
