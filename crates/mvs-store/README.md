# mvs-store

The store: what the import wrote and the one thing the running game reads. A folder holding a manifest (`store.json`)
and one pack file per kind. `mvs-import` writes it (`writer`, `manage`); `mvs-data`, `mvs-render`, `mvs-ui`,
`mvs-audio`, `mvs-app` and the tools read it (`Store`, `Pack`). The crate knows nothing about what an entry means.

## Words
- **Kind**: one sort of content (`texture`, `fighter`, `gamedata`, ...). The importer defines the kinds; the store
  holds one pack per kind.
- **Entry**: a byte string with a path and a content type. The path is the build's object path (`/Game/A/B.B`) or a
  path the kind makes up. Lookup is exact.
- **Pack**: the file of one kind, `<kind>@<version>-<run>.pack`.
- **Manifest** (`Manifest`, `KindRecord`): the build id, the catalog file, and per kind its version, pack file,
  entry count, bytes, failures, whether it was built from a narrowed list (`partial`) and which packs of other kinds
  it was built from (`reads`).
- **Mod layer**: entries rebuilt over the player's mod paks, in `<store>/mods/`, laid over the base by `Store::open`.

## Where to start reading
- `src/lib.rs`: the pack format in the module comment (`MVSPACK2`, entries, index, 24-byte footer `MVSPIDX2`; codec
  0 raw, 1 zstd), `Store` (`open`, `kind`, `version`, `manifest`, `base`), `Pack` (`paths`, `has`, `record`,
  `content_type`, `bytes`), `dev_store_dir`.
- `src/writer.rs`: `PackWriter` and `encode_entry`: compress, index sorted by path, write to `.tmp`, reopen and check,
  rename.
- `src/manage.rs`: the manifest and the folder. `staleness` is the one rule for what an import rebuilds, used by the
  importer and by the launcher before it offers Play. `write_manifest`, `clean_store`, `pack_complete`, the file
  names (`MANIFEST`, `LOCK`, `is_layout_file`).
- `src/layer.rs`: the mod layer's manifest and `NEVER_LAYERED` (`gamedata`: the sim never reads a mod).
- `src/cosmetics.rs` gives a custom fighter its own names for imported visuals and sounds and stores its checked
  draw description. `src/cosmetics/glb.rs` accepts the app's converted GLB outputs. Hold `Cosmetics` with the
  package for as long as it can be drawn. These names include the
  package digest, are private to the opened store and never appear in `Pack::paths`.
- `src/cache.rs`: `Cache`, what the game builds from entries, kept once per process and trimmed by budget.

## How a read flows
1. `Store::open(dir)` reads `store.json` and, when `mods/manifest` is current for it, the layer.
   The store knows the base build. The app also calls `mvs_import::mods::matches_open_store` to
   check the layer's packs and the current profile's ordered paks. An older layer without a
   source path hint takes the hash check even when a file's name, size and timestamp match.
2. `store.kind("texture")` opens the pack once (shared by every clone of the `Store`) and reads its index.
3. `pack.bytes(path)` does a positioned read and inflates the entry; any number of threads can read at once.
4. `store.cached(key, make, weight)` keeps a typed value built from an entry; two threads asking for it build it once.
Which store: `dev_store_dir()` is `CONTENT_STORE`, else `content/local.json`'s `"store"`, else `content/.store`.

## What makes a kind stale
`manage::staleness(dir, build_id, catalog_version, kinds, force)` marks a kind for rebuild when any of these holds:
forced; the store is for another build or has no manifest; the manifest has no record of it; its recorded **version**
differs from the importer's `Kind::version()`; it is `partial`; its pack is missing or unfinished; a kind it reads
is no longer the pack it was built from; or a kind it reads is itself being rebuilt. A change to a kind's code with
no version bump is **not** noticed: the store counts it current and keeps the old entries.

## Traps
- Packs are not byte-stable: entries land in the order threads finish them. Compare stores entry by entry
  (`mvs-import same-entries`), never file by file.
- Format changes: `STORE_FORMAT` is checked by `Store::open`. A change to the pack layout needs the constants in
  `lib.rs`, `writer.rs` and the footer check in `manage::pack_complete` to agree.
- The manifest is replaced last and atomically, so a run that dies leaves the previous store whole. Keep that order
  in anything that writes a store.
- The dependency files (`<pack>.deps`) are written by `mvs-import`, but `clean_store` and `is_layout_file` here decide
  they belong to the store; a new file kind in the folder needs a row in `is_layout_file` or it is removed.

## Check your change
- `cargo dev check -p mvs-store --tests`.
- `cargo dev store` shows what a real store holds, `cargo dev store ls <kind>` and `cargo dev store cat <kind> <path>`
  look inside.
