//! `cargo dev test`: runs the tests and says how many of the passes checked nothing. A test that needs the dev
//! store, a recording or a graphics device prints a note and passes without them, and cargo hides a passing test's
//! output: this asks for that output, reads the notes out of it and sums them up after the run.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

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

/// Whether a line a test printed says it checked nothing, and for lack of what.
fn lack_of(line: &str) -> Option<Lack> {
    let l = line.to_ascii_lowercase();
    if !(l.contains("skipped") || l.contains("nothing checked") || l.contains("not checked") || l.starts_with("skip:"))
    {
        return None;
    }
    Some(if l.contains("tape") || l.contains("trace") || l.contains("oracle") {
        Lack::Recording
    } else if l.contains("store") || l.contains("bundle") || l.contains("import") || l.contains("initbank") {
        Lack::Store
    } else if l.contains("device") {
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
}

/// Reads one test program's output: prints it as cargo would without `--show-output`, and counts the passed tests
/// whose output holds a note.
struct Reader {
    /// Inside the harness's dump of the passed tests' output, which is not printed.
    in_successes: bool,
    /// What the passed test whose output is being read lacked, once a note said so.
    block: Option<Option<Lack>>,
    /// Prints the lines cargo would print (off in this module's own tests).
    print: bool,
}

impl Reader {
    fn show(&self, line: &str) {
        if self.print {
            println!("{line}");
        }
    }

    fn end_block(&mut self, sums: &mut Sums) {
        if let Some(Some(lack)) = self.block.take() {
            *sums.unchecked.entry(lack).or_default() += 1;
        }
    }

    fn line(&mut self, line: &str, sums: &mut Sums) {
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
        if line.starts_with("---- ") && line.ends_with(" stdout ----") {
            self.end_block(sums);
            self.block = Some(None);
        } else if line == "successes:" {
            // (the list of the passed tests' names follows the dump: neither is printed)
            self.end_block(sums);
        } else if line == "failures:" || line.starts_with("test result:") {
            self.end_block(sums);
            self.in_successes = false;
            self.show(line);
        } else if let Some(found) = &mut self.block
            && found.is_none()
        {
            *found = lack_of(line);
        }
    }
}

/// `cargo test` over `scope` with the passed tests' output shown to this reader, then the summary.
pub fn run(scope: &[&str], rest: &[&str]) -> Res<()> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut args = vec!["test", "--profile", "trace", "--no-fail-fast"];
    args.extend(scope);
    args.extend(rest);
    eprintln!("> cargo {} -- --show-output  (the passed tests' output is read, not printed)", args.join(" "));
    args.extend(["--", "--show-output"]);
    let mut child = Command::new(cargo)
        .args(&args)
        .current_dir(root())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cargo did not start: {e}"))?;
    let out = child.stdout.take().ok_or("no output from cargo")?;
    let mut sums = Sums::default();
    let mut reader = Reader { in_successes: false, block: None, print: true };
    for line in BufReader::new(out).lines() {
        let line = line.map_err(|e| e.to_string())?;
        reader.line(line.trim_end(), &mut sums);
    }
    reader.end_block(&mut sums);
    let status = child.wait().map_err(|e| e.to_string())?;

    let unchecked: u64 = sums.unchecked.values().sum();
    println!();
    println!(
        "{} passed, {} failed, {} ignored. Of the passed, {} checked something and {unchecked} did not:",
        sums.passed,
        sums.failed,
        sums.ignored,
        sums.passed.saturating_sub(unchecked)
    );
    if unchecked == 0 {
        println!("  (none: every passed test ran its check)");
    }
    for (lack, n) in &sums.unchecked {
        println!("  {n:>5} lacked {}", lack.label());
    }
    if status.success() { Ok(()) } else { Err("tests failed".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_names_what_was_missing() {
        assert_eq!(lack_of("no dev store: skipped"), Some(Lack::Store));
        assert_eq!(lack_of("note: no trace x.trace; nothing checked"), Some(Lack::Recording));
        assert_eq!(lack_of("no device: skipped"), Some(Lack::Device));
        assert_eq!(lack_of("note: INPUT_TAPE names no tape: not checked"), Some(Lack::Recording));
        assert_eq!(lack_of("12 frames compared"), None);
    }

    #[test]
    fn the_output_of_passed_tests_is_counted_and_hidden() {
        let out = "running 3 tests\ntest a ... ok\ntest b ... ok\ntest c ... ok\n\nsuccesses:\n\n---- a stdout ----\n\
                   no dev store: skipped\n\n---- b stdout ----\nall good\n\n\nsuccesses:\n    a\n    b\n\n\
                   test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s";
        let mut sums = Sums::default();
        let mut reader = Reader { in_successes: false, block: None, print: false };
        for l in out.lines() {
            reader.line(l, &mut sums);
        }
        reader.end_block(&mut sums);
        assert_eq!((sums.passed, sums.failed, sums.ignored), (3, 0, 1));
        assert_eq!(sums.unchecked.get(&Lack::Store), Some(&1));
        assert_eq!(sums.unchecked.len(), 1);
    }
}
