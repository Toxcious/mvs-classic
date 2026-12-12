# mvs-uasset

Reads UE 4.26 cooked packages (`.uasset` / `.umap` with their `.uexp`): the header, the names, the imports resolved
through the packages they name, the exports, and each export's properties and native data. `mvs-import`'s kinds read
the build's objects through it; it reads files through `mvs-pak`. It holds no game data, and nothing in it writes the
store.

It is a port of CUE4Parse 1.2.2 (Apache-2.0; the licence is `LICENSE-CUE4Parse`, the notice `NOTICE`), cut down to
what an unversioned 4.26 cooked package holds. Names such as `UObj`'s C# type, `chain` and `WriteJson` come from
there: when something looks odd, read the C# class of the same name.

## Where to start reading
- `src/lib.rs`: the module list and who reads what.
- `src/package.rs`: `Package` (summary, names, imports, exports of one file), `Resolved` (an index followed to the
  object it names, across packages), `PackageCache` (packages and objects read from a `FileSource`, held within a byte
  budget; `package`, `get`, `resolve`, `object`, `find`).
- `src/objects.rs`: `UObj`, one export as read; `construct_type` (the C# type an export is built as) and
  `deserialize_object`, which reads the tagged properties and then runs the class chain's native readers.
- `src/props.rs`: tagged properties. `read_value` reads one value of a property type.
- `src/structs.rs`: native structs, the ones read by a fixed layout instead of as tagged properties
  (`read_native_struct`).
- `src/classes.rs`: the registry of native chains (`CHAINS`, sorted by class name and searched by binary search).
- `src/natives/mod.rs`: the `Native` table (`deserialize`, `json`, `extra`) and one module per group of classes
  (`assets`, `texture`, `components`, `wwise`, ...). The heavy readers (`skeletal_mesh`, `static_mesh`,
  `anim_sequence`, `lighting`, `frozen` for shader maps) are called by their own kinds, not through the table.
- `src/value.rs`: `Value` and `Props`, what everything is read into. `src/typed.rs`: an export as an `AssetObject`
  (the `object` kind's shape). `src/locres.rs`: `Game.locres`, the text a player reads.

## How an export is read
1. `PackageCache::get(pak_path)` parses the header: `Package::parse` reads the summary, names, imports and exports.
2. `PackageCache::object(pkg, index)` calls `deserialize_object`. It finds the export's class through the imports,
   builds the class's `chain` (`classes::chain_of`), and reads the tagged properties (`props`).
3. Each class on the chain with an entry in `natives::native(class)` then reads what follows the properties
   (`Native::deserialize`, base class first, each calling `objects::super_deserialize`).
4. A class on the chain with no entry is not ported: the object is read as far as the ported classes go and is marked
   `partial`. A read that fails with `ReadError::NotPorted` says so; it is never skipped in silence.
5. `Native::json` and `extra` add what the C# `WriteJson` adds (and the binary data a class holds inline).

## How to ...
**Read a new property type.** Add the case to `props.rs` `read_value`, then test it on a package that holds one.
**Read a new native struct.** Add its name to the `match` in `structs.rs` `read_native_struct`, reading it in the
member order of the C# struct.
**Read a new native class.**
1. Write `deserialize` (and `json`, `extra` if the C# class has them) in a module under `natives/`, as the C# class
   does: call `super_deserialize(obj, ar, valid_pos, level + 1)` first.
2. Put a `Native { .. }` in that module's `NATIVES` and make sure the module's table is listed in `TABLES` in
   `natives/mod.rs`.
3. Make sure the class has a row in `classes.rs` `CHAINS` (keep it sorted), with the C# class names most derived first.
4. Test it on a package of the build. The effect shows in `mvs-import`'s `object` kind: `cargo dev store cat object
   <path>` (after an import with `--dev-object`) or `mvs-import entry object <path>` prints the object.
Changing what a reader returns changes the kinds built on it: bump those kinds' versions (see `mvs-import`'s README).

## Traps
- `CHAINS` must stay sorted by name (a binary search); `natives::native` takes the first match in `TABLES`.
- Numbers are written as the oracle (an earlier TypeScript importer, not published) wrote them: floats as the
  shortest decimal that reads back, 64-bit integers past 2^53 lose digits. `value.rs` says how each is written; do not
  "fix" them without checking every kind that reads them.
- The caches are bounded: a `Resolved` or `Arc<UObj>` you hold keeps its package alive, but `PackageCache::trim` drops
  everything else once past the budget.

## Check your change
- `cargo dev check -p mvs-uasset --tests`. `tests/package_fixtures.rs` (`MVS_PACKAGE_FIXTURES`, else
  `.scratch/fixtures`) and `tests/wwise_bank_fixtures.rs` (`MVS_BANK_FIXTURES`) compare against fixtures made from
  the build; they pass with a line when there are none, so a green run without them proves less.
- Then import the kinds that read what you changed and compare before and after (`mvs-import`'s README).
