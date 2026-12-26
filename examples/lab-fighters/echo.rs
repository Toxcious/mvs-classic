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
    // The meter tracks the last three seconds of personal movement.
    let count = history(0, 0) as i32;
    write_i32(words::charge, count / 60);
    if pressed(button::SPECIAL) != 0 {
        consume(button::SPECIAL);
        let y = axis(1);
        if y < -0.5 {
            if count > 1 {
                rewind(count.min(61), 3);
            }
        } else if clock_info(3) > 0 {
            clock(clock_info(0), clock_info(1), 0, 0);
        } else {
            let id = fighter(1, view::ID) as i32;
            if id >= 0 {
                let stock = fighter(1, view::STOCK) as i32;
                if y > 0.5 {
                    clock(id, stock, 32768, 180);
                } else {
                    clock(id, stock, 0, 90);
                }
            }
        }
        return;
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
