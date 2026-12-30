# mvs-app

The game's program: the two binaries a player runs, `mvs` (the game) and `mvs-launcher` (setup, the import, Home
with its Play, the updater), and the library they share. It owns the window, the input devices, the frame loop and
which screen runs: the title, the menus, a match's load, the match, the results. Everything else is called from
here: the sim (`mvs-sim`) steps the World, `mvs-view` and `mvs-render` draw it, `mvs-ui` draws the menus, HUD and
launcher screens, `mvs-audio` plays the sound, `mvs-net` runs online play, `mvs-import` builds the store (in a
child process). Nothing depends on this crate.

The source is one flat folder of modules plus a few subfolders. The map below groups them by job.

## Where to start reading
1. `src/bin/mvs.rs`: the game's `main`, its flags (`parse`, `USAGE`) and `run`, which picks the first screen.
2. `src/app.rs`: `Shell` (what every screen shares: window, GPU, store, renderer, sound, UI, settings), `Go` (where
   to go next), `State` (the screen running), `App::run` (the frame loop), `MatchStart` and `MatchKind`.
3. `src/menus.rs`: `MenuHost`, the title and menu screens; `MenuHost::go_of` turns a menu's exit into a `Go`.
4. `src/loading.rs` and `src/prepare.rs`: the loading screen, and the match's load built on the loader's threads.
5. `src/run.rs`: `MatchLoop`, the match: `new`, `frame`, `tick` / `step`, `draw`, `over`.
6. `src/results.rs`: `ResultsHost`, the results over the podium.
7. `src/apply.rs`: `Shell::apply_settings`, which turns a settings change into its effect each frame.
8. `src/platform.rs` (Windows) or `src/platform_sdl.rs` (Linux): the window and its message pump.
9. `src/launcher.rs` and `src/launcher/host.rs`: the launcher program.

## How it flows
From `mvs --play --store <dir>` to a running match:
1. `main` (`src/bin/mvs.rs`) handles the one-shot jobs first (`--import-worker`, `--map-pictures`, `--update-now`,
   `--finish-update`, `--version`, `--compat-id`, `--self-test`, `--net-test`), then `parse` makes `Args`.
2. `run` builds the `Shell` (`Shell::new`: window, GPU, `Shell::open_store`), starts online play for a player's run
   (`online::glue::start`) and picks the first `Go`: `Go::Title` with `--play`, else the command line's match as
   `Go::Match(MatchStart)`.
3. `App::new` opens that screen (`enter`), and `App::run` loops: pump the window, `State::frame`, the sound,
   `Shell::apply_settings`, then switch screens when the frame answered anything but `Go::Stay`.
4. In the menus, `MenuHost::frame` runs the `mvs-ui` screens. A screen that starts a match exits with
   `MenuExit::Match` or `MenuExit::OpenLevel { level, .. }`; `MenuHost::go_of` (with `start_of`) makes the
   `MatchStart` and its `MatchKind`, and answers `Go::Load`.
5. `Loading::new` starts `prepare::PrepareJob` on the loader (`mvs-load`); `Loading::frame` draws the loading screen
   until it is ready, then answers `Go::Match`.
6. `MatchLoop::new` installs what was prepared. Each `MatchLoop::frame` runs the 60 Hz ticks due (`tick`: `step`
   reads the devices or a replay's inputs, the bots think, the World steps; `present_tick` places views, effects,
   HUD and camera), the mode's own frame (Lab, tutorial, Waves, Gauntlet, pause), then `draw`.
7. At the match's end `over` returns a `MatchEnd`; `go_of` (in `app.rs`) turns it into the next `Go`: the results,
   the menus, the custom lobby or a Lab restart.

The launcher: `src/bin/mvs-launcher.rs` `main` -> `launcher::host::run` -> the screens' logic in `launcher.rs` ->
`import::Worker` runs each import job as a child `mvs-launcher --import-worker <op>` -> Play is
`launcher::game::Game::start`, which runs the game with `--play --store <store>`.

## The modules by job
All under `src/`.
- **Window and platform**: `platform.rs` / `platform_sdl.rs` (the window), `platform_common.rs` (window sizes),
  `console.rs` (output to the terminal that started the program), `rumble.rs`.
- **Input**: `input.rs` (each player's device read into the sim's `InputState`), and `input/`: `keys`, `keyboards`,
  `stick`, `pad` / `pad_sdl`, `controller` (saved device preferences and the setup screen),
  `mapping` (raw joystick capture), `pad_windows` / `sony` (Windows fallback).
- **The app's states**: `app.rs`, `menus.rs`, `loading.rs`, `prepare.rs`, `results.rs`; beside them `apply.rs`
  (settings), `perf.rs` and `fps.rs` (readouts).
- **The match loop**: `run.rs`, with `pause.rs`, `spectator.rs`, `shapes.rs` (hit shapes drawn), `weather.rs`,
  `rave_tier.rs`, and the match's sound in `audio.rs` and `audio/`.
- **[Lab Tools](../../docs/lab-sandbox.md)** in the offline 2D Lab. `run/sandbox/mod.rs` owns the session.
  `prep.rs` loads the roster and prepares the renderer when the player checks Lab Tools. `controls.rs`
  reads the player's Lab Tools binding (F1 or right stick press by default), `stage.rs` handles placement
  and camera movement, `history.rs` keeps the original game and local checkpoints, and `presets.rs`
  validates and reapplies saved setups. On a regular Lab lineup change, `roster.rs` carries input
  tracks and compatible edits into the replacement fight. `remap.rs` maps the ordinary slots by
  panel and extra bots by spawn order.
- **Modes on a match**: the Lab (`lab_host.rs`, `match_lab.rs`, `lab_setup.rs`, `lab_backdrop.rs`),
  `tutorial.rs`, `waves.rs`, `gauntlet.rs`, `wheel.rs` (Chaos Wheel), `highlight.rs` and `highlight/` (the KO cam
  and the play of the match).
- **The menus' flow**: `menus.rs`, `menu_audio.rs`, `pre_match_voice.rs`, `backdrop.rs` (the stage select's live
  stage), `map_pictures.rs`. The screens themselves are `mvs-ui`'s.
- **Online glue**: `online.rs` and `online/`: `glue` (the online parts made and fed), `hub` (`OnlineHub`: what the
  menus see and ask), `client`, `port`, `net_match`, `queue`, `queue_end`, `pre_match`, `gate`, `link` (join
  links), `profile`, `recent`, `tables`, `dev` (`--relay` runs), `fake_queue`, `fake_lobbies`; and `match_chat.rs`.
- **Replays**: `replay.rs` and `replay/` cover recording, the `.mvsreplay` format, mod requirements
  (`deps`, `stage`), playback, listing and controls. `mod_cache.rs` keeps approved copies for playback.
- **Launcher, import worker, updater**: `launcher.rs` and `launcher/` (`host`, `game`, `online`, `mods`, `notes`,
  `link`, `net_test`, `setup_os`); `import/` (the import as a child process); `update/`.
- **Checks and dev runs**: `script.rs` (`--input-script`), `tape.rs`, `selftest.rs` (`--self-test`),
  `self_check.rs` (the start-up hash check before online play), `load_bench.rs`, `match_sweep.rs`, `swim_test.rs`,
  `film.rs` (`--film`: a match filmed along a camera path), `bin/film-match.rs` (the match a film shows, played
  from a script of keys with no window), `bin/film-matte.rs` (a studio film's two takes made into pictures with an
  alpha channel).

### The mod library

The launcher and game share `data/mods`. A package folder holds its manifest and private files.
Cosmetic paks sit directly in the library or one level down in ordinary folders.
[mods.rs](src/launcher/mods.rs) tracks switches and order in the profile's `mods.json`.
[folders.rs](src/launcher/folders.rs) moves unambiguous older installations at startup, saves the
original settings beside them with a `.before-flat` suffix and journals moves in `mods-upgrade.jsonl`.
Linked libraries and conflicting entries stay in place. [archive.rs](src/launcher/archive.rs)
identifies sibling packages in a ZIP before handing them to the individual installers.

[cosmetics.rs](src/import/cosmetics.rs) checks the selected paks against the layer the game or
picture worker actually opened. If they differ, the reader uses the base store. Direct Play can
refresh the layer with the same worker as the launcher when it holds the profile's game lock and
the store belongs to that profile's setup. A preview or script never starts that import.

[content.rs](src/launcher/content.rs) owns stage and rule choices in `content.json`. The library
checks packages on a worker. Approval pins the ID, path and revision. Game startup loads the
same choices once, before the menus or map pictures are built. [managed.rs](src/launcher/managed.rs)
keeps stage and rule replacements on the mods drive and restores interrupted publications.
[rules.rs](src/rules.rs) resolves a custom game's proposed rule settings against the enabled
definitions. The lobby exchanges references. The game never installs content from a peer.

[deps.rs](src/replay/deps.rs) records only fighters and variants picked and rules actually played,
including their settings. These replays use format 4. A downloaded stage alone uses format 3.
[stage.rs](src/replay/stage.rs) checks its ID, gameplay and presentation hashes, combined revision
and script API. Ordinary matches still write format 2. Moonbridge replays work with its switch off.
KO Cam and Play of the Match use the live match's own snapshots and recorded inputs.

[mod_cache.rs](src/mod_cache.rs) keeps a local copy of each approved revision in `data/replay-mods`.
Watch verifies an exact copy from the active library or this cache without changing any switches.
The file carries no package paths or scripts. A missing copy is explained in the replay list.
The loader checks availability once per selection on each refresh. Watch reads the file again,
checks every required copy, then prepares the match behind the loading screen.
At clean shutdown the game removes unused copies once no saved replay references them.

### Custom fighter packages

[Script a fighter trial](../../examples/fighter-trials/README.md) with an imported store.
[trial.rs](src/packages/trial.rs) compares direct and prepared matches, checks move
coverage and replays inputs from checkpoints. [rig/trial.rs](src/packages/rig/trial.rs)
samples the selected clip, visible parts and cue bits without opening a window.

[Use fighter-check](../../docs/making-fighters.md#check-a-package) to validate
a folder without starting the game. [preflight.rs](src/packages/preflight.rs) asks the same
loader for move descriptions and reports missing clips alongside the validated revisions.
The `package-parity` feature adds developer tests for catalog loading, signature perks, prepared
matches and actor counts after rewind. With `MVS_STORE` set to the local import, run
`cargo test --profile trace -p mvs-app --features package-parity --lib packages:: -- --ignored --skip projectile_wall_policy`.
The wall test takes a separate trial folder and suite.

[Full presentations](../../docs/fighter-presentation.md) are mounted by
[presentation.rs](src/packages/presentation.rs) on the match's copy of the fighter.
The plan keeps the qualified resources alive through preparation, play and rewind.
[The comparison](src/packages/tests/presentation.rs) also needs the `m4-flow` recording in
`MVS_RUST_TRACES`. It checks poses, actor draws, particles, camera, HUD and posted sound calls.
For a second run set `MVS_PARITY_PIXELS=1` on a Direct3D machine and use `--test-threads=1`.
Set `MVS_PARITY_PNG` to an absolute scratch directory to keep the paired frames.
The left side is native. The right side loads a temporary fighter from the same import.
These comparisons never need a sound device. Keep generated data outside version control.

The default build includes custom fighters. The launcher switch starts off.
[install.rs](src/packages/install.rs) stages and validates packages before installation.
[library.rs](src/packages/library.rs) caches the enabled catalog and computes the complete
online roster. Missing or invalid gameplay files block admission. Only the offline Lab
accepts a creator's override in MVS_LAB_FIGHTERS. [catalog.rs](src/packages/catalog.rs) reads the selected
packages. For `simulation = 1` it feeds the same JSON and sample bytes to the simulation compiler,
gameplay digest and preparation key. The short form uses lowered TOML moves and an optional guest.
[rig.rs](src/packages/rig.rs) selects the current clip.
[glb.rs](src/packages/rig/glb.rs) converts the model and clips to the normal stage formats.
[paths.rs](src/packages/rig/glb/paths.rs) bakes optional bone tracks before the gameplay digest.
Direct and prepared starts share dependency resolution before binding the world.
[library.rs](src/packages/rig/library.rs) resolves timed mesh exclusions at load.
[offsets.rs](src/packages/rig/offsets.rs) adds display-only translations to the sampled
bone matrices and attached bursts. Both use the current clip
frame, so a seek requires no event history. See [timing](../../tools/fighter-assets/README.md#time-a-mesh-or-bone-change).
See [the Lab examples](../../examples/lab-fighters/README.md#play).

## Windows and Linux
Each platform-specific part is a pair of files with the same public items and signatures, one picked at build time:
- `platform.rs` (Win32) and `platform_sdl.rs` (SDL3), both seen as `platform` (`lib.rs`, `#[path]`);
- in `mvs-audio`, `out/wasapi.rs` and `out/sdl.rs`.

`console.rs`, `launcher/setup_os.rs` and `update/http.rs` keep both platforms in one file under `#[cfg(windows)]`, as do
`crash/context.rs` and `launcher/game.rs` (each a few `#[cfg]` pairs of one function). `crash/windows.rs` is Windows only
(the unhandled-exception filter that writes the report of an access violation); on Linux a crash outside a panic is
known from the exit's signal only, which the launcher reports.
A change to one side of a pair is made to the other too. Check the Linux side from Windows with
`tools/linux-build.sh cargo clippy --profile trace -p mvs-app` (podman or docker; `docs/development.md` "Build on
Linux").

### Controller checks

Both platforms use SDL3 gamepads. Windows pumps SDL input without replacing the Win32 window. To compare
against XInput and the Sony HID reader, set `$env:MVS_PAD_BACKEND = 'legacy'` in Windows PowerShell before
launch. Remove it with `Remove-Item Env:MVS_PAD_BACKEND`. The fallback lacks SDL mapping and controller setup.
The SDL reader uses analog triggers above 30/255 even for Sony devices, whose legacy reader uses digital bits.

- `cargo test --profile trace -p mvs-app --lib input::virtual_tests::virtual_gamepads` uses an isolated SDL
  session with synthetic controllers. Hardware, external remappers and transport behaviour need a separate check.
- `cargo run --profile trace -p mvs-app --example pad_log -- 15` lists raw gamepad changes for 15 seconds.
  Add `--rumble` to try the motors. Test USB and Bluetooth separately, including reconnection and sleep.
  On Windows, Bluetooth effects may switch a PlayStation controller into enhanced mode until power cycled.

## The data folder
`mvs_settings::data_dir`: `--data <dir>` when given; else, for a program built in the workspace's `target/`, the
repo's `.dev/` (ignored by git); else `data/` at the top of the release folder. It holds `settings.json`, `stats.mvs`,
`crashes/` (one report per crash, the newest ten: a panic, an exception, a lost graphics device, a run that ends
on an error; `mvs_app::crash`), `logs/` (`game.log`, the game's stderr when the launcher started it, and the run
before it), `replays/`, `replay-mods/`, `desyncs/`, `mods/` and `mods.json`, `patch-notes.json` and the EOS cache. The game prints
its other messages to stderr as `mvs: ...`, which a terminal start shows and the launcher keeps in `logs/`
(`console.rs`). A stderr that is a file (the launcher's log, a `2> file`) is put behind a pipe at the game's start
(`crash/stderr.rs`): a thread copies the pipe to the file and drops what the file does not take (a full or pulled
drive), so an `eprintln!` never fails and closes the game; the panic hook, the exception filter and the end of
`main` wait for it to drain, and an abort can lose the last line or two.

## How to add a command-line flag
1. In `src/bin/mvs.rs`: a field in `Args` (or in `ShellOptions`, `RunOptions` or `MatchOptions` when that part reads
   it), its default in `parse`'s `Args { .. }`, and a `match` arm in `parse`'s loop.
2. A flag for test or scripted runs goes in `TEST_FLAGS` too: such a run is muted and its window opens in the
   background unless `--sound` / `--foreground` is given.
3. A flag that needs or excludes another: a check after the loop, with the others there.
4. Hand it on in `run` (as `shell.weather = a.weather`) or where its options struct is read.
5. Add it to `USAGE` and to the file's header comment: two lists, written by hand.
6. Check: `cargo dev run --help`, then a run with the flag. `mvs-launcher` passes arguments it does not know on to
   the game, so `cargo dev play --play --your-flag` works too.

## How to add an app state or a match kind
A new screen (a state):
1. A host type with `new(shell: &mut Shell, ..) -> Result<Self>` and `frame(&mut self, shell, &Frame) -> Result<Go>`
   (`Loading` in `loading.rs` is the shortest example).
2. In `app.rs`: a `Go` variant, a `State` variant, their arms in `State::frame`, `State::leave` and `enter`.
3. Answer the new `Go` from the screen that leads to it.

A new kind of match:
1. A `MatchKind` variant in `app.rs` (what the match keeps for its end).
2. Where it starts: a menu's exit in `MenuHost::go_of` / `start_of` (`menus.rs`), or the command line in `run`.
3. `MatchLoop::over` (`run.rs`) matches every kind: say where its end goes (a `MatchEnd`).
4. The other places test kinds with `matches!` and do not fail to compile: search `MatchKind::` (`run.rs`,
   `weather.rs` `pick_of`, `replay/record.rs` `kind_of`, `pause.rs`, `wheel.rs`, `menus.rs`, `prepare.rs`) and
   decide each.
5. A mode with its own frame adds it to `MatchLoop::frame` beside `waves_frame` and `gauntlet_frame`.

## How to add a setting end to end
`Settings.graphics.decorations` (the Christmas decorations switch) is the model.
1. `mvs-settings` `src/lib.rs`: the field with its doc comment in its section's struct, its default in that struct's
   `Default`, and a `take(...)` line in `Settings::from_value`.
2. The control: for the port's own switches, `mvs-ui` `menu/widgets/preferences_classic.rs` (an `OwnRow` variant, its
   `OWN_ROWS` entry, its arm in `own_field`); the label and tooltip in `mvs-ui` `menu/custom_text.rs`.
3. The effect: `Shell::apply_settings` in `src/apply.rs` diffs the settings once a frame and gives each target its
   new value; the save follows by itself.
4. Check: change it in the game's Settings, see the effect, restart and see it kept (`settings.json` in `.dev/`).

## How to run a match and take a picture
```
cargo dev run --bots 1 --fighters <key>[,<key>] --stage <stage key> --shot 300 --out .shots
```
A run without `--play` plays one match on the dev store (two Shaggys on `trainingroomsmall` unless told) and ends
after its last shot: `.shots/shot-300.png`, the frame at tick 300 (5 s). `--out` must name an existing folder.
`--shape ffa8` (or `4v4`, `2v2v2`) makes it a match of that many players and teams (a big match's HUD),
`--seed <n>` changes the World's seed, `--size 1920x1080` the window, `--shot-results <s>` takes the results screen,
`--replay <match>` plays a recorded trace match. `cargo dev run --help` lists all.

Use `--spectate-test --foreground --sound` to watch bots locally in a visible window.
Without the last two flags the demo runs hidden and muted. With `--input-script` the script operates the
spectator controls from frame zero. Use `--shot-frames` to save a camera cut or a menu.
For example, send `Digit4` for the split view, `KeyR` for the match camera and `Tab` to hide
or recall the controls. Automatic hiding is optional under Display. Send `Digit9` to detach
the camera, hold `KeyW` to fly forward and drag to turn. Select it again to start at the
current match view. In a menu script,
`spectatePreMatch` takes the lineup shape, phase
and role, for example `["4v4", "reveal", "guest"]`.

The results screen of any player count without playing the match: `--results-test teams:8/4` (or `ffa:6`,
`teams:6`; `teams:8/4@3,2,1` gives the order the other teams went out, `#all` makes the others humans with toast
buttons, `!5` presses player 5's) opens it at once on a made-up end, the fighters `--fighters`', with
`--shot-results 9` to picture it.

## Traps
- A setting with no `take(...)` line in `from_value` is never kept: every save reads the settings back through it.
  `mvs-settings`' test `every_saved_field_is_read_back` fails for one.
- `src/audio/posted.rs` is generated. A new sound event posted by a string literal fails the `posted` test; rewrite
  the file with `MVS_WRITE_POSTED=1` set while running `cargo test --profile trace -p mvs-app --test all posted::`.
- Comments that name a `.ts` file, "the oracle" or "the TS" refer to an earlier TypeScript version of the game that
  this code was checked against; it is not in the repo. `script.rs` and `tape.rs` read files in its format.
- Dev-only environment variables: `MVS_TRACES` (where `--replay` finds a trace), `MVS_GAUNTLET_FROM=wave,level,gold`
  and `MVS_GAUNTLET_DRAFT` (`gauntlet.rs`, `run.rs`), `MVS_DEV_SESSION_ON` and `MVS_EOS_FRESH_DEVICE`
  (`online/glue.rs`), `MVS_EOS_DLL` and `MVS_EOS_CREDENTIALS` (Epic's SDK and credentials when not beside the exe).

## Check your change
- `cargo dev check -p mvs-app --tests` covers formatting, Clippy and the suite. Tests that need a store or a GPU
  print a note and pass when there is none.
- A change that reaches the sim's inputs or the match's set-up: `cargo dev trace`.
- A change you can see: a picture as above, or `cargo dev play`.
- A platform file: the Linux check above.
