//! (the port's own) The highlights a custom game shows before its results (`docs/experimental.md`): the KO cam, the
//! match-winning ring-out again, slowed, from the director's camera; and the play of the match, the match's best
//! combo again with its card. Each off by default; a lobby's option.
//!
//! The match keeps its state every second (`keep`) and scores its moments from its events (`pick`), pinning the
//! state before its best; at Travel the recorder's inputs re-run the last seconds, and the best moment, from the
//! kept states, first headless to find what to frame and check the re-run is the match (`show`), then shown by the
//! match loop (`run.rs`, `Phase::Highlight`). Nothing of it writes to the live World, the recorder or the sound.

pub mod keep;
pub mod pick;
pub mod show;
#[cfg(test)]
mod tests;
