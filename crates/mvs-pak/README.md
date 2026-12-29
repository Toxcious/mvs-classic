# mvs-pak

The beta's `.pak` files, read. It opens UE 4.26 paks (version 11, the beta's; versions 3 to 10 for a mod's), decrypts
and inflates their entries, merges several paks into one set, and checks the player's copy of the beta. It is the
bottom of the import: `mvs-uasset` reads packages through a [`PakSet`], `mvs-import` builds the store from them, and
`mvs-app` and the `mvs-import` program call `setup` to check the player's folder. It holds no game data.

## Where to start reading
- `src/lib.rs`: `PakSet` (open, `entry`, `read`, `read_range`), `AesKey`, `PakError`, and the footer layout in the
  module comment. A set merges its paks in priority order and looks paths up without regard to case.
- `src/index.rs`: one pak's footer, primary index and directory index, decrypted and checked. `FOOTERS` holds the
  older versions' footer sizes.
- `src/paths.rs`: `BuildPaths`, the mount table (`/Game/` is `MultiVersus/Content/`), and the two path forms: a
  build object path (`/Game/A/B.B`) and a pak file path (`MultiVersus/Content/A/B.uasset`). Use
  `split_object_path` and `join_object_path`, never string slicing.
- `src/setup.rs`: the build list (`build.json`: each pak's name, size and SHA-256, and nothing from inside the
  paks), `source_check` (what a folder is, by names and sizes), `setup_check` (the hash pass), `key_from_exe`.
- `src/deps.rs`: the dependency recorder. A thread opens a recording; every pak file and store entry read on it is
  noted. The import writes the notes beside each pack as `.deps` files, and the mod import reads them.
- `src/mods.rs` classifies manifest folders in `data/mods`. `Cosmetics::read` maps each cosmetic key in
  `mods.json` to its actual file, including older layouts. `mod_paks` rechecks ownership before opening
  enabled paks in order. A recognized manifest reserves the whole folder even when it fails validation.

## How a read flows
1. `setup::key_from_exe(setup::exe_beside_paks(dir))` finds the AES key in the player's own shipping exe.
2. `pak_files_in(dir)` lists the paks; `PakSet::open(&files, &key)` reads every index and checks its SHA1.
3. `BuildPaths::from_paks(&set)` reads the mounts. `package_file` turns an object path into a pak path.
4. `set.read(path)` (whole entry) or `set.read_range(path, offset, len)` (only the blocks it touches). Reads take
   `&self` and work from any number of threads.

## Traps
- The key is read from the player's exe at run time and never stored, printed or committed. `AesKey` has a `Debug`
  that prints `AesKey(..)`; keep it that way, and never log the bytes.
- Path lookup ignores case, and a pak path is `MultiVersus/Content/...`, not `/Game/...`. Convert with `BuildPaths`.
- `build.json` is the one place the expected beta is named. A new beta build means a new list (the id is a hash of
  the pak lines and `check_list` verifies it).
- Which pak wins when two hold one path is not decoded from the engine (a comment on `PakSet::open` says
  so); the beta has no path in two paks. Mod paks are laid over it by `open_like` and the mod import.

## Check your change
- `cargo dev check -p mvs-pak --tests`. The tests in `tests/` use your paks (`cargo dev setup <paks dir>` or
  `MVS_PAKS`) and say so and pass when there are none.
