//! Capture one offline screen. Keep the original and every revision in separate folders.

mod scene;

use crate::{Res, cargo, output, root, with_args};
use scene::{Route, Scene};
use serde_json::{Value, json};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

// Different name widths and portraits make tight layouts easier to spot.
const LINEUP: &str = "shaggy,batman,wonderwoman,finn,garnet,jake,superman,taz";

// A new menu profile normally picks an icon at random. Use one of the default choices in both takes.
fn menu_settings() -> Value {
    let icon = "ProfileIcon_WB_WaterTower";
    json!({"hydra":{"profile_icon":{
        "slug":"profile_icon_wb_watertower",
        "path":format!("/Game/Panda_Main/Blueprints/Rewards/ProfileIcons/{icon}.{icon}")
    }}})
}

fn file_error(path: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    |e| format!("{}: {e}", path.display())
}

// Check each existing directory from the root down before reading a saved recipe or writing files.
fn local_folder(path: &Path) -> Res<()> {
    let actual = path.canonicalize().map_err(file_error(path))?;
    let parent = path.parent().unwrap().canonicalize().map_err(file_error(path))?;
    if !path.is_dir() || actual != parent.join(path.file_name().unwrap()) {
        return Err(format!("expected a local folder at {}", path.display()));
    }
    Ok(())
}

fn next_take(folder: &Path) -> Res<PathBuf> {
    for number in 1.. {
        let path = folder.join(format!("after-{number}"));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(file_error(&path)(e)),
        }
    }
    unreachable!()
}

fn stamp(path: &Path) -> Res<Value> {
    let file = fs::metadata(path).map_err(file_error(path))?;
    let time = file.modified().map_err(file_error(path))?;
    Ok(json!([path, file.len(), time]))
}

/// Compare the effective defaults and data as well as the command line. A new build is expected.
fn inputs(scene: &Scene, store: &Path) -> Res<Value> {
    let mut inputs = json!({"view":scene.label,"store":stamp(&store.join("store.json"))?});
    match &scene.route {
        Route::Launcher(page) => inputs["page"] = json!(page),
        Route::Script { lines, players, .. } => {
            inputs["script"] = json!(lines);
            if players.is_some() {
                inputs["lineup"] = json!(LINEUP);
            } else {
                inputs["settings"] = menu_settings();
            }
        }
        Route::Replay { name, .. } => {
            // Same search order as the game (mvs_sim_trace::run::shown_trace).
            let traces = match std::env::var_os("MVS_TRACES") {
                Some(dir) => root().join(dir),
                None => {
                    let scratch = output::main_tree()?.join(".scratch");
                    let traces = scratch.join("traces");
                    if traces.is_dir() { traces } else { scratch.join("baseline") }
                }
            };
            inputs["recording"] = stamp(&traces.join(format!("{name}.trace")))?;
        }
    }
    Ok(inputs)
}

// Include the app in feature resolution to reuse its renderer, UI and sim. Only build the
// launcher picture tool, then run that exact executable even with a custom target directory.
fn launcher(args: &[String]) -> Res<()> {
    let build = [
        "build",
        "--profile",
        "trace",
        "-p",
        "mvs-app",
        "-p",
        "mvs-ui",
        "--bin",
        "launcher-shots",
        "--features",
        "mvs-ui/custom-fighters",
        "--message-format=json-render-diagnostics",
    ];
    eprintln!("> cargo {}", build.join(" "));
    let out = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(build)
        .current_dir(root())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("launcher-shots build failed".into());
    }
    let exe = out
        .stdout
        .split(|&b| b == b'\n')
        .find_map(|line| {
            let v = serde_json::from_slice::<Value>(line).ok()?;
            if v["reason"] != "compiler-artifact" || v["target"]["name"] != "launcher-shots" {
                return None;
            }
            v["executable"].as_str().map(PathBuf::from)
        })
        .ok_or("Cargo did not report launcher-shots")?;
    eprintln!("> launcher-shots {}", args.join(" "));
    let status = Command::new(exe).args(args).current_dir(root()).status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err("launcher-shots failed".into()) }
}

fn capture(scene: &Scene, store: &Path, out: &Path) -> Res<()> {
    let [w, h] = scene.size;
    let mut args = vec![
        "--out".into(),
        out.display().to_string(),
        "--size".into(),
        format!("{w}x{h}"),
        "--store".into(),
        store.display().to_string(),
    ];
    let file = match &scene.route {
        Route::Launcher(page) => {
            args.extend(["--only".into(), page.to_string()]);
            launcher(&args)?;
            format!("launcher-{page}.png")
        }
        Route::Replay { name, tick } => {
            args.extend(["--replay".into(), name.clone(), "--shot".into(), tick.to_string()]);
            format!("shot-{tick}.png")
        }
        Route::Script { lines, frame, players, browser } => {
            let path = out.join("scene.jsonl");
            fs::write(&path, lines).map_err(file_error(&path))?;
            args.extend(["--input-script".into(), path.display().to_string()]);
            if let Some(n) = players {
                args.extend(["--results-test".into(), format!("teams:{n}"), "--fighters".into(), LINEUP.into()]);
            } else {
                // Scripted play with an explicit store skips both the launcher and online sign-in.
                let data = out.join("data");
                fs::create_dir(&data).map_err(file_error(&data))?;
                fs::write(data.join("settings.json"), menu_settings().to_string()).map_err(file_error(&data))?;
                args.push("--play".into());
                if *browser {
                    args.push("--fake-lobbies".into());
                }
            }
            format!("scene-f{frame}.png")
        }
    };
    if !matches!(scene.route, Route::Launcher(_)) {
        args.extend([
            "--background".into(),
            "--no-audio".into(),
            "--data".into(),
            out.join("data").display().to_string(),
        ]);
        cargo(&with_args(&["run", "--quiet", "--profile", "trace", "-p", "mvs-app", "--bin", "mvs"], &args))?;
    }
    let raw = out.join(file);
    check_picture(&raw, scene.size)?;
    fs::rename(&raw, out.join("preview.png")).map_err(file_error(&raw))
}

// A successful process can have exited before the shot. Check the expected file, size and PNG end.
fn check_picture(path: &Path, size: [u32; 2]) -> Res<()> {
    let bytes = fs::read(path).map_err(file_error(path))?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || bytes.get(16..20) != Some(&size[0].to_be_bytes())
        || bytes.get(20..24) != Some(&size[1].to_be_bytes())
        || !bytes.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82")
    {
        return Err(format!("expected a complete {}x{} PNG at {}", size[0], size[1], path.display()));
    }
    Ok(())
}

pub fn run(args: &[String]) -> Res<()> {
    if args.is_empty() || (args.len() == 1 && matches!(args[0].as_str(), "--help" | "-h" | "--list")) {
        println!("{}", scene::HELP);
        return Ok(());
    }
    let mut options = args.to_vec();
    let after = args[0] == "--after";
    let name = if after {
        if args.len() != 2 {
            return Err("use preview --after <name> alone to repeat the original options".into());
        }
        args[1].clone()
    } else if let Some(i) = args.iter().position(|s| s == "--before") {
        let name = args.get(i + 1).ok_or("give --before a name")?.clone();
        options.drain(i..=i + 1);
        name
    } else {
        SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis().to_string()
    };
    scene::check_name(&name)?;
    let shots = root().join(".shots");
    let folder = shots.join(format!("preview-{name}"));
    let before = folder.join("before");
    let recipe = before.join("scene.json");
    let saved = if after {
        for dir in [&shots, &folder, &before] {
            local_folder(dir)?;
        }
        let data = fs::read(&recipe).map_err(file_error(&recipe))?;
        let saved: Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        // Never execute a saved command line. Parse the same limited scene options again.
        options = serde_json::from_value(saved["options"].clone()).map_err(|e| e.to_string())?;
        Some(saved)
    } else {
        None
    };
    let scene = scene::parse(&options)?;
    let store = root().join(mvs_store::dev_store_dir());
    let expected = inputs(&scene, &store)?;
    let out = if let Some(saved) = saved {
        if saved["inputs"] != expected {
            return Err("scene, store or recording changed. Start another --before with a new name".into());
        }
        check_picture(&before.join("preview.png"), scene.size)?;
        next_take(&folder)?
    } else {
        fs::create_dir_all(&shots).map_err(file_error(&shots))?;
        local_folder(&shots)?;
        if let Err(e) = fs::create_dir(&folder) {
            if e.kind() == ErrorKind::AlreadyExists {
                return Err(format!(
                    "preview {name} exists. Repeat a completed capture with --after {name} or choose another name"
                ));
            }
            return Err(file_error(&folder)(e));
        }
        fs::create_dir(&before).map_err(file_error(&before))?;
        before.clone()
    };
    eprintln!("> {}", scene.label);
    capture(&scene, &store, &out)?;
    if inputs(&scene, &store)? != expected {
        return Err("the inputs changed during capture. Repeat with stable data".into());
    }
    println!("Picture: {}", out.join("preview.png").display());
    if after {
        let page = out.join("compare.html");
        let text = include_str!("preview/compare.html.txt").replace("@@LABEL@@", &scene.label);
        fs::write(&page, text).map_err(file_error(&page))?;
        println!("Compare: {}", page.display());
    } else {
        let settings = json!({"options":options,"inputs":expected});
        fs::write(&recipe, settings.to_string()).map_err(file_error(&recipe))?;
    }
    println!("Repeat: cargo dev preview --after {name}");
    Ok(())
}
