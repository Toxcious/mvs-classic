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
    words [guard, blocked, returned, dealt, taken, attack, defense, contacts]
    moves [Slide, Rise, Hammer, Needle, Riposte]
}

const RIPOSTE: i32 = moves::Riposte;
const SLIDE: i32 = moves::Slide;
const RISE: i32 = moves::Rise;
const HAMMER: i32 = moves::Hammer;
const NEEDLE: i32 = moves::Needle;

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    let air = input(field::AIRBORNE) != 0;
    let active = input(field::ACTIVE_MOVE);
    let guard = active < 0 && !air && axis(1) < -0.6;
    write_i32(words::guard, guard as i32);
    if pressed(button::SPECIAL) != 0 {
        if active == SLIDE {
            branch_move(NEEDLE);
        } else if active < 0 {
            start_move(if air { RISE } else { NEEDLE });
        } else {
            return;
        }
        consume(button::SPECIAL);
    } else if !air && active < 0 && pressed(button::ATTACK) != 0 {
        start_move(if axis(0).abs() > 0.5 { SLIDE } else { HAMMER });
        if axis(0).abs() <= 0.5 {
            armor(16., 12);
        }
        consume(button::ATTACK);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn contact(defending: i32, shot: i32, damage: f32) {
    if defending == 0 {
        write_i32(words::blocked, (damage * 100.) as i32);
        set_damage(damage + 2.);
        set_pierce(1);
    } else if read_i32(words::guard) != 0 {
        write_i32(words::guard, 0);
        if shot != 0 {
            reflect();
        } else {
            counter(RIPOSTE);
        }
    } else {
        write_i32(words::returned, (damage * 100.) as i32);
        set_damage((damage - 1.).max(0.));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn hit_given(damage: f32) {
    write_i32(words::dealt, (damage * 100.) as i32);
}
#[unsafe(no_mangle)]
pub extern "C" fn hit_taken(damage: f32) {
    write_i32(words::taken, (damage * 100.) as i32);
}
#[unsafe(no_mangle)]
pub extern "C" fn outcome(defending: i32, result: i32) {
    write_i32(words::attack + defending, result);
    write_i32(words::contacts, read_i32(words::contacts).wrapping_add(1));
}
