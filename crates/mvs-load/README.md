# mvs-load

The loader: a few worker threads, below normal priority, that build what a load needs while the frame thread goes
on drawing. `mvs-app` (a match's load in `prepare.rs`, the stage select's backdrop), `mvs-render` and `mvs-audio`
use it. One file, `src/lib.rs`.

- `spawn(job)` starts a load and gives a `Ticket`. The frame thread polls `Ticket::try_take` each frame and installs
  the value when it is there (`Ok`; `Err(Panicked)` when the job panicked); `Ticket::wait` blocks for a load it
  cannot go on without.
- `map(items, f)` runs `f` over the items on every loader thread at once (a decode per medium, say), results in the
  items' order. Called from a loader thread, that thread joins the work.
- `threads()` is the pool's size: one per core but two, at least two, at most eight.

A job returns plain owned data. What several loads share (the store's cache, decoded sound) is kept by its own
cache, so a job asked twice costs a lookup. A job that panics does not take the game down: `try_take` and `wait`
give `Err(Panicked)` with the panic's text (`is_ready` is true for it), and the caller goes on without the value,
never asking for it again on its own thread, where it would meet the same panic.

Check: `cargo dev check -p mvs-load --tests`.
