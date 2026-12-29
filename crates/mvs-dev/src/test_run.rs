//! `cargo dev test`: count passing tests that report a missing input. The public suite can run without the
//! developer's data. A named check or a strict suite needs all its inputs.
//!
//! Cargo runs one test program after another; this runs them side by side. All together use the threads of
//! `RUST_TEST_THREADS` (every logical processor without it), and a program whose tests keep real time runs alone.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use serde_json::Value;

use crate::{Res, root};

/// What a test that passed without checking lacked, from its note.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Lack {
    Store,
    Recording,
    Device,
    Other,
}

impl Lack {
    fn label(self) -> &'static str {
        match self {
            Lack::Store => "the dev store, or a newer import of it (cargo dev import)",
            Lack::Recording => "a recording: a tape or trace this repo does not hold, or your baseline",
            Lack::Device => "a graphics or sound device",
            Lack::Other => "something else",
        }
    }
}

/// Recognize a missing input, without treating counts such as "0 skipped" as a missing fixture.
fn lack_of(line: &str) -> Option<Lack> {
    let l = line.trim().to_ascii_lowercase();
    if !(l.starts_with("skip:")
        || l.starts_with("skip ")
        || l.contains("nothing checked")
        || l.contains("nothing to check")
        || l.contains("not checked")
        || l == "exe audio tapes: 0 matches compared"
        || l.ends_with("voice tapes not compared")
        || l.contains(": skipped")
        || l.ends_with("; skipped")
        || l.ends_with(", skipped")
        || l.contains(", skipping ")
        || l.ends_with(" skipped") && (l.starts_with("no ") || l.starts_with("guard:")))
    {
        return None;
    }
    Some(if l.contains("tape") || l.contains("trace") || l.contains("oracle") {
        Lack::Recording
    } else if l.contains("store") || l.contains("bundle") || l.contains("import") || l.contains("initbank") {
        Lack::Store
    } else if l.contains("device") || l.contains("gpu") {
        Lack::Device
    } else {
        Lack::Other
    })
}

/// The run's numbers, read from the test harness's output.
#[derive(Default)]
struct Sums {
    passed: u64,
    failed: u64,
    ignored: u64,
    /// The tests that passed with a note, by what they lacked.
    unchecked: BTreeMap<Lack, u64>,
}

impl Sums {
    /// `test result: ok. 12 passed; 0 failed; 1 ignored; ...`
    fn result_line(&mut self, line: &str) {
        let count = |word: &str| -> u64 {
            let before = line.split(word).next().unwrap_or("");
            before.rsplit([' ', '.', ';']).find(|w| !w.is_empty()).and_then(|n| n.parse().ok()).unwrap_or(0)
        };
        self.passed += count(" passed");
        self.failed += count(" failed");
        self.ignored += count(" ignored");
    }

    fn missing(&self) -> u64 {
        self.unchecked.values().sum()
    }

    fn verify(&self, strict: bool) -> Res<u64> {
        let missing = self.missing();
        if self.failed > 0 {
            Err(format!("{} tests failed", self.failed))
        } else if self.passed == 0 && self.ignored == 0 {
            Err("no tests selected. Check the filter and enabled features".into())
        } else if self.passed == 0 {
            Err("all selected tests were ignored".into())
        } else if missing >= self.passed || (strict && missing > 0) {
            Err(format!("{missing} of {} passing tests reported missing inputs", self.passed))
        } else {
            Ok(self.passed - missing)
        }
    }
}

/// Reads one test program's output: prints it as cargo would without `--show-output`, and counts the passed tests
/// whose output holds a note.
struct Reader<'a> {
    /// Inside the harness's dump of the passed tests' output, which is not printed.
    in_successes: bool,
    /// The passed test being read and what it lacked, once a note said so.
    block: Option<(&'a str, Option<Lack>)>,
    /// Prints the lines cargo would print (off in this module's own tests).
    print: bool,
}

impl<'a> Reader<'a> {
    fn show(&self, line: &str) {
        if self.print {
            println!("{line}");
        }
    }

    fn end_block(&mut self, sums: &mut Sums) {
        if let Some((name, Some(lack))) = self.block.take() {
            let count = sums.unchecked.entry(lack).or_default();
            *count += 1;
            // Enough names for a focused rerun, even if an entire store is missing.
            if self.print && *count <= 5 {
                println!("missing input for {name}");
            }
        }
    }

    fn line(&mut self, line: &'a str, sums: &mut Sums) {
        if line.starts_with("test result:") {
            sums.result_line(line);
        }
        if !self.in_successes {
            if line == "successes:" {
                self.in_successes = true;
            } else {
                self.show(line);
            }
            return;
        }
        if let Some(name) = line.strip_prefix("---- ").and_then(|s| s.strip_suffix(" stdout ----")) {
            self.end_block(sums);
            self.block = Some((name, None));
        } else if line == "successes:" {
            // (the list of the passed tests' names follows the dump: neither is printed)
            self.end_block(sums);
        } else if line == "failures:" || line.starts_with("test result:") {
            self.end_block(sums);
            self.in_successes = false;
            self.show(line);
        } else if let Some((_, found)) = &mut self.block
            && found.is_none()
        {
            *found = lack_of(line);
        }
    }
}

fn read_output(output: &str, print: bool, sums: &mut Sums) {
    let mut reader = Reader { in_successes: false, block: None, print };
    for line in output.lines() {
        reader.line(line.trim_end(), sums);
    }
    reader.end_block(sums);
}

/// A focused suite must run at least one test and cannot silently skip a fixture.
pub(super) fn checked(output: &[u8], print: bool) -> Option<u64> {
    let mut sums = Sums::default();
    read_output(&String::from_utf8_lossy(output), print, &mut sums);
    if print {
        for (missing, count) in &sums.unchecked {
            eprintln!("{count} lacked {}", missing.label());
        }
    }
    sums.verify(true).ok()
}

/// The arguments of `cargo dev test`: what builds the tests, and what each test program is run with.
#[derive(Debug, Default, PartialEq, Eq)]
struct Args {
    build: Vec<String>,
    program: Vec<String>,
    /// Names targets (`--lib`, `--test`, ...): the documentation's tests are not among them.
    targets: bool,
    strict: bool,
}

/// A positive name filter can come before or after `--`. Excluding a test from a suite still runs a suite.
fn focused(program: &[String]) -> bool {
    let mut args = program.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--skip" | "--test-threads" | "--format" | "--color" | "--shuffle-seed" | "--logfile" | "-Z" => {
                args.next();
            }
            "--ignored" | "--exact" => return true,
            name if !name.starts_with('-') => return true,
            _ => {}
        }
    }
    false
}

/// Splits as cargo does: a bare word is a test's name, and what follows `--` is the test program's.
fn split_args(rest: &[&str]) -> Args {
    const VALUED: &[&str] = &[
        "-p",
        "--package",
        "--exclude",
        "--features",
        "-F",
        "--test",
        "--bin",
        "--example",
        "--target",
        "-j",
        "--jobs",
    ];
    let mut args = Args::default();
    let mut it = rest.iter();
    while let Some(&a) = it.next() {
        if a == "--" {
            args.program.extend(it.by_ref().map(|x| (*x).to_string()));
        } else if a == "--strict" {
            args.strict = true;
        } else if a.starts_with('-') {
            args.targets |= matches!(
                a.split('=').next().unwrap_or(a),
                "--lib" | "--bins" | "--bin" | "--tests" | "--test" | "--examples" | "--example" | "--all-targets"
            );
            args.build.push(a.to_string());
            if VALUED.contains(&a) {
                args.build.extend(it.next().map(|x| (*x).to_string()));
            }
        } else {
            args.program.push(a.to_string());
        }
    }
    args.strict |= focused(&args.program);
    args
}

/// A built test program.
#[derive(Clone, Debug)]
struct Program {
    /// `<crate> <target>`.
    name: String,
    exe: PathBuf,
    /// Its package's folder, where cargo runs it.
    dir: PathBuf,
    /// Its tests by the run's filters.
    tests: usize,
    /// Its tests keep real time: nothing runs beside it.
    alone: bool,
}

/// The programs a package's manifest says run alone: `[package.metadata.tests] alone = ["<target>", ...]`.
fn alone_of(cargo: &OsStr) -> Res<HashSet<(String, String)>> {
    let out = Command::new(cargo)
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(root())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cargo metadata did not start: {e}"))?;
    let meta: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
    let mut found = HashSet::new();
    for p in meta["packages"].as_array().into_iter().flatten() {
        for t in p["metadata"]["tests"]["alone"].as_array().into_iter().flatten() {
            let (Some(p), Some(t)) = (p["name"].as_str(), t.as_str()) else { continue };
            found.insert((p.to_string(), t.to_string()));
        }
    }
    Ok(found)
}

/// Builds the test programs and reports whether any selected library supports doctests.
fn build(cargo: &OsStr, args: &[String]) -> Res<(Vec<Program>, bool)> {
    let alone = alone_of(cargo)?;
    let mut child = Command::new(cargo)
        .args(["test", "--profile", "trace", "--no-run", "--message-format=json-render-diagnostics"])
        .args(args)
        .current_dir(root())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cargo did not start: {e}"))?;
    let out = child.stdout.take().ok_or("no output from cargo")?;
    let mut programs = Vec::new();
    let mut docs = false;
    for line in BufReader::new(out).lines() {
        let line = line.map_err(|e| e.to_string())?;
        let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
        if m["reason"] != "compiler-artifact" || m["profile"]["test"] != true {
            continue;
        }
        let Some(exe) = m["executable"].as_str() else { continue };
        let dir = Path::new(m["manifest_path"].as_str().unwrap_or("")).parent().unwrap_or(Path::new("")).to_path_buf();
        let package = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let target = m["target"]["name"].as_str().unwrap_or("").to_string();
        docs |= m["target"]["doctest"] == true;
        let alone = alone.contains(&(package.clone(), target.clone()));
        programs.push(Program { name: format!("{package} {target}"), exe: exe.into(), dir, tests: 0, alone });
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() { Ok((programs, docs)) } else { Err("the tests did not build".into()) }
}

/// The threads the tests may use together: `RUST_TEST_THREADS`, or every logical processor.
fn thread_budget() -> usize {
    let given = std::env::var("RUST_TEST_THREADS").ok().and_then(|n| n.parse().ok()).filter(|n| *n > 0);
    given.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, std::num::NonZero::get))
}

/// List tests in parallel before running any of them. Join contiguous groups in Cargo's order so a
/// failed listing reports the same first error as a serial pass.
fn discover(waiting: &mut [Program], budget: usize, list: impl Fn(&mut Program) -> Res<()> + Sync) -> Res<()> {
    if waiting.len() < 2 || budget == 1 {
        return waiting.iter_mut().try_for_each(list);
    }
    let size = waiting.len().div_ceil(budget);
    std::thread::scope(|s| {
        let mut jobs = Vec::new();
        for group in waiting.chunks_mut(size) {
            let list = &list;
            jobs.push(s.spawn(move || group.iter_mut().try_for_each(list)));
        }
        for job in jobs {
            job.join().expect("test discovery worker panicked")?;
        }
        Ok(())
    })
}

/// The next program to start with `free` of `budget` threads: the first that fits, the ones that run alone last and
/// only on an idle machine. Its place in `waiting` and its threads.
fn next_program(waiting: &[Program], free: usize, budget: usize) -> Option<(usize, usize)> {
    let shared = waiting.iter().position(|p| !p.alone && p.tests.min(budget) <= free);
    if let Some(i) = shared {
        // A single test can have its own pool, e.g. the baseline round trip. Give it the idle slot.
        let alone = waiting.len() == 1 && free == budget && waiting[i].tests == 1;
        let threads = if alone { budget } else { waiting[i].tests.min(budget) };
        return Some((i, threads));
    }
    // (its tests wait on the clock, not on the processor: twice the threads)
    (free == budget && !waiting.is_empty()).then_some((0, 2 * budget))
}

fn command(p: &Program, sysroot: &str) -> Command {
    let mut c = Command::new(&p.exe);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let libs = Path::new(sysroot).join(if cfg!(windows) { "bin" } else { "lib" });
    // (a procedural macro's tests load the compiler's own libraries)
    if let Ok(path) = std::env::join_paths(std::iter::once(libs).chain(std::env::split_paths(&path))) {
        c.env(if cfg!(windows) { "PATH" } else { "LD_LIBRARY_PATH" }, path);
    }
    c.current_dir(&p.dir).env("CARGO_MANIFEST_DIR", &p.dir).env_remove("RUST_TEST_NOCAPTURE");
    c
}

/// What one program printed and how it ended.
struct Ran {
    program: Program,
    threads: usize,
    seconds: f64,
    out: String,
    err: String,
    ok: bool,
}

fn run_program(program: Program, threads: usize, args: &[String], sysroot: &str) -> Ran {
    let start = Instant::now();
    let done = command(&program, sysroot)
        .args(args)
        .arg("--show-output")
        .env("RUST_TEST_THREADS", threads.to_string())
        .env("MVS_MAX_THREADS", threads.to_string())
        .output();
    let seconds = start.elapsed().as_secs_f64();
    match done {
        Ok(o) => Ran {
            program,
            threads,
            seconds,
            out: String::from_utf8_lossy(&o.stdout).into_owned(),
            err: String::from_utf8_lossy(&o.stderr).into_owned(),
            ok: o.status.success(),
        },
        Err(e) => Ran { program, threads, seconds, out: String::new(), err: format!("did not start: {e}"), ok: false },
    }
}

/// Builds the tests of `scope`, runs their programs side by side within the thread budget, then prints the summary.
pub fn run(scope: &[&str], rest: &[&str]) -> Res<()> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let args = split_args(rest);
    if args.program.iter().any(|a| matches!(a.as_str(), "--nocapture" | "--no-capture")) {
        return Err("dev test needs captured output to identify missing inputs. Use cargo test for live output".into());
    }
    let mut to_build: Vec<String> = scope.iter().map(|s| (*s).to_string()).collect();
    to_build.extend(args.build.iter().cloned());
    eprintln!("> cargo test --profile trace --no-run {}", to_build.join(" "));
    let start = Instant::now();
    let (mut waiting, docs) = build(&cargo, &to_build)?;
    let built = start.elapsed().as_secs_f64();
    let start = Instant::now();
    let sysroot = Command::new("rustc").args(["--print", "sysroot"]).current_dir(root()).output();
    let sysroot = sysroot.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let budget = thread_budget();
    discover(&mut waiting, budget, |p| {
        let list = command(p, &sysroot)
            .args(&args.program)
            .arg("--list")
            .output()
            .map_err(|e| format!("could not list {}: {e}", p.name))?;
        if !list.status.success() {
            return Err(format!(
                "could not list {} ({}): {}",
                p.name,
                list.status,
                String::from_utf8_lossy(&list.stderr).trim()
            ));
        }
        p.tests = String::from_utf8_lossy(&list.stdout).lines().filter(|l| l.ends_with(": test")).count();
        Ok(())
    })?;
    waiting.retain(|p| p.tests > 0);
    waiting.sort_by(|a, b| b.tests.cmp(&a.tests).then_with(|| a.name.cmp(&b.name)));
    let discovery = start.elapsed().as_secs_f64();
    eprintln!("> {} test programs, {budget} threads together", waiting.len());

    let start = Instant::now();
    let mut sums = Sums::default();
    let mut failed: Vec<String> = Vec::new();
    let mut times: Vec<(f64, String)> = Vec::new();
    let (tx, rx) = std::sync::mpsc::channel::<Ran>();
    let (mut free, mut running) = (budget, 0);
    while running > 0 || !waiting.is_empty() {
        while let Some((i, threads)) = next_program(&waiting, free, budget) {
            let p = waiting.remove(i);
            free = free.saturating_sub(threads);
            running += 1;
            let (tx, args, sysroot) = (tx.clone(), args.program.clone(), sysroot.clone());
            std::thread::spawn(move || {
                let _ = tx.send(run_program(p, threads, &args, &sysroot));
            });
        }
        let r = rx.recv().map_err(|e| e.to_string())?;
        running -= 1;
        free = (free + r.threads).min(budget);
        println!("\n== {} ({:.1} s, {} threads)", r.program.name, r.seconds, r.threads);
        read_output(&r.out, true, &mut sums);
        if !r.ok {
            println!("{}", r.err);
            failed.push(r.program.name.clone());
        }
        times.push((r.seconds, r.program.name));
    }
    let ran = start.elapsed().as_secs_f64();
    let start = Instant::now();
    if !args.targets && docs {
        let mut c = Command::new(&cargo);
        c.args(["test", "--profile", "trace", "--doc", "--no-fail-fast"]);
        // A selected binary can enable features of a library's dependencies. Dropping its
        // package here makes Cargo build those dependencies again just for the doctests.
        c.args(to_build.iter().filter(|a| *a != "--no-fail-fast"));
        let out = c
            .arg("--")
            .args(&args.program)
            .arg("--show-output")
            .env_remove("RUST_TEST_NOCAPTURE")
            .current_dir(root())
            .stderr(Stdio::inherit())
            .output();
        let out = out.map_err(|e| format!("cargo did not start: {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout);
        read_output(&text, false, &mut sums);
        if !out.status.success() {
            println!("{text}");
            failed.push("the documentation's tests".into());
        }
    }
    let doctests = start.elapsed().as_secs_f64();
    times.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("\nbuild {built:.2} s, discovery {discovery:.2} s, tests {ran:.2} s, doctests {doctests:.2} s");
    for (s, name) in times.iter().take(5) {
        println!("  {s:>6.1} s  {name}");
    }

    println!();
    println!(
        "{} passed, {} failed, {} ignored. {} passing tests reported missing inputs.",
        sums.passed,
        sums.failed,
        sums.ignored,
        sums.missing()
    );
    for (lack, n) in &sums.unchecked {
        println!("  {n:>5} lacked {}", lack.label());
    }
    if !failed.is_empty() {
        return Err(format!("tests failed: {}", failed.join(", ")));
    }
    sums.verify(args.strict).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_names_what_was_missing() {
        assert_eq!(lack_of("no dev store: skipped"), Some(Lack::Store));
        assert_eq!(lack_of("no local store, skipping Lab Tools team drill"), Some(Lack::Store));
        assert_eq!(lack_of("no store: nothing to check"), Some(Lack::Store));
        assert_eq!(lack_of("skip wwise_bank_fixtures: no folder"), Some(Lack::Other));
        assert_eq!(lack_of("note: no trace x.trace; nothing checked"), Some(Lack::Recording));
        assert_eq!(lack_of("no device: skipped"), Some(Lack::Device));
        assert_eq!(lack_of("note: INPUT_TAPE names no tape: not checked"), Some(Lack::Recording));
        assert_eq!(lack_of("12 frames compared"), None);
        assert_eq!(lack_of("draws vectors: 56 equal, 0 differ, 0 skipped"), None);
    }

    fn program(name: &str, tests: usize, alone: bool) -> Program {
        Program { name: name.into(), exe: PathBuf::new(), dir: PathBuf::new(), tests, alone }
    }

    #[test]
    fn discovery_keeps_counts_and_errors_in_cargo_order() {
        let mut w = [program("a", 0, false), program("bb", 0, false), program("ccc", 0, true)];
        discover(&mut w, 2, |p| {
            p.tests = p.name.len();
            Ok(())
        })
        .unwrap();
        assert_eq!(w.each_ref().map(|p| p.tests), [1, 2, 3]);
        let result = discover(&mut w, 2, |p| if p.name == "a" { Ok(()) } else { Err(p.name.clone()) });
        assert_eq!(result, Err("bb".into()));
    }

    #[test]
    fn small_programs_share_the_threads_and_timed_ones_run_alone() {
        let w = [program("timed", 9, true), program("big", 300, false), program("small", 1, false)];
        assert_eq!(next_program(&w, 4, 4), Some((1, 4)));
        assert_eq!(next_program(&w, 2, 4), Some((2, 1)));
        assert_eq!(next_program(&w[2..], 4, 4), Some((0, 4)), "one test with its own workers");
        assert_eq!(next_program(&w[2..], 2, 4), Some((0, 1)), "another program still runs");
        assert_eq!(next_program(&[program("two", 2, false)], 4, 4), Some((0, 2)));
        assert_eq!(next_program(&w[..1], 3, 4), None, "something still runs");
        assert_eq!(next_program(&w[..1], 4, 4), Some((0, 8)));
        assert_eq!(next_program(&[], 4, 4), None);
    }

    #[test]
    fn arguments_go_to_the_build_or_to_the_programs() {
        let a = split_args(&["-p", "mvs-net", "--test", "all", "sessions::", "--", "--skip", "x"]);
        assert_eq!(a.build, ["-p", "mvs-net", "--test", "all"]);
        assert_eq!(a.program, ["sessions::", "--skip", "x"]);
        assert!(a.targets && a.strict);
        assert!(!split_args(&["-p", "mvs-net"]).targets);
        let suite = split_args(&["-p", "mvs-net", "--strict"]);
        assert!(suite.strict);
        assert_eq!(suite.build, ["-p", "mvs-net"]);
        assert!(split_args(&["--", "sessions::"]).strict);
        assert!(!split_args(&["--", "--skip", "round_trip_of_the_baselines"]).strict);
    }

    #[test]
    fn the_output_of_passed_tests_is_counted_and_hidden() {
        let out = "running 3 tests\ntest a ... ok\ntest b ... ok\ntest c ... ok\n\nsuccesses:\n\n---- a stdout ----\n\
                   no dev store: skipped\n\n---- b stdout ----\nall good\n\n\nsuccesses:\n    a\n    b\n\n\
                   test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s";
        let mut sums = Sums::default();
        read_output(out, false, &mut sums);
        assert_eq!((sums.passed, sums.failed, sums.ignored), (3, 0, 1));
        assert_eq!(sums.unchecked.get(&Lack::Store), Some(&1));
        assert_eq!(sums.unchecked.len(), 1);
        assert_eq!(sums.verify(false), Ok(2));
        assert_eq!(checked(out.as_bytes(), false), None);
        assert_eq!(checked(out.replace("no dev store: skipped", "checked").as_bytes(), false), Some(3));
    }

    #[test]
    fn even_a_non_strict_suite_needs_a_check() {
        let mut sums = Sums::default();
        assert!(sums.verify(false).is_err());
        sums.ignored = 1;
        assert!(sums.verify(false).is_err());
        sums.passed = 1;
        sums.unchecked.insert(Lack::Recording, 1);
        assert!(sums.verify(false).is_err());
    }
}
