//! Solo Waves controls and the run result.

pub const HOME: &str = "Home";
pub const BACK: &str = "Back to Waves";
pub const RUN_OVER: &str = "Run over";
pub const CLEARED: &str = "Cleared!";
pub const TIME: &str = "Clear time";

pub fn ring_outs(count: u32) -> &'static str {
    if count == 1 { "Ring-out" } else { "Ring-outs" }
}

pub fn best(fighter: &str) -> String {
    format!("{fighter}'s best")
}
