# mvs-sim-derive

`#[derive(State)]`, the proc macro behind the sim's rollback state. On a struct or an enum it writes:

- **`Clone`**, whose `clone_from` copies field by field. A rollback save copies the World into a ring slot that
  already holds one of the same shape, so its `Vec`s, `String`s and maps are reused and nothing is allocated (the
  standard derive's `clone_from` clones the whole value again). For an enum, the same variant on both sides copies
  field by field; a different one is replaced.
- **`StateHash`**, the desync hash's walk: every field in declaration order, an enum's variant index first.

`#[state(skip)]` on a field leaves it out of both `clone_from` and the hash: the destination keeps its own value.
`clone` still clones it. Use it for what is not rollback state: events, scratch buffers, fixed tables.

The generated code names `::mvs_sim::state::StateHash`, so the derive is used only inside `mvs-sim` (which declares
`extern crate self as mvs_sim`) and by crates that depend on it. Everything is in `src/lib.rs`.

Traps: reordering a type's fields or variants changes the hash, so two builds with different orders do not agree
online. A field type needs `StateHash` itself (derived, or by hand in `mvs-sim/src/state.rs`).

Check: `cargo dev check -p mvs-sim --tests` (`tests/state.rs` and `tests/snapshot_alloc.rs` test the derive).
