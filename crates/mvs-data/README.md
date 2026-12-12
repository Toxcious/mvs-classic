# mvs-data

The game's bound data as the sim reads it: the store's `gamedata` kind, decoded into typed records. The importer
(`mvs-import`, `src/kinds/gamedata/`) reads the player's beta and writes one entry per character, one per stage and
the shared tables; at match start `GameData::load` reads the entries that match needs and hands them to
`mvs_sim::World::new` as an `Arc<GameData>`. The sim, the view, the renderer, the UI and the audio read their parts
of it. This crate also reads the sound kinds (`sound.rs`).

Nothing in this crate holds the build's data: it is the shape of the data, and the code that reads it.

## Where to start reading

1. `lib.rs`: `GameData` (one match's data), `CharData` (one character's), `GameData::load`, the entry paths
   (`path`), and the kind's format (`KIND_VERSION`, `format_of`). Its header lists every entry of the kind.
2. `fighter.rs`: `FighterData`, a character's data: the pawn's class defaults (`pawn`), components, anim sets,
   montages (`Montage`, with its `Notify` list), the attack tables' rows (`AttackEntry`).
3. `def.rs`: `CharDef`, the character's definition the importer makes from the fighter data: its movement
   numbers, capsule, anim and nav sets, sounds.
4. `stage.rs`: `StageData`, `StageManifest`, `ItemsData`.
5. `tables.rs`: the shared tables: perks, ring outs, the announcer, mutators, bot trees, the `Index` of lists.
6. `boxes.rs`: `BoxIndex`, the hit box frames.
7. `value.rs`: `Value` and `Props`, the untyped part. A class default object or a notify's properties is a `Props`
   bag; every number keeps its exact bits.
8. `dump.rs`: the canonical text dump of a record (what `gamedata-dump` writes).

## How a load goes

1. `GameData::load(store, keys, stage)` checks the store's version of the kind against `KIND_VERSION` (a mismatch is
   `DataError::Version`: run the import).
2. It reads `/GameData/Index`, adds the default character and the data-only keys the match's characters need
   (`Index::match_needs`), then reads each `/GameData/Char/<key>` (`char_data`), the stage and the shared tables.
3. Each entry is decoded from the kind's encoding (`value.rs`) into its record with serde.

## How to ...

### Look at the data

```
cargo dev tool gamedata-dump --out .scratch/dump /GameData/Char/taz
cargo dev tool gamedata-dump --load trainingroomsmall shaggy taz
```

The first writes the record of every entry whose path holds the text as a text file (`GameData_Char_taz.txt`);
without arguments it decodes every entry. `--load` times a match's load. Its `--ts` option compares with dumps of
the oracle (the earlier TypeScript version of the game, not published), which an outside reader does not have.

### Read a property the sim does not read yet

A class default or a notify's property is usually in its `Props` bag already: read it there
(`Props::get` and `Value::as_*`). A typed record changes only when a new member is needed:

1. The importer's bind writes it: `mvs-import/src/kinds/gamedata/` (the fighter's parts in `fighter/`, its key
   order in `shape.rs` `FIGHTER_KEY_ORDER`). Raise `GAMEDATA_BIND_VERSION` in `mvs-import/src/game.rs` so the kind
   is built again.
2. The record here gets the member, in the same place as the entry's keys.
3. `cargo dev import`, then `cargo dev check -p mvs-data --tests`: every entry must decode and encode back to the
   same bytes.

## Traps

- **Records are `deny_unknown_fields`.** A key the importer writes and the record does not name fails the decode;
  the importer and the record change together.
- **Member order is the entry's key order.** The encoder writes members in field order, and the round trip test
  (`tests/reencode.rs`) compares bytes.
- **A number keeps its bits**, `-0` and NaN included. Convert to the sim's `f32` only where the build does.
- **The tests need an imported store.** Without one they print a note and pass.

## Check your change

```
cargo dev check -p mvs-data --tests
cargo dev trace --all        # when the sim reads what you changed
```
