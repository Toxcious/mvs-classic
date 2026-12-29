//! Optional room settings, including the fields a team or one player can change independently.
use serde::{Deserialize, Serialize};

const TEAMS: usize = 4;
const PLAYERS: usize = 8;
const BYTES: usize = 11;

/// The same table defines the global defaults and valid ranges, and how to store a local
/// choice. Zero bits in a field inherit. Other codes are one plus the value in menu steps.
/// A switch and its count share one control, so changing either pins the whole control.
macro_rules! physics {
    ($($name:ident : $ty:ident = $default:expr, $min:literal..=$max:literal, $step:literal, $bits:literal $(+ $pair:ident)?;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct Physics {
            $(pub $name: $ty,)*
            /// 0 is the usual time, 1 instant or off, higher values one plus seconds.
            pub respawn_delay: u8,
            pub respawn_protection: u8,
            pub random_fighter: bool,
            pub sudden_death: bool,
            pub blast_zone: u16,
            pub shrinking_arena: bool,
            pub random_gravity: bool,
            pub explosive_ringouts: bool,
            #[serde(skip_serializing_if = "Overrides::is_empty")]
            pub overrides: Overrides,
        }

        impl Default for Physics {
            fn default() -> Self {
                Self {
                    $($name: $default,)*
                    respawn_delay: 0,
                    respawn_protection: 0,
                    random_fighter: false,
                    sudden_death: false,
                    blast_zone: 100,
                    shrinking_arena: false,
                    random_gravity: false,
                    explosive_ringouts: false,
                    overrides: Overrides::default(),
                }
            }
        }

        impl Physics {
            pub fn valid(&self) -> bool {
                self.respawn_delay <= 6 && self.respawn_protection <= 6 && (25..=200).contains(&self.blast_zone)
                    $(&& ($min..=$max).contains(&u16::from(self.$name)))*
            }

            fn copy_fighters(&mut self, other: &Self) {
                $(self.$name = other.$name;)*
            }
        }

        const _: () = assert!(0 $(+ $bits)* <= BYTES * 8);

        impl Slot {
            fn apply(self, target: &mut Physics) -> bool {
                if self == Self::default() { return true; }
                let mut packed = self.bits();
                $(
                    let code = (packed & ((1 << $bits) - 1)) as u16;
                    packed >>= $bits;
                    if code != 0 {
                        let n = (code - 1) * $step;
                        if !($min..=$max).contains(&n) { return false; }
                        target.$name = unpack!($ty, n);
                    }
                )*
                packed == 0
            }

            fn edit(&mut self, base: &Physics, previous: &Physics, edited: &Physics) {
                let mut packed = self.bits();
                let mut at = 0;
                $(
                    if edited.$name != previous.$name $(|| edited.$pair != previous.$pair)? {
                        let inherit = edited.$name == base.$name $(&& edited.$pair == base.$pair)?;
                        let code = if inherit { 0 } else { 1 + u128::from(edited.$name) / $step };
                        packed = (packed & !(((1_u128 << $bits) - 1) << at)) | (code << at);
                    }
                    at += $bits;
                )*
                debug_assert!(at <= BYTES * 8);
                self.0.copy_from_slice(&packed.to_le_bytes()[..BYTES]);
            }
        }
    };
}

macro_rules! unpack {
    (bool, $n:ident) => {
        $n != 0
    };
    (u8, $n:ident) => {
        $n as u8
    };
    (u16, $n:ident) => {
        $n
    };
}

// In wire order. The air jump count of six leaves the fighter's own limit alone.
// Six air specials selects unlimited.
physics! {
    gravity: u16 = 100, 25..=200, 25, 4;
    size: u16 = 100, 50..=200, 25, 4;
    jump: u16 = 100, 50..=200, 25, 4;
    speed: u16 = 100, 50..=200, 25, 4;
    knockback: u16 = 100, 25..=300, 25, 4;
    damage: u16 = 100, 0..=300, 25, 4;
    projectile_speed: u16 = 100, 25..=300, 25, 4;
    starting_damage: u16 = 0, 0..=300, 25, 4;
    fast_fall: u16 = 100, 25..=200, 25, 4;
    attack_speed: u16 = 100, 25..=200, 25, 4;
    weight: u16 = 100, 25..=200, 25, 4;
    hitstun: u16 = 100, 25..=200, 25, 4;
    hitstop: u16 = 100, 25..=200, 25, 4;
    cooldown_speed: u16 = 100, 25..=200, 25, 4 + instant_cooldowns;
    instant_cooldowns: bool = false, 0..=1, 1, 2 + cooldown_speed;
    air_jumps: u8 = 6, 0..=6, 1, 3 + unlimited_jumps;
    unlimited_jumps: bool = false, 0..=1, 1, 2 + air_jumps;
    air_specials: u8 = 2, 0..=6, 1, 3;
    unlimited_dodges: bool = false, 0..=1, 1, 2;
    unlimited_ammo: bool = false, 0..=1, 1, 2;
    wall_fatigue: u8 = 0, 0..=2, 1, 2;
    attack_decay: u8 = 0, 0..=2, 1, 2;
    heal_on_ko: u8 = 0, 0..=50, 1, 6;
    regeneration: u8 = 0, 0..=2, 1, 2;
    grow_on_ko: bool = false, 0..=1, 1, 2;
    recharge_speed: u8 = 0, 0..=2, 1, 2;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
struct Slot([u8; BYTES]);

impl Slot {
    fn bits(self) -> u128 {
        let mut bytes = [0; 16];
        bytes[..BYTES].copy_from_slice(&self.0);
        u128::from_le_bytes(bytes)
    }
}

/// Keep the lobby's Copy option value compact even when every player has different settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Overrides([Slot; TEAMS + PLAYERS]);

impl Overrides {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl Serialize for Overrides {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().enumerate().filter(|(_, s)| **s != Slot::default()))
    }
}

impl<'de> Deserialize<'de> for Overrides {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Slots;
        impl<'de> serde::de::Visitor<'de> for Slots {
            type Value = Overrides;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("one entry per modified team or player")
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Overrides, A::Error> {
                let mut out = Overrides::default();
                while let Some((index, slot)) = seq.next_element::<(usize, Slot)>()? {
                    if index >= out.0.len()
                        || out.0[index] != Slot::default()
                        || slot == Slot::default()
                        || !slot.apply(&mut Physics::default())
                    {
                        return Err(serde::de::Error::custom("invalid physics override"));
                    }
                    out.0[index] = slot;
                }
                Ok(out)
            }
        }
        deserializer.deserialize_seq(Slots)
    }
}

impl Physics {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Match slots are zero based. An absent team or player (255) inherits.
    pub fn resolved(&self, team: u8, player: u8) -> Self {
        let mut out = *self;
        out.overrides = Overrides::default();
        if let Some(slot) = self.overrides.0[..TEAMS].get(usize::from(team)) {
            slot.apply(&mut out);
        }
        if let Some(slot) = self.overrides.0[TEAMS..].get(usize::from(player)) {
            slot.apply(&mut out);
        }
        out
    }

    /// The menu has Everyone (0), teams (1..=4) and players (5..=12). Only the player
    /// view needs a team number, the zero based team the selected player is on now.
    pub fn scoped(&self, scope: u8, team: u8) -> Self {
        match scope {
            1..=4 => self.resolved(scope - 1, 255),
            5..=12 => self.resolved(team, scope - 5),
            _ => *self,
        }
    }

    pub fn has_scope(&self, scope: u8) -> bool {
        if scope == 0 {
            self.reset_scope(0) != *self
        } else {
            self.overrides.0.get(usize::from(scope - 1)).is_some_and(|s| *s != Slot::default())
        }
    }

    /// Only changed fields become local. Editing a local choice back to its parent's
    /// value lets it follow that parent again.
    pub fn with_scope(&self, scope: u8, team: u8, edited: Self) -> Self {
        if scope == 0 {
            return Self { overrides: self.overrides, ..edited };
        }
        let mut out = *self;
        if let Some(slot) = out.overrides.0.get_mut(usize::from(scope - 1)) {
            let base = if scope > 4 { self.resolved(team, 255) } else { *self };
            if edited.valid() {
                slot.edit(&base, &self.scoped(scope, team), &edited);
            }
        }
        out
    }

    pub fn reset_scope(&self, scope: u8) -> Self {
        let mut out = *self;
        if scope == 0 {
            out.copy_fighters(&Self::default());
        } else if let Some(slot) = out.overrides.0.get_mut(usize::from(scope - 1)) {
            *slot = Slot::default();
        }
        out
    }

    pub fn reset_match(&self) -> Self {
        let mut out = Self { overrides: self.overrides, ..Default::default() };
        out.copy_fighters(self);
        out
    }

    pub fn swap_teams(&mut self) {
        self.overrides.0.swap(0, 1);
    }

    pub fn has_player_overrides(&self) -> bool {
        self.overrides.0[TEAMS..].iter().any(|slot| *slot != Slot::default())
    }

    pub fn reorder_players(&mut self, old_slots: [Option<usize>; PLAYERS]) {
        let old = self.overrides;
        for (slot, from) in self.overrides.0[TEAMS..].iter_mut().zip(old_slots) {
            *slot = from.and_then(|i| old.0[TEAMS..].get(i).copied()).unwrap_or_default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn team_and_player_inherit_individual_fields() {
        let p = Physics { gravity: 50, random_gravity: true, ..Default::default() };
        let p = p.with_scope(1, 255, Physics { jump: 125, ..p });
        let p = p.with_scope(5, 0, Physics { gravity: 100, ..p.scoped(5, 0) });
        let p = p.with_scope(1, 255, Physics { jump: 150, ..p.scoped(1, 255) });
        assert_eq!(p.resolved(0, 0).gravity, 100);
        assert_eq!(p.resolved(0, 0).jump, 150);
        assert_eq!(p.resolved(0, 1).gravity, 50);
        assert_eq!(p.resolved(1, 0).jump, 100);
        assert_eq!(p.reset_scope(5).resolved(0, 0).gravity, 50);
        assert_eq!(p.reset_scope(0).resolved(0, 1).jump, 150);
        assert!(p.reset_scope(0).random_gravity);
        assert!(!p.reset_match().random_gravity);
        assert!(!p.with_scope(5, 0, p.scoped(1, 255)).has_scope(5));
        assert!(p.valid());
    }

    #[test]
    fn every_slot_can_override_all_values_and_reset() {
        let mut p = Physics::default();
        for slot in 1..=12 {
            p = p.with_scope(
                slot,
                255,
                Physics {
                    gravity: 25,
                    size: 200,
                    jump: 50,
                    speed: 175,
                    knockback: 300,
                    damage: 0,
                    projectile_speed: 300,
                    starting_damage: 300,
                    air_jumps: 5,
                    air_specials: 6,
                    fast_fall: 25,
                    wall_fatigue: 2,
                    attack_speed: 200,
                    weight: 25,
                    hitstun: 50,
                    hitstop: 125,
                    attack_decay: 1,
                    cooldown_speed: 200,
                    unlimited_ammo: true,
                    unlimited_dodges: true,
                    heal_on_ko: 50,
                    regeneration: 2,
                    grow_on_ko: true,
                    recharge_speed: 2,
                    ..Default::default()
                },
            );
            assert!(p.has_scope(slot));
            assert_eq!(p.scoped(slot, 255).heal_on_ko, 50);
            assert_eq!(p.scoped(slot, 255).recharge_speed, 2);
            assert_eq!(p.scoped(slot, 255).damage, 0);
        }
        assert!(p.valid());
        for slot in 1..=12 {
            p = p.reset_scope(slot);
        }
        assert!(p.is_default());
    }
}
