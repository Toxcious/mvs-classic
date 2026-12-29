//! A lobby pins the enabled set at admission. Queue admission offers the player's
//! own roster, then queue.found pins just the shared gameplay identities.
//! The wire carries gameplay identities only, never the player's files.

use super::{ClientMessage, OnlineHub, PartyCmd, ServerMessage};
use mvs_protocol::fighters::FighterRow;
use mvs_protocol::messages::{LobbyErrorWhy, QueueWhy};
use mvs_ui::menu::online::{FighterPool, KickNote, OnlineEvent};

#[derive(Default)]
pub(super) struct Admission {
    pub(super) pool: FighterPool,
    pub(super) sent: Option<Vec<FighterRow>>,
    waiting: Option<Box<ClientMessage>>,
    pub(super) waiting_ready: bool,
    refreshed: Option<f64>,
    #[cfg(test)]
    pub(super) checking_for_test: bool,
}

impl Admission {
    #[cfg(test)]
    pub(super) fn hold_for_test(&mut self, m: ClientMessage) {
        self.waiting = Some(Box::new(m));
    }

    pub(super) fn clear(&mut self) {
        self.waiting = None;
        self.waiting_ready = false;
        self.sent = None;
        self.refreshed = None;
    }

    pub(super) fn pins(&self) -> &[FighterRow] {
        self.sent.as_deref().unwrap_or_default()
    }
}

impl OnlineHub {
    fn read_fighters(&self) -> Option<Result<Vec<FighterRow>, String>> {
        #[cfg(test)]
        if self.admission.checking_for_test {
            return None;
        }
        #[cfg(feature = "custom-fighters")]
        if let Some(data) = self.data.as_deref() {
            return crate::packages::online::enabled(data);
        }
        Some(Ok(Vec::new()))
    }

    /// Start the library worker while in menus. While a session is admitted,
    /// its roster stays pinned, even if the launcher changes its settings.
    pub(super) fn refresh_fighters(&mut self, now: f64) {
        if self.admission.sent.is_some() || self.admission.waiting.is_some() || self.admission.waiting_ready {
            return;
        }
        if self.admission.refreshed.is_some_and(|at| now - at < 1000.) {
            return;
        }
        let Some(result) = self.read_fighters() else {
            self.admission.pool = FighterPool::Checking;
            self.admission.refreshed = None;
            return;
        };
        self.admission.pool = match result {
            Ok(rows) => FighterPool::Ready(rows),
            Err(why) => FighterPool::Invalid(why),
        };
        self.admission.refreshed = Some(now);
    }

    /// A member's Ready can start the leader's ticket. Check first, then re-read at the actual join
    /// in case the launcher changed the roster while the leader was picking.
    pub(super) fn member_ready(&mut self, now: f64) {
        self.admission.waiting_ready = false;
        match self.read_fighters() {
            None => {
                self.admission.pool = FighterPool::Checking;
                self.admission.refreshed = None;
                self.admission.waiting_ready = true;
            }
            Some(Err(why)) => self.fighter_error(true, why),
            Some(Ok(rows)) => {
                self.admission.pool = FighterPool::Ready(rows);
                if let Some(q) = &mut self.queue {
                    let mut out = Vec::new();
                    q.start_matchmaking(now, &mut out);
                    self.q_out(out);
                }
            }
        }
    }

    pub(super) fn resume_admission(&mut self) {
        if self.admission.waiting_ready {
            return self.member_ready(self.clock());
        }
        if self.admission.waiting.is_none() {
            return;
        }
        // The party may have broken up while the library was reading packages.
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
            if matches!(m, ClientMessage::QueueJoin { .. })
                && let Some(q) = &mut self.queue
            {
                q.checking_fighters();
            }
            self.admission.pool = FighterPool::Checking;
            self.admission.refreshed = None;
            self.admission.waiting = Some(Box::new(m));
        }
    }

    pub(super) fn cancel_admission(&mut self) {
        // A retry can still hold the previous search's pins. Don't leave the button on Checking forever.
        if self.admission.waiting.is_some() || self.admission.waiting_ready {
            self.admission.clear();
        }
    }

    pub(super) fn refuse_fighters(&mut self, queue: bool) {
        let reply = if queue {
            ServerMessage::QueueState { on: false, why: Some(QueueWhy::Fighters), name: None }
        } else {
            ServerMessage::LobbyError { why: LobbyErrorWhy::Fighters, name: None }
        };
        self.message(reply, self.clock());
    }

    fn fighter_error(&mut self, queue: bool, why: String) {
        eprintln!("mvs: online: cannot verify enabled fighters: {why}");
        self.admission.sent = None;
        self.admission.pool = FighterPool::Invalid(why.clone());
        if queue {
            if let Some(q) = &mut self.queue {
                let mut out = Vec::new();
                q.admission_failed(KickNote::FighterFiles(why), &mut out);
                self.q_out(out);
            }
        } else {
            self.events.push(OnlineEvent::FighterFiles(why));
        }
    }

    fn admit(&mut self, mut m: ClientMessage, rows: Result<Vec<FighterRow>, String>) {
        let (target, queue) = match &mut m {
            ClientMessage::LobbyJoin { fighters, .. } | ClientMessage::LobbyEnter { fighters, .. } => (fighters, false),
            ClientMessage::QueueJoin { fighters, stages, stock, modes, character, skin, backup, .. } => {
                self.prepare_queue_mods(modes, character, skin, backup.as_deref(), stages, stock);
                (fighters, true)
            }
            _ => return,
        };
        match rows {
            Err(why) => self.fighter_error(queue, why),
            Ok(rows) => {
                if !rows.is_empty() {
                    eprintln!("mvs: online: {} custom fighters enabled", rows.len());
                }
                target.clone_from(&rows);
                if queue {
                    // Page links aren't used in matchmaking. Keep the bounded ticket small.
                    for row in target {
                        row.page.clear();
                    }
                }
                self.admission.pool = FighterPool::Ready(rows.clone());
                self.admission.sent = Some(rows);
                self.send_now(&m);
                if queue {
                    let now = self.clock();
                    if let Some(say) = self.queue.as_mut().and_then(|q| q.join_sent(now)) {
                        self.party_cmd(PartyCmd::Say(say));
                    }
                }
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
    fn a_cancelled_retry_allows_the_roster_to_refresh_again() {
        let (mut h, _) = super::super::tests::hub();
        h.admission.sent = Some(vec![row()]);
        h.admission.pool = FighterPool::Ready(vec![row()]);
        h.refresh_fighters(0.0);
        assert_eq!(h.view().fighter_pool, FighterPool::Ready(vec![row()]));
        h.admission.hold_for_test(ClientMessage::LobbyEnter { compat: "a".into(), fighters: Vec::new() });
        h.admission.pool = FighterPool::Checking;
        h.cancel_admission();
        h.refresh_fighters(1.0);
        assert_eq!(h.view().fighter_pool, FighterPool::Ready(Vec::new()));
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
                stages: Vec::new(),
                stock: [0; 4],
                modes: vec![QueueMode::OneVOne],
                character: row().id,
                skin: String::new(),
                backup: None,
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
            let error = if matches!(m, ClientMessage::QueueJoin { .. }) {
                let mut queue = crate::online::queue::QueueSession::new(vec![QueueMode::OneVOne], None, "c".into());
                queue.live = true;
                queue.searching = true;
                h.queue = Some(queue);
                let note = KickNote::FighterFiles("broken".into());
                OnlineEvent::PreMatch(mvs_ui::menu::online::PreMatchEvent::Kick(note))
            } else {
                OnlineEvent::FighterFiles("broken".into())
            };
            h.admit(m.clone(), Err("broken".into()));
            assert_eq!(sent().len(), before);
            let invalid = h.view();
            assert_eq!(invalid.fighter_pool, FighterPool::Invalid("broken".into()));
            assert!(invalid.events.contains(&error));
            assert!(!h.queue.as_ref().is_some_and(|q| q.searching));
            h.admit(m.clone(), Ok(vec![row()]));
            assert_eq!(h.view().fighter_pool, FighterPool::Ready(vec![row()]));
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
