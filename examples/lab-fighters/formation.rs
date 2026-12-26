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
pub extern "C" fn hit_given(_: f32) {
    write_i32(words::charge, (read_i32(words::charge) + 1).min(3));
}

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    let special = pressed(button::SPECIAL) != 0;
    let attack = pressed(button::ATTACK) != 0;
    let puppeting = input(button::SPECIAL) != 0;
    let live = |slot| body(slot, view::ID) >= 0.;
    let generation = |slot| body(slot, body_field::GENERATION) as i32;
    if special && !live(0) && !live(1) {
        for slot in 0..2 {
            let x = if slot == 0 { 180. } else { -180. };
            puppet(slot, generation(slot), 1, x, 45., 600, 0., 0., 0);
        }
        consume(button::SPECIAL);
        return;
    }
    for slot in 0..2 {
        if !live(slot) {
            continue;
        }
        let epoch = generation(slot);
        if attack {
            let index = if body(slot, view::AIRBORNE) > 0. {
                moves::Tuck
            } else if slot == 0 {
                moves::Sweep
            } else {
                moves::Gust
            };
            body_move(slot, epoch, index);
        } else {
            // With special held, split the pair using opposite directions.
            // Otherwise return each body to its own side of the leader.
            let side = if slot == 0 { 1. } else { -1. };
            let delta = fighter(0, view::X) + side * 180. - body(slot, view::X);
            let x = if puppeting {
                side * axis(0)
            } else if delta.abs() < 30. {
                0.
            } else {
                delta.signum()
            };
            let jump = if pressed(button::JUMP) != 0 { 1 << button::JUMP } else { 0 };
            puppet(slot, epoch, 0, 0., 0., 0, x, 0., jump);
        }
    }
    if attack {
        if !puppeting && input(field::ACTIVE_MOVE) < 0 {
            start_move(if input(field::AIRBORNE) != 0 { moves::Tuck } else { moves::Sweep });
        }
        consume(button::ATTACK);
    }
}
