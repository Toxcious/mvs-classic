# mvs-release

What a release of the game is, shared by the programs that read a release (`mvs-app`: the game, the launcher, the
updater) and the tool that makes one (`mvs-dist`). No program logic lives here, only names and small parsers.

## Where to start reading
- `src/lib.rs`:
  - the file names: `GAME_EXE` and `LAUNCHER_EXE` (a release's), `BUILT_GAME_EXE` and `BUILT_LAUNCHER_EXE` (Cargo's),
    the `PLATFORM_*` names for the platform being built, `GAME_DIR`, `DATA_DIR`, `ONLINE_JSON`, `SELF_CHECK_JSON`,
    `RELEASE_FILES`;
  - where things are from a program's folder: `app_root`, `game_exe`, `launcher_exe`, `online_json`. They work both
    in a release folder and in Cargo's `target/`;
  - the update feed: `FEED` (set by `MVS_UPDATE_FEED` at build time; none means the build never checks), `Release`,
    `newer`, `parse_version`, and the patch notes (`ReleaseNotes`, `notes_from_github`);
  - the zip names (`game_zip_name`, `platform_zip_name`).
- `src/zip.rs`: zip writing for the packing tool and one reader for the guard, the updater and the launcher's mods.

## Traps
- A release's layout is the launcher at the top and the game in `game/`. `OLD_TOP_LEVEL` lists the names an older
  layout had at the top, which an update removes; a file moved again goes there too.
- An update replaces and removes only the files `release-files.txt` lists, so a file a player added stays.

Check: `cargo dev check -p mvs-release --tests`. How a release is made: `docs/releasing.md`.
