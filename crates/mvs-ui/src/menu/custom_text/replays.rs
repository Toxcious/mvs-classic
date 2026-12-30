//! The replay list's unavailable files and the required versions of their mods.

pub const FILE_ERROR: &str = "File error";
pub const UNREADABLE: &str = "Can’t read file";
pub const NO_DETAILS: &str = "Replay details unavailable";
pub const RULE: &str = "Missing rule";
pub const DISABLED: &str = "Rule disabled";
pub const FIGHTER: &str = "Missing fighter";
pub const STAGE: &str = "Check stage";
pub const REQUIRED: &str = "Required version";

pub fn rule(id: &str, disabled: bool) -> String {
    let name = id
        .split('_')
        .filter_map(|word| {
            let mut letters = word.chars();
            Some(format!("{}{}", letters.next()?.to_ascii_uppercase(), letters.as_str()))
        })
        .collect::<Vec<_>>()
        .join(" ");
    let name = if name.is_empty() { id } else { &name };
    if disabled {
        format!("Turn on {name} under Mods → Rules in the launcher and restart the game.")
    } else {
        format!("Install {name}, turn it on under Mods → Rules in the launcher and restart the game.")
    }
}

pub fn fighter(name: &str) -> String {
    format!("Install {name}, turn it on under Mods → Fighters in the launcher and restart the game.")
}

pub fn revision(id: &str, digest: &str) -> String {
    format!("{id} {} {}", super::REPLAY_DOT, digest.get(..12).unwrap_or(digest))
}
