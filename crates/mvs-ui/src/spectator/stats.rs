//! A spectator sees each scoreboard slot with its current fighter and running match totals.

use crate::bundle::Rgba;
use crate::results::PlayerStats;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WatchPlayer {
    /// Camera target in match order, independent of how teams are laid out on the scoreboard.
    pub slot: usize,
    pub team: u8,
    pub name: String,
    pub bot: bool,
    pub character: String,
    pub skin: String,
    /// The scoreboard's resolved portrait brush, team colour and last painted bounds in HUD pixels.
    pub portrait: Option<String>,
    pub color: Rgba,
    pub rect: Option<[f64; 4]>,
    pub ringouts: u32,
    pub damage: u32,
    pub dodges: u32,
    /// Additional results counters, available once the session has started tracking confirmed ticks.
    pub stats: Option<PlayerStats>,
}
