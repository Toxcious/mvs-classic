//! Word 0 counts accepted casts, 1 shows current link, 2 counts throws.
#![no_std]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}

#[path = "../api.rs"]
mod api;
use api::*;

names! {
    words [drops, mode, reels]
    moves [Tap]
}

const DROP: i32 = 0;
const REEL: i32 = 1;
const PULL: i32 = 2;
const GRAB: i32 = 3;
const THROW: i32 = 4;
const SWAP: i32 = 5;

#[unsafe(no_mangle)]
pub extern "C" fn hit_given(_: f32) {}

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    // endpoints and only commits these counters on an accepted request.
    let mode = input(field::LINK);
    write_i32(words::mode, mode);
    if mode == GRAB {
        if input(button::ATTACK) == 0 && input(button::SPECIAL) == 0 {
            link(THROW, 0., 1250., 850., 0);
            write_i32(words::reels, read_i32(words::reels).wrapping_add(1));
        }
    } else if mode != 0 {
        if input(button::SPECIAL) == 0 {
            link(DROP, 0., 0., 0., 0);
        } else if mode == PULL && input(field::AT_HAND) != 0 {
            link(GRAB, 0., 45., 12., 90);
        }
    } else if pressed(button::SPECIAL) != 0 {
        let y = axis(1);
        if y > 0.6 {
            link(REEL, 1200., 500., 450., 60);
        } else if y < -0.6 {
            link(SWAP, 1600., 0., 0., 0);
        } else {
            link(PULL, 700., 1050., 0., 90);
        }
        consume(button::SPECIAL);
        write_i32(words::drops, read_i32(words::drops).wrapping_add(1));
    } else if pressed(button::ATTACK) != 0 && axis(0).abs() > 0.5 {
        link(GRAB, 480., 45., 12., 90);
        consume(button::ATTACK);
        write_i32(words::drops, read_i32(words::drops).wrapping_add(1));
    }
}
