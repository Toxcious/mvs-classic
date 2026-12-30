//! Public lobby list, availability and search feedback.

pub const PUBLIC: &str = "PUBLIC LOBBIES";
pub const SEATS: &str = "SEATS";
pub const STATUS: &str = "STATUS";
pub const OPEN: &str = "OPEN";
pub const JOIN: &str = "JOIN";
pub const FULL: &str = "FULL";
pub const IN_MATCH: &str = "IN A MATCH";
pub const MISMATCH: &str = "VERSION MISMATCH";

pub fn open_count(count: usize) -> String {
    format!("{count} {OPEN}")
}

pub const EMPTY: &str = "No public lobbies yet";
pub const EMPTY_ACTION: &str = "Create a lobby or enter a room code to join friends.";
pub const FAILED: &str = "Couldn't load public lobbies";
pub const TIMEOUT: &str = "The search timed out. Select Refresh to try again.";
pub const RETRY: &str = "Select Refresh to try again.";
pub const OFFLINE: &str = "Connect to online play to see public lobbies.";
pub const AUTO_REFRESH: &str = "This list refreshes automatically.";
pub const AUTO_RETRY: &str = "We'll keep trying automatically.";
pub const PARTIAL: &str = "Some lobbies couldn't be loaded. We'll keep trying.";
