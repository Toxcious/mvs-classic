//! Run external fighter scenarios against an imported store.
use std::{path::PathBuf, process::ExitCode};

const HELP: &str = "fighter-trial <store> <package-directory> <suite.json> [--trace <new.jsonl>] [--perk <id>]
    Play offline scripted inputs and check expectations, move coverage and rollback.
    Print JSON. Exit 0 for a pass, 1 for a failed trial, 2 for incorrect usage.";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let usage = || {
        eprintln!("{HELP}");
        ExitCode::from(2)
    };
    let [store, packages, suite, flags @ ..] = args.as_slice() else {
        return usage();
    };
    let (mut trace, mut perk) = (None, None);
    for flag in flags.chunks(2) {
        match flag {
            [name, path] if name == "--trace" && trace.is_none() => trace = Some(PathBuf::from(path)),
            [name, id] if name == "--perk" && perk.is_none() => {
                let Some(id) = id.to_str().filter(|s| !s.is_empty()) else { return usage() };
                perk = Some(id);
            }
            _ => return usage(),
        }
    }
    let result =
        mvs_app::fighter_trial_with_perk(store.as_ref(), packages.as_ref(), suite.as_ref(), trace.as_deref(), perk);
    println!("{result}");
    if result["ok"] == true { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
