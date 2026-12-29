//! Lobbies admit the whole roster, queues the shared fighters. Check again
//! at match start and pin only the selected visuals in memory for the match.
use super::{
    Plan,
    library::{TurnedOn, turned_on},
};
use mvs_protocol::fighters::{FighterRow, MAX_FIGHTERS};
use mvs_sim::MatchSetup;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub(super) fn hex(play: &[u8; 32]) -> String {
    play.iter().map(|b| format!("{b:02x}")).collect()
}

/// None only while a library read is in flight. Never advertise a partial
/// list as a smaller mod set (or an unmodded installation).
pub(crate) fn enabled(data: &Path) -> Option<Result<Vec<FighterRow>, String>> {
    Some(turned_on(data)?.and_then(|on| rows(&on)))
}

fn rows(on: &[TurnedOn]) -> Result<Vec<FighterRow>, String> {
    if on.len() > MAX_FIGHTERS {
        return Err(format!("Only {MAX_FIGHTERS} custom fighters can be enabled online."));
    }
    let mut rows = Vec::with_capacity(on.len());
    for f in on {
        let mut row = FighterRow {
            id: f.id.clone(),
            name: f.name.clone(),
            version: f.version,
            page: f.page.clone(),
            play: hex(&f.play),
        };
        // A creator's optional link is presentation only.
        if !row.valid() {
            row.page.clear();
            if !row.valid() {
                return Err(format!("{} cannot be advertised online.", row.id));
            }
        }
        rows.push(row);
    }
    rows.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    if rows.windows(2).any(|p| p[0].id == p[1].id) {
        return Err("Duplicate fighter in the online library.".to_owned());
    }
    Ok(rows)
}

type Loaded = Result<Plan, String>;

enum Load {
    Under(mvs_load::Ticket<Loaded>),
    Done(Loaded),
}

/// One pinned match. Only the chosen fighters and skins allocate presentation
/// resources. Keep their exact bytes across prepare, load and view binding.
#[derive(Clone)]
pub(crate) struct Held {
    load: Arc<Mutex<Option<Load>>>,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Held").field("ready", &self.ready()).finish_non_exhaustive()
    }
}

fn load(data: &Path, rows: &[FighterRow], setup: &MatchSetup, subset: bool) -> Loaded {
    let active = if subset {
        super::library::online_subset(data, rows.iter().map(|r| r.id.clone()).collect())?
    } else {
        super::library::online_catalog(data)?
    };
    let catalog = Plan(Arc::default(), active);
    let installed = &catalog.1.rows;
    if installed.len() != rows.len() || installed.iter().zip(rows).any(|(r, pin)| r.id != pin.id) {
        return Err("Enabled fighters changed since joining.".into());
    }
    // Same budgets and slot bindings as local play. Verify the gameplay of
    // selected fighters from the exact entry that will run. For everyone
    // else read only gameplay, never their models, audio or costume files.
    let plan = catalog.select(setup)?;
    for (row, pin) in installed.iter().zip(rows) {
        let play = match plan.0.iter().find(|e| e.id == row.id) {
            Some(entry) => entry.play,
            None => row.play()?,
        };
        if hex(&play) != pin.play {
            return Err(format!("{} changed since joining.", pin.name));
        }
    }
    Ok(plan)
}

impl Held {
    /// The replay resolver already loaded and verified the bytes for every pick.
    pub(super) fn loaded(plan: Plan) -> Self {
        Self { load: Arc::new(Mutex::new(Some(Load::Done(Ok(plan))))) }
    }

    /// At match.start, all picks are known. Check the roster in the background,
    /// including when everyone chose a built-in fighter in a modded session.
    pub(crate) fn begin(data: Option<PathBuf>, rows: &[FighterRow], setup: &MatchSetup) -> Option<Held> {
        Self::start(data, rows, setup, false)
    }

    /// A queue can pair players with different libraries. The picks must all
    /// be present in the intersection, still enabled, and match the pinned play.
    pub(crate) fn begin_subset(data: Option<PathBuf>, rows: &[FighterRow], setup: &MatchSetup) -> Option<Held> {
        Self::start(data, rows, setup, true)
    }

    fn start(data: Option<PathBuf>, rows: &[FighterRow], setup: &MatchSetup, subset: bool) -> Option<Held> {
        if rows.is_empty() {
            return None;
        }
        let mut pins = rows.to_vec();
        pins.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        let setup = setup.clone();
        let ticket = mvs_load::spawn(move || match data {
            Some(d) => load(&d, &pins, &setup, subset),
            None => Err("There is no data folder.".into()),
        });
        Some(Held { load: Arc::new(Mutex::new(Some(Load::Under(ticket)))) })
    }

    pub(crate) fn ready(&self) -> bool {
        match &mut *self.load.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
            Some(Load::Under(t)) => t.is_ready(),
            _ => true,
        }
    }

    pub(crate) fn select(&self, setup: &MatchSetup) -> Loaded {
        let mut slot = self.load.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let done = match slot.take() {
            Some(Load::Done(d)) => d,
            Some(Load::Under(t)) => t.wait().unwrap_or_else(|p| Err(p.to_string())),
            None => Err("The custom fighters did not load.".into()),
        };
        *slot = Some(Load::Done(done.clone()));
        let plan = done?;
        plan.validate(setup)?;
        Ok(plan)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn on(id: &str, page: &str) -> TurnedOn {
        TurnedOn { id: id.into(), name: "A".into(), version: 1, page: page.into(), play: [0xab; 32] }
    }

    #[test]
    fn a_page_the_lobby_refuses_is_told_as_none() {
        let long = format!("https://a.b/{}", "x".repeat(300));
        let told = rows(&[on("mod.x.two", "https://a.b/c"), on("mod.x.one", &long)]).unwrap();
        assert_eq!(
            told.iter().map(|r| (r.id.as_str(), r.page.as_str())).collect::<Vec<_>>(),
            [("mod.x.one", ""), ("mod.x.two", "https://a.b/c")]
        );
        assert!(told.iter().all(FighterRow::valid) && told[0].play == "ab".repeat(32));
    }

    #[test]
    fn exact_sets_never_drop_invalid_duplicate_or_excess_fighters() {
        assert!(rows(&[on("mod.x.one", ""), on("shaggy", "")]).is_err());
        assert!(rows(&[on("mod.x.one", ""), on("mod.x.one", "")]).is_err());
        let mut many: Vec<_> = (0..MAX_FIGHTERS).map(|i| on(&format!("mod.x.f{i}"), "")).collect();
        assert_eq!(rows(&many).unwrap().len(), MAX_FIGHTERS);
        many.push(on("mod.x.last", ""));
        assert!(rows(&many).is_err());
    }

    const ECLIPSE: &str = "mod.example.eclipse";
    const BROOK: &str = "mod.example.brook";

    /// A data folder with examples installed and turned on.
    pub struct Data(pub PathBuf);
    impl Data {
        pub fn new(name: &str, examples: &[&str]) -> Data {
            let d = Data(std::env::temp_dir().join(format!("mvs-held-{name}-{}", std::process::id())));
            let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters");
            for e in examples {
                copy(&from.join(e), &d.0.join(crate::launcher::folders::FIGHTERS).join(e));
            }
            let on: Vec<String> = examples.iter().map(|e| format!("mod.example.{e}")).collect();
            std::fs::write(d.0.join("fighters.json"), serde_json::json!({"on": true, "enabled": on}).to_string())
                .unwrap();
            d
        }
        fn pins(&self) -> Vec<FighterRow> {
            let plan = Plan::installed(&self.0, false).unwrap();
            let row = |r: &super::super::catalog::Header| FighterRow {
                id: r.id.clone(),
                name: r.name.clone(),
                version: r.version,
                page: String::new(),
                play: hex(&r.load(false).unwrap().play),
            };
            plan.1.rows.iter().map(row).collect()
        }
    }
    impl Drop for Data {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
            let to = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy(&e.path(), &to);
            } else {
                std::fs::copy(e.path(), to).unwrap();
            }
        }
    }
    pub fn setup(a: &str, b: &str) -> MatchSetup {
        super::super::tests::key(Plan::default(), a, b).setup
    }

    #[test]
    fn matchmaking_admits_only_shared_enabled_gameplay_and_lobbies_still_require_the_roster() {
        let data = Data::new("intersection", &["eclipse", "brook"]);
        let pins = data.pins();
        let mut shared = pins[..1].to_vec();
        assert_eq!(shared[0].id, BROOK);
        shared[0].name = "Another display name".into();
        shared[0].version += 1;
        let solo = setup(BROOK, "shaggy");
        let join = |rows: &[FighterRow], setup: &MatchSetup| {
            Held::begin_subset(Some(data.0.clone()), rows, setup).unwrap().select(setup)
        };
        assert!(Held::begin(Some(data.0.clone()), &shared, &solo).unwrap().select(&solo).is_err());
        assert!(join(&shared, &setup(BROOK, ECLIPSE)).is_err());
        assert!(join(&[shared[0].clone(), shared[0].clone()], &solo).is_err());
        std::fs::remove_dir_all(data.0.join("mods/eclipse")).unwrap();
        let plan = join(&shared, &solo).unwrap();
        assert_eq!(plan.1.rows.len(), 1);
        assert_eq!(plan.0[0].id, BROOK);
        shared[0].play = "00".repeat(32);
        assert!(join(&shared, &solo).is_err());
        std::fs::write(data.0.join("fighters.json"), r#"{"on":false,"enabled":["mod.example.brook"]}"#).unwrap();
        assert!(join(&pins[..1], &solo).is_err());
    }

    #[test]
    fn selected_entries_are_pinned_and_every_gameplay_digest_is_required() {
        let data = Data::new("pins", &["eclipse", "brook"]);
        let mut pins = data.pins();
        pins.reverse();
        assert_eq!(pins.len(), 2);
        let pair = setup(ECLIPSE, BROOK);
        let hold = |pins: &[FighterRow], setup: &MatchSetup| Held::begin(Some(data.0.clone()), pins, setup).unwrap();
        let held = hold(&pins, &pair);
        let plan = held.select(&pair).unwrap();
        let ids: Vec<&str> = plan.0.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, [BROOK, ECLIPSE], "one order on every PC");
        let solo = setup(BROOK, "shaggy");
        let base = setup("shaggy", "bugs");
        assert_eq!(hold(&pins, &solo).select(&solo).unwrap().0.len(), 1);
        assert!(hold(&pins, &base).select(&base).unwrap().0.is_empty());
        assert!(hold(&pins[..1], &pair).select(&pair).is_err());
        assert!(Held::begin(Some(data.0.clone()), &[], &pair).is_none());
        let file = data.0.join("mods/eclipse/fighter.toml");
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("jumps = 1\n{text}")).unwrap();
        // This match reuses the loaded bytes. New matches detect changed
        // enabled fighters even when no player chose them.
        let again = held.select(&pair).unwrap().select(&pair).unwrap();
        assert!(plan.0.iter().zip(again.0.iter()).all(|(a, b)| Arc::ptr_eq(a, b)));
        for setup in [&pair, &solo, &base] {
            assert!(hold(&pins, setup).select(setup).is_err());
        }
    }

    /// Two games over a lagging, losing link, each with the fighters it holds: every state hash is the same, and each
    /// shows a time stop's pulse at most once.
    #[test]
    fn two_games_with_custom_fighters_stay_in_sync() {
        use crate::packages::time::Pulses;
        use mvs_net::link::{MatchLink, SimNet, Way, Ways};
        use mvs_net::session::{Session, SessionConfig, SlotKind};
        use mvs_protocol::match_wire::TICK_MS;
        use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("note: no store; nothing checked");
            return;
        };
        const TICKS: u32 = 1800;
        let data = Data::new("sync", &["eclipse", "brook"]);
        let pins = data.pins();
        let sums = |s: &mut Session| {
            let got = Rc::new(RefCell::new(BTreeMap::new()));
            let g = Rc::clone(&got);
            s.on_checksum(Box::new(move |t, v, _| {
                g.borrow_mut().insert(t, v);
            }));
            got
        };
        let mut games: Vec<_> = (0..2)
            .map(|me| {
                let mut k = super::super::tests::key(Plan::default(), ECLIPSE, BROOK);
                let held = Held::begin(Some(data.0.clone()), &pins, &k.setup).unwrap();
                (k.packages, k.me, k.online) = (held.select(&k.setup).unwrap(), me, true);
                let w = k.bind(k.data(&store).unwrap(), &store).unwrap();
                let kinds = (0..2).map(|i| if i == me { SlotKind::Local } else { SlotKind::Remote }).collect();
                let mut s = Session::new(&w, SessionConfig::new(kinds), 0.0).unwrap();
                let got = sums(&mut s);
                (w, s, got, Pulses::new(Some(2)), 0u32)
            })
            .collect();
        let way = Way { latency: 4.0 * TICK_MS, jitter: 2.0 * TICK_MS, loss: 0.02, cut: false };
        let mut net = SimNet::new(2, &[0, 1], Ways { up: way, down: way }, 0.0, 5);
        for frame in 0..TICKS {
            let now = f64::from(frame) * TICK_MS;
            net.pump(now);
            for (slot, (w, s, _, pulses, heard)) in games.iter_mut().enumerate() {
                while let Some(b) = net.link(slot).recv(now) {
                    s.receive(&b, now);
                }
                let n = frame + 11 * u32::try_from(slot).unwrap();
                let input = mvs_sim::InputState {
                    x: mvs_sim::real(f64::from((n / 25) % 3) - 1.0),
                    special: n % 47 < 3,
                    attack: n % 31 < 2,
                    jump: n.is_multiple_of(60),
                    ..Default::default()
                };
                let _ = pulses.advance(s, w, &mut [None, None], input, now);
                *heard += u32::from(pulses.live(w));
                assert!(!pulses.live(w), "a second presentation of the same tick repeated a pulse");
                for b in s.packets() {
                    net.link(slot).send(b.as_slice(), now);
                }
            }
        }
        let (a, b) = (games[0].2.borrow(), games[1].2.borrow());
        let both: Vec<_> = a.iter().filter(|(t, _)| b.contains_key(*t)).collect();
        assert!(both.len() > 40 && both.iter().all(|(t, v)| b[*t] == **v), "{} hashes", both.len());
        for (_, s, _, _, heard) in &games {
            assert_eq!(s.desync(), None);
            eprintln!("{} rollbacks, {heard} pulses", s.stats().rollbacks);
            assert!(s.stats().rollbacks > 20);
        }
        assert!(
            games[0].4 >= 10 && games[1].4 >= 10 && games[0].4.abs_diff(games[1].4) <= 1,
            "{} and {} pulses",
            games[0].4,
            games[1].4
        );
    }
}
