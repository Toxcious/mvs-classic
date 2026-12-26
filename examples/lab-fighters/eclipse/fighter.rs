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
    words [charge, casts]
    moves [Sundial]
    timelines [Exchange, Slow]
}

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    // only if the selected timeline can start.
    let charge = read_i32(words::charge);
    if charge == 24 && pressed(button::SPECIAL) != 0 {
        timeline(if axis(1) < -0.6 { timelines::Slow } else { timelines::Exchange });
        consume(button::SPECIAL);
        write_i32(words::charge, 0);
        write_i32(words::casts, read_i32(words::casts).wrapping_add(1));
    } else if charge < 24 {
        write_i32(words::charge, charge + 1);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn hit_given(_: f32) {}
