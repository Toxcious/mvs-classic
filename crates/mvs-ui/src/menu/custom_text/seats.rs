//! Spectator seats, outgoing spectator invitations and Winner Stays On.

pub const YOU: &str = "YOU";
pub const INVITE_TO_WATCH: &str = "Invite to Watch";
pub const ONLINE: &str = "Online";

pub fn selected(count: usize) -> String {
    format!("{count} selected")
}

pub fn invite(count: usize) -> String {
    match count {
        0 => "Invite Spectators".into(),
        1 => "Invite 1 Spectator".into(),
        n => format!("Invite {n} Spectators"),
    }
}
