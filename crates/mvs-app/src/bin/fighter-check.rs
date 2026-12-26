//! Offline author check. Use the same package reader as the Lab without starting a match.
use std::{path::Path, process::ExitCode};

const HELP: &str = "fighter-check <package-directory>\n\
    Print a JSON report for the entire offline Lab catalog. No store or window required.\n\
    Exit 0 for a valid catalog, 1 for invalid packages, 2 for incorrect usage.";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let Some(root) = args.next().filter(|_| args.next().is_none()) else {
        eprintln!("{HELP}");
        return ExitCode::from(2);
    };
    if root == "--help" || root == "-h" {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let report = mvs_app::fighter_report(Path::new(&root));
    println!("{report}");
    if report["ok"] == true { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
