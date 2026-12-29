//! A linked worktree reads the main store and recordings by default. Check write destinations
//! before building the importer or recorder so a local experiment cannot replace those inputs.

use crate::{Res, root};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn main_tree() -> Res<PathBuf> {
    let here = root();
    if !here.join(".git").is_file() {
        return Ok(here);
    }
    let out = Command::new("git")
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .current_dir(here)
        .output()
        .map_err(|e| format!("cannot locate the main worktree: {e}"))?;
    if !out.status.success() {
        return Err("cannot locate the main worktree with git rev-parse".into());
    }
    let common = String::from_utf8(out.stdout).map_err(|e| e.to_string())?;
    Path::new(common.trim()).parent().map(|p| p.components().collect()).ok_or("missing git directory".into())
}

/// Use exactly the output option the child will see. Reject ambiguous duplicate destinations.
pub fn option(args: &[String], flag: &str) -> Res<Option<PathBuf>> {
    let mut found = None;
    for (i, _) in args.iter().enumerate().filter(|(_, s)| *s == flag) {
        if found.is_some() {
            return Err(format!("give {flag} only once"));
        }
        let value = args.get(i + 1).filter(|s| !s.is_empty() && !s.starts_with("--"));
        found = Some(PathBuf::from(value.ok_or_else(|| format!("{flag} needs a directory"))?));
    }
    Ok(found)
}

/// Resolve junctions even when the last part of the destination does not exist yet.
fn resolve(path: &Path) -> Res<PathBuf> {
    match path.canonicalize() {
        Ok(full) => Ok(full),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(format!("{}: {e}", path.display()));
            };
            Ok(resolve(parent)?.join(name))
        }
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub fn check(dir: &Path, operation: &str) -> Res<()> {
    let here = root();
    let dest = here.join(dir);
    eprintln!("> {operation} writes to {}", dest.display());
    let main = main_tree()?;
    if here == main {
        return Ok(());
    }
    let dest = resolve(&dest)?;
    let content = main.join("content");
    let config = content.join("local.json");
    let custom = match std::fs::read_to_string(&config) {
        Ok(s) => {
            let json: serde_json::Value = serde_json::from_str(&s).map_err(|e| format!("{}: {e}", config.display()))?;
            json.get("store").and_then(|s| s.as_str()).map(|s| content.join(s))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{}: {e}", config.display())),
    };
    for shared in [main.join(".scratch/baseline"), content.join(".store")].into_iter().chain(custom) {
        if dest.starts_with(resolve(&shared)?) {
            return Err(format!(
                "this worktree shares {} with main. Use a private folder for writes (import --store <dir>, \
                 MVS_RUST_TRACES for baseline, or trace --record <dir>)",
                shared.display()
            ));
        }
    }
    Ok(())
}
