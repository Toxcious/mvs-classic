//! The launcher's Online page: the match servers with their pings, Epic, LAN and its port and the direct links over
//! online.json's, saved into the player's settings.
//!
//! While the page is open each match server, those turned off too, is probed every PING_EVERY on a thread of its own
//! (mvs_net probe_relay): how long its hello took, and whether it takes this game version's matches. No key is kept
//! for one: the main server names the key a match server must prove when it sends a match there. At least one way to
//! play a match (a server or Epic) stays on.
//! While the game the launcher started runs, the sign-in lines of Epic and LAN are its net service's (mvs_net
//! NetState, read from the data folder's NET_STATE_FILE).
//! Deviation: the net service is the game's. Without a running game only a connection test can report an Epic
//! sign-in failure.
//! At the top (the port's own) the menus' one line of online play, from the game's net state while it runs, else from
//! the last Test connection (net_test.rs, a child process), whose lines it lists.
//! A change the player makes reaches a running game through the settings file (glue.rs follow_settings): at once in
//! the menus, else once its lobby or queue closes (NetState::held, "Applies when you leave the lobby").

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use mvs_net::backend::BackendKind;
use mvs_net::link::relay::{ClientOptions, RelayProbe, probe_relay};
use mvs_net::service::api::{BackendOff, NET_STATE_FILE, NetState, OffWhy, StatusWhy};
use mvs_ui::menu::online::{OfflineWhy, OnlineLine};
use mvs_ui::menu::online_line::{self, LineTone};
use mvs_ui::menu::online_text::{host_start_why_text, off_why_text};

use mvs_protocol::match_server::SERVERS_MAX;
use mvs_protocol::relay_wire::{RELAY_PORT, parse_address};
use mvs_protocol::version::MATCH_FORMAT;
use mvs_settings::online::{
    LAN_DISCOVERY_PORT, MatchServer, OnlineConfig, OnlineSetting, effective_online, match_server_list,
    read_online_config, same_address,
};
use mvs_ui::launcher::{Note, OnlineSettingsView, Ping, ServerRow, Tone, words as w};

use super::game::GameArgs;
use super::net_test::{self, LanPort, TestResult, TestUses};
use crate::online::hub::{LineLatch, line_of};
use crate::online::port::NetStatus;

/// A match server is probed again this often while the page is open.
const PING_EVERY: Duration = Duration::from_secs(30);
/// The game's net state is read again this often while it runs.
const STATE_EVERY: Duration = Duration::from_millis(500);
/// The test child is stopped when it runs longer (its own waits end in about 8 s).
const TEST_LIMIT: Duration = Duration::from_secs(15);
/// The test child is looked at this often while it runs.
const TEST_POLL: Duration = Duration::from_millis(50);

/// The Test connections this launcher started: the next one's number in its result file's name (test_file).
static TESTS: AtomicU32 = AtomicU32::new(0);

/// A Test connection under way: its child (killed past TEST_LIMIT, or when the launcher quits), its answer, and
/// whether it tested the relay alone (a game ran) with what started it (a full test again if the game quit).
#[derive(Debug)]
struct Testing {
    obsolete: bool,
    child: Arc<Mutex<Child>>,
    answer: Receiver<Result<TestResult, String>>,
    relay_only: bool,
    game: GameArgs,
    /// The child's `--out` file (removed once read, or when the launcher quits).
    out: PathBuf,
}

/// A match server's ping: the last one shown, the probe under way and when it began.
#[derive(Debug)]
struct Pinged {
    address: String,
    ping: Ping,
    asked: Instant,
    pending: Option<Receiver<RelayProbe>>,
}

#[derive(Debug)]
pub struct OnlineTab {
    /// online.json's values.
    file: OnlineConfig,
    pings: Vec<Pinged>,
    /// Why the address typed was not added; how many were.
    add_note: Note,
    added: u32,
    port_bad: bool,
    lan_line: Note,
    /// The characters typed since the last frame (the boxes').
    pub typed: Vec<char>,
    /// The running game's net state (None: no game, or none written since it started).
    net: Option<NetState>,
    state_read: Option<Instant>,
    /// The Test connection under way.
    test: Option<Testing>,
    /// The last test's result, or why it could not run.
    tested: Option<Result<TestResult, String>>,
    /// The line from the game's net state (read_state), kept at not reached through the relay's retries.
    game_line: Option<OnlineLine>,
    latch: LineLatch,
}

impl Drop for OnlineTab {
    /// A test child under way ends with the launcher, and its result file with it.
    fn drop(&mut self) {
        if let Some(t) = &self.test {
            let _ = lock(&t.child).kill();
            let _ = std::fs::remove_file(&t.out);
        }
    }
}

fn lock(c: &Arc<Mutex<Child>>) -> std::sync::MutexGuard<'_, Child> {
    c.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A port a LAN game may listen on: 1 to 65535 but the discovery port.
fn port_of(text: &str) -> Option<u16> {
    let t = text.trim();
    if t.is_empty() || t.len() > 5 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u32 = t.parse().ok()?;
    u16::try_from(n).ok().filter(|p| *p != 0 && *p != LAN_DISCOVERY_PORT)
}

impl OnlineTab {
    pub fn new(file: &Path) -> OnlineTab {
        OnlineTab {
            file: read_online_config(file, &mut |_| {}),
            pings: Vec::new(),
            add_note: Note::default(),
            added: 0,
            port_bad: false,
            lan_line: Note::default(),
            typed: Vec::new(),
            net: None,
            state_read: None,
            test: None,
            tested: None,
            game_line: None,
            latch: LineLatch::default(),
        }
    }

    /// The game's net state from `data`, at most every STATE_EVERY; `since` the game's start (None: no game runs).
    /// A file older than the game is a run before's (one that did not end cleanly) and is not read.
    pub fn read_state(&mut self, data: &Path, since: Option<SystemTime>) {
        let Some(since) = since else {
            self.net = None;
            self.state_read = None;
            self.game_line = None;
            return;
        };
        if self.state_read.is_some_and(|t| t.elapsed() < STATE_EVERY) {
            return;
        }
        self.state_read = Some(Instant::now());
        let file = data.join(NET_STATE_FILE);
        let fresh = std::fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|m| m >= since);
        self.net = fresh
            .then(|| std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<NetState>(&b).ok()))
            .flatten();
        // (the update and self checks are the game's own and not in its net state: no gate)
        self.game_line = self.net.as_ref().map(|n| {
            let status = status_of(n);
            self.latch.follow(line_of(&status, None, n.udp == Some(false)), &status)
        });
    }

    /// Keep Epic's technical error in the test details and the copied report.
    fn epic_line(&self) -> Option<Note> {
        let why = if let Some(net) = &self.net {
            let b = net.backends.iter().find(|b| b.kind == BackendKind::Epic && b.on)?;
            if b.online {
                return Some(Note::new(w::EPIC_SIGNED_IN, Tone::Ok));
            }
            b.why.as_ref().unwrap_or(&OffWhy::SigningIn)
        } else {
            let test = self.tested.as_ref()?.as_ref().ok()?;
            let Err(why @ OffWhy::Backend { .. }) = &test.epic else { return None };
            why
        };
        Some(match why {
            OffWhy::Backend { .. } => Note::new(w::EPIC_SIGN_IN_FAILED, Tone::Bad),
            OffWhy::SigningIn | OffWhy::Connecting { .. } | OffWhy::SettingsChanged | OffWhy::SignInChanged => {
                Note::new(w::sign_in_pending(&off_why_text(BackendKind::Epic, why)), Tone::Plain)
            }
            _ => Note::new(w::not_signed_in(&off_why_text(BackendKind::Epic, why)), Tone::Warn),
        })
    }

    /// LAN's line: what a custom game this PC hosts listens on, or why it does not.
    fn lan_line_now(&self) -> Option<Note> {
        let net = self.net.as_ref()?;
        let b = net.backends.iter().find(|b| b.kind == BackendKind::Lan)?;
        if !b.on {
            return None;
        }
        if !b.online {
            let why = off_why_text(BackendKind::Lan, b.why.as_ref().unwrap_or(&OffWhy::Off));
            return Some(Note::new(w::lan_not_on(&why), Tone::Bad));
        }
        let Some(d) = &net.direct else { return Some(Note::new(w::LAN_ON, Tone::Ok)) };
        Some(if !d.listening.is_empty() {
            let moved = d.listening.iter().any(|l| !l.ends_with(&format!(":{}", d.port)));
            Note::new(w::lan_listening(&d.listening, d.port, moved), Tone::Ok)
        } else if let Some(why) = &d.why {
            Note::new(w::lan_not_listening(&host_start_why_text(why)), Tone::Bad)
        } else if let Some(a) = d.addresses.first() {
            Note::new(w::lan_ready(a, d.port), Tone::Ok)
        } else {
            Note::new(w::LAN_NO_NETWORK, Tone::Bad)
        })
    }

    pub fn effective(&self, s: &OnlineSetting) -> OnlineConfig {
        effective_online(&self.file, s)
    }

    // A check already running must still reap its child, but describes the old settings.
    pub(super) fn settings_changed(&mut self) {
        self.tested = None;
        if let Some(t) = &mut self.test {
            t.obsolete = true;
        }
    }

    /// What the tab draws from the player's setting.
    pub fn view(&self, s: &OnlineSetting) -> OnlineSettingsView {
        let c = self.effective(s);
        let lan_now = if c.lan.is_none() {
            Note::default()
        } else if self.lan_line.text.is_empty() {
            self.lan_line_now().unwrap_or_default()
        } else {
            self.lan_line.clone()
        };
        let epic_now = self.epic_line().unwrap_or_default();
        let (line, line_detail) = self.line(&c);
        let listed = match_server_list(&self.file, s);
        OnlineSettingsView {
            line,
            line_detail,
            held: self.net.as_ref().is_some_and(|n| n.held),
            servers_full: listed.len() >= SERVERS_MAX,
            servers: listed
                .into_iter()
                .map(|l| ServerRow {
                    ping: self.ping_of(&l.server.address),
                    address: l.server.address,
                    name: l.server.name,
                    on: l.on,
                    added: l.added,
                })
                .collect(),
            add_note: self.add_note.clone(),
            added: self.added,
            eos: c.eos,
            epic_now,
            lan_now,
            lan: c.lan,
            lan_port: c.lan.or(self.file.lan).unwrap_or(RELAY_PORT).to_string(),
            port_bad: self.port_bad,
            direct: c.direct,
            test: match &self.tested {
                Some(Ok(r)) => net_test::notes(r),
                Some(Err(why)) => vec![Note::new(w::test_failed(why), Tone::Bad)],
                None => Vec::new(),
            },
            testing: self.test.is_some(),
        }
    }

    fn ping_of(&self, address: &str) -> Ping {
        self.pings.iter().find(|p| same_address(&p.address, address)).map_or(Ping::Checking, |p| p.ping)
    }

    /// The one line of online play: the game's while it runs (its net state; the update and self checks are the
    /// game's own and not in it), else the last test's, else "turned off" when every switch is off (None shown
    /// before a test).
    fn line(&self, c: &OnlineConfig) -> (Note, String) {
        let text = |head: &str, detail: &str, tone| (Note::new(head, tone), detail.to_owned());
        // (reached, and not usable: said unless Epic takes its place)
        let version = || text(w::VERSION_TITLE, w::VERSION_HELP, Tone::Warn);
        let lan_only = || text(w::LAN_ONLY, w::LAN_ONLY_HELP, Tone::Plain);
        let line = if let Some(n) = &self.net {
            let up = |k: BackendKind| n.backends.iter().any(|b| b.kind == k && b.on && b.online);
            if up(BackendKind::Relay) && n.relay_proto.is_some() && !up(BackendKind::Epic) {
                return version();
            }
            if up(BackendKind::Lan) && !up(BackendKind::Relay) && !up(BackendKind::Epic) && !signing_in(n) {
                return lan_only();
            }
            self.game_line.clone()
        } else {
            match &self.tested {
                Some(Err(why)) => return text(w::TEST_ERROR, &w::test_failed(why), Tone::Warn),
                Some(Ok(r)) if r.relay_other_version().is_some() && r.uses != TestUses::Epic => return version(),
                Some(Ok(r)) if r.uses == TestUses::Lan => return lan_only(),
                Some(Ok(r)) => Some(line_of_test(r)),
                None if c.relay.is_none() && !c.eos && c.lan.is_none() => {
                    Some(OnlineLine::Offline(OfflineWhy::TurnedOff))
                }
                None => None,
            }
        };
        line.map(|l| line_note(&l)).unwrap_or_default()
    }

    /// Test connection: a child `mvs.exe --net-test` on the game's data and online defaults (net_test) that writes its
    /// result to a file of this test's own in the data folder (`--out`, test_file) as well as to stdout, its result
    /// taken by `poll_test` (run_child). While the game runs the child tests the relay alone and Epic and LAN are the
    /// game's.
    pub fn start_test(&mut self, game: &GameArgs) {
        if self.test.is_some() {
            return;
        }
        // (the game's instance mutex: a game just started, or one this launcher did not start, counts)
        let data = mvs_settings::data_dir(game.data.as_deref());
        let relay_only = crate::online::link::running_game(&data).is_some();
        let mut cmd = std::process::Command::new(&game.exe);
        cmd.arg("--net-test").arg("--online-defaults").arg(&game.online_defaults);
        if let Some(d) = &game.data {
            cmd.arg("--data").arg(d);
        }
        if relay_only {
            cmd.arg("--relay-only");
        }
        let out = test_file(&data);
        let _ = std::fs::remove_file(&out);
        cmd.arg("--out").arg(&out);
        if let Some(d) = game.exe.parent() {
            cmd.current_dir(d);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: no console flashes up for the child
            cmd.creation_flags(0x0800_0000);
        }
        cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        self.tested = None;
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = std::fs::remove_file(&out);
                self.tested = Some(Err(e.to_string()));
                return;
            }
        };
        let stdout = child.stdout.take();
        let child = Arc::new(Mutex::new(child));
        let (tx, rx) = mpsc::channel();
        let waited = child.clone();
        let read = out.clone();
        std::thread::spawn(move || {
            let _ = tx.send(run_child(&waited, stdout, &read));
        });
        self.test = Some(Testing { obsolete: false, child, answer: rx, relay_only, game: game.clone(), out });
    }

    /// A Test connection runs (PLAY waits for it: its Epic sign-in would take the game's place).
    pub fn testing(&self) -> bool {
        self.test.is_some()
    }

    /// The test's result once the child gave it: true when the view changed. A relay-only test takes Epic's and
    /// LAN's lines from the game's net state.
    /// A relay-only test whose game quit before the answer runs again in full (the game's state is gone, and Epic and
    /// LAN are free to test).
    pub fn poll_test(&mut self) -> bool {
        let Some(t) = &self.test else { return false };
        let got = match t.answer.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Err(w::TEST_STOPPED.to_owned()),
        };
        let Some(t) = self.test.take() else { return false };
        if t.obsolete {
            return true;
        }
        if t.relay_only && got.is_ok() {
            if let Some(n) = &self.net {
                self.tested = Some(got.map(|mut r| {
                    game_lines(&mut r, n);
                    r
                }));
                return true;
            }
            let data = mvs_settings::data_dir(t.game.data.as_deref());
            if crate::online::link::running_game(&data).is_none() {
                self.start_test(&t.game);
                return true;
            }
        }
        self.tested = Some(got);
        true
    }

    /// The last test's result as text for the clipboard (None: no test run yet).
    pub fn copy_test(&self) -> Option<String> {
        match self.tested.as_ref()? {
            Ok(r) => Some(net_test::as_text(r)),
            Err(why) => Some(w::test_failed(why)),
        }
    }

    /// Probes each match server whose last probe began PING_EVERY ago, or that has none (the page's while it is open).
    pub fn check_servers(&mut self, s: &OnlineSetting) {
        let listed = match_server_list(&self.file, s);
        self.pings.retain(|p| listed.iter().any(|l| same_address(&l.server.address, &p.address)));
        for l in listed {
            let had = self.pings.iter().position(|p| same_address(&p.address, &l.server.address));
            if had.is_some_and(|i| self.pings[i].pending.is_some() || self.pings[i].asked.elapsed() < PING_EVERY) {
                continue;
            }
            let (tx, rx) = mpsc::channel();
            let address = l.server.address.clone();
            std::thread::spawn(move || {
                let app = format!("{} {}", crate::online::glue::PRODUCT, mvs_version::VERSION);
                let _ = tx.send(probe_relay(&address, &ClientOptions::new(&app, Instant::now())));
            });
            // (the ping before stays shown while it is measured again)
            let ping = had.map_or(Ping::Checking, |i| self.pings[i].ping);
            let p = Pinged { address: l.server.address, ping, asked: Instant::now(), pending: Some(rx) };
            match had {
                Some(i) => self.pings[i] = p,
                None => self.pings.push(p),
            }
        }
    }

    /// The probes' answers that came.
    pub fn poll_servers(&mut self) {
        for p in &mut self.pings {
            let Some(rx) = &p.pending else { continue };
            p.ping = match rx.try_recv() {
                Ok(r) => ping_of_probe(&r),
                Err(mpsc::TryRecvError::Empty) => continue,
                Err(mpsc::TryRecvError::Disconnected) => Ping::NoAnswer,
            };
            p.pending = None;
        }
    }

    pub fn restore(&mut self, s: &mut OnlineSetting) {
        // (the main server's kept key goes too: a config that names none takes the one it proves next)
        let mut known_relays = std::mem::take(&mut s.known_relays);
        known_relays.retain(|k| !self.file.relay.as_ref().is_some_and(|r| same_address(&k.address, r)));
        *s = OnlineSetting { known_relays, ..OnlineSetting::default() };
        self.add_note = Note::default();
        self.port_bad = false;
        self.lan_line = Note::default();
    }

    /// The box's address as a match server of the player's own, turned on; the log line, or None with why it was not
    /// taken in `add_note`.
    pub fn add_server(&mut self, s: &mut OnlineSetting, text: &str) -> Option<String> {
        let address = text.trim();
        let listed = match_server_list(&self.file, s);
        let why = if parse_address(address).is_none() {
            w::NOT_AN_ADDRESS
        } else if listed.iter().any(|l| same_address(&l.server.address, address)) {
            w::SERVER_LISTED
        } else if listed.len() >= SERVERS_MAX {
            w::SERVERS_FULL
        } else {
            self.add_note = Note::default();
            self.added += 1;
            s.match_servers.push(MatchServer { address: address.to_owned(), on: true });
            return Some(w::server_added(address));
        };
        self.add_note = Note::new(why, Tone::Bad);
        None
    }

    /// The player's own server at `address` taken off the list; the log line when it changed.
    pub fn remove_server(&mut self, s: &mut OnlineSetting, address: &str) -> Option<String> {
        let l = match_server_list(&self.file, s).into_iter().find(|l| same_address(&l.server.address, address))?;
        if !l.added || l.on && self.ways_on(s) == 1 {
            return None;
        }
        s.match_servers.retain(|m| !same_address(&m.address, address));
        Some(w::server_removed(address))
    }

    /// A match server's switch; the log line when it changed (the last way to play a match stays on).
    pub fn toggle_server(&mut self, s: &mut OnlineSetting, address: &str) -> Option<String> {
        let l = match_server_list(&self.file, s).into_iter().find(|l| same_address(&l.server.address, address))?;
        if l.on && self.ways_on(s) == 1 {
            return None;
        }
        let on = !l.on;
        s.match_servers.retain(|m| l.added || !same_address(&m.address, address));
        // (one of online.json's follows the file while it is on)
        match s.match_servers.iter_mut().find(|m| same_address(&m.address, address)) {
            Some(m) => m.on = on,
            None if on => {}
            None => s.match_servers.push(MatchServer { address: l.server.address.clone(), on }),
        }
        let name = if l.server.name.is_empty() { &l.server.address } else { &l.server.name };
        Some(w::server_switched(name, on))
    }

    /// How many ways to play a match are on: the match servers and Epic.
    fn ways_on(&self, s: &OnlineSetting) -> usize {
        match_server_list(&self.file, s).iter().filter(|l| l.on).count() + usize::from(self.effective(s).eos)
    }

    /// Epic's switch; the log line when it changed (the last way to play a match stays on).
    pub fn toggle_eos(&self, s: &mut OnlineSetting) -> Option<String> {
        let on = !self.effective(s).eos;
        if !on && self.ways_on(s) == 1 {
            return None;
        }
        s.eos = (self.file.eos != on).then_some(on);
        Some(if on { w::EPIC_ON_SAVED } else { w::EPIC_OFF_SAVED }.to_string())
    }

    pub fn toggle_direct(&self, s: &mut OnlineSetting) -> String {
        let on = !self.effective(s).direct;
        s.direct = (self.file.direct != on).then_some(on);
        if on { w::DIRECT_ON_SAVED } else { w::DIRECT_OFF_SAVED }.to_string()
    }

    /// The LAN switch: off when on; on with the port box's port (else online.json's, else the relay's).
    pub fn toggle_lan(&mut self, s: &mut OnlineSetting, port_text: &str) -> String {
        if self.effective(s).lan.is_some() {
            s.lan = self.file.lan.is_some().then_some(None);
            return w::LAN_OFF_SAVED.to_string();
        }
        let port = port_of(port_text).or(self.file.lan).unwrap_or(RELAY_PORT);
        s.lan = (self.file.lan != Some(port)).then_some(Some(port));
        self.port_bad = false;
        self.lan_line = Note::default();
        w::lan_on_saved(port)
    }

    /// The port box's text, saved when it is a port.
    pub fn set_port(&mut self, s: &mut OnlineSetting, text: &str) -> Option<String> {
        let Some(port) = port_of(text) else {
            self.port_bad = true;
            self.lan_line = Note::new(w::bad_port(LAN_DISCOVERY_PORT), Tone::Bad);
            return None;
        };
        self.port_bad = false;
        self.lan_line = Note::default();
        let next = (self.file.lan != Some(port)).then_some(Some(port));
        (s.lan != next).then(|| s.lan = next).map(|()| w::lan_saved(port))
    }
}

/// What a match server's probe says of it: it must take this game version's matches (one of before the match servers
/// names no format).
fn ping_of_probe(r: &RelayProbe) -> Ping {
    match r {
        RelayProbe::Found { ms, matches: Some(MATCH_FORMAT), .. } => Ping::Ms(*ms),
        RelayProbe::Found { .. } => Ping::OtherVersion,
        RelayProbe::Failed(_) => Ping::NoAnswer,
    }
}

/// The main server or Epic is on its way in.
fn signing_in(n: &NetState) -> bool {
    n.backends.iter().any(|b| {
        b.kind != BackendKind::Lan
            && b.on
            && !b.online
            && matches!(b.why, None | Some(OffWhy::SigningIn | OffWhy::Connecting { .. }))
    })
}

/// The game's sign-in as its net state has it (the menus' NetStatus): online while any backend is, else each one
/// off with its reason (none yet: signing in).
fn status_of(n: &NetState) -> NetStatus {
    if n.backends.iter().any(|b| b.online) {
        return NetStatus { online: true, me: String::new(), why: StatusWhy::Online };
    }
    let backends: Vec<BackendOff> =
        n.backends.iter().filter_map(|b| b.why.clone().map(|why| BackendOff { kind: b.kind, why })).collect();
    let why = if backends.is_empty() { StatusWhy::SigningIn } else { StatusWhy::Off { backends } };
    NetStatus { online: false, me: String::new(), why }
}

/// The line a test's result gives: what online uses, else why not.
fn line_of_test(r: &TestResult) -> OnlineLine {
    match r.uses {
        TestUses::Relay | TestUses::Epic | TestUses::Lan => OnlineLine::Online,
        TestUses::RelaySlower => OnlineLine::Slower,
        TestUses::Nothing => {
            let off = |e: &Result<(), OffWhy>| matches!(e, Err(OffWhy::NotOn | OffWhy::TurnedOff | OffWhy::Off));
            OnlineLine::Offline(match &r.relay {
                Err(why) if why.is_empty() && off(&r.epic) => OfflineWhy::TurnedOff,
                Err(why) if !why.is_empty() => OfflineWhy::NotReached,
                _ => OfflineWhy::Other,
            })
        }
    }
}

/// The line as the launcher's card: the headline as a note, and under it what it means or what to do (on the Online
/// tab itself, "turned off" says no more).
fn line_note(l: &OnlineLine) -> (Note, String) {
    let detail = match l {
        OnlineLine::Offline(OfflineWhy::TurnedOff) => String::new(),
        _ => online_line::advice(l).unwrap_or_default(),
    };
    let head = online_line::headline(l);
    let tone = match online_line::tone(l) {
        LineTone::Good => Tone::Ok,
        LineTone::Plain => Tone::Plain,
        LineTone::Bad => Tone::Bad,
    };
    (Note::new(head, tone), detail)
}

/// A relay-only test's Epic and LAN from the running game's net state: Epic signed in or its reason; LAN's port free
/// while the game's LAN host listens on it (its own games take it), in use when it could not; what online uses again.
fn game_lines(r: &mut TestResult, n: &NetState) {
    let of = |k: BackendKind| n.backends.iter().find(|b| b.kind == k);
    r.epic = match of(BackendKind::Epic) {
        Some(b) if b.online => Ok(()),
        Some(b) if b.on => Err(b.why.clone().unwrap_or(OffWhy::SigningIn)),
        _ => Err(OffWhy::NotOn),
    };
    r.lan = match (of(BackendKind::Lan), &n.direct) {
        (Some(b), Some(d)) if b.on => match d.listening.iter().find_map(|a| port_of_address(a)) {
            Some(p) => LanPort::Game(p),
            // (the game's host does not listen: whether another program holds the port)
            None => net_test::lan_test(Some(d.port), false),
        },
        _ => LanPort::Off,
    };
    r.uses = net_test::uses_of(r);
}

/// The port of a listening address ("192.168.1.20:7777").
fn port_of_address(a: &str) -> Option<u16> {
    a.rsplit_once(':')?.1.parse().ok()
}

/// A Test connection's result file in the player's data folder, this launcher's own: its process id and the test's
/// number. Not the temp folder, which every user of a Linux machine shares: another user could plant the file or a
/// link under the name first.
fn test_file(data: &Path) -> PathBuf {
    let n = TESTS.fetch_add(1, Ordering::Relaxed);
    data.join(format!("net-test-{}-{n}.json", std::process::id()))
}

/// The child's run: waited for up to TEST_LIMIT (then killed), its result the `--out` file's `out` or its stdout's
/// (result_of). The file is removed whatever the end.
fn run_child(
    child: &Arc<Mutex<Child>>,
    stdout: Option<std::process::ChildStdout>,
    out: &Path,
) -> Result<TestResult, String> {
    let r = wait_child(child, stdout).and_then(|text| result_of(std::fs::read_to_string(out).ok().as_deref(), &text));
    let _ = std::fs::remove_file(out);
    r
}

/// The test's result from the child's `--out` file's text (`file`; None: none read) and its stdout: the file's when
/// it parses, else the last line of stdout that parses (on Linux the EOS SDK prints lines of its own around the
/// JSON), else the last non-empty line's error (no line: TEST_STOPPED).
fn result_of(file: Option<&str>, stdout: &str) -> Result<TestResult, String> {
    if let Some(r) = file.and_then(|f| serde_json::from_str(f).ok()) {
        return Ok(r);
    }
    if let Some(r) = stdout.lines().rev().find_map(|l| serde_json::from_str(l).ok()) {
        return Ok(r);
    }
    let line = stdout.lines().rev().find(|l| !l.trim().is_empty()).ok_or_else(|| w::TEST_STOPPED.to_owned())?;
    serde_json::from_str(line).map_err(|e| e.to_string())
}

/// The child waited for up to TEST_LIMIT (then killed: TEST_TOO_LONG), its stdout once it ended.
fn wait_child(child: &Arc<Mutex<Child>>, stdout: Option<std::process::ChildStdout>) -> Result<String, String> {
    // (read on a thread of its own: a full pipe would hold the child)
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut o) = stdout {
            let _ = o.read_to_string(&mut text);
        }
        text
    });
    let end = Instant::now() + TEST_LIMIT;
    loop {
        if lock(child).try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        if Instant::now() >= end {
            let _ = lock(child).kill();
            let _ = lock(child).wait();
            return Err(w::TEST_TOO_LONG.to_owned());
        }
        std::thread::sleep(TEST_POLL);
    }
    Ok(reader.join().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use mvs_net::service::api::{BackendState, DirectStatus};
    use mvs_protocol::relay_wire::KnownRelay;
    use mvs_protocol::version::PROTOCOL;
    use mvs_settings::online::ServerEntry;

    use super::*;

    #[test]
    fn the_games_net_state_gives_the_sign_in_lines() {
        let mut tab = OnlineTab::new(Path::new("no such online.json"));
        let s = OnlineSetting { eos: Some(true), lan: Some(Some(7777)), ..OnlineSetting::default() };
        // no game: the switches' lines alone
        let v = tab.view(&s);
        assert!(v.epic_now.text.is_empty() && v.lan_now.text.is_empty());
        let state = |kind, online, why| BackendState { kind, on: true, online, why };
        tab.net = Some(NetState {
            backends: vec![
                state(BackendKind::Relay, true, None),
                state(BackendKind::Epic, false, Some(OffWhy::SigningIn)),
                state(BackendKind::Lan, true, None),
            ],
            direct: Some(DirectStatus {
                addresses: vec!["192.168.1.5".into()],
                port: 7777,
                listening: vec!["192.168.1.5:7778".into()],
                why: None,
            }),
            relay: Some("relay.example.org".into()),
            udp: Some(true),
            held: false,
            relay_proto: None,
        });
        let v = tab.view(&s);
        assert_eq!(v.epic_now.tone, Tone::Plain);
        assert!(v.epic_now.text.ends_with('.') && v.epic_now.text.starts_with(|c: char| c.is_uppercase()));
        assert_eq!(v.lan_now, Note::new(w::lan_listening(&["192.168.1.5:7778".into()], 7777, true), Tone::Ok));
        tab.net.as_mut().expect("set").backends[1] =
            state(BackendKind::Epic, false, Some(OffWhy::Backend { text: "EOS_InvalidAuth".into() }));
        let failure = Note::new(w::EPIC_SIGN_IN_FAILED, Tone::Bad);
        assert_eq!(tab.view(&s).epic_now, failure);
        // a relay-only test beside the game: Epic's reason and LAN's port as the game holds them (it moved to 7778)
        let mut r = TestResult { relay: Ok((42, 1)), udp: Some(true), ..TestResult::default() };
        game_lines(&mut r, tab.net.as_ref().expect("set"));
        assert_eq!(r.epic, Err(OffWhy::Backend { text: "EOS_InvalidAuth".into() }));
        assert_eq!(r.lan, LanPort::Game(7778));
        assert_eq!(r.uses, TestUses::Relay);
        tab.net = None;
        tab.tested = Some(Ok(r));
        let v = tab.view(&s);
        assert_eq!(v.epic_now, failure);
        assert!(v.test.iter().any(|line| line.text.contains("EOS_InvalidAuth")));
        assert!(tab.copy_test().is_some_and(|report| report.contains("EOS_InvalidAuth")));
        tab.settings_changed();
        assert!(tab.view(&s).epic_now.text.is_empty());
    }

    /// The line from the game's state stays at not reached through the relay's next try.
    #[test]
    fn the_games_line_does_not_flip_at_each_retry() {
        let dir = std::env::temp_dir().join(format!("mvs-online-tab-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("made");
        let mut tab = OnlineTab::new(Path::new("no such online.json"));
        let relay = |why| BackendState { kind: BackendKind::Relay, on: true, online: false, why: Some(why) };
        let since = SystemTime::now() - Duration::from_secs(60);
        let read = |tab: &mut OnlineTab, why: OffWhy| {
            let st = NetState { backends: vec![relay(why)], ..NetState::default() };
            std::fs::write(dir.join(NET_STATE_FILE), serde_json::to_vec(&st).expect("json")).expect("written");
            tab.state_read = None;
            tab.read_state(&dir, Some(since));
            tab.game_line.clone()
        };
        let not_reached = Some(OnlineLine::Offline(OfflineWhy::NotReached));
        assert_eq!(read(&mut tab, OffWhy::Retrying { text: "refused".into(), in_ms: 2000 }), not_reached);
        assert_eq!(read(&mut tab, OffWhy::Connecting { address: "relay.example.org".into() }), not_reached);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A tab over an online.json with the main server and one other.
    fn tab() -> OnlineTab {
        let mut tab = OnlineTab::new(Path::new("no such online.json"));
        let at = |address: &str, name: &str| ServerEntry { address: address.into(), name: name.into() };
        tab.file = OnlineConfig {
            relay: Some("eu.example".into()),
            match_servers: vec![at("eu.example", "Europe"), at("na.example", "North America")],
            eos: true,
            lan: None,
            ..tab.file.clone()
        };
        tab
    }

    fn rows(tab: &OnlineTab, s: &OnlineSetting) -> Vec<(String, bool, bool)> {
        tab.view(s).servers.into_iter().map(|r| (r.address, r.on, r.added)).collect()
    }

    #[test]
    fn a_server_is_added_switched_and_removed() {
        let mut tab = tab();
        let mut s = OnlineSetting::default();
        for (bad, why) in [("not an address", w::NOT_AN_ADDRESS), ("EU.example:7777", w::SERVER_LISTED)] {
            assert_eq!(tab.add_server(&mut s, bad), None);
            assert_eq!(tab.view(&s).add_note.text, why);
        }
        assert_eq!(s, OnlineSetting::default());
        assert_eq!(tab.add_server(&mut s, " mine.example:9000 "), Some(w::server_added("mine.example:9000")));
        assert!(tab.view(&s).add_note.text.is_empty() && tab.view(&s).added == 1);
        let row = |a: &str, on, added| (a.to_owned(), on, added);
        let first = [row("eu.example", true, false), row("na.example", true, false)];
        assert_eq!(rows(&tab, &s), [&first[..], &[row("mine.example:9000", true, true)]].concat());
        // the player's own keeps its place while it is off
        assert!(tab.toggle_server(&mut s, "mine.example:9000").is_some());
        assert_eq!(rows(&tab, &s)[2], row("mine.example:9000", false, true));
        // one of the file's leaves no entry once it is on again, and cannot be removed
        assert_eq!(tab.toggle_server(&mut s, "na.example"), Some(w::server_switched("North America", false)));
        assert_eq!(rows(&tab, &s)[1], row("na.example", false, false));
        assert_eq!(tab.remove_server(&mut s, "na.example"), None);
        assert_eq!(tab.toggle_server(&mut s, "na.example"), Some(w::server_switched("North America", true)));
        assert_eq!(tab.remove_server(&mut s, "mine.example:9000"), Some(w::server_removed("mine.example:9000")));
        assert_eq!(s, OnlineSetting::default());
    }

    #[test]
    fn no_more_servers_than_a_match_can_name() {
        let mut tab = tab();
        let mut s = OnlineSetting::default();
        for i in 2..SERVERS_MAX {
            assert!(!tab.view(&s).servers_full);
            assert!(tab.add_server(&mut s, &format!("s{i}.example")).is_some());
        }
        assert!(tab.view(&s).servers_full);
        assert_eq!(tab.add_server(&mut s, "more.example"), None);
        assert_eq!(tab.view(&s).add_note.text, w::SERVERS_FULL);
    }

    #[test]
    fn the_last_way_to_play_a_match_stays_on() {
        let mut tab = tab();
        let mut s = OnlineSetting::default();
        tab.add_server(&mut s, "mine.example");
        for a in ["eu.example", "na.example"] {
            assert!(tab.toggle_server(&mut s, a).is_some());
        }
        assert!(tab.toggle_eos(&mut s).is_some());
        assert_eq!(tab.toggle_server(&mut s, "mine.example"), None);
        assert_eq!(tab.remove_server(&mut s, "mine.example"), None);
        // Epic alone
        assert_eq!(tab.toggle_eos(&mut s), Some(w::EPIC_ON_SAVED.to_string()));
        assert!(tab.remove_server(&mut s, "mine.example").is_some());
        assert_eq!(tab.toggle_eos(&mut s), None);
        assert_eq!(s.eos, None);
    }

    #[test]
    fn a_ping_is_shown_until_the_next_one_and_a_gone_servers_is_forgotten() {
        let mut tab = tab();
        let s = OnlineSetting::default();
        let found =
            |ms, matches| RelayProbe::Found { version: 7, relay: "r".into(), ms, udp: true, proto: None, matches };
        let put = |tab: &mut OnlineTab, address: &str, r: RelayProbe| {
            let (tx, rx) = mpsc::channel();
            tx.send(r).expect("sent");
            tab.pings.retain(|p| p.address != address);
            tab.pings.push(Pinged {
                address: address.into(),
                ping: Ping::Checking,
                asked: Instant::now(),
                pending: Some(rx),
            });
        };
        put(&mut tab, "eu.example", found(24, Some(MATCH_FORMAT)));
        put(&mut tab, "na.example", found(108, None));
        put(&mut tab, "gone.example", RelayProbe::Failed("refused".into()));
        let pings = |tab: &OnlineTab| tab.view(&s).servers.iter().map(|r| r.ping).collect::<Vec<_>>();
        assert_eq!(pings(&tab), [Ping::Checking, Ping::Checking]);
        tab.poll_servers();
        assert_eq!(pings(&tab), [Ping::Ms(24), Ping::OtherVersion]);
        assert_eq!(tab.ping_of("gone.example"), Ping::NoAnswer);
        // (asked just now: none is probed again)
        tab.check_servers(&s);
        assert!(tab.pings.len() == 2 && tab.pings.iter().all(|p| p.pending.is_none()));
        assert_eq!(pings(&tab), [Ping::Ms(24), Ping::OtherVersion]);
    }

    /// The line at the top names a main server of another version unless Epic takes its place, and LAN alone as such.
    #[test]
    fn the_line_says_what_can_be_played() {
        let mut tab = tab();
        let s = OnlineSetting::default();
        let b = |kind, online, why| BackendState { kind, on: true, online, why };
        let (relay, epic) = (b(BackendKind::Relay, true, None), b(BackendKind::Epic, true, None));
        let (lan, signing) = (b(BackendKind::Lan, true, None), b(BackendKind::Epic, false, Some(OffWhy::SigningIn)));
        let head = |tab: &mut OnlineTab, backends: Vec<BackendState>, relay_proto| {
            tab.net = Some(NetState { backends, relay_proto, ..NetState::default() });
            tab.view(&s).line.text
        };
        let other = Some(PROTOCOL - 1);
        assert_eq!(head(&mut tab, vec![relay.clone()], other), w::VERSION_TITLE);
        assert_ne!(head(&mut tab, vec![relay.clone(), epic], other), w::VERSION_TITLE);
        assert_eq!(head(&mut tab, vec![lan.clone()], None), w::LAN_ONLY);
        assert_ne!(head(&mut tab, vec![lan, signing], None), w::LAN_ONLY);
        tab.net = None;
        assert!(tab.view(&s).line.text.is_empty(), "nothing is known before a test");
        tab.tested = Some(Ok(TestResult { uses: TestUses::Lan, ..TestResult::default() }));
        assert_eq!(tab.view(&s).line.text, w::LAN_ONLY);
        tab.tested = Some(Err("no program".into()));
        assert_eq!(tab.view(&s).line.text, w::TEST_ERROR);
        tab.settings_changed();
        assert!(tab.view(&s).line.text.is_empty() && tab.view(&s).test.is_empty());
    }

    #[test]
    fn the_lan_switch_and_a_held_change() {
        let mut tab = tab();
        let mut s = OnlineSetting::default();
        assert_eq!(tab.toggle_lan(&mut s, "9000"), w::lan_on_saved(9000));
        assert_eq!(s.lan, Some(Some(9000)));
        assert_eq!(tab.toggle_lan(&mut s, "9000"), w::LAN_OFF_SAVED);
        assert_eq!(s.lan, None);
        assert!(!tab.view(&s).held);
        tab.net = Some(NetState { held: true, ..NetState::default() });
        assert!(tab.view(&s).held);
    }

    /// A child's result and its JSON line.
    fn test_json(ms: u64) -> (TestResult, String) {
        let r = TestResult { relay: Ok((ms, 7)), udp: Some(true), uses: TestUses::Relay, ..TestResult::default() };
        let j = serde_json::to_string(&r).expect("its JSON");
        (r, j)
    }

    #[test]
    fn the_result_file_wins_over_stdout() {
        let (file, file_json) = test_json(16);
        let (_, other) = test_json(99);
        let stdout = format!("{other}\nShutdown handler: cleanup.\n");
        assert_eq!(result_of(Some(&file_json), &stdout), Ok(file));
    }

    #[test]
    fn with_no_good_file_the_stdout_line_that_parses_is_the_result() {
        // (the child's stdout on Linux with EOS: the SDK's own lines before and after the JSON)
        let (r, j) = test_json(16);
        let stdout = format!("Shutdown handler: initialize.\n{j}\nShutdown handler: cleanup.\n");
        // no file, or one not read (None), or garbage in it
        assert_eq!(result_of(None, &stdout), Ok(r.clone()));
        assert_eq!(result_of(Some("{\"relay\":"), &stdout), Ok(r.clone()));
        assert_eq!(result_of(Some(""), &stdout), Ok(r));
    }

    #[test]
    fn with_nothing_that_parses_the_last_lines_error_is_said() {
        let last = "Shutdown handler: cleanup.";
        let today = serde_json::from_str::<TestResult>(last).expect_err("not JSON").to_string();
        let got = result_of(Some("garbage"), &format!("Shutdown handler: initialize.\n{last}\n\n"));
        assert_eq!(got, Err(today));
        assert_eq!(got, Err("expected value at line 1 column 1".to_owned()));
    }

    #[test]
    fn with_no_stdout_and_no_file_the_test_stopped() {
        assert_eq!(result_of(None, ""), Err(w::TEST_STOPPED.to_owned()));
        assert_eq!(result_of(None, "\n  \n"), Err(w::TEST_STOPPED.to_owned()));
    }

    #[test]
    fn restoring_keeps_known_servers_and_discards_drafts() {
        let mut tab = tab();
        let known = KnownRelay { address: "example.org".into(), id: None };
        let mut s = OnlineSetting {
            known_relays: vec![known.clone()],
            match_servers: vec![MatchServer { address: "mine.example".into(), on: true }],
            lan: Some(Some(7500)),
            eos: Some(false),
            direct: Some(true),
        };
        tab.set_port(&mut s, "abc");
        tab.add_server(&mut s, "bad address");
        tab.restore(&mut s);
        assert_eq!(s, OnlineSetting { known_relays: vec![known], ..Default::default() });
        assert!(!tab.port_bad && tab.add_note.text.is_empty());
        // the main server's kept key goes
        let main = tab.file.relay.clone().unwrap();
        s.known_relays.push(KnownRelay { address: main, id: Some("r1".into()) });
        tab.restore(&mut s);
        assert_eq!(s.known_relays.len(), 1);
    }
}
