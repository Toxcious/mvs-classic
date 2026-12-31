//! Draws each launcher screen to a PNG, with made-up facts: the splash, setup's three steps (the build running and
//! stopped, its details), the guide, Home ready, rebuilding, with a problem, with an update offered (and its more
//! menu), updating, the more menu, the settings' tabs (the Online page in each of its states: servers
//! added, one option left, tested, a running game holding a change), the patch notes over Home. Home's picture and the patch
//! notes' come from a store when one is given. `--notes` shows the releases of a file in place of the made-up ones,
//! the first as the one installed: the launcher's kept list (`patch-notes.json` of its data folder), or one written
//! by hand to see a release's text before it is published (`[{"version": "0.2.0", "name": "..", "published_at":
//! "2026-03-01T12:00:00Z", "body": "<its Markdown>"}]`).
//!
//! `--only <prefix>` draws the screens whose name starts with it alone.
//!
//! (the port's own) Home with a crash notice, alone and under a repair problem.
//!
//! (the port's own) The Mods page: empty, its list, a mod opened, the mods applied with a clash, an apply that failed,
//! and Home with the mods on, applying and failed. `--mods <dir>` lists the `.pak` files of a folder and of the
//! folders in it, read in place (names and sizes only); `--mods-report <file>` a mod layer's report (`report.json`,
//! `mvs_pak::mods::ModReport`) for the applied shots. Without them the list is made up.
//!
//! Usage: launcher-shots --out <dir> [--size 1600x900] [--store <dir>] [--notes <file>] [--time <seconds>]
//!        [--only <prefix>] [--mods <dir>] [--mods-report <file>]

use std::path::{Path, PathBuf};

use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
use mvs_pak::mods::{ModEntry, ModList, ModReport};
use mvs_render::Assets;
use mvs_render::gpu::{Gpu, TexDesc, TexKind, TexViews};
use mvs_render::image::write_png;
use mvs_settings::ModTab;
use mvs_store::Store;
use mvs_ui::launcher::draw::Pointer;
use mvs_ui::launcher::mods::{Applied, ModFile, ModsView, on_count, rows};
use mvs_ui::launcher::notes::{self, NoteAge, PatchNote};
use mvs_ui::launcher::{
    Build, CrashNotice, HomeState, LauncherUi, LibraryRow, LogLine, Model, Note, OnlineSettingsView, Phase, PhaseState,
    Ping, Screen, ServerRow, Shortcuts, Source, Tone, words as w,
};
use mvs_ui::menu::online::{OfflineWhy, OnlineLine};

const PICTURE: &str = "/Game/Panda_Main/PreMatch/Maps/MapBG_TreeFort2v2SinglePlatform.MapBG_TreeFort2v2SinglePlatform";

struct Args {
    out: PathBuf,
    size: [u32; 2],
    store: Option<PathBuf>,
    notes: Option<PathBuf>,
    time: f64,
    only: String,
    mods: Option<PathBuf>,
    mods_report: Option<PathBuf>,
}

fn args() -> Result<Args, String> {
    let mut a = Args {
        out: PathBuf::from("."),
        size: [1600, 900],
        store: None,
        notes: None,
        time: 3.0,
        only: String::new(),
        mods: None,
        mods_report: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut val = || it.next().ok_or(format!("{arg}: no value"));
        match arg.as_str() {
            "--out" => a.out = PathBuf::from(val()?),
            "--store" => a.store = Some(PathBuf::from(val()?)),
            "--notes" => a.notes = Some(PathBuf::from(val()?)),
            "--time" => a.time = val()?.parse().map_err(|_| "--time: a number")?,
            "--only" => a.only = val()?,
            "--mods" => a.mods = Some(PathBuf::from(val()?)),
            "--mods-report" => a.mods_report = Some(PathBuf::from(val()?)),
            "--size" => {
                let v = val()?;
                let (x, y) = v.split_once('x').ok_or("--size: WxH")?;
                a.size = [x.parse().map_err(|_| "--size")?, y.parse().map_err(|_| "--size")?];
            }
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    Ok(a)
}

fn line(time: &str, tone: Tone, em: &str, text: &str) -> LogLine {
    LogLine { time: time.into(), tone, em: em.into(), text: text.into() }
}

/// Made-up releases' texts, in the Markdown a release's page is written in.
const NOTES: [([u32; 3], &str, &str); 3] = [
    (
        [0, 1, 1],
        "2026-02-14T18:00:00Z",
        "A second release, a few weeks after the first.

> [!IMPORTANT]
> This release changes the lobby protocol: everyone in a lobby needs it, and a [relay](https://example.org/relay)
> you host yourself must be updated with its players.

## New

- **Patch notes in the launcher.** The latest releases show as cards on the home screen; click one to read what
  changed.
- **A longer practice list.** The Lab's bot menu holds more behaviours, and remembers the one you picked.
  - The dummy can be told to tech in place, away or toward you.
  - A recorded input can loop.
- **Quicker rematches.** Both players pressing **REMATCH** start the next match without the results screen.

## Fixes

- **A queue that lost its connection** no longer leaves the pre-match screen waiting; it ends and says why.
- A long list in a drop-down now scrolls instead of running off the window.
- The settings' **Online** tab keeps the relay address you typed when the test fails.
- Text chat no longer opens while a controller's menu button is held.

## Performance

- Lower memory use in long sessions: screens and effects no longer in use are let go.
- The first match after the launcher opens starts sooner.

## Download

Download `MVS-Classic-0.1.1.zip`, unzip it and run the launcher.",
    ),
    (
        [0, 1, 0],
        "2026-01-20T12:00:00Z",
        "The first release.

## What's in it

- The open beta's roster, stages and match rules
- Local matches, the Lab and the tutorials
- Online play with rollback netcode",
    ),
    ([0, 0, 9], "2026-01-02T12:00:00Z", ""),
];

/// A release of `--notes`' file.
#[derive(serde::Deserialize)]
struct Kept {
    version: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    body: String,
}

/// The notes shown: the releases of `file`, else the made-up ones; the first is the one installed.
fn patch_notes(file: Option<&Path>) -> Result<Vec<PatchNote>, String> {
    let list: Vec<([u32; 3], String, String, String)> = match file {
        Some(f) => {
            let at = |e: &dyn std::fmt::Display| format!("{}: {e}", f.display());
            let kept: Vec<Kept> = serde_json::from_slice(&std::fs::read(f).map_err(|e| at(&e))?).map_err(|e| at(&e))?;
            kept.into_iter()
                .map(|k| {
                    let mut numbers = [0; 3];
                    for (n, part) in numbers.iter_mut().zip(k.version.split('.')) {
                        *n = part.parse().unwrap_or(0);
                    }
                    (numbers, k.name, k.published_at, k.body)
                })
                .collect()
        }
        None => NOTES
            .iter()
            .map(|([a, b, c], at, text)| {
                ([*a, *b, *c], format!("MVS Classic {a}.{b}.{c}"), (*at).into(), (*text).into())
            })
            .collect(),
    };
    let pictures = notes::pictures(&list.iter().map(|n| (n.0, notes::named_picture(&n.3))).collect::<Vec<_>>());
    Ok(list
        .into_iter()
        .zip(pictures)
        .enumerate()
        .map(|(k, (([major, minor, patch], title, at, text), picture))| PatchNote {
            version: format!("{major}.{minor}.{patch}"),
            title,
            date: notes::day(&at).map(|(y, m, d)| w::note_day(y, m, d)).unwrap_or_default(),
            age: if k == 0 { NoteAge::Current } else { NoteAge::Old },
            picture,
            blocks: notes::parse(&text),
        })
        .collect())
}

/// The facts the screens are drawn with.
fn model(notes: Vec<PatchNote>) -> Model {
    let mut m = Model::default();
    m.install.root = "D:\\Games\\MVS Classic\\data".into();
    m.install.space = Some(Note::new(w::space_ok("412.6 GB"), Tone::Ok));
    m.install.can_continue = true;
    m.install.can_default = true;
    m.beta.sources = Some(vec![
        Source {
            note: "The MultiVersus open beta".into(),
            path: "C:\\Program Files (x86)\\Steam\\steamapps\\content\\app_1818750\\depot_1818751\\MultiVersus\\Content\\Paks".into(),
            paks: PathBuf::from("C:/beta/Paks"),
            usable: true,
        },
        Source {
            note: "MultiVersus (2024): a later version, not the open beta".into(),
            path: "C:\\Program Files (x86)\\Steam\\steamapps\\common\\MultiVersus".into(),
            paks: PathBuf::from("C:/later/Paks"),
            usable: false,
        },
    ]);
    m.beta.chosen = Some(PathBuf::from("C:/beta/Paks"));
    let phase = |name: &str, state, n: &str| Phase { name: name.into(), state, n: n.into() };
    m.build = Build {
        frac: 0.43,
        now: "Models and textures".into(),
        count: "texture 3,214 / 7,980".into(),
        left: w::time_left(4),
        written: w::written("1.9 GB"),
        place: w::installing_to("D:\\Games\\MVS Classic\\data"),
        phases: vec![
            phase("Checking your copy", PhaseState::Done, ""),
            phase("Reading the beta's packages", PhaseState::Done, ""),
            phase("Characters", PhaseState::Done, ""),
            phase("Stages", PhaseState::Done, ""),
            phase("Models and textures", PhaseState::Now, "1 / 2"),
            phase("Effects and materials", PhaseState::Wait, "0 / 5"),
            phase("Sound and music", PhaseState::Wait, "0 / 2"),
            phase("Menus and text", PhaseState::Wait, "0 / 10"),
        ],
        log: vec![
            ("21:04:11".into(), Tone::Plain, "checking 61 files (24.8 GB)".into()),
            ("21:05:40".into(), Tone::Plain, "reading 31,206 packages".into()),
            ("21:06:02".into(), Tone::Warn, "texture T_Unused_01: no mips, skipped".into()),
            ("21:07:15".into(), Tone::Plain, "fighter: 26 built".into()),
        ],
        ..Build::default()
    };
    m.home.state = HomeState::Ready;
    m.home.status = (Tone::Plain, w::READY_TO_PLAY.into(), String::new());
    m.home.can_rebuild = true;
    m.home.check_updates = Some(true);
    m.home.problem = w::unreadable("the folder D:\\Beta is gone");
    m.log = vec![
        line("21:03:58", Tone::Plain, w::EM_STARTED, w::LAUNCHER_OPENED),
        line(
            "21:04:02",
            Tone::Ok,
            w::EM_FOUND,
            "C:\\Program Files (x86)\\Steam\\steamapps\\content\\app_1818750\\depot_1818751",
        ),
        line("21:04:03", Tone::Plain, w::EM_BUILDING, w::FROM_BETA),
        line("21:16:40", Tone::Ok, w::EM_BUILD_DONE, &w::built(33, 12, 4)),
        line("21:17:02", Tone::Warn, "", "The game could not start: the game data is not ready"),
    ];
    m.settings.root = "D:\\Games\\MVS Classic\\data".into();
    m.settings.beta = Some("C:\\Program Files (x86)\\Steam\\steamapps\\content\\app_1818750\\depot_1818751".into());
    m.settings.data = (Tone::Plain, w::READY.into());
    m.settings.beta_health = (Tone::Plain, w::FOUND.into());
    m.settings.can_rebuild = true;
    m.settings.shortcuts = Shortcuts { available: true, desktop: true, start_menu: false };
    m.notes = notes;
    m
}

/// The Mods page's facts: the mods folder shown, its list and files, the report of its layer.
struct ModsFacts {
    folder: String,
    list: ModList,
    files: Vec<ModFile>,
    report: Option<ModReport>,
}

/// The `.pak` files of `dir` and of the folders in it (read only: names and sizes), else made-up ones.
fn mods_facts(dir: Option<&Path>, report: Option<&Path>) -> Result<ModsFacts, String> {
    let mut files = Vec::new();
    match dir {
        Some(dir) => {
            let mut look = |d: &Path| {
                let Ok(rd) = std::fs::read_dir(d) else { return };
                for e in rd.flatten() {
                    let path = e.path();
                    let pak = path.extension().is_some_and(|x| x.eq_ignore_ascii_case("pak"));
                    if pak && let Ok(meta) = e.metadata() {
                        let relaunch = ["utoc", "ucas"].iter().any(|x| path.with_extension(x).is_file());
                        let file = e.file_name().to_string_lossy().into_owned();
                        files.push(ModFile { file, bytes: meta.len(), relaunch });
                    }
                }
            };
            look(dir);
            let subs: Vec<PathBuf> = std::fs::read_dir(dir)
                .map_err(|e| format!("{}: {e}", dir.display()))?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            for s in subs {
                look(&s);
            }
        }
        None => {
            for (file, bytes) in
                [("Luffy_P.pak", 4_184_095), ("Sonic_Pv3.5.pak", 6_422_484), ("shrek/ShrekV2_P.pak", 879_919)]
            {
                files.push(ModFile { file: file.into(), bytes, relaunch: false });
            }
        }
    }
    let report = match report {
        Some(f) => {
            let at = |e: &dyn std::fmt::Display| format!("{}: {e}", f.display());
            Some(serde_json::from_slice(&std::fs::read(f).map_err(|e| at(&e))?).map_err(|e| at(&e))?)
        }
        None => None,
    };
    let list =
        ModList { use_mods: true, mods: files.iter().map(|f| ModEntry { file: f.file.clone(), on: true }).collect() };
    let folder = "D:\\Games\\MVS Classic\\data\\mods".into();
    Ok(ModsFacts { folder, list, files, report })
}

/// The page's view of `f`, with its report or none.
fn mods_view(f: &ModsFacts, applied: bool) -> ModsView {
    let report = if applied { f.report.as_ref() } else { None };
    ModsView {
        use_mods: f.list.use_mods,
        folder: f.folder.clone(),
        rows: rows(&f.list, &f.files, report),
        replace: None,
        applied: if applied { Applied::Current } else { Applied::Pending },
        notes: Vec::new(),
        on: on_count(&f.list),
    }
}

/// Home's picture and the note pictures, from the store.
fn pictures(gpu: &Gpu, store: &Path, ui: &mut LauncherUi) -> Result<(), String> {
    let assets = Assets::open(Store::open(store).map_err(|e| e.to_string())?, gpu).map_err(|e| e.to_string())?;
    match assets.texture(PICTURE) {
        Ok(t) => ui.set_picture(Some(t)),
        Err(e) => eprintln!("launcher-shots: home's picture: {e}"),
    }
    for (k, name) in notes::PICTURES.iter().enumerate() {
        match assets.texture(name) {
            Ok(t) => ui.set_note_picture(k, Some(t)),
            Err(e) => eprintln!("launcher-shots: note picture {name}: {e}"),
        }
    }
    Ok(())
}

fn main() -> Result<(), String> {
    // (DXVK-native's settings, before any thread: the device reads them)
    mvs_d3d::set_linux_wsi();
    let a = args()?;
    std::fs::create_dir_all(&a.out).map_err(|e| e.to_string())?;
    let gpu = Gpu::new(None, false).map_err(|e| e.to_string())?;
    let target = gpu
        .texture(
            &TexDesc {
                kind: TexKind::D2,
                size: [a.size[0], a.size[1], 1],
                mips: 1,
                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                views: TexViews { rtv: true, srv: true, ..Default::default() },
            },
            &[],
        )
        .map_err(|e| e.to_string())?;
    let mut ui = LauncherUi::new(&gpu).map_err(|e| e.to_string())?;
    let base = model(patch_notes(a.notes.as_deref())?);
    type Shot = (&'static str, fn(&mut Model), (bool, Option<usize>, bool, bool));
    let none = (false, None, false, false);
    let shots: Vec<Shot> = vec![
        ("splash", |m| m.screen = Screen::Splash, none),
        ("setup-1-install", |m| m.screen = Screen::Install, none),
        ("setup-2-beta", |m| m.screen = Screen::Beta, none),
        ("setup-2-guide", |m| m.screen = Screen::Beta, (true, None, false, false)),
        (
            "setup-2-typed-path",
            |m| {
                m.screen = Screen::Beta;
                m.beta.problem = Some(Note::new(w::PATH_NO_FOLDER, Tone::Bad));
            },
            none,
        ),
        (
            "setup-2-overlap",
            |m| {
                m.screen = Screen::Beta;
                m.beta.overlap = true;
                m.install.root =
                    r"C:\Program Files (x86)\Steam\steamapps\content\app_1818750\depot_1818751\data".into();
            },
            none,
        ),
        ("setup-3-build", |m| m.screen = Screen::Build, none),
        (
            "setup-3-recovering",
            |m| {
                m.screen = Screen::Build;
                m.build.recovering = true;
            },
            none,
        ),
        ("home", |m| m.screen = Screen::Home, none),
        ("setup-3-details", |m| m.screen = Screen::Build, (false, None, false, true)),
        (
            "setup-3-crash",
            |m| {
                m.screen = Screen::Build;
                m.build.stopped = Some(w::BUILD_CRASH.into());
                m.build.diagnostics = true;
                m.build.frac = 0.1;
                m.build.now.clear();
                m.build.count.clear();
                m.build.written.clear();
                for phase in &mut m.build.phases[2..] {
                    phase.state = PhaseState::Wait;
                    phase.n.clear();
                }
            },
            none,
        ),
        (
            "setup-3-stopped",
            |m| {
                m.screen = Screen::Build;
                m.build.stopped = Some(w::BUILD_FILES.into());
                m.build.diagnostics = true;
                m.build.left.clear();
            },
            none,
        ),
        (
            "home-build-error",
            |m| {
                m.screen = Screen::Home;
                m.home.play_problem = Some(mvs_ui::launcher::PlayProblem::Rebuild(w::BUILD_MEMORY.into()));
                m.home.status.1 = w::CURRENT_READY.into();
                m.build.diagnostics = true;
            },
            none,
        ),
        ("home-ready", |m| m.screen = Screen::Home, none),
        (
            "home-playing",
            |m| {
                m.screen = Screen::Home;
                m.home.state = HomeState::Running;
                m.home.status = (Tone::Plain, w::PLAYING.into(), w::elapsed(252));
            },
            none,
        ),
        ("home-menu", |m| m.screen = Screen::Home, (false, None, true, false)),
        (
            "home-rebuild",
            |m| {
                m.screen = Screen::Home;
                m.home.state = HomeState::Rebuild;
                m.home.status = (Tone::Warn, w::BUILDING_STATUS.into(), w::STARTS_AFTER.into());
            },
            none,
        ),
        (
            "home-problem",
            |m| {
                m.screen = Screen::Home;
                m.home.state = HomeState::Problem;
                m.home.status = (Tone::Bad, w::CANT_PLAY.into(), w::UNREADABLE.into());
            },
            none,
        ),
        (
            "home-crash",
            |m| {
                m.screen = Screen::Home;
                m.home.crash = Some(crash_notice(w::CRASH_DRIVER));
            },
            none,
        ),
        (
            "home-crash-problem",
            |m| {
                m.screen = Screen::Home;
                m.home.state = HomeState::Problem;
                m.home.status = (Tone::Bad, w::CANT_PLAY.into(), w::UNREADABLE.into());
                m.home.problem = w::unreadable("pakchunk3-WindowsNoEditor.pak");
                m.home.crash = Some(crash_notice(w::CRASH_FILES));
            },
            none,
        ),
        (
            "home-update",
            |m| {
                m.screen = Screen::Home;
                m.home.state = HomeState::Update;
                m.home.status = (Tone::Warn, w::is_out("0.1.1"), w::INSTALLS_SOON.into());
                for (n, age) in m.notes.iter_mut().zip([NoteAge::New, NoteAge::Current]) {
                    n.age = age;
                }
            },
            none,
        ),
        (
            "home-update-failed",
            |m| {
                m.screen = Screen::Home;
                m.home.state = HomeState::Update;
                m.home.status = (Tone::Warn, w::is_out("0.1.1"), w::INSTALLS_SOON.into());
                m.home.update_by_hand = true;
                let why = "C:\\Games\\MVS Classic\\MVSC Launcher.exe: Access is denied. (os error 5)";
                m.home.update_problem = Some(w::update_not_installed("0.1.1", why));
            },
            none,
        ),
        (
            "home-update-menu",
            |m| {
                m.screen = Screen::Home;
                m.home.state = HomeState::Update;
                m.home.status = (Tone::Warn, w::is_out("0.1.1"), w::INSTALLS_SOON.into());
            },
            (false, None, true, false),
        ),
        (
            "home-updating",
            |m| {
                m.screen = Screen::Home;
                m.home.state = HomeState::Updating;
                m.home.status = (Tone::Warn, w::UPDATING_STATUS.into(), w::STARTS_AGAIN.into());
                m.home.progress_label = w::downloading("0.1.1");
                m.home.percent = 37.0;
                m.home.check_updates = Some(false);
            },
            none,
        ),
        ("settings-general", |m| m.screen = Screen::Home, (false, Some(0), false, false)),
        ("settings-files", |m| m.screen = Screen::Home, (false, Some(1), false, false)),
        (
            "settings-online",
            |m| {
                m.screen = Screen::Home;
                let o = &mut m.settings.online;
                online_default(o);
            },
            (false, Some(2), false, false),
        ),
        (
            "settings-online-checking",
            |m| {
                m.screen = Screen::Home;
                let o = &mut m.settings.online;
                online_default(o);
                for s in &mut o.servers {
                    s.ping = Ping::Checking;
                }
            },
            (false, Some(2), false, false),
        ),
        (
            "settings-online-more",
            |m| {
                m.screen = Screen::Home;
                let o = &mut m.settings.online;
                online_default(o);
                // (servers of the player's own, one off, one of another version; Epic off)
                let own = |address: &str, on, ping| ServerRow {
                    address: address.into(),
                    on,
                    added: true,
                    ping,
                    ..ServerRow::default()
                };
                o.servers.push(own("play.example.net:9000", true, Ping::Ms(61)));
                o.servers.push(own("a-server-with-a-long-name.of.a.friend.example.org:12345", true, Ping::NoAnswer));
                o.servers.push(own("old.example.net", false, Ping::OtherVersion));
                o.eos = false;
            },
            (false, Some(2), false, false),
        ),
        (
            "settings-online-add",
            |m| {
                m.screen = Screen::Home;
                let o = &mut m.settings.online;
                online_default(o);
                o.add_note = Note::new(w::NOT_AN_ADDRESS, Tone::Bad);
            },
            (false, Some(2), false, false),
        ),
        (
            "settings-online-one-left",
            |m| {
                m.screen = Screen::Home;
                let o = &mut m.settings.online;
                online_default(o);
                for s in &mut o.servers {
                    s.on = false;
                }
                o.epic_now = Note::new(w::EPIC_SIGN_IN_FAILED, Tone::Bad);
            },
            (false, Some(2), false, false),
        ),
        (
            "settings-online-tested",
            |m| {
                m.screen = Screen::Home;
                let o = &mut m.settings.online;
                online_default(o);
                online_line(o, &OnlineLine::Online);
                o.test = vec![
                    Note::new(w::test_relay_reached(24), Tone::Ok),
                    Note::new(w::TEST_UDP_ON, Tone::Ok),
                    Note::new(w::TEST_EPIC_ON, Tone::Ok),
                    Note::new(w::TEST_LAN_OFF, Tone::Plain),
                    Note::new(w::TEST_USES_RELAY, Tone::Ok),
                ];
            },
            (false, Some(2), false, false),
        ),
        (
            "settings-online-foot",
            |m| {
                m.screen = Screen::Home;
                let o = &mut m.settings.online;
                online_default(o);
                o.lan = Some(7777);
                o.lan_now = Note::new(w::lan_ready("192.168.1.20", 7777), Tone::Ok);
                o.direct = true;
            },
            (false, Some(2), false, false),
        ),
        (
            "settings-online-held",
            |m| {
                m.screen = Screen::Home;
                let o = &mut m.settings.online;
                online_default(o);
                m.home.state = HomeState::Running;
                online_line(o, &OnlineLine::Online);
                o.held = true;
                o.epic_now = Note::new(w::EPIC_SIGNED_IN, Tone::Ok);
            },
            (false, Some(2), false, false),
        ),
        (
            "settings-online-down",
            |m| {
                m.screen = Screen::Home;
                let o = &mut m.settings.online;
                online_default(o);
                online_line(o, &OnlineLine::Offline(OfflineWhy::NotReached));
                o.servers[0].ping = Ping::NoAnswer;
            },
            (false, Some(2), false, false),
        ),
        ("settings-about", |m| m.screen = Screen::Home, (false, Some(3), false, false)),
    ];
    if let Some(s) = &a.store
        && let Err(e) = pictures(&gpu, s, &mut ui)
    {
        eprintln!("launcher-shots: the store's pictures: {e}");
    }
    let pointer = Pointer { at: None, down: false, click: false, wheel: 0.0 };
    // (the patch notes over Home, after the others: the newest release's, an older one's, one with no text)
    let notes: [(&str, Option<usize>); 3] = [("notes", Some(0)), ("notes-older", Some(1)), ("notes-empty", Some(2))];
    let shots = shots.into_iter().map(|s| (s, None)).chain(notes.map(|(name, k)| {
        let home: Shot = (name, |m| m.screen = Screen::Home, none);
        (home, k)
    }));
    // (the Mods page and Home with mods: each its view and whether the page is open)
    let facts = mods_facts(a.mods.as_deref(), a.mods_report.as_deref())?;
    let names: Vec<String> = facts.list.mods.iter().map(|e| mvs_pak::mods::display_name(&e.file)).collect();
    let empty = ModsView { use_mods: true, folder: facts.folder.clone(), ..ModsView::default() };
    let mut failed_view = mods_view(&facts, false);
    failed_view.applied = Applied::Failed("the mod layer is not built yet".into());
    let mut clash = mods_view(&facts, true);
    if a.mods.is_none() && a.mods_report.is_none() {
        let sample = |name: &str, size: u64| mvs_ui::launcher::mods::ModRow {
            name: name.into(),
            size: w::size(size),
            on: true,
            ..Default::default()
        };
        let mut colors = sample("Midnight colors", 4_184_095);
        let cape = sample("Ember cape", 2_000_000);
        colors.clashes.push(format!("{} {}", w::overridden_by(&cape.name, "cape texture"), w::OTHER_CHANGES));
        clash.rows = vec![colors, cape];
        clash.on = clash.rows.len();
    }
    let mut replace = mods_view(&facts, false);
    let voice =
        |bytes| mvs_ui::launcher::FighterName { name: w::cosmetic_copy("Voice.pak", bytes), ..Default::default() };
    replace.replace = Some(mvs_ui::launcher::FighterSwap { old: voice(8_000_000), new: voice(12_000_000) });
    let mod_shots: Vec<(&str, ModsView, bool)> = vec![
        #[cfg(feature = "custom-fighters")]
        ("mods-fighters", mods_view(&facts, false), true),
        ("mods-stages", mods_view(&facts, false), true),
        ("mods-rules", mods_view(&facts, false), true),
        ("mods-stage-error", empty.clone(), true),
        ("mods-empty", empty, true),
        ("mods-list", mods_view(&facts, false), true),
        ("mods-replace", replace, true),
        ("mods-clash", clash, true),
        ("mods-failed", failed_view.clone(), true),
        ("home-mods-on", mods_view(&facts, true), false),
        ("home-mods-applying", mods_view(&facts, false), false),
        ("home-mods-failed", failed_view, false),
    ];
    for (name, view, open) in mod_shots {
        if !name.starts_with(a.only.as_str()) {
            continue;
        }
        let mut m = base.clone();
        m.screen = Screen::Home;
        m.mods = view;
        if name == "home-mods-applying" {
            m.home.state = HomeState::Rebuild;
            m.home.status = (Tone::Warn, w::APPLYING_STATUS.into(), w::applying(&names));
            m.build = Build { frac: 0.31, now: w::applying(&names), ..Build::default() };
            m.mods.applied = Applied::Applying;
        }
        ui.frame(&gpu, &target, &m, pointer, &[], &[], 0.0).map_err(|e| e.to_string())?;
        ui.open(false, None, false, false);
        // The four pages of the same installed library should show the same counts.
        if matches!(name, "mods-fighters" | "mods-stages" | "mods-rules" | "mods-list" | "mods-stage-error") {
            #[cfg(feature = "custom-fighters")]
            {
                m.fighters.folder = facts.folder.clone();
                m.fighters.on = true;
                for (id, name, on) in [("mod.example.rivet", "Rivet", true), ("mod.example.feint", "Feint", false)] {
                    m.fighters.rows.push(mvs_ui::launcher::FighterRow {
                        managed: on,
                        portrait: None,
                        id: id.into(),
                        name: name.into(),
                        creator: String::new(),
                        page: String::new(),
                        version: 1,
                        on,
                    });
                }
            }
            m.stages.on = true;
            m.stages.rows = vec![
                LibraryRow {
                    name: "Moonbridge".into(),
                    id: "moonbridge".into(),
                    detail: w::library::detail("stage", "1.0.0", "MVS Classic"),
                    on: true,
                    included: true,
                    ..Default::default()
                },
                LibraryRow {
                    name: "Landing".into(),
                    id: "landing".into(),
                    detail: w::library::detail("stage", "1.0.0", ""),
                    managed: true,
                    ..Default::default()
                },
                LibraryRow {
                    name: "Switchyard".into(),
                    id: "switchyard".into(),
                    detail: format!("{}  ·  {}", w::library::detail("stage", "1.0.0", ""), w::library::SCRIPT),
                    managed: true,
                    on: true,
                    ..Default::default()
                },
            ];

            m.rules.on = true;
            m.rules.rows = vec![
                LibraryRow {
                    name: "Meteor Shower".into(),
                    id: "meteor".into(),
                    detail: w::library::detail("mutator", "1.0.0", ""),
                    on: true,
                    managed: true,
                    ..Default::default()
                },
                LibraryRow {
                    name: "Hold the Line".into(),
                    id: "hold".into(),
                    detail: w::library::detail("mode", "1.0.0", ""),
                    ..Default::default()
                },
            ];

            if name == "mods-stage-error" {
                m.stages.rows.insert(
                    1,
                    LibraryRow {
                        name: "Harbour".into(),
                        id: "harbour".into(),
                        detail: w::library::detail("stage", "1.0.0", ""),
                        problem: "layout.json is missing.".into(),
                        ..Default::default()
                    },
                );
            }
        }
        ui.set_mod_tab(match name {
            #[cfg(feature = "custom-fighters")]
            "mods-fighters" => ModTab::Fighters,
            "mods-stages" | "mods-stage-error" => ModTab::Stages,
            "mods-rules" => ModTab::Rules,
            _ => ModTab::Cosmetics,
        });
        ui.open_mods(open);
        // Start the workspace transition before capturing the settled page.
        ui.frame(&gpu, &target, &m, pointer, &[], &[], 0.0).map_err(|e| e.to_string())?;
        ui.frame(&gpu, &target, &m, pointer, &[], &[], a.time).map_err(|e| e.to_string())?;
        ui.frame(&gpu, &target, &m, pointer, &[], &[], a.time).map_err(|e| e.to_string())?;
        let px = gpu.read_texture(&target).map_err(|e| e.to_string())?;
        let file = a.out.join(format!("launcher-{name}.png"));
        write_png(&file, a.size[0], a.size[1], &px)?;
        println!("{}", file.display());
    }
    for ((name, set, (guide, settings, menu, details)), note) in shots {
        if !name.starts_with(a.only.as_str()) {
            continue;
        }
        let mut m = base.clone();
        set(&mut m);
        // (a first frame at 0 starts the screen's clocks: the pictures' fade in)
        ui.frame(&gpu, &target, &m, pointer, &[], &[], 0.0).map_err(|e| e.to_string())?;
        ui.open(guide, settings, menu, details);
        ui.open_note(note);
        ui.show_add_server(name.ends_with("-add").then_some("play example"));
        ui.show_test_details(name.ends_with("-tested"));
        // (the page scrolled to its foot)
        ui.scroll_online(if name.ends_with("-foot") { 10_000.0 } else { 0.0 });
        // (Tree Fort's sweep to a page starts on the frame after it is opened: settled by `a.time`)
        ui.frame(&gpu, &target, &m, pointer, &[], &[], 0.0).map_err(|e| e.to_string())?;
        ui.frame(&gpu, &target, &m, pointer, &[], &[], a.time).map_err(|e| e.to_string())?;
        // (once more, a second on: the first draw at the scroll asked clamps it to the tab's foot, and a page's own
        // fade starts on the frame that first draws it)
        ui.frame(&gpu, &target, &m, pointer, &[], &[], a.time + 1.0).map_err(|e| e.to_string())?;
        let px = gpu.read_texture(&target).map_err(|e| e.to_string())?;
        let file = a.out.join(format!("launcher-{name}.png"));
        write_png(&file, a.size[0], a.size[1], &px)?;
        println!("{}", file.display());
    }
    Ok(())
}

/// (the port's own) A crash notice of reason `text`, its report a made-up path.
fn crash_notice(text: &str) -> CrashNotice {
    CrashNotice { text: text.into(), report: PathBuf::from("data/crashes/2026-12-19 14-03-22.txt") }
}

/// The Online page as a new player has it: the release's two match servers with their pings, Epic on.
fn online_default(o: &mut OnlineSettingsView) {
    let row = |address: &str, name: &str, ms| ServerRow {
        address: address.into(),
        name: name.into(),
        on: true,
        added: false,
        ping: Ping::Ms(ms),
    };
    o.servers = vec![row("eu.example.org", "Europe", 24), row("na.example.org", "North America", 108)];
    o.eos = true;
    o.lan_port = "7777".into();
    o.epic_now = Note::default();
}

fn online_line(o: &mut OnlineSettingsView, l: &OnlineLine) {
    let tone = if *l == OnlineLine::Online { Tone::Ok } else { Tone::Bad };
    o.line = Note::new(mvs_ui::menu::online_line::headline(l), tone);
    o.line_detail = mvs_ui::menu::online_line::advice(l).unwrap_or_default();
}
