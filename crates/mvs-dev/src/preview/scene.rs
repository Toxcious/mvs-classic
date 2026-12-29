//! Fixed offline routes into the game and launcher. Only the options for that screen are accepted.

use crate::Res;
use serde_json::json;
use std::collections::BTreeMap;

pub const HELP: &str = "cargo dev preview <scene> [options] [--size WxH] [--before <name>]
cargo dev preview --after <name>

  menu          settled main menu
  settings      game settings
  local         Local Play
  characters    Lab character selector
  stages        stage selection with weather
  lobby         offline custom lobby
  room-host, room-guest
                Room Settings preview with custom gravity and jump height
  lobbies       browser with simulated listings
  results       synthetic team results (--players 2..8, default 4)
                Use --frame N for the screens above (60 frames per second).
                --hover X,Y moves the pointer there up to 60 frames before the shot.
  hud           recorded match (--match NAME --tick N, default hud-run at 825)
  launcher      launcher Home with sample data
  launcher-settings, launcher-online, mods
                launcher settings, connection results or mod list with sample data

Each run uses isolated settings. Sizes default to 1920x1080 or 1600x900 for the launcher.
Give the first shot a name with --before or use the printed name. Run --after for each revision.
  cargo dev preview results --players 8 --before scoreboard
  cargo dev preview --after scoreboard";

pub(super) struct Scene {
    pub label: String,
    pub size: [u32; 2],
    pub route: Route,
}

pub(super) enum Route {
    Launcher(&'static str),
    Replay { name: String, tick: u32 },
    Script { lines: String, frame: u32, players: Option<u32>, browser: bool },
}

pub(super) fn check_name(name: &str) -> Res<()> {
    if name.len() > 80
        || !name.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return Err("use a short name starting with a letter or digit, with only letters, digits, - and _".into());
    }
    Ok(())
}

fn size(text: &str) -> Res<[u32; 2]> {
    let bad = "use --size WxH, from 320x180 to 4096x4096";
    let (w, h) = text.split_once('x').ok_or(bad)?;
    let w = w.parse().map_err(|_| bad)?;
    let h = h.parse().map_err(|_| bad)?;
    if !(320..=4096).contains(&w) || !(180..=4096).contains(&h) {
        return Err(bad.into());
    }
    Ok([w, h])
}

fn modal(class: &str, id: &str) -> String {
    json!({"f":0,"ev":"do","what":"showModal","args":[class,id]}).to_string()
}

pub(super) fn parse(args: &[String]) -> Res<Scene> {
    let (scene, rest) = args.split_first().ok_or("choose a scene with cargo dev preview --help")?;
    let mut flags = BTreeMap::new();
    for pair in rest.chunks(2) {
        let [key, value] = pair else { return Err(format!("{} needs a value", pair[0])) };
        if flags.insert(key.as_str(), value.as_str()).is_some() {
            return Err(format!("give {key} only once"));
        }
    }
    let scene = scene.as_str();
    let default = if matches!(scene, "launcher" | "launcher-settings" | "launcher-online" | "mods") {
        "1600x900"
    } else {
        "1920x1080"
    };
    let [w, h] = size(flags.remove("--size").unwrap_or(default))?;
    let (title, route) = match scene {
        "launcher" => ("Launcher".into(), Route::Launcher("home-ready")),
        "launcher-settings" => ("Launcher settings".into(), Route::Launcher("settings-general")),
        "launcher-online" => ("Launcher connection test".into(), Route::Launcher("settings-online-tested")),
        "mods" => ("Launcher mods".into(), Route::Launcher("mods-list")),
        "hud" => {
            let name = flags.remove("--match").unwrap_or("hud-run");
            check_name(name)?;
            let tick = flags.remove("--tick").unwrap_or("825").parse().map_err(|_| "expected --tick N")?;
            (format!("{name} · tick {tick}"), Route::Replay { name: name.into(), tick })
        }
        _ => {
            let mut players = None;
            let hover = flags.remove("--hover");
            let (mut title, events, default) = match scene {
                "menu" => ("Main menu".into(), String::new(), if hover.is_some() { "60" } else { "0" }),
                "settings" => ("Settings".into(), modal("UI_PreferencesRework", "settings"), "90"),
                "local" => ("Local Play".into(), modal("UI_LocalPlay", "localPlay"), "90"),
                "characters" => {
                    let args = ["UI_LAB_CharacterSelector", "labCharacterSelector", "lab"];
                    let open = json!({"f":0,"ev":"do","what":"showModal","args":args});
                    ("Lab character select".into(), open.to_string(), "90")
                }
                "stages" => {
                    let open = json!({"f":0,"ev":"do","what":"stageSelect","args":["confirm","weather"]});
                    ("Stage select".into(), open.to_string(), "90")
                }
                "lobby" => ("Custom lobby".into(), modal("WBP_CustomGame", "customGame"), "90"),
                "room-host" | "room-guest" => {
                    let who = if scene == "room-host" { "host" } else { "guest" };
                    let lobby = modal("WBP_CustomGame", "customGame");
                    let physics = json!({"gravity": 50, "jump": 125});
                    let edit = json!({"f":40,"ev":"do","what":"lobbyOption","args":["physics",physics]});
                    let open = json!({"f":60,"ev":"do","what":"lobbySettings","args":[who]});
                    (format!("Room Settings ({who})"), format!("{lobby}\n{edit}\n{open}"), "150")
                }
                "lobbies" => ("Sample lobbies".into(), modal("CustomGameBrowser", "customGames"), "90"),
                "results" => {
                    let n = flags
                        .remove("--players")
                        .unwrap_or("4")
                        .parse()
                        .ok()
                        .filter(|n| (2..=8).contains(n))
                        .ok_or("expected --players 2..8")?;
                    players = Some(n);
                    (format!("Results · {n} players"), String::new(), "480")
                }
                _ => return Err(format!("unknown preview {scene}. See cargo dev preview --help")),
            };
            let frame = flags
                .remove("--frame")
                .unwrap_or(default)
                .parse::<u32>()
                .ok()
                .filter(|n| *n <= 3600)
                .ok_or("expected --frame 0..3600")?;
            // Inline shots also set the script's end. Command line shots alone can exit a frame early.
            let mut lines = format!("{}\n{events}\n", json!({"shots":[frame]}));
            // The initial pointer is over a tile in the Lab. Keep its animated hover out of a
            // roster comparison unless the developer chose a specific point.
            if let Some(point) = hover.or((scene == "characters").then_some("1,1")) {
                let bad = "expected --hover X,Y inside the picture";
                let (x, y) = point.split_once(',').ok_or(bad)?;
                let x = x.parse::<u32>().ok().filter(|x| *x < w).ok_or(bad)?;
                let y = y.parse::<u32>().ok().filter(|y| *y < h).ok_or(bad)?;
                let event = json!({"f":frame.saturating_sub(60),"ev":"move","x":x,"y":y});
                lines.push_str(&event.to_string());
                if hover.is_some() {
                    title.push_str(&format!(" · hover {x},{y}"));
                }
            }
            (format!("{title} · frame {frame}"), Route::Script { lines, frame, players, browser: scene == "lobbies" })
        }
    };
    if let Some(key) = flags.keys().next() {
        return Err(format!("{scene} does not accept {key}. See cargo dev preview --help"));
    }
    Ok(Scene { label: format!("{title} · {w} × {h}"), size: [w, h], route })
}
