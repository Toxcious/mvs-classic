//! (the port's own) The highlights a custom game shows before its results: the KO cam, the match-winning ring-out
//! again, slowed, from the director's camera (`docs/experimental.md`). Off by default; a lobby's option.
//!
//! The match keeps its state every second (`keep`); at Travel the recorder's inputs re-run the last seconds from
//! the kept state, first headless to find the ring-out and check the re-run is the match (`show`), then shown by the
//! match loop (`run.rs`, `Phase::Highlight`). Nothing of it writes to the live World, the recorder or the sound.

pub mod keep;
pub mod show;
#[cfg(test)]
mod tests;
