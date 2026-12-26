//! Alternate guest for Squall. Compile this file beside api.rs and put
//! the resulting fighter.wasm in a private copy of the Squall package.
#![no_std]

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}

mod api;
use api::*;

names! {
    words [charge]
    moves [Sweep, Gust, Tuck]
    form_order [Glide]
}

#[unsafe(no_mangle)]
pub extern "C" fn hit_given(_: f32) {}

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    let air = input(field::AIRBORNE) != 0;
    let fallback = if air { moves::Tuck } else { moves::Sweep };
    let slot = if axis(1) > 0.5 { 2 } else { 1 };
    let side = if axis(1) < -0.5 { 2 } else { 1 };
    let available = donor(side, slot) == if air { 2 } else { 1 };
    write_i32(words::charge, if available { 3 } else { 0 });
    if input(field::ACTIVE_MOVE) >= 0 {
        return;
    }
    if pressed(button::SPECIAL) != 0 {
        consume(button::SPECIAL);
        let id = fighter(side, view::ID) as i32;
        let stock = fighter(side, view::STOCK) as i32;
        borrow_move(id, stock, slot, fallback);
    } else if pressed(button::ATTACK) != 0 {
        consume(button::ATTACK);
        start_move(fallback);
    }
}
