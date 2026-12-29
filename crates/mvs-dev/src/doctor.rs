//! `cargo dev doctor`: what a machine has of what the project needs, one line each, and the next command to run.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Res, baseline_dir, has_traces, root};

/// The first line a program prints, when it runs and ends well.
fn first_line(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).current_dir(root()).output().ok().filter(|o| o.status.success())?;
    String::from_utf8_lossy(&out.stdout).lines().next().map(|l| l.trim().to_owned())
}

/// The compiler `rust-toolchain.toml` names.
fn pinned_rust() -> Option<String> {
    let text = std::fs::read_to_string(root().join("rust-toolchain.toml")).ok()?;
    let line = text.lines().find(|l| l.trim_start().starts_with("channel"))?;
    Some(line.split('"').nth(1)?.to_owned())
}

/// Whether a C and C++ compiler is installed: on Windows the Visual Studio C++ build tools, elsewhere `cc`.
fn c_compiler() -> Option<String> {
    if cfg!(windows) {
        let pf = std::env::var_os("ProgramFiles(x86)")?;
        let vswhere = Path::new(&pf).join("Microsoft Visual Studio").join("Installer").join("vswhere.exe");
        let found = first_line(
            &vswhere.to_string_lossy(),
            &[
                "-latest",
                "-products",
                "*",
                "-requires",
                "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                "-property",
                "installationPath",
            ],
        )?;
        (!found.is_empty()).then_some(found)
    } else {
        first_line("cc", &["--version"])
    }
}

/// The paks folder the tools read: `MVS_PAKS`, else "paks" of `content/local.json`.
fn paks_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("MVS_PAKS") {
        return Some(PathBuf::from(d));
    }
    let text = std::fs::read_to_string(root().join("content").join("local.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("paks")?.as_str().map(PathBuf::from)
}

fn line(ok: bool, what: &str, detail: &str) {
    println!("{} {what}: {detail}", if ok { "  ok     " } else { "  MISSING" });
}

pub fn run() -> Res<()> {
    let mut next: Option<&str> = None;
    let mut blocked = false;

    let want = pinned_rust().unwrap_or_default();
    match first_line("rustc", &["--version"]) {
        Some(v) if v.split(' ').nth(1) == Some(want.as_str()) => line(true, "Rust", &v),
        Some(v) => {
            line(false, "Rust", &format!("{v}, but rust-toolchain.toml pins {want}: install Rust through rustup"));
            blocked = true;
        }
        None => {
            line(false, "Rust", "rustc did not run: install Rust through rustup (https://rustup.rs)");
            blocked = true;
        }
    }
    match c_compiler() {
        Some(c) => line(true, "C++ compiler", &c),
        None if cfg!(windows) => {
            line(false, "C++ compiler", "install the Visual Studio Build Tools with \"Desktop development with C++\"");
            blocked = true;
        }
        None => {
            line(false, "C++ compiler", "no `cc`: install gcc or clang");
            blocked = true;
        }
    }
    match first_line("git", &["--version"]) {
        Some(v) => line(true, "git", &v),
        None => line(false, "git", "not found (the trace tools find the baseline's folder through it)"),
    }

    match paks_dir() {
        Some(d) if d.is_dir() => {
            let paks = std::fs::read_dir(&d)
                .map(|rd| rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "pak")).count())
                .unwrap_or(0);
            if paks > 0 {
                line(true, "the beta's paks", &format!("{} ({paks} paks)", d.display()));
            } else {
                line(false, "the beta's paks", &format!("{} holds no .pak file", d.display()));
                next.get_or_insert("cargo dev setup <the Paks folder of your depot_1818751>");
            }
        }
        Some(d) => {
            line(false, "the beta's paks", &format!("{} is not a folder", d.display()));
            next.get_or_insert("cargo dev setup <the Paks folder of your depot_1818751>");
        }
        None => {
            line(false, "the beta's paks", "not set (the README's \"Install\" shows how to download the beta)");
            next.get_or_insert("cargo dev setup <the Paks folder of your depot_1818751>");
        }
    }

    let store = mvs_store::dev_store_dir();
    match mvs_store::Store::open(&store) {
        Ok(s) => {
            let m = s.manifest();
            let failed: u64 = m.kinds.values().map(|k| k.failed).sum();
            let partial = m.kinds.values().filter(|k| k.partial).count();
            let mut detail = format!("{} ({} kinds, build {})", store.display(), m.kinds.len(), m.build_id);
            if partial > 0 {
                detail += &format!("; {partial} kinds built from a narrowed list: `cargo dev import` completes them");
            }
            if failed > 0 {
                detail += &format!("; {failed} entries failed (`cargo dev store` shows where)");
            }
            line(true, "the dev store", &detail);
        }
        Err(_) => {
            line(false, "the dev store", &format!("none at {}", store.display()));
            next.get_or_insert("cargo dev import");
        }
    }

    let baseline = baseline_dir()?;
    if has_traces(&baseline) {
        line(true, "the trace baseline", &baseline.display().to_string());
    } else {
        line(
            false,
            "the trace baseline",
            &format!("none at {} (needed only to check a sim change)", baseline.display()),
        );
        next.get_or_insert("cargo dev baseline");
    }

    println!();
    if blocked {
        return Err("install what is missing above, then run `cargo dev doctor` again".into());
    }
    match next {
        Some(n) => println!("next: {n}"),
        None => println!("everything is here: `cargo dev play` runs the game, `cargo dev check` checks a change"),
    }
    Ok(())
}
