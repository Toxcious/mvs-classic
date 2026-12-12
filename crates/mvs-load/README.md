# mvs-load

The loader: a few worker threads, below normal priority, that build what a load needs while the frame thread goes
on drawing. `mvs-app` (a match's load in `prepare.rs`, the stage select's backdrop), `mvs-render` and `mvs-audio`
use it. One file, `src/lib.rs`.

- `spawn(job)` starts a load and gives a `Ticket`. The frame thread polls `Ticket::try_take` each frame and installs
  the value when it is there; `Ticket::wait` blocks for a load it cannot go on without.
- `map(items, f)` runs `f` over the items on every loader thread at once (a decode per medium, say), results in the
  items' order. Called from a loader thread, that thread joins the work.
- `threads()` is the pool's size: one per core but two, at least two, at most eight.

A job returns plain owned data. What several loads share (the store's cache, decoded sound) is kept by its own
cache, so a job asked twice costs a lookup. A job that panics panics again on the thread that takes its ticket.

Check: `cargo dev check -p mvs-load --tests`.
