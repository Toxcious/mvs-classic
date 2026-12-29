//! Each changed revision runs in a clean, offline process. A failed edit cannot overwrite
//! the last picture and a trial starts again from the same seed.

use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use super::{Result, package};

/// The page has a fixed local image source. No stage data or folder names are interpolated.
fn viewer(out: &Path, name: &str) -> Result<PathBuf> {
    fs::create_dir_all(out)?;
    let path = out.join(format!("{name}.html"));
    let html = include_str!("preview/watch.html").replace("@frame@", name);
    match fs::File::create_new(&path) {
        Ok(mut file) => file.write_all(html.as_bytes())?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            if path.symlink_metadata()?.len() != html.len() as u64 || fs::read(&path)? != html.as_bytes() {
                return Err(format!("{} already exists, choose another --out folder", path.display()).into());
            }
        }
        Err(e) => return Err(e.into()),
    }
    eprintln!("Open {} for the live preview", path.display());
    Ok(path)
}

#[derive(PartialEq)]
struct Stamp {
    path: PathBuf,
    time: SystemTime,
    bytes: u64,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let file = path.symlink_metadata().ok()?;
    Some(Stamp { path: path.to_owned(), time: file.modified().ok()?, bytes: file.len() })
}

fn refresh(args: &[std::ffi::OsString]) -> Result<Value> {
    let frame = std::process::Command::new(std::env::current_exe()?).args(args).output()?;
    let report: Value =
        serde_json::from_slice(&frame.stdout).map_err(|_| format!("stage tool exited with {}", frame.status))?;
    if !frame.status.success() {
        return Err(report["result"]["error"].as_str().unwrap_or("stage tool failed").to_owned().into());
    }
    let body = report["result"].clone();
    eprintln!("stage {} {} passed", report["command"], body["revision"]);
    Ok(body)
}

pub(super) fn run(folder: &Path, seconds: u32, script: Option<&Path>, picture: Option<(&Path, &str)>) -> Result<Value> {
    if !(1..=86400).contains(&seconds) {
        return Err("choose --watch between 1 and 86400 seconds".into());
    }
    let mut args = std::env::args_os().skip(1);
    let mut child_args = vec![];
    while let Some(arg) = args.next() {
        if arg == "--watch" {
            args.next();
        } else {
            child_args.push(arg);
        }
    }
    let page = picture.map(|(out, name)| viewer(out, name)).transpose()?;
    let until = Instant::now() + Duration::from_secs(u64::from(seconds));
    let mut previous: Vec<Stamp> = vec![];
    let mut last = None;
    let mut problem = None;
    let mut updates = 0_u32;
    loop {
        if previous.is_empty() || previous.iter().any(|old| stamp(&old.path).as_ref() != Some(old)) {
            let result = package::load(folder).map_err(Into::into).and_then(|p| {
                let mut paths = vec![folder.to_owned()];
                paths.extend(p.files.keys().map(|name| folder.join(name)));
                if let Some(script) = script {
                    paths.push(script.to_owned());
                }
                previous = paths.iter().filter_map(|path| stamp(path)).collect();
                if previous.len() != paths.len() {
                    previous.clear();
                }
                drop(p);
                refresh(&child_args)
            });
            match result {
                Ok(value) => {
                    last = Some(value);
                    updates += 1;
                    problem = None;
                }
                Err(error) => {
                    let error = error.to_string();
                    if problem.as_ref() != Some(&error) {
                        eprintln!("stage: {error}");
                    }
                    problem = Some(error);
                }
            }
        }
        if Instant::now() >= until {
            break;
        }
        std::thread::sleep(Duration::from_millis(650));
    }
    if let Some(error) = problem {
        return Err(error.into());
    }
    let mut body = last.ok_or("no revision was checked")?;
    body["updates"] = Value::from(updates);
    if let Some(path) = page {
        body["viewer"] = serde_json::to_value(path)?;
    }
    Ok(body)
}
