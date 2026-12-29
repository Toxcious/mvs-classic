# Developing MVS Classic

How to build the game from source, build its content from your own copy of the beta, run it and check a change.
`crates/README.md` says what each crate does, `AGENTS.md` holds the rules for a change, and making a release is in
`docs/releasing.md`.

## Quick start
On Windows, with the tools under "What you need" installed and the beta downloaded:

```powershell
cargo dev doctor
```

```powershell
cargo dev setup "C:\Program Files (x86)\Steam\steamapps\content\app_1818750\depot_1818751\MultiVersus\Content\Paks"
```

```powershell
cargo dev import
```

```powershell
cargo dev play
```

`doctor` lists what the machine has and what is missing, and names the next command. `setup` takes the `Paks`
folder of your own download. `import` builds the game's content from it, once. `play` builds the game and opens it.

`cargo dev` is the one command for everyday jobs. It prints the plain cargo command it runs, so you can always see
what happened and run that yourself. `cargo dev` alone lists every command.

## What you need
- Windows 10 or 11, 64-bit, with a Direct3D 11 graphics card. Linux builds in a container: see "Build on Linux".
- Rust, installed through [rustup](https://rustup.rs). The repo pins its compiler in `rust-toolchain.toml`, and
  rustup installs that version by itself the first time you build.
- The Visual Studio Build Tools with "Desktop development with C++", including C++ CMake tools for Windows.
  For plain Cargo commands put CMake on PATH or set `CMAKE` to its executable. Use CMake 3.21 or newer with
  Visual Studio 2022. The Windows build compiles [SDL3](https://www.libsdl.org/) from source for gamepads
  and links it statically. Players need no separate SDL installation.
- git.
- The 2023 open beta, downloaded through the Steam console as the README's "Install" shows. The tools read its paks
  where Steam put them and never change them.
- Disk space: about 5 GB for the dev store and half a GB for a trace baseline. The build folder (`target/`) is the
  large one: it grows to tens of GB as you build more of the workspace, and `cargo clean` empties it.

## The words used here
- **The beta, the paks**: your download of the 2023 open beta, and the `.pak` files in it that hold its content.
- **The store**: the game's content as the port reads it, built from the paks by the import. The game never reads
  the paks while it runs. A developer's store is the **dev store**, in `content/.store`.
- **A kind**: one sort of content in the store (meshes, textures, fighters, text, ...), one pack file each.
- **The sim**: the match code, `mvs-sim`. It is deterministic: the same inputs give the same match everywhere.
- **A trace**: a recording of one match, every field of the sim at every tick. The **baseline** is the set of
  traces you record before a change, to compare with after it.
- **The oracle, the TS**: an earlier TypeScript version of the game that the Rust sim was checked against. It is
  not published; code comments that mention it describe where a rule was first checked.

## First time

### Point the tools at your beta
`cargo dev setup <paks dir>` writes the folder into `content/local.json` (`content/` is ignored by git) and checks
that it holds the build the port expects. You can write the file by hand instead:

```json
{ "paks": "C:/Program Files (x86)/Steam/steamapps/content/app_1818750/depot_1818751/MultiVersus/Content/Paks" }
```

The importer reads the paks' key from the beta's exe beside them; it is never typed in or printed.

### Build the store
```powershell
cargo dev import
```

A player's launcher does this once; a developer builds the dev store in `content/.store`. The first import reads
the whole beta and takes a while; a later run rebuilds only the kinds whose version number changed (`--kind <id>`
builds one, `--force` all). Editing a kind's code does not by itself rebuild it: bump its version, as
`crates/mvs-import/README.md` shows. The tools and tests find the dev store by themselves.

`cargo dev store` lists what the store holds, `cargo dev store ls <kind>` a kind's entries, and
`cargo dev store cat <kind> <path>` prints one.

To read the beta itself rather than the store (a package as JSON, a Blueprint as pseudo-code), `cargo dev dump` runs
the dumper on your paks: `tools/analysis/README.md` is the recipe.
What others already decoded of the engine and the native code is in `docs/engine-facts/`.

### Run it
```powershell
cargo dev play
```

builds the launcher and the game and opens the launcher on the dev store, at its Home: PLAY starts the game.
`cargo dev play --play` goes straight into the game. Arguments the launcher does not know go on to the game, for
example `cargo dev play --play --size 1920x1080 --no-audio`. `play.bat` does the same from Explorer.

`cargo dev run <arguments>` starts the game alone with its own arguments; `cargo dev run --help` lists them.

Builds use the `trace` profile: release code built incrementally, so a rebuild after a small change takes seconds,
not minutes. `--release` is for timings and what ships.

### Preview a screen

Capture the screen before editing. Run the second command again after each change.

```powershell
cargo dev preview results --players 8 --before scoreboard
cargo dev preview --after scoreboard
```

The command builds the current code, uses fresh settings and prints the PNG path. Each repeat
keeps the original and writes a new picture and a local `compare.html` under `.shots/preview-scoreboard/`.
Open it to drag between the two pictures or switch between them. Keep the folder together.
Choose a new name to start another comparison. Omit `--before` to get an automatic name.

- Use `cargo dev preview --help` for the list. Try `preview settings`, `preview local` or
  `preview stages --size 1280x720`. Menus and synthetic results take `--frame N` on a 60 Hz script.
  Add `--hover 960,540` to move the pointer to that pixel up to one second before the shot.
  Previews pin the menu profile icon and park the pointer off the Lab roster by default.
  Results default to the scoreboard at frame 480. Use `--frame 180` for the podium.
- `cargo dev preview hud --match hud-run --tick 825` needs the recorded match. Use `MVS_TRACES`
  to point the game at a different folder of recordings. Keep the recording and dev store fixed.
- `preview lobbies` uses simulated listings. `preview launcher`, `preview launcher-settings`,
  `preview launcher-online` and `preview mods` render sample data offline. To check a real interaction,
  exercise that path in the app as well.

## Check a change
```powershell
cargo dev check
```

runs the format check and Clippy over the workspace, as the checks on GitHub do: any warning fails.
Repeat `-p <crate>` to limit both formatting and Clippy to the crates you changed. Add `--tests` to run
their suites in the same command. Feature flags apply to Clippy and the tests.

Custom fighters are the Cargo feature `custom-fighters`, on by default in `mvs-app` and `mvs-sim-trace`. A library
crate checked alone (`-p mvs-sim`, `-p mvs-ui`) is built without it. Use
`cargo dev check -p mvs-sim --features custom-fighters` to include it or
`cargo dev check -p mvs-app --no-default-features` to check the game without it.

`cargo dev test -p <crate>` runs a crate's test programs side by side. It reports build, discovery and test
times. Some tests pass with a note when they lack a store, recording or graphics device. The summary
counts those notes. Empty selections, runs with only ignored tests and runs where every pass reports
a missing input fail. A name filter makes any such note an error. For the same rule across a suite,
use `cargo dev test --strict -p <crate>` or `cargo dev check -p <crate> --tests --strict`. Some recordings
are private, so a full suite on a fresh checkout can have missing inputs.

A crate's files in `tests/` are the modules of one program, `tests/all.rs`: list a new file there, and run one file
with `cargo dev test -p <crate> --test all <file>::`. A test that needs a process to itself (a global allocator, state
the whole program shares) or keeps real time has a `[[test]]` of its own in `Cargo.toml`; the ones that keep real time
are also in its `[package.metadata.tests]`, so nothing runs beside them.

### Custom fighter iteration

With an imported store, run `cargo dev fighters` after changing a script or the host. It builds the runtime,
native callback tests and scripted combat tests together. Use `MVS_STORE` to select a store explicitly.
A missing store or an empty test suite fails the run. The summary separates build time from test time.

- `cargo dev fighters --packages` adds the other package simulation tests and the roster sweep.
- To include a local fighter in the rollback tests, set `MVS_ROLLBACK_FIGHTER` to its folder and use
  `--packages`. Otherwise the command leaves that case out.
- Add `--source` to either command to rebuild the scripted examples and compare their bytes.
  This requires `wasm32v1-none`.
- For a change to Spark alone, follow [the example](../examples/lab-fighters/README.md) to reload it in the Lab
  without rebuilding the game. Use `--source` after changing the example.

These focused checks leave app tests, timings, lint and vanilla trace comparison to the milestone checks.

### A change to the match code
The match code (`mvs-sim` and the crates it uses) is also checked with traces. The recordings hold the build's
numbers, so they are not in the repo: you record your own from your store. The matches are defined in
`crates/mvs-sim-trace/matches.json` (set-ups, seeds and the rules that make each player's inputs).

Before the change, on a clean checkout:

```powershell
cargo dev baseline
```

After it:

```powershell
cargo dev trace
```

Each match is stepped again with the recorded inputs and compared field by field, every tick, over the fields the
trace records (`crates/mvs-sim-trace/README.md` says how a new field gets recorded). A change not meant to change
how a match plays leaves every match `same`. A match that differs names the tick, the field and both values, and
prints the command that shows the recorded frame.

- `cargo dev trace` runs a kept set of matches. Use `--all` for every recording or repeat `--match <name>`
  for specific cases. Preview the names with `cargo dev trace --list --changed` before running
  `cargo dev trace --changed`. Check the number actually compared in the summary.
- Linked Git worktrees share the main checkout's baseline by default. Keep writes local with
  `MVS_RUST_TRACES` for `cargo dev baseline` and `--store <dir>` for `cargo dev import`. Choose directories
  outside the main store and baseline. The commands refuse to overwrite those shared inputs from a linked tree.
- `cargo dev trace --help` lists the other modes.
- Record the baseline again (`cargo dev baseline --replace`) after you import the store again, and after a change
  that is meant to change a match, once you have read what it moved.
- `cargo dev tool trace-show <file> --tick <n>` prints a frame, `cargo dev tool trace-diff <a> <b>` compares two
  traces or two folders of them.

## When something goes wrong
- **`cargo dev` is not a command.** Run it inside the repo: the alias is in `.cargo/config.toml`.
- **The build fails in `mvs-freetype` or `zstd-sys`.** The C++ build tools are missing; `cargo dev doctor` says so.
- **"no store at ..."**: run `cargo dev import`.
- **The importer warns that the folder is not the whole beta.** `cargo dev setup <paks dir>` says what is missing
  or different. Only the 2023 open beta's depot works, not the 2024 relaunch.
- **The game does not start and shows nothing.** The reason is in `crashes/` in the game's data folder, beside
  `settings.json` (one report per crash), and the run's own lines in `logs/game.log` when the launcher started
  it. Without a sound device, `--no-audio` runs without sound.
- **`cargo dev trace` says the header names another store.** The store was imported again since the baseline was
  recorded: record it again.
- **Tests pass although you have no store.** Use `cargo dev test --strict` to catch reported missing inputs.

## Folders and variables the tools read
| Name | What |
|---|---|
| `content/local.json` | `"paks"`: your beta's `Paks` folder; `"store"`: another dev store folder, relative to `content/` |
| `MVS_PAKS` | the `Paks` folder, over `local.json` |
| `CONTENT_STORE` | the store the tools and tests read, over `local.json` |
| `MVS_RUST_TRACES` | the baseline's folder, instead of `.scratch/baseline` |
| `MVS_TRACES` | a folder of recorded matches for `mvs --replay`, `render-frame --match` and `preview --match` |
| `MVS_UPDATE_FEED` | set when building: the update feed the build checks (none when unset) |
| `MVS_NOTES_FEED` | set when running: the list of releases the launcher's patch notes read |

`.scratch/` (ignored by git) is where the tools put what they record. `target/` is cargo's build folder.

## Development flags and the patch notes
The `mvs` flags below are the game's own, for `cargo dev run` or after `cargo dev play --play`.

- The launcher's Home shows the latest releases' patch notes: the text of each release on GitHub, read from the
  list of releases beside the update feed and kept in the data folder (`patch-notes.json`). A dev build has no
  update feed and shows none; set `MVS_NOTES_FEED` to a list's address
  (`https://api.github.com/repos/<owner>/<repo>/releases`) to see them. To see how a release's text will read
  before it is published, write it into a file and draw the launcher's screens with it:
  `cargo run --profile trace -p mvs-ui --bin launcher-shots -- --out <dir> --store content/.store --notes <file>`
  (the file's shape is in the tool's header). A `## Download` section is the page's and is left out.
- `mvs --fighters <key>[,..]` (dev) sets the command line's match's fighters, player by player, the last one for the
  rest: with `--bots 1 --shot <tick>[,..] --out <dir>`, a picture of any fighter (a mod's say) without a menu.
- `mvs --free-cam [<yaw>,<pitch>,<zoom>]` (dev, any match) draws through a free camera: an orbit about the point the
  game's lens looks at. The optional start is degrees, degrees and a distance factor (`90,5,1.4` is the side view;
  `0,0,1`, the default, is the game's own). Mouse: right-drag orbits, middle-drag or Shift + right-drag pans, the wheel
  zooms. F8 turns the keys on and off; while on, the keyboard drives the camera and no fighter: WASD or the arrows
  orbit and tilt, Q / E zoom, R back to the game's view, F follows the fighters or holds the pivot where it is.
- `mvs --film <file> --out <dir>` (dev, any match; a replay with `--play-replay`) films the match along a camera path
  (`docs/filming.md` is the guide to it and to the tools around it):
  the run steps to the file's `start` tick, writes `frames` pictures (`film-<n>.png`, 60 a second) and ends. The
  file (JSON) keys the free camera's orbit, lens, roll and shake, its pivot (moved, held, or on a fighter), the HUD,
  and the match's ticks a frame (slow
  motion drawn between ticks, or the match held while the camera moves) and may stand pictures in the stage (`cards`:
  a title behind the fighters) or leave the stage out for a plain backdrop (`studio`: a green screen, a shot from an
  angle the stage has no scenery for): `crates/mvs-app/src/film.rs` has the format. A test run's window is hidden, so
  `--size` may be larger than the screen (`--size 3840x2160`); `--audio-tape <file>` beside it records the sound for
  `tape-wav` (mvs-audio). `film-match <script.json> <out.mvsreplay>` (mvs-app, dev) plays the match such a film
  shows with no window: bots, or fighters that press the keys the script lists by tick, so a clip shows the move it
  was planned for (`film-match --help` has the script's format). `film-matte <dark dir> <light dir> <out dir>` makes
  pictures with an alpha channel of a film shot twice in the studio, on black and on a light backdrop.
- `mvs --test-3d` (dev, a local match: the Lab, Local Play, the command line's match; `cargo dev play --play --test-3d`
  passes it through the launcher) is a feel test of 3D movement (`mvs_sim::world::depth3d`). The 2D fight runs in a
  vertical plane through the stage's middle that turns toward the line through the first two fighters (at most 240
  degrees a second), and the camera turns with it. Each fighter steps off the plane: E toward the camera, Q away
  from it, or on a pad L3 held with the left stick up (away) and down (toward); a fighter with its hit boxes out does
  not step. A hit needs the two depths within 110 cm (a projectile keeps its owner's depth at its spawn), so a
  sidestep dodges. The bot does not strafe; the stage's edges and blast box stay the 2D plane's, the depth is held
  within 700 cm of the middle. Effects placed from the sim's x (not on a fighter's bones) stay on the 2D plane.

## The mod layer
[Cosmetic mods](mods.md#cosmetic-mods) use a layer in `<store>/mods/`. The importer rebuilds only the look
entries touched by the player's paks. The game loads [custom fighters](making-fighters.md) separately.
The importer's own commands build and check the cosmetic layer
(`cargo run --profile trace -p mvs-import -- help` lists them all):

- `mvs-import mods --store content/.store --data <dir>` builds the layer from the profile's `mods/` folder
  and `mods.json` switches and order. The report lists each pak's changes. Package folders keep their private
  files even when their manifest is invalid.
- `--mods <dir>` picks a different source folder. Without `--data` the importer takes cosmetics in name order.
  An empty selection or omitting both options deletes the layer. The base store stays intact.
- To play with the result, give `mvs` the same `--store` and `--data`. The game checks the opened layer against
  the enabled files in that profile's library. A mismatch leaves the game on the base store.
- For a comparison, use `mvs-import import --store <other-dir> --mods <dir> --data <profile>` to build
  a separate whole store with the same selection.
- `mvs-import layer-check --store <dir> --whole <dir>` compares the layered store with a whole import over beta
  and mods.
- `mvs-import same-entries --store <a> --other <b>` compares two stores entry by entry (packs are not
  byte-stable: entries land in the order the threads finish them).

## Many builds at once
`tools/cargo-slot.ps1` runs cargo when one of a few build slots is free, at low priority, so several builds at
once (worktrees, agents) queue instead of taking the whole machine. The script shows the profile, jobs,
queue wait and Cargo time separately. Run it in the same Windows account and environment for a shared queue.
Plain `cargo` works too.

## Build on Linux
`tools/linux-build.sh` builds in the Steam Runtime "sniper" SDK container, with podman or docker, so what it builds
needs glibc 2.31 at most and runs on a Steam Deck and on ordinary desktop distributions. The renderer runs on
DXVK-native, which turns Direct3D 11 into Vulkan.

- `tools/linux-build.sh deps` builds DXVK-native at the version the script pins into `target/linux-deps/dxvk`. Run
  it once, and again when the pin changes.
- `tools/linux-build.sh cargo <args>` runs `cargo <args>` in the container, with the target dir
  `target/linux-sniper`; for example `tools/linux-build.sh cargo test --profile trace -p mvs-sim`. The first run
  installs the compiler `rust-toolchain.toml` names into a container volume that later runs reuse. Tests that need
  a GPU or a window skip in the container, which has neither.
- `tools/linux-build.sh release` builds the launcher and the game for release and lays out the release folder in
  `target/linux-release`: `MVSC Launcher` at the top, and in `game/` the game (`MVS Classic`), DXVK's and SDL3's
  libraries, `online.json`, their licenses and `linux-build.json` (the version and both programs' SHA-256). It
  fails if anything in the folder needs a glibc newer than 2.31. `MVS_VERSION` sets the programs' version
  and `MVS_UPDATE_FEED` the update feed they check (none when it is not set).

Packing a release on Linux needs more: `docs/releasing.md`.

## When you change Direct3D code or HLSL
The Linux build needs two things that Windows makes for itself. Both are files in the repo, made again by a command
when the code changes, and the Linux check on GitHub fails until they are.

- **A D3D11, DXGI or Direct3D item the port has not used before** (an interface, a struct, a constant, a function):
  add its Win32 metadata name to `crates/mvs-d3d/names.txt`, in the form the file already uses (for example
  `Windows.Win32.Foundation.RECT`), then run

  ```
  cargo run --manifest-path tools/d3d-bindings/Cargo.toml
  ```

  (`cargo dev bindings` runs it; `cargo dev bindings --check` only compares).
  It rewrites `crates/mvs-d3d/src/linux/bindings.rs`, on Windows or Linux alike. Commit both files. Until then the
  Linux build cannot find the item and names it. `-- --check` after the same command only compares, which is what
  the Linux check runs.
- **A change to the port's own HLSL** (the shaders `mvs-render` and `mvs-ui` compile): Linux has no `D3DCompile`, so
  it loads the DXBC that Windows made of each shader, committed in `crates/mvs-render/shaders/` and
  `crates/mvs-ui/shaders/` with a `keys.txt` that ties each blob to its source. After the edit, on Windows, for each
  of the two crates whose shaders changed (here `mvs-render`), in PowerShell:

  ```
  $env:MVS_WRITE_DXBC = 'C:\temp\dxbc-render'
  cargo test --profile trace -p mvs-render the_committed_dxbc_is_what_d3dcompile_makes
  Remove-Item Env:MVS_WRITE_DXBC
  ```

  That run writes every blob and `keys.txt` into the folder and then fails on purpose ("written, run again without
  MVS_WRITE_DXBC"). Replace the `.dxbc` files and `keys.txt` in `crates/mvs-render/shaders/` with the ones written,
  and run the same `cargo test` again: it passes when the committed blobs are what `D3DCompile` makes. Until then
  that test fails on Windows, and `every_listed_shader_has_its_blob` fails on Linux and in the Linux check.

## Where things are
- `crates/`: the program, one crate per part (`crates/README.md`).
- `AGENTS.md`: the rules for a change, by hand or with an agent.
- `docs/code-style.md`: how code and comments are written.
- `docs/experimental.md`: the custom lobby's opt-in rules.
- `docs/mods.md`: what a player's mods may change.
- `docs/relay.md`: running a relay.
- `docs/releasing.md`: making a release.
- `online.json`: the default relay the game connects to.
