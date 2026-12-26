//! Meter, random state, cards 1 through 3, then the number left.
#![no_std]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}

#[path = "../api.rs"]
mod api;
use api::*;

names! {
    words [meter, seed, first, second, third, remaining]
    moves [Tap, Dash, Lift, Crush]
    form_order [Light, Medium, Heavy]
}

const FULL: i32 = 1000;

#[unsafe(no_mangle)]
pub extern "C" fn hit_given(damage: f32) {
    write_i32(words::meter, read_i32(words::meter).saturating_add((damage * 100.) as i32).min(FULL));
}

fn draw() -> i32 {
    // the shuffle and cursor only if the requested form fits.
    let mut left = read_i32(words::remaining);
    if left == 0 {
        let mut rng = read_i32(words::seed) as u32;
        if rng == 0 {
            rng = input(field::SEED) as u32;
        }
        write_i32(words::first, form_order::Light);
        write_i32(words::second, form_order::Medium);
        write_i32(words::third, form_order::Heavy);
        left = 3;
        let mut i = 3u32;
        while i > 1 {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            let j = 2 + (rng % i) as i32;
            let k = 1 + i as i32;
            let swap = read_i32(j);
            write_i32(j, read_i32(k));
            write_i32(k, swap);
            i -= 1;
        }
        write_i32(words::seed, rng as i32);
    }
    write_i32(words::remaining, left - 1);
    read_i32(1 + left)
}

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    if input(field::ACTIVE_MOVE) >= 0 {
        return;
    }
    let form = input(field::FORM);
    if pressed(button::SPECIAL) != 0 && form == 0 && read_i32(words::meter) == FULL {
        transform(draw(), 300);
        write_i32(words::meter, 0);
        consume(button::SPECIAL);
    } else if pressed(button::ATTACK) != 0 && input(field::AIRBORNE) == 0 {
        start_move(match form {
            form_order::Light => moves::Dash,
            form_order::Medium => moves::Lift,
            form_order::Heavy => moves::Crush,
            _ => moves::Tap,
        });
        consume(button::ATTACK);
    }
}
