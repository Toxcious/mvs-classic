//! Small, no_std wrappers around the checked scalar host calls.
#![allow(dead_code)]

macro_rules! imports {
    ($(fn $name:ident($($arg:ident: $ty:ty),*) $(-> $result:ty)?;)*) => {
        mod host {
            #[link(wasm_import_module = "mvs_v1")]
            unsafe extern "C" {
                $(pub fn $name($($arg:$ty),*) $(-> $result)?;)*
            }
        }
        $(
            #[inline(always)]
            pub fn $name($($arg:$ty),*) $(-> $result)? {
                // SAFETY: ABI 1 checks each scalar signature and bounds every argument.
                unsafe { host::$name($($arg),*) }
            }
        )*
    };
}

imports! {
    fn body(slot: i32, field: i32) -> f32;
    fn body_move(slot: i32, generation: i32, index: i32);
    fn clock(target: i32, stock: i32, rate: i32, ticks: i32);
    fn clock_info(field: i32) -> i32;
    fn history(age: i32, field: i32) -> f32;
    fn rewind(age: i32, flags: i32);
    fn portal(field: i32) -> f32;
    fn gate(generation: i32, op: i32, ax: f32, ay: f32, bx: f32, by: f32, radius: f32, ticks: i32, mask: i32);
    fn puppet(slot: i32, generation: i32, op: i32, x: f32, y: f32, ticks: i32, horizontal: f32, vertical: f32, buttons: i32);
    fn fighter(side:i32,field:i32)->f32;
    fn read_state(key:i32)->i32;
    fn has_perk(key:i32)->i32;
    fn impulse(x:f32,y:f32);
    fn armor(amount: f32, ticks: i32);
    fn axis(index: i32) -> f32;
    fn branch_move(index: i32);
    fn consume(index: i32);
    fn counter(index: i32);
    fn direct(slot: i32, generation: i32, op: i32, x: f32, y: f32, on: i32);
    fn direct_from(slot: i32, generation: i32, op: i32, x: f32, y: f32, on: i32, source: i32, source_generation: i32);
    fn direct_cast(slot: i32, generation: i32, op: i32, x: f32, y: f32, on: i32);
    fn mark(source: i32, slot: i32, field: i32) -> i32;
    fn set_mark(slot:i32, generation:i32, target:i32, stock:i32, key:i32, stacks:i32, ticks:i32, helper:i32, helper_generation:i32);
    fn event(field: i32) -> i32;
    fn helper(slot: i32, field: i32) -> i32;
    fn input(field: i32) -> i32;
    fn link(op: i32, reach: f32, x: f32, y: f32, ticks: i32);
    fn link_to(id: i32, stock: i32, op: i32, reach: f32, x: f32, y: f32, ticks: i32);
    fn move_frame() -> f32;
    fn pressed(button: i32) -> i32;
    fn read_i32(slot: i32) -> i32;
    fn reflect();
    fn set_damage(amount: f32);
    fn set_pierce(enabled: i32);
    fn donor(side: i32, slot: i32) -> i32;
    fn borrow_move(id: i32, stock: i32, slot: i32, fallback: i32);
    fn start_move(index: i32);
    fn timeline(index: i32);
    fn transform(index: i32, ticks: i32);
    fn write_i32(slot: i32, value: i32);
}

pub const fn key(name: &str) -> i32 {
    let bytes = name.as_bytes();
    let mut i = 0;
    let mut hash = 0x811c9dc5u32;
    while i < bytes.len() {
        hash = (hash ^ bytes[i] as u32).wrapping_mul(0x01000193);
        i += 1;
    }
    hash as i32
}
pub mod signal {
    pub const MOVE_START: i32 = 0;
    pub const MOVE_END: i32 = 1;
    pub const POINT: i32 = 2;
    pub const LAND: i32 = 3;
    pub const LEAVE: i32 = 4;
    pub const KO: i32 = 5;
    pub const TIMER: i32 = 6;
}
pub mod body_field {
    pub const GENERATION: i32 = 12;
    pub const TICKS: i32 = 13;
}
pub mod view {
    pub const X: i32 = 0;
    pub const Y: i32 = 1;
    pub const VX: i32 = 2;
    pub const VY: i32 = 3;
    pub const AIRBORNE: i32 = 4;
    pub const ACTIVE_MOVE: i32 = 5;
    pub const DAMAGE: i32 = 6;
    pub const STATE: i32 = 7;
    pub const FRAME: i32 = 8;
    pub const FACING: i32 = 9;
    pub const ID: i32 = 10;
    pub const STOCK: i32 = 11;
}
pub mod marks {
    pub const GENERATION: i32 = 0;
    pub const KEY: i32 = 1;
    pub const TARGET: i32 = 2;
    pub const STOCK: i32 = 3;
    pub const STACKS: i32 = 4;
    pub const TICKS: i32 = 5;
    pub const HELPER: i32 = 6;
    pub const HELPER_GENERATION: i32 = 7;
    pub const SOURCE_STOCK: i32 = 8;
}
pub mod button {
    pub const ATTACK: i32 = 0;
    pub const SPECIAL: i32 = 1;
    pub const JUMP: i32 = 2;
    pub const DODGE: i32 = 3;
    pub const ITEM: i32 = 4;
}

pub mod field {
    pub const AIRBORNE: i32 = 4;
    pub const ACTIVE_MOVE: i32 = 5;
    pub const FORM: i32 = 6;
    pub const SEED: i32 = 7;
    pub const LINK: i32 = 8;
    pub const AT_HAND: i32 = 9;
    pub const SECTION: i32 = 10;
    pub const CAST: i32 = 11;
}

// Keep the guest's binding order in the module. The loader compares it with
// fighter.toml before any code runs. Forms and helper types start at one.
#[macro_export]
macro_rules! names {
    ($($kind:ident [$($name:ident),* $(,)?])*) => {
        $(
            #[allow(dead_code, non_camel_case_types, non_upper_case_globals)]
            mod $kind {
                #[repr(i32)]
                enum Id { $($name,)* }
                $(pub const $name:i32=Id::$name as i32+$crate::names!(@offset $kind);)*
            }
        )*
        const NAMES:&str=concat!($(stringify!($kind),"=",$(stringify!($name),",",)*"\n",)*);
        #[used]
        #[unsafe(link_section = "mvs.names")]
        static BINDINGS:[u8;NAMES.len()]=*NAMES.as_bytes().first_chunk().unwrap();
    };
    (@offset helpers)=>{1};
    (@offset form_order)=>{1};
    (@offset $other:ident)=>{0};
}

/// Fields read by helper(slot, field).
pub mod helper_field {
    pub const GENERATION: i32 = 0;
    pub const TEMPLATE: i32 = 1;
    pub const AGE: i32 = 2;
    pub const X: i32 = 3;
    pub const Y: i32 = 4;
    pub const PHASE: i32 = 5;
    pub const RELEASE: i32 = 6;
    pub const NEW_OWNER: i32 = 7;
    pub const SEQUENCE: i32 = 8;
    pub const MOVE: i32 = 9;
    pub const CAST: i32 = 10;
}

pub mod helper_phase {
    pub const FREE: i32 = 0;
    pub const RESERVED: i32 = 1;
    pub const LIVE: i32 = 2;
}

pub mod helper_release {
    pub const NONE: i32 = 0;
    pub const DISMISSED: i32 = 1;
    pub const EXPIRED: i32 = 2;
    pub const REMOVED: i32 = 3;
    pub const TRANSFERRED: i32 = 4;
    pub const STOCK: i32 = 5;
    pub const SPAWN_FAILED: i32 = 6;
    pub const DISABLED: i32 = 7;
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

pub mod impact {
    pub const ATTACKER: i32 = 0;
    pub const VICTIM: i32 = 1;
    pub const CREATOR: i32 = 2;
    pub const KIND: i32 = 3;
    pub const MOVE: i32 = 4;
    pub const ROW: i32 = 5;
    pub const CAST: i32 = 6;
    pub const SEQUENCE: i32 = 7;
    pub const GENERATION: i32 = 8;
    pub const RESOLUTION: i32 = 9;
    pub const ATTACKER_STOCK: i32 = 10;
    pub const VICTIM_STOCK: i32 = 11;
}
