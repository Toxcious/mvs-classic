# mvs-trace

The per-tick trace of a match: the record of one tick, the binary file that holds a match's ticks, the reader and
writer, and the compare. It has no dependency on the sim. `mvs-sim-trace` maps the sim's World onto this record and
back, and runs the checks (`crates/mvs-sim-trace/README.md` is the guide to the whole trace tooling, start there).
Two small programs here read the files: `trace-show` and `trace-diff`.

A trace is a recording of one match: for every tick, the inputs the step took and every field of the World after it.
You record a baseline with `cargo dev baseline`, and compare a change with it (`docs/development.md`, "A change to
the match code").

## Where to start reading
1. `src/file.rs`: the file. `MVTRACE1`, the header's length, the header (JSON, `Header`: the match's name and
   definition, set-up, World seed, the store's build id, the writer's commit, the tick count, why it stopped, and the
   schema), then one zstd stream of frames. `Trace::read`, `Trace::frame`, `TraceWriter`.
2. `src/field.rs`: how one field is written, read, compared and shown (the `Field` trait; leaves `f64`, `bool`,
   `String`, `Option`, `Vec`), and the `record!` macro that turns a struct of fields into all of that, in field
   order. The first lines of the file give the byte layout.
3. `src/record.rs`: the record: `Frame` (inputs + `WorldRecord`), `FighterRecord`, the actors, a record per
   character, `frame_schema()`. Large (about 3,000 lines of struct definitions); each field's doc comment names the
   state it holds.
4. `src/value.rs`: `Value`, a small tree for what has no typed field (a fighter's or actor's `rest` bag, an event's
   fields). An object's keys are sorted and each appears once.
5. `src/diff.rs`: `compare` and `diff_frames`: equal bytes are equal records, so only a frame whose bytes differ is
   read field by field.
6. `src/stable.rs`: the "stage-B class", a table of path patterns saying which differences count when comparing with
   recordings made by the unpublished TypeScript version of the game (see below). Used by `--stage-b`.

## The programs
- `trace-show <file>` prints the header and size. `--tick <n>` (repeatable; `a..b` a range) prints frame n, one field
  a line; `--path <prefix>` keeps fields under a path (`--path world.fighters[0]`), `--grep <text>` lines holding a
  text, `--changed` a field only where it differs from the frame before, `--schema` the schema. Frames are numbered
  from 0.
- `trace-diff <expected> <actual>` compares two files, or two folders (each `*.trace` against the one of the same
  name). It first checks the headers name the same run, then prints `same` or the first differing frame, the field
  with both values and the field over the frames around it (`--around <n>`, `--all` every field of the frame).
  Exit 1 when a match differs.

Run them with `cargo dev tool trace-show ...` and `cargo dev tool trace-diff ...`. `sim-trace --out <dir>` writes the
traces of a run, to compare with `trace-diff <baseline> <dir>`.

## How to add a field to the record
1. Add the field to its struct in `src/record.rs`, with a doc comment naming what it holds. The position matters:
   fields are written in the order they are declared.
2. Map it in `mvs-sim-trace` (`crates/mvs-sim-trace/README.md`, "Make a new sim field traced").
3. Add an owner row there. If the field is a count, id, tick, string or flag, check that `src/stable.rs` reads it as
   one (a number the class does not know is treated as a float and not compared).
4. Every baseline now fails to read (below). Record again: `cargo dev baseline --replace`.

If a key needs no typed field, put it in the record's `rest` bag instead: that does not change the file's schema.

## Traps
- **The schema is part of the file.** The header holds every leaf's path and kind. Add, remove or move a typed field
  and an older file fails with `the trace's schema differs from this reader's at leaf <n>: the file has ..., the
  reader ...`. Nothing else is wrong: record again. Moving a field is as much a change as adding one.
- The bytes of a float are exact: every NaN is written as one quiet NaN, the sign of zero is kept, so two records are
  equal exactly when their floats have the same bits.
- Some tests read recordings of the unpublished TypeScript version of the game (the "oracle") and print
  `no oracle trace in ...: skipped` and pass without them: `rust_writer_gives_the_oracle_bytes` and
  `finds_a_change_in_an_oracle_trace` in `tests/trace.rs`, and the oracle tests in `tests/stable.rs` (which read
  `MVS_TRACES`, else `.scratch/traces`). The other tests of `tests/trace.rs` and `tests/stable.rs` build their own
  frames and run for everyone.
- The format has a version (`file::FORMAT`), separate from the schema. Change it only for a change to the file
  layout itself.

## Check your change
`cargo dev check -p mvs-trace --tests`. A record change is checked for real by recording the baseline again and running
`cargo dev trace` (`crates/mvs-sim-trace/README.md`).
