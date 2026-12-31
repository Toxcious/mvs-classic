//! Leaderboard reads. No search ticket, party or match setup contains ratings.
use serde::{Deserialize, Serialize};
pub const PAGE: usize = 8;
pub const PLACEMENTS: u32 = 5;
pub const WIN_RATE_GAMES: u32 = 10;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    /// HistoryMode. Zero is solo, one is teams.
    pub mode: u8,
    /// Empty for the overall board.
    pub fighter: String,
    pub metric: Metric,
    pub period: Period,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Metric {
    #[default]
    Elo,
    Wins,
    WinRate,
    BestStreak,
    Ringouts,
    Peak,
    Doubles,
}
impl Metric {
    pub const ALL: [Self; 7] =
        [Self::Elo, Self::Wins, Self::WinRate, Self::BestStreak, Self::Ringouts, Self::Peak, Self::Doubles];
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Period {
    #[default]
    Lifetime,
    Month,
    Week,
}
impl Period {
    pub const ALL: [Self; 3] = [Self::Lifetime, Self::Month, Self::Week];
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Query {
    /// No page number jumps to the caller.
    Page { filter: Filter, page: Option<u32> },
    /// Empty ids asks for the caller alone.
    Cards { ids: Vec<String>, fighter: String },
    /// Only the caller's own deltas are returned.
    Result { game: String },
}
impl Query {
    pub fn valid(&self) -> bool {
        let valid = |f: &str| f.is_empty() || crate::roster::CHARACTERS.contains(&f);
        match self {
            Self::Page { filter, .. } => filter.mode < 2 && valid(&filter.fighter),
            Self::Cards { ids, fighter } => {
                ids.len() <= 4 && ids.iter().all(|i| !i.is_empty() && i.len() <= 64) && valid(fighter)
            }
            Self::Result { game } => !game.is_empty() && game.len() <= 64,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub games: u32,
    pub wins: u32,
    pub kos: u32,
    pub doubles: u32,
    pub streak: u32,
    pub best: u32,
    pub elo: i32,
    pub peak: i32,
    pub gain: i32,
    /// Oldest first, at most ten.
    pub recent: Vec<bool>,
}
impl Stats {
    pub fn score(&self, f: &Filter) -> i64 {
        match f.metric {
            Metric::Elo if f.period != Period::Lifetime => i64::from(self.gain),
            Metric::Elo => i64::from(self.elo),
            Metric::Wins => i64::from(self.wins),
            Metric::WinRate => i64::from(self.wins) * 100000 / i64::from(self.games.max(1)),
            Metric::BestStreak => i64::from(self.best),
            Metric::Peak => i64::from(self.peak),
            Metric::Ringouts => i64::from(self.kos),
            Metric::Doubles => i64::from(self.doubles),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub rank: u32,
    pub change: Option<i32>,
    pub name: String,
    pub icon: String,
    pub fighter: String,
    pub stats: Stats,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub mine_index: Option<u32>,
    pub page: u32,
    pub total: u32,
    pub rows: Vec<Row>,
    pub mine: Option<Row>,
    pub progress: u32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rank {
    pub rank: u32,
    pub games: u32,
    pub elo: i32,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub modes: [Rank; 2],
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delta {
    pub elo: i32,
    pub change: i32,
    pub rank: u32,
    pub moved: Option<i32>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    Page(Box<Page>),
    Cards(Vec<Card>),
    Result(Option<[Delta; 2]>),
}
