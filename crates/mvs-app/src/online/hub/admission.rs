//! Matchmaking and lobbies send one complete enabled set at admission.
//! The wire carries gameplay identities only, never the player's files.

use super::{ClientMessage, OnlineHub, ServerMessage};
use mvs_protocol::fighters::FighterRow;
use mvs_protocol::messages::{LobbyErrorWhy, QueueWhy};

#[derive(Default)]
pub(super) struct Admission {
    pub(super) enabled: Vec<FighterRow>,
    pub(super) sent: Option<Vec<FighterRow>>,
    waiting: Option<Box<ClientMessage>>,
    refreshed: Option<f64>,
}

impl Admission {
    pub(super) fn clear(&mut self) {
        self.waiting = None;
        self.sent = None;
        self.refreshed = None;
    }

    pub(super) fn pins(&self) -> &[FighterRow] {
        self.sent.as_deref().unwrap_or_default()
    }
}

impl OnlineHub {
    fn read_fighters(&self) -> Option<Result<Vec<FighterRow>, String>> {
        #[cfg(feature = "custom-fighters")]
        if let Some(data) = self.data.as_deref() {
            return crate::packages::online::enabled(data);
        }
        Some(Ok(Vec::new()))
    }

    /// Start the library worker while in menus. While a session is admitted,
    /// its roster stays pinned, even if the launcher changes its settings.
    pub(super) fn refresh_fighters(&mut self, now: f64) {
        if self.admission.sent.is_some() || self.admission.waiting.is_some() {
            return;
        }
        if self.admission.refreshed.is_some_and(|at| now - at < 1000.) {
            return;
        }
        if let Some(result) = self.read_fighters() {
            self.admission.enabled = result.unwrap_or_default();
            self.admission.refreshed = Some(now);
        }
    }

    pub(super) fn resume_admission(&mut self) {
        if self.admission.waiting.is_none() {
            return;
        }
        // The queue may have timed out or the party may have broken up while
        // the library was reading packages. Never start a search after it ended.
        if matches!(self.admission.waiting.as_deref(), Some(ClientMessage::QueueJoin { .. }))
            && !self.queue.as_ref().is_some_and(|q| q.searching)
        {
            self.cancel_admission();
            return;
        }
        if let Some(rows) = self.read_fighters()
            && let Some(m) = self.admission.waiting.take()
        {
            self.admit(*m, rows);
        }
    }

    pub(super) fn request_admission(&mut self, m: ClientMessage) {
        self.admission.waiting = None;
        if let Some(rows) = self.read_fighters() {
            self.admit(m, rows);
        } else {
            // Do not enter vanilla while an enabled package is being checked.
            self.admission.waiting = Some(Box::new(m));
        }
    }

    pub(super) fn cancel_admission(&mut self) {
        self.admission.waiting = None;
    }

    pub(super) fn refuse_fighters(&mut self, queue: bool) {
        let reply = if queue {
            ServerMessage::QueueState { on: false, why: Some(QueueWhy::Fighters), name: None }
        } else {
            ServerMessage::LobbyError { why: LobbyErrorWhy::Fighters, name: None }
        };
        self.message(reply, self.clock());
    }

    fn admit(&mut self, mut m: ClientMessage, rows: Result<Vec<FighterRow>, String>) {
        let (target, queue) = match &mut m {
            ClientMessage::LobbyJoin { fighters, .. } | ClientMessage::LobbyEnter { fighters, .. } => (fighters, false),
            ClientMessage::QueueJoin { fighters, .. } => (fighters, true),
            _ => return,
        };
        match rows {
            Err(why) => {
                eprintln!("mvs: online: cannot verify enabled fighters: {why}");
                self.refuse_fighters(queue);
            }
            Ok(rows) => {
                if !rows.is_empty() {
                    eprintln!("mvs: online: {} custom fighters enabled", rows.len());
                }
                target.clone_from(&rows);
                self.admission.enabled.clone_from(&rows);
                self.admission.sent = Some(rows);
                self.send_now(&m);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_protocol::online::QueueMode;

    fn row() -> FighterRow {
        FighterRow {
            id: "mod.test.demo".into(),
            name: "One".into(),
            version: 1,
            page: String::new(),
            play: "a".repeat(64),
        }
    }

    #[test]
    fn pre_match_rechecks_gameplay_but_allows_local_names() {
        let (mut h, w) = super::super::tests::hub();
        h.open(mvs_net::service::api::SessionTarget::Host, 0.);
        h.admission.sent = Some(vec![row()]);
        let begin = |fighter: FighterRow| {
            serde_json::from_value(serde_json::json!({
                "t": "pm.begin", "id": "pm1", "kind": "lobby", "mode": null,
                "teamStyle": 0, "map": "", "me": 0, "fighters": [fighter],
                "players": [
                    { "id": "a", "name": "Ann", "team": 0, "character": "", "skin": "", "bot": false },
                    { "id": "b", "name": "Bob", "team": 1, "character": "", "skin": "", "bot": false }
                ]
            }))
            .unwrap()
        };
        h.message(begin(FighterRow { play: "b".repeat(64), ..row() }), 0.);
        assert!(!h.playing);
        assert!(super::super::tests::sent(&w).contains(&ClientMessage::PmLeave.text()));
        h.message(begin(FighterRow { name: "Two".into(), ..row() }), 1.);
        assert!(h.playing);
    }

    #[test]
    fn one_roster_on_every_entry_and_no_partial_join() {
        let (mut h, w) = super::super::tests::hub();
        h.open(mvs_net::service::api::SessionTarget::Host, 0.);
        for mut m in [
            ClientMessage::LobbyEnter { compat: "a".into(), fighters: Vec::new() },
            ClientMessage::LobbyJoin { compat: "b".into(), fighters: Vec::new(), lobby: "x".into() },
            ClientMessage::QueueJoin {
                modes: vec![QueueMode::OneVOne],
                character: row().id,
                skin: String::new(),
                compat: "c".into(),
                fighters: Vec::new(),
                loadout: None,
                draw: None,
                party: None,
                rtt: None,
            },
        ] {
            let sent = || super::super::tests::sent(&w);
            let before = sent().len();
            h.admit(m.clone(), Err("broken".into()));
            assert_eq!(sent().len(), before);
            h.admit(m.clone(), Ok(vec![row()]));
            match &mut m {
                ClientMessage::LobbyJoin { fighters, .. }
                | ClientMessage::LobbyEnter { fighters, .. }
                | ClientMessage::QueueJoin { fighters, .. } => fighters.push(row()),
                _ => unreachable!(),
            }
            assert_eq!(h.admission.pins(), &[row()]);
            assert_eq!(sent().last(), Some(&m.text()));
            h.admission.waiting = Some(Box::new(m));
            if matches!(h.admission.waiting.as_deref(), Some(ClientMessage::QueueJoin { .. })) {
                h.resume_admission();
                assert!(h.admission.waiting.is_none());
                assert_eq!(sent().len(), before + 1);
            }
            h.no_lobby();
            assert!(h.admission.waiting.is_none() && h.admission.pins().is_empty());
        }
    }
}
