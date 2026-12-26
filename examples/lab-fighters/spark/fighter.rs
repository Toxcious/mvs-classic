#![no_std]

use core::panic::PanicInfo;

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}

#[path = "../api.rs"]
mod api;
use api::*;

names! {
    words [gain0, gain1, gain2, gain3, gain4, gain5, gain6, gain7, gain8, gain9, gain10, gain11, gain12, gain13, gain14, gain15, head, meter]
    moves [Tap, Burst]
}

const HEAD: i32 = words::head;
const METER: i32 = words::meter;
const SPECIAL: i32 = button::SPECIAL;
const BURST: i32 = moves::Burst;
const FULL: i32 = 10_000; // hundredths of one damage point

#[unsafe(no_mangle)]
pub extern "C" fn hit_given(damage: f32) {
    if damage <= 0.0 {
        return;
    }
    let gain = (damage.min(100.0) * 100.0) as i32;
    let i = read_i32(HEAD) & 15;
    let old = read_i32(i);
    write_i32(i, gain);
    write_i32(HEAD, (i + 1) & 15);
    write_i32(METER, read_i32(METER) - old + read_i32(i));
}

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    if pressed(SPECIAL) == 0 || read_i32(METER) < FULL {
        return;
    }
    start_move(BURST);
    consume(SPECIAL);
    for i in 0..18 {
        write_i32(i, 0);
    }
}
