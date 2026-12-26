//! `cargo dev <command>`: the developer's one command (the alias is in `.cargo/config.toml`). Each command runs the
//! cargo command a developer would otherwise type, with the profile, the package and the folders it needs, and
//! prints that command first. `cargo dev` alone lists them; `cargo dev doctor` says what a machine still lacks.

mod doctor;
mod dump;
mod fighters;
mod test_run;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const USAGE: &str = "cargo dev <command> [arguments]

First steps
  doctor                 what this machine has and what is still missing, with the next command to run
  setup <paks dir>       points the tools at your copy of the beta (writes content/local.json)
  import [arguments]     builds the dev store from the beta; later runs rebuild only what changed
                         (--kind <id>: one kind, --force: all)
  play [arguments]       builds the launcher and the game and opens the launcher on the dev store
                         (--play: straight into the game; other arguments go on to the game)

While you work
  run [arguments]        the game alone, with its own arguments (cargo dev run --help lists them)
  check [-p <crate>]... [--tests]
                         the format check and Clippy as CI runs them; --tests: the tests too
  test [-p <crate>]... [cargo test arguments]
                         the tests, then how many passed without checking anything (for lack of the
                         dev store, a recording or a device) instead of a plain count of passes
  fighters [--packages] [--source]
                         scripted fighter tests with the dev store, or the wider package suite
                         (--source also rebuilds Spark with wasm32v1-none)
  trace [arguments]      compares the sim with the recorded baseline (sim-trace; --all: every match,
                         --match <name>: one, --help: the rest)
  baseline [--replace] [arguments]
                         records the baseline the trace run compares with; --replace records over one
  store [ls <kind> [prefix] | cat <kind> <path>]
                         what the dev store holds
  dump <command> <regex> [outdir]
                         reads packages out of your paks with tools/cue4dump (list, json, tex, mesh,
                         anim: its header lists them); needs the .NET 10 SDK
  bindings [--check]     writes the Direct3D bindings again from their name list (--check: only compares)
  tool <program> [arguments]
                         any other program of the workspace by its name (trace-show, render-frame, ...)

Every command prints the cargo command it runs. Arguments after the command go to the program it starts.";

type Res<T> = Result<T, String>;

/// The repo's root: two folders above this crate's manifest, fixed when the tool is built.
fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.parent().and_then(Path::parent).unwrap_or(here).to_path_buf()
}

/// Runs cargo with `args` in the repo's root, printing the command first; an error when it does not end well.
fn cargo(args: &[&str]) -> Res<()> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    eprintln!("> cargo {}", args.join(" "));
    let status =
        Command::new(cargo).args(args).current_dir(root()).status().map_err(|e| format!("cargo did not start: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("`cargo {}` failed", args[0])) }
}

/// `head`, then `--`, then the developer's own arguments.
fn with_args<'a>(head: &[&'a str], rest: &'a [String]) -> Vec<&'a str> {
    let mut v = head.to_vec();
    v.push("--");
    v.extend(rest.iter().map(String::as_str));
    v
}

/// The baseline's folder: `MVS_RUST_TRACES`, else `.scratch/baseline` of the main tree (a worktree shares it).
fn baseline_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("MVS_RUST_TRACES") {
        return PathBuf::from(d);
    }
    let common = Command::new("git")
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .current_dir(root())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()));
    let main = common.as_deref().and_then(Path::parent).map_or_else(root, Path::to_path_buf);
    // (git answers with forward slashes: the path is printed as the system writes it)
    main.components().collect::<PathBuf>().join(".scratch").join("baseline")
}

fn has_traces(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| rd.flatten().any(|e| e.path().extension().is_some_and(|x| x == "trace")))
}

/// Writes the paks folder into `content/local.json`, keeping the file's other fields.
fn setup(args: &[String]) -> Res<()> {
    let [dir] = args else { return Err("setup <paks dir>: the Paks folder of your depot_1818751".into()) };
    let paks = std::path::absolute(dir).map_err(|e| format!("{dir}: {e}"))?;
    if !paks.is_dir() {
        return Err(format!("{} is not a folder", paks.display()));
    }
    let file = root().join("content").join("local.json");
    let mut v = match std::fs::read_to_string(&file) {
        Ok(t) => serde_json::from_str::<serde_json::Value>(&t).map_err(|e| format!("{}: {e}", file.display()))?,
        Err(_) => serde_json::json!({}),
    };
    let fields = v.as_object_mut().ok_or_else(|| format!("{} is not a JSON object", file.display()))?;
    fields.insert("paks".into(), paks.to_string_lossy().replace('\\', "/").into());
    std::fs::create_dir_all(root().join("content")).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    std::fs::write(&file, text + "\n").map_err(|e| format!("{}: {e}", file.display()))?;
    println!("wrote {}", file.display());
    // (names and sizes, and whether the key in the beta's exe opens a pak)
    cargo(&["run", "--release", "-q", "-p", "mvs-import", "--", "setup", &paks.to_string_lossy()])?;
    println!("next: cargo dev import");
    Ok(())
}

fn import(args: &[String]) -> Res<()> {
    let store = mvs_store::dev_store_dir();
    let store = store.to_string_lossy();
    let mut head = vec!["run", "--release", "-p", "mvs-import", "--", "import"];
    if !args.iter().any(|a| a == "--store") {
        head.extend(["--store", &store]);
    }
    head.extend(args.iter().map(String::as_str));
    cargo(&head)
}

fn play(args: &[String]) -> Res<()> {
    let store = mvs_store::dev_store_dir();
    if !store.join("store.json").is_file() {
        return Err(format!("no store at {}: run `cargo dev import` first", store.display()));
    }
    let store = store.to_string_lossy();
    let head = ["run", "--profile", "trace", "-p", "mvs-app", "--bin", "mvs-launcher", "--", "--store", &store];
    let mut v = head.to_vec();
    v.extend(["--online-defaults", "online.json"]);
    v.extend(args.iter().map(String::as_str));
    // (the launcher starts the game's exe beside it: both are built)
    cargo(&["build", "--profile", "trace", "-p", "mvs-app", "--bin", "mvs", "--bin", "mvs-launcher"])?;
    cargo(&v)
}

/// The format check and Clippy as CI runs them, over the workspace or the crates named; `--tests` adds the tests.
fn check(args: &[String]) -> Res<()> {
    let mut crates: Vec<&str> = Vec::new();
    let mut tests = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--tests" => tests = true,
            "-p" => crates.extend(["-p", it.next().ok_or("-p: no crate")?.as_str()]),
            other => return Err(format!("check: unknown argument {other} (check [-p <crate>]... [--tests])")),
        }
    }
    let scope: Vec<&str> = if crates.is_empty() { vec!["--workspace"] } else { crates };
    cargo(&["fmt", "--all", "--check"])?;
    let mut clippy = vec!["clippy", "--profile", "trace", "--all-targets"];
    clippy.extend(&scope);
    clippy.extend(["--", "-D", "warnings"]);
    cargo(&clippy)?;
    if tests {
        test_run::run(&scope, &[])?;
    } else {
        println!("format and Clippy pass; the tests were not run (--tests runs them)");
    }
    Ok(())
}

fn trace(args: &[String]) -> Res<()> {
    let dir = baseline_dir();
    let own = args.iter().any(|a| a == "--traces" || a == "--record" || a == "--help" || a == "-h");
    if !own && !has_traces(&dir) {
        return Err(format!("no baseline in {}: record one with `cargo dev baseline`", dir.display()));
    }
    cargo(&with_args(&["run", "--profile", "trace", "-p", "mvs-sim-trace", "--bin", "sim-trace"], args))
}

fn baseline(args: &[String]) -> Res<()> {
    let replace = args.iter().any(|a| a == "--replace");
    let rest: Vec<String> = args.iter().filter(|a| *a != "--replace").cloned().collect();
    let dir = baseline_dir();
    if has_traces(&dir) && !replace {
        return Err(format!(
            "{} holds a baseline already: `cargo dev baseline --replace` records over it (record it at a commit \
             you trust, before your change)",
            dir.display()
        ));
    }
    let dir = dir.to_string_lossy();
    let mut v = vec!["run", "--profile", "trace", "-p", "mvs-sim-trace", "--bin", "sim-trace", "--", "--record", &dir];
    v.extend(rest.iter().map(String::as_str));
    cargo(&v)
}

fn dispatch(command: &str, rest: &[String]) -> Res<()> {
    match command {
        "doctor" => doctor::run(),
        "setup" => setup(rest),
        "import" => import(rest),
        "play" => play(rest),
        "run" => cargo(&with_args(&["run", "--profile", "trace", "-p", "mvs-app", "--bin", "mvs"], rest)),
        "check" => check(rest),
        "test" => {
            let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
            let scoped = rest.iter().any(|a| *a == "-p" || *a == "--workspace" || *a == "--package");
            test_run::run(if scoped { &[] } else { &["--workspace"] }, &rest)
        }
        "fighters" => fighters::run(rest),
        "trace" => trace(rest),
        "baseline" => baseline(rest),
        "store" => {
            let mut v = vec!["run", "--release", "-q", "-p", "mvs-import", "--", "store"];
            v.extend(rest.iter().map(String::as_str));
            cargo(&v)
        }
        "bindings" => cargo(&with_args(&["run", "--locked", "--manifest-path", "tools/d3d-bindings/Cargo.toml"], rest)),
        "dump" => dump::run(&root(), rest),
        "tool" => {
            let Some((program, args)) = rest.split_first() else {
                return Err("tool <program> [arguments]: a program of the workspace, such as trace-show".into());
            };
            cargo(&with_args(&["run", "--profile", "trace", "--bin", program], args))
        }
        other => Err(format!("unknown command {other}\n\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    };
    if matches!(command.as_str(), "help" | "--help" | "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match dispatch(command, rest) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cargo dev: {e}");
            ExitCode::FAILURE
        }
    }
}
