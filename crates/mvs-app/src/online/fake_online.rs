//! (dev) `--fake-online`: the social panel's online list answers with made-up players, no relay asked, and the
//! panel shows as if signed in, to see how the list and its Activity fold draw. Every status is there: the menus, a
//! custom lobby, searching (one queue and several), queue matches of each mode, custom games and their watchers.

use mvs_protocol::online::QueueMode;
use mvs_ui::menu::online::{OnlinePlayer, PresenceStatus};

/// The made-up players: a name, a status and the queue modes their presence names.
const PLAYERS: [(&str, PresenceStatus, &[QueueMode]); 16] = [
    ("Ada", PresenceStatus::Menus, &[]),
    ("Bram", PresenceStatus::Queue, &[QueueMode::OneVOne, QueueMode::TwoVTwo]),
    ("Cleo", PresenceStatus::Queue, &[QueueMode::TwoVTwo]),
    ("Dax", PresenceStatus::OneVOne, &[QueueMode::OneVOne]),
    ("Eve", PresenceStatus::OneVOne, &[QueueMode::OneVOne]),
    ("Finch", PresenceStatus::TwoVTwo, &[QueueMode::Chaos]),
    ("Gus", PresenceStatus::TwoVTwo, &[QueueMode::Chaos]),
    ("Hana", PresenceStatus::TwoVTwo, &[]),
    ("Ivo", PresenceStatus::TwoVTwo, &[]),
    ("Juno", PresenceStatus::TwoVTwo, &[]),
    ("Kit", PresenceStatus::TwoVTwo, &[]),
    ("Lux", PresenceStatus::Spectating, &[]),
    ("Mo", PresenceStatus::Lobby, &[]),
    ("Nia", PresenceStatus::Ffa, &[]),
    ("Oz", PresenceStatus::Match, &[]),
    ("Pip", PresenceStatus::Queue, &[]),
];

/// The online list's answer.
pub fn players() -> Vec<OnlinePlayer> {
    PLAYERS
        .iter()
        .enumerate()
        .map(|(i, &(name, status, modes))| OnlinePlayer {
            id: format!("fake-{i}"),
            name: name.to_owned(),
            busy: status.busy(),
            icon: String::new(),
            present: true,
            status: Some(status),
            modes: modes.to_vec(),
        })
        .collect()
}
