//! One form changes movement and vulnerability. Air attacks override both body profiles.
#![no_std]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}

#[path = "../api.rs"]
mod api;
use api::*;

names! {
    words [charge]
    moves [Sweep, Gust, Tuck]
    form_order [Glide]
}

#[unsafe(no_mangle)]
pub extern "C" fn hit_given(_: f32) {
    write_i32(words::charge, (read_i32(words::charge) + 1).min(3));
}

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    // Sweep, Gust and Tuck in this order.
    if input(field::ACTIVE_MOVE) >= 0 {
        return;
    }
    let form = input(field::FORM);
    if pressed(button::SPECIAL) != 0 {
        if form == 0 {
            transform(form_order::Glide, 180);
        } else {
            transform(0, 0);
        }
        consume(button::SPECIAL);
    } else if pressed(button::ATTACK) != 0 {
        // A ground attack uses the form directly. Check that the named slots still agree.
        const { assert!(moves::Sweep == 0 && moves::Gust == form_order::Glide) };
        start_move(if input(field::AIRBORNE) != 0 { moves::Tuck } else { form });
        consume(button::ATTACK);
    }
}
