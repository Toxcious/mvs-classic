# trial-tape

A reader for "tapes": files of the calls one piece of the unpublished TypeScript version of the game (the "oracle")
made in a real run, with what each call returned. A Rust port replays a tape's calls and compares every result bit for
bit. The crate only reads the format and offers `same_bits`; the replays are tests in other crates (`mvs-math`'s
`tests/tape.rs` and `mvs-vfx`'s `tests/tape.rs`).

**A public contributor has no tapes.** Only the oracle's recorder writes them, and they hold the build's data, so
they are never in the repo. The tape tests look for their file (`MVS_MATH_TAPE`, else
`.scratch/rust-trial/math.tape`; `MVS_VFX_TAPE`, else `.scratch/vfx/vfx.tape`), print `skip` or `no tape at ...:
skipped`, and pass. Nothing in this crate can be run or checked beyond `cargo dev check -p trial-tape`.

## The format
All numbers little-endian.
- `MVTAPE01` (8 bytes), a u32 length, the header (UTF-8 JSON, `TapeHeader`): `slice` (what piece of the oracle was
  recorded), `source { commit, run }`, `calls` (`[{ id, name, layout }]`: each call's id, its name and the layout
  of its values) and `fixtures` (names of files beside the tape that hold the data the piece read).
- Then records to the end of the file: u16 call id, u16 0, u32 payload length, the payload: the call's values in
  the order its `layout` says.

## Where to start reading
`src/lib.rs` is the whole crate:
- `Tape::open` / `Tape::from_bytes` read the file and walk it once, so a cut tape fails at once; `records()` iterates
  without copying. `TapeHeader::id(name)` is a call's id; it panics when the tape has no such call (a tape of
  another slice).
- `Cursor` reads one record's values in order (`f64`, `f32`, `u32`, `i32`, `u8`, `done`).
- `same_bits` / `same_bits32`: the one rule for a float: the same bits, or both NaN. A NaN's payload is not compared.
  Every integer and flag must be equal. A tape that fails is a bug in the port: no tolerance.
- `Tape::fixture_path` joins the tape's folder and a fixture name.

## How to replay a tape in a test
1. Add `trial-tape.workspace = true` to the crate's `[dev-dependencies]`.
2. Open the tape from an environment variable or a `.scratch/` path, and return with a note when it is not there, as
   the existing tests do, so the test passes for people who have none.
3. Map each call name to the port's function (`tape.header.id("name")` gives the id), walk `records()`, read the
   arguments and the result with a `Cursor`, call the port, compare with `same_bits`.
