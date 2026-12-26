//! A scripted mesh's PlayMontageCallbackProxy posts to the actor that played the montage.

use super::{MeshHooks, MontageEvent};
use crate::package::full::decisions::marker;

const NOTIFY_BEGIN: i32 = 10;
const NOTIFY_END: i32 = 11;
const BLEND_OUT: i32 = 12;
const COMPLETED: i32 = 13;
const INTERRUPTED: i32 = 14;

pub(crate) fn scripted_hooks() -> MeshHooks {
    MeshHooks {
        notify_begin: Some(|w, a, cue, _| marker(w, a, NOTIFY_BEGIN, cue)),
        notify_end: Some(|w, a, cue, _| marker(w, a, NOTIFY_END, cue)),
        montage_event: Some(|w, a, event, montage| {
            let kind = match event {
                MontageEvent::BlendOut => BLEND_OUT,
                MontageEvent::Completed => COMPLETED,
                MontageEvent::Interrupted => INTERRUPTED,
            };
            marker(w, a, kind, montage);
        }),
        ..MeshHooks::default()
    }
}

#[cfg(test)]
mod tests;
