//! The net service's queue and party against the oracle's: its queue and party tests (their memory
//! halves) as the tape has them, every page event and backend call equal (common/tape.rs).

use crate::tape;
use mvs_net::{
    backend::{
        BackendKind,
        memory::{MemoryNet, MemoryNetOptions},
    },
    service::{
        NetService, ServiceOptions,
        api::{NetEvent, NetRequest, SessionTarget},
    },
};
use mvs_protocol::{
    agreement::MAX_STAGES, fighters::FighterRow, messages::ClientMessage, online::QueueMode, queue_rules::QueueStage,
    version::PROTOCOL,
};
use serde_json::{Value, json};

/// Run the Epic fallback's two real queue cores over the memory backend.
/// One peer has to discover the other's lobby and replay its complete join.
#[test]
fn peer_discovery_ignores_mods_and_replays_both_catalogs() {
    let net = MemoryNet::new(MemoryNetOptions { list_delay_ms: 100., ..Default::default() }, 0.);
    let mut peers = [true, false].map(|first| {
        let mut service = NetService::new(ServiceOptions::default(), 0.);
        service.start_backend(BackendKind::Epic, Box::new(net.player(None, BackendKind::Epic)), 0.);
        let page = service.open_page(1.);
        service.take(page, NetRequest::Open(SessionTarget::Queue), 1.);
        let name = if first { "First" } else { "Second" };
        let hello = json!({"t":"hello", "proto":PROTOCOL, "app":"test", "name":name});
        service.take(page, NetRequest::Msg(hello.to_string()), 1.);
        let fighter = |id: &str, digest: &str| FighterRow {
            id: id.into(),
            name: name.into(),
            play: digest.repeat(64),
            version: 1,
            page: String::new(),
        };
        let join = ClientMessage::QueueJoin {
            modes: vec![QueueMode::OneVOne],
            character: if first { "mod.test.changed" } else { "shaggy" }.into(),
            skin: String::new(),
            compat: "ctest.1".into(),
            fighters: vec![fighter("mod.test.shared", "a"), fighter("mod.test.changed", if first { "b" } else { "c" })],
            stages: (0..MAX_STAGES)
                .map(|i| QueueStage {
                    map: format!("map_stage_shared{i:02}"),
                    revision: "d".repeat(64),
                    modes: vec![QueueMode::OneVOne],
                })
                .collect(),
            stock: [1; 4],
            backup: None,
            party: None,
            draw: None,
            rtt: None,
            loadout: None,
        }
        .text();
        assert!(join.len() > 4096);
        assert!(!join.contains("\"backup\""));
        service.take(page, NetRequest::Msg(join), 1.);
        (service, page, Vec::<Value>::new())
    });
    for step in 1..=1500 {
        let now = f64::from(step * 10);
        net.pump(now);
        for (service, page, messages) in &mut peers {
            service.pump(now);
            for event in service.events(*page) {
                if let NetEvent::Msg(text) = event {
                    messages.push(serde_json::from_str(&text).expect("a host message"));
                }
            }
        }
        if peers.iter().all(|(_, _, ms)| ms.iter().any(|m| m["t"] == "pm.begin")) {
            break;
        }
    }
    let mut matches = Vec::new();
    for (_, _, messages) in peers {
        let found = messages
            .iter()
            .find(|m| m["t"] == "queue.found")
            .unwrap_or_else(|| panic!("no match: {messages:?}, lobbies: {:?}", net.lobbies()));
        assert_eq!(found["repick"], true);
        assert_eq!(found["fighters"].as_array().unwrap().len(), 1);
        assert_eq!(found["fighters"][0]["id"], "mod.test.shared");
        assert_eq!(found["stages"].as_array().unwrap().len(), MAX_STAGES);
        assert_eq!(found["stages"][0]["map"], "map_stage_shared00");
        assert_eq!(found["stages"][0]["revision"], "d".repeat(64));
        let begin = messages.iter().find(|m| m["t"] == "pm.begin").expect("pick again");
        assert_eq!(begin["fighters"], found["fighters"]);
        assert!(begin["rematch"].is_null());
        matches.push(found["match"].clone());
    }
    assert_eq!(matches[0], matches[1]);
}

#[test]
fn queue_tape() {
    let Some(t) = tape::load("app/tests/queue.ts") else { return };
    // Deviation: the services whose lobby the oracle's queue fills with bots after the wait (worlds 0 and 1: a lone 1v1
    // queuer; world 4: three 2v2 queuers in one lobby) are not compared: a queue never fills with bots, so the port's
    // lobby keeps waiting for the humans. relay_queue.rs checks that.
    let mut r = tape::replay(&t);
    r.retain(|s| !(s.service == 0 && matches!(s.world, 0 | 1 | 4)));
    tape::check("queue", &r, &[]);
}

#[test]
fn party_tape() {
    let Some(t) = tape::load("app/tests/party.ts") else { return };
    // Deviation: the tape's worlds 3 to 9 queue a party on a relay by lobby search (the leader's lobby, the member's
    // follow), which a relay no longer does: its one queue core holds every queuer (relay_host.rs). They are not
    // compared; relay_queue.rs's party tests check that queue (a party filled with bots, with a solo queuer, the party
    // ending while it queues, a member who never joins). Worlds 0 to 2 (presence, the party itself) are.
    let mut r = tape::replay(&t);
    r.retain(|s| !(3..=9).contains(&s.world));
    tape::check("party", &r, &[]);
}
