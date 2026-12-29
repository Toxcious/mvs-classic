# mvs-import

The import: it builds the store from the player's own copy of the beta. It lists what the beta's paks hold, builds
each asset into the form the game reads, and writes one pack per **kind** into the store. The launcher runs it once
(`mvs-app`'s `import` module); developers run it with the `mvs-import` program (`cargo dev import`). It calls
`mvs-pak` (the paks), `mvs-uasset` (the packages) and `mvs-store` (the store), and the game kinds also call game
crates (`mvs-data`, `mvs-material`, `mvs-anim`) for the formats they must write exactly as those read them. After the
import the game never touches the paks again.

## The path, in order
1. **Paks**: `mvs-pak` opens the beta's paks with the key it reads from the beta's exe. The key is never printed,
   stored or passed on the command line.
2. **Packages**: `catalog` scans every package header once (`scan_catalog`): each package's top-level exports and
   their classes. Every kind's list reads it. `mvs-uasset` reads the packages themselves, through the run's
   `PackageCache`.
3. **Kinds**: each `Kind` (`kind.rs`) has a `list` (which assets it holds: `Item`s) and a `build` (the bytes of one
   entry). `kinds::KINDS` holds all of them.
4. **The store**: `run::import` runs the phases below and `mvs-store` writes the packs and the manifest.

`run/mod.rs` has the phases: catalog; list (each stale kind's list); build (items cut into one task per source
package, run on every core over one package cache, each entry compressed where it was built and sent to its kind's
writer thread); write (a kind's pack finished, checked and renamed into place); switch (the manifest replaced, then
files no manifest names removed). A kind that reads other kinds from the store (`Kind::reads`) waits for them; a kind
whose list or pack fails is not switched in, the store keeps its old pack, and the others go on. An entry that fails
is counted in the kind's `failed` and listed; it never ends the run.

## Words
- **Kind**: one sort of content, one pack in the store: `texture`, `mesh`, `fighter`, `gamedata`, `ui`, ... A kind
  has an id, a version, a content type per entry, a list and a build. The whole list is `kinds::KINDS`; each file
  of `src/kinds/` starts with what that kind holds.
- **Entry / item**: an item is one listed asset (a path, and for a few kinds the object `source` it is built from); an
  entry is what its build gave, kept under the same path.
- **Look side / sim side** (`Kind::side`): `gamedata` holds the beta's simulation data. Cosmetic paks can rebuild
  entries of other kinds (drawing, sound, names). The app loads [custom fighters](../../docs/mods.md#custom-fighters)
  separately, without changing `gamedata`.
- **Game kind**: a kind built from what other kinds wrote into the store (`reads`) and from the build's objects,
  into exactly what a game crate reads (`gamedata`, `fighter`, `stage`, `scenery`, `ui`, ...). Their versions are
  composed in `game.rs`.
- **json-bin**: the container many kinds use: a 4-byte magic, a length, a JSON header, then binary sections
  (`jsonbin.rs`). `json.rs` prints JSON the way the earlier importer did, byte for byte (see "Traps").
- **The oracle**: an earlier TypeScript importer and game, not published. The Rust kinds were made to give its bytes,
  so you meet its name in comments and in the compare commands.
- **Not stored** (`Kind::stored` false): `object` and `shadermap` are built only as proof of their ports
  (`--dev-object`, `--dev-shadermap`); no game code reads them.

## Where to start reading
- `src/kind.rs`: `Kind`, `Item`, `KindError`, `Cx` (what a list and a build read), `Shared` and `Memo` (values made
  once per run).
- `src/kinds/font.rs`: the smallest complete kind, the template to copy.
  `src/kinds/mod.rs`: `KINDS` and the version pins.
- `src/run/mod.rs`: `import`, `ImportOptions`, the phases. `run/tasks.rs`, `run/memory.rs`: task cutting and the
  memory budget. `run/store_lock.rs` and `lock.rs`: see "The locks".
- `src/game.rs`: the versions of the game kinds, their entry paths, `STAGE_BIND_VERSION`, `fold`.
- `src/catalog.rs`, `src/objview.rs`, `src/reads.rs`: the catalog, a build's object as the binds read it, a game kind's
  reads of the store.
- `src/deps.rs` and `src/mods.rs`: the dependency files and the mod layer (`docs/mods.md`).
- `src/bin/mvs-import/main.rs`: the program; read `USAGE` first.

## The program
Run it as `cargo run --profile trace -p mvs-import -- <command>`; `help` lists all of them. The paks come from
`--paks <dir>`, else `MVS_PAKS`, else `content/local.json`'s `"paks"`; the store from `--store <dir>`, else
`CONTENT_STORE`, else `"store"` of `content/local.json`, else `content/.store`. `cargo dev setup <paks dir>` writes
`local.json`.
- `setup <paks dir>`: what the folder is and the hash check (the same check the launcher does).
- `ls [prefix]` and `cat <pak path> [-o file]`: look at the paks. `read-all`: read every file once (a speed test).
- `import --store <dir> [--kind <id>]... [--force] [--filter <prefix>]`: the real import (`cargo dev import`).
  `--filter` builds a narrowed list and marks the kinds partial, so the next import redoes them.
- `kind <id> [--out <pack>] [--filter <prefix>]`: one kind over the build, written only with `--out`. Use it to try a
  change without touching a store.
- `entry <kind> <path>`: build one entry from the paks with the current code and print it (JSON, or a container's
  header; `-o <file>` writes the bytes). It scans the whole catalog first, so it is not instant.
- `store`, `store ls <kind> [prefix]`, `store cat <kind> <path> [-o <file>]`: look inside a store
  (`cargo dev store ...`): each kind's version, entries, bytes and state; its entries; one entry as stored.
  `entry` shows what the code builds now, `store cat` what is in the store; when they differ the store is stale
  or the code changed.
- `compare <ours.pack> --kind <id> [--deep]`: the compare commands check against the oracle's store, which is
  unpublished; with no `--store` it compares with the dev store, which is how to see before and after (below).
  `soundbank` and `menuscene` have comparers that only make sense against an oracle store.
- `mods`, `layer-check`, `same-entries`: the mod layer and two stores compared entry by entry (`docs/development.md`).
  `mods --data <dir>` reads that profile's `mods.json` and `mods/` without moving files or saving a list.
  `--mods <dir>` selects another source folder. The launcher, direct Play and the CLI all use
  `mvs_pak::mods::Cosmetics` to keep files in manifest folders out of the cosmetic layer.

## The locks
Two imports on one machine would spoil each other's memory and time, and two into one store would corrupt it.
- The machine lock (`lock.rs`): `mvs-import.lock` in the temp folder holds the importing process's id. A second import
  waits and says whose it waits for; a lock of an ended process is taken over. `import` and `kind` take it.
- The store lock (`run/store_lock.rs`): `import.lock` in the store folder, touched every 10 s. One whose process is
  gone or which was not touched for a minute is dead and moved aside. If an import says it is waiting and nothing
  is running, look for these two files.

## How to add a kind
Say the kind is `thing`. Every place, in order:
1. `src/kinds/thing.rs` (copy `font.rs`): `pub const THING_KIND_VERSION: u64 = 1;`, a unit struct, and `impl Kind`
   with `id`, `version`, `content_type`, `list` (from `cx.catalog` or the paks) and `build`. Override `reads`
   (the kinds it reads from the store, with the versions it reads), `side` (`Side::Sim` only for what the sim reads),
   and `stored` (false for a proof-only kind).
2. `src/kinds/mod.rs`: add `pub mod thing;`; add `&thing::Thing` to `KINDS` after every kind it reads (a test checks
   the order); add its row to the version list in `each_kind_once`, and to the `unstored` list if it is not stored.
3. If other kinds read it, give them `("thing", THING_KIND_VERSION)` in their `reads`, and for the game kinds fold the
   version into theirs in `src/game.rs` (`GAMEDATA_KIND_VERSION`, `STAGE_KIND_VERSION`, ... : a kind that runs
   another's code in-process changes with it).
4. `src/bin/mvs-import/compare.rs`: a `format_of` arm (`Format::JsonBin(magic)`, `Json`, `Raw` or `GameData`), so
   `entry`, `store cat` and `compare` can show it. Without one, bytes print as a size.
5. `mvs-ui` `src/launcher/import_view.rs`: put the id in a group of `GROUPS`, and give it a `weight` if it is slow. A
   test in `mvs-app` fails while a stored kind is in no group.
6. `mvs-sim-trace` `src/lib.rs`: if the sim never reads the kind, add it to `DRAWN_KINDS`, so a change to it does not
   invalidate the recorded traces.
7. The reader in the game crate: `store.kind("thing")?.bytes(path)`. Have it check `store.version("thing")` against
   the format it reads and say "run the import" when it differs, as `mvs-data`, `mvs-render`'s `stagedraw.rs` and
   `mvs-data`'s `sound.rs` do. `mvs-data`'s `KIND_VERSION` and `mvs-render`'s `stagedraw::KIND_VERSION` are such
   format numbers.
8. Check: `cargo dev check -p mvs-import --tests`, then `cargo dev import --kind thing` and `cargo dev store ls thing`.

## How to change what a kind holds
1. Edit its `list` or `build`.
2. Bump its version constant (`*_KIND_VERSION`, or the `*_BIND_VERSION` in `game.rs` for a game kind). The store
   decides what to rebuild only by comparing the recorded version with `Kind::version()` (and the build id,
   `partial`, and the packs it read); a change with no bump is not seen, and old entries stay.
3. Run `cargo dev check -p mvs-import --tests`. The `each_kind_once` test fails and prints the new version; update
   the pin in `kinds/mod.rs`. `reads_at_the_registry_versions` fails for each kind that reads it: update their
   `reads`.
4. If a reader checks the format (step 7 above), raise that number in step with the bump.
5. Before and after: before editing, `cargo dev import` (or have a current dev store); after, `cargo run --profile trace
   -p mvs-import -- kind thing --out <file>.pack`, then `... -- compare <file>.pack --kind thing` against the dev store.
   Or import into a second store (`--store`) and `same-entries --store <a> --other <b> --kind thing`.
6. `cargo dev import` now rebuilds the kind and every kind that reads it. Players' stores rebuild at their next import:
   the launcher finds the version differs (`mvs-app` `import/serve.rs` calls `staleness`). starting the game
   without the launcher does not check the store; only `mvs-data`, `stagedraw` and `sound` check a version at load.

## Traps
- Output must be byte-stable and independent of thread count and task order. A kind that depends on the order of a
  hash map, the clock or the machine will make two players' stores differ.
- `json.rs` prints numbers and keys the way JavaScript's `JSON.stringify` does, and floats go through f32 or .NET-style
  rounding in places (`f32_dotnet`). That is deliberate: do not "simplify" a writer without comparing before and after.
- A kind that reads the store must name it in `reads`; a read that is not declared is not noticed as stale, and breaks
  the order of the waves.
- Kinds in `KINDS` order: the import lists and builds in waves by `reads`, but the tests demand a read kind comes first.
- Nothing from the build (data, text, keys, dumps) is committed: not in `src/`, not as a test fixture. Tests that need
  the paks use yours and pass with a line when there are none.

## Check your change
- `cargo dev check -p mvs-import --tests` (the runner's tests use fake kinds and need no paks; kind tests use your
  paks and skip without them).
- A kind's change: the before and after above, plus `cargo dev store` and a look at the game that draws it.
- A change to the runner or the store: `cargo dev import --force --kind <small kind>` into a scratch `--store`.
