//! Every member tells the room their enabled mods. Only seated humans decide which fighters can be picked.

use mvs_protocol::fighters::{FighterRow, ModKey, ModKind, ModRow};
use mvs_protocol::messages::ServerMessage;

use crate::core::{Client, Core, Lobby};
use crate::link::ConnKey;

pub(crate) enum Offer {
    Joined,
    Changed,
    Unchanged,
}

impl Client {
    pub(crate) fn has_mods(&self) -> bool {
        !self.lobby_fighters.is_empty() || !self.lobby_mods.is_empty()
    }

    pub(crate) fn offers_mod(&self, key: &ModKey) -> bool {
        let rows = match key.kind {
            ModKind::Fighter => return self.fighter(&key.id).is_some(),
            ModKind::Stage => &self.lobby_mods.stages,
            ModKind::Rule => &self.lobby_mods.rules,
        };
        rows.binary_search_by(|row| row.id.cmp(&key.id)).is_ok()
    }

    fn mod_offer(&self) -> ServerMessage {
        let fighters = self.lobby_fighters.iter().map(|f| ModRow::new(&f.id, &f.name, &f.play)).collect();
        ServerMessage::LobbyMods { id: self.id.clone(), fighters, mods: self.lobby_mods.clone() }
    }

    fn fighter(&self, id: &str) -> Option<&FighterRow> {
        let i = self.lobby_fighters.binary_search_by(|row| row.id.as_str().cmp(id)).ok()?;
        self.lobby_fighters.get(i)
    }

    fn has_fighter(&self, row: &FighterRow) -> bool {
        self.fighter(&row.id).is_some_and(|f| f.play == row.play)
    }

    pub(crate) fn can_play(&self, rows: &[FighterRow]) -> bool {
        rows.iter().all(|row| self.has_fighter(row))
    }
}

impl Lobby {
    pub(crate) fn mod_disabled(&self, kind: ModKind, id: &str) -> bool {
        mvs_protocol::fighters::mod_disabled(&self.disabled_mods, kind, id)
    }
}

impl Core {
    pub(crate) fn shared_fighters(&self, players: &[ConnKey]) -> Vec<FighterRow> {
        let Some(lobby) = &self.lobby else { return Vec::new() };
        let Some((&first, others)) = players.split_first() else { return Vec::new() };
        self.c(first)
            .lobby_fighters
            .iter()
            .filter(|row| !lobby.mod_disabled(ModKind::Fighter, &row.id))
            .filter(|row| others.iter().all(|&k| self.c(k).has_fighter(row)))
            .cloned()
            .collect()
    }

    /// Send each member's offer separately after lobby.state identifies the members. The games
    /// derive availability from those offers and the seats, even when a spectator takes a seat.
    pub(crate) fn publish_mods(&mut self, k: ConnKey, others: &[ConnKey], offer: Offer) {
        match offer {
            Offer::Unchanged => return,
            Offer::Joined => {
                for &other in others {
                    if self.c(other).has_mods() {
                        self.send(k, &self.c(other).mod_offer());
                    }
                }
                if !self.c(k).has_mods() {
                    return;
                }
            }
            // An empty replacement clears the previous offer on every screen.
            Offer::Changed => {}
        }
        let text = self.c(k).mod_offer().text();
        self.send_text(k, &text);
        for &other in others {
            self.send_text(other, &text);
        }
    }
}
