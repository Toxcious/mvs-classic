//! Alternate guest for Squall. Compile this file beside api.rs and put
//! the Wasm and passage.toml in a copy of Squall as described in README.md.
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
    helpers [Ferry, Wall]
}

#[unsafe(no_mangle)]
pub extern "C" fn hit_given(_: f32) {
    write_i32(words::charge, (read_i32(words::charge) + 1).min(3));
}

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    if pressed(button::SPECIAL) != 0 {
        consume(button::SPECIAL);
        let y = axis(1);
        if y.abs() > 0.5 {
            let (slot, kind, vx) = if y > 0. { (0, helpers::Ferry, 105.) } else { (1, helpers::Wall, 0.) };
            let op = if helper(slot, helper_field::PHASE) == helper_phase::FREE { kind } else { -1 };
            direct(slot, helper(slot, helper_field::GENERATION), op, if op > 0 { vx } else { 0. }, 0., 0);
        } else {
            let epoch = portal(0) as i32;
            if portal(1) > 0. {
                gate(epoch, -1, 0., 0., 0., 0., 0., 0, 0);
            } else {
                let x = fighter(0, view::X);
                let y = fighter(0, view::Y) + 24.;
                let dx = fighter(0, view::FACING) * 420.;
                gate(epoch, 1, x, y, x + dx, y, 64., 360, 15);
            }
        }
    }
    if helper(0, helper_field::PHASE) == helper_phase::LIVE && !(pressed(button::SPECIAL) != 0 && axis(1) > 0.5) {
        let vx = if helper(0, helper_field::AGE) % 180 < 90 { 105. } else { -105. };
        direct(0, helper(0, helper_field::GENERATION), 0, vx, 0., 0);
    }
    if pressed(button::ATTACK) != 0 && input(field::ACTIVE_MOVE) < 0 {
        start_move(if input(field::AIRBORNE) != 0 {
            moves::Tuck
        } else if axis(0).abs() > 0.5 {
            moves::Gust
        } else {
            moves::Sweep
        });
        consume(button::ATTACK);
    }
}
