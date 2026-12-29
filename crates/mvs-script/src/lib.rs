//! Calls stage changes in caller-owned storage. No VM state belongs to a match snapshot.
use std::fmt::Debug;

#[derive(Clone, Copy, Debug)]
pub enum Phase {
    Actor {
        kind: i32,
        role: i32,
        slot: i32,
        generation: i32,
    },
    Signal {
        kind: i32,
        id: i32,
    },
    BeforeControl {
        pressed: u32,
        held: u32,
        axes: [f32; 2],
        air: bool,
        active: i32,
        form: i32,
        seed: i32,
        link: i32,
        touching: bool,
        frame: f32,
        section: i32,
        cast: i32,
    },
    Contact {
        defending: bool,
        projectile: bool,
        damage: f32,
    },
    HitTaken {
        damage: f32,
    },
    TeamOutcome {
        defending: bool,
        result: i32,
        tick: u32,
    },
    Outcome {
        defending: bool,
        result: i32,
    },
    HitGiven {
        damage: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Link {
    Drop,
    Reel { speed: f32, delta: [f32; 2], ticks: u16 },
    Pull { reach: f32, speed: f32, ticks: u16 },
    Grab { reach: f32, offset: [f32; 2], ticks: u16 },
    Throw { velocity: [f32; 2] },
    Swap { reach: f32 },
    Ride { reach: f32, offset: [f32; 2], ticks: u16 },
    Shift { offset: [f32; 2] },
}

/// One command per owner-local body slot, staged for the next controller pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyOrder {
    pub start: Option<u32>,
    pub generation: i32,
    pub op: i32,
    pub offset: [f32; 2],
    pub ticks: u16,
    pub axes: [f32; 2],
    pub buttons: i32,
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct PortalOrder {
    pub generation: i32,
    pub op: i32,
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub radius: f32,
    pub ticks: u16,
    pub mask: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BorrowOrder {
    pub id: i32,
    pub stock: i32,
    pub slot: i32,
    pub fallback: u32,
}

pub const HISTORY_LIMIT: usize = 180;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockOrder {
    pub target: i32,
    pub stock: i32,
    pub rate: u32,
    pub ticks: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RewindOrder {
    pub age: u16,
    pub flags: i32,
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Commands {
    /// One local choice returned by on_actor. Zero is a choice, too.
    pub act: Option<u32>,
    pub borrow: Option<BorrowOrder>,
    pub clock: Option<ClockOrder>,
    pub rewind: Option<RewindOrder>,
    pub portal: Option<PortalOrder>,
    pub bodies: [Option<BodyOrder>; 2],
    pub mark: Option<MarkOrder>,
    pub timeline: Option<u32>,
    pub start: Option<u32>,
    pub consume: u32,
    pub branch: bool,
    pub link: Option<Link>,
    pub link_target: Option<[i32; 2]>,
    pub transform: Option<(u32, u16)>,
    pub impulse: Option<[f32; 2]>,
    pub armor: Option<(f32, u16)>,
    pub damage: Option<f32>,
    pub pierce: Option<bool>,
    pub reflect: bool,
    pub counter: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Overrun,
    Trap,
    /// A local failure, including native stack exhaustion. A peer may have completed the call.
    Unavailable,
    Invalid(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub fuel: u32,
    pub queries: u32,
    pub commands: u32,
}
impl Default for Budget {
    fn default() -> Self {
        Self { fuel: 32768, queries: 256, commands: 256 }
    }
}

/// One owner-local slot as seen at control entry. Orders are staged until
/// the entire callback, including any ordinary fighter commands, succeeds.
#[derive(Clone, Copy, Default, Debug)]
pub struct Helper {
    pub phase: i32,
    pub release: i32,
    pub new_owner: i32,
    pub sequence: i32,
    pub action: i32,
    pub cast: i32,
    pub generation: i32,
    pub template: i32,
    pub age: i32,
    pub x: i32,
    pub y: i32,
    pub origin: Option<(i32, i32)>,
    /// Live source slot and generation for a remote reservation.
    pub proxy: Option<(i32, i32)>,
    pub order: Option<Order>,
}

#[derive(Clone, Copy, Debug)]
pub struct Order {
    pub generation: i32,
    pub op: i32,
    pub velocity: [f32; 2],
    pub active: bool,
}

/// Contact identity is frozen before either side can change it. Resolution facts follow the hit.
#[derive(Clone, Copy, Default, Debug)]
pub struct Event {
    pub owner: i32,
    pub victim: i32,
    pub owner_stock: i32,
    pub victim_stock: i32,
    pub creator: i32,
    pub kind: i32,
    pub action: i32,
    pub index: i32,
    pub cast: i32,
    pub projectile: i32,
    pub generation: i32,
    pub resolution: i32,
}

/// Bits returned by event(9). Multiple facts can hold on the same contact.
pub mod resolution {
    pub const RESOLVED: i32 = 1;
    pub const BLOCKED: i32 = 2;
    pub const ARMOR_APPLIED: i32 = 4;
    pub const ARMOR_BROKE: i32 = 8;
    pub const TEMP_ABSORBED: i32 = 16;
    pub const LAUNCH: i32 = 32;
}

/// Only the issuing fighter can edit its eight public effect slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarkOrder {
    pub slot: i32,
    pub generation: i32,
    pub target_id: i32,
    pub target_stock: i32,
    pub key: i32,
    pub stacks: i32,
    pub ticks: i32,
    pub helper_slot: i32,
    pub helper_generation: i32,
}

/// Frozen reads from the match. The second fighter is the other party
/// during contact, otherwise the nearest living opponent.
#[derive(Clone, Default, Debug)]
pub struct View {
    /// Read-only scalar fields supplied for this actor event.
    pub actor: Option<[i32; 32]>,
    pub donors: [[i32; 4]; 4],
    pub fighters: [[f32; 12]; 4],
    pub clock: [i32; 4],
    pub history: Vec<[f32; 5]>,
    pub portal: [f32; 8],
    pub bodies: [[f32; 14]; 2],
    pub owner_id: i32,
    pub marks: Vec<(i32, [[i32; 9]; 8])>,
    pub state: [(i32, i32); 16],
    pub perks: [i32; 4],
}

pub trait Program: Send + Sync + Debug {
    fn reads_borrow(&self) -> bool {
        false
    }
    fn needs_history(&self) -> bool {
        false
    }
    fn reads_history(&self) -> bool {
        false
    }
    fn reads_bodies(&self) -> bool {
        false
    }
    fn reads_marks(&self) -> bool {
        false
    }

    fn with_view(
        &self,
        owner: u32,
        phase: Phase,
        words: &mut [i32],
        budget: &mut Budget,
        slots: &mut [Helper],
        context: (Option<Event>, View),
    ) -> Result<Commands, Fault> {
        self.with_context(owner, phase, words, budget, slots, context.0)
    }
    fn with_context(
        &self,
        owner: u32,
        phase: Phase,
        words: &mut [i32],
        budget: &mut Budget,
        slots: &mut [Helper],
        _event: Option<Event>,
    ) -> Result<Commands, Fault> {
        self.with_helpers(owner, phase, words, budget, slots)
    }
    fn with_helpers(
        &self,
        owner: u32,
        phase: Phase,
        words: &mut [i32],
        budget: &mut Budget,
        _slots: &mut [Helper],
    ) -> Result<Commands, Fault> {
        self.call(owner, phase, words, budget)
    }
    fn listens(&self, phase: Phase) -> bool {
        !matches!(phase, Phase::TeamOutcome { .. } | Phase::Actor { .. })
    }
    fn call(&self, owner: u32, phase: Phase, words: &mut [i32], budget: &mut Budget) -> Result<Commands, Fault>;
}

mod host;
mod profile;
mod runtime;
mod world;
pub use runtime::{compile, compile_world};
pub use world::{Interface, WorldCommand, WorldProgram, WorldView};

#[cfg(test)]
mod tests;
