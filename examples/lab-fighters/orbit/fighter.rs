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
    words [drone, zone, platform, direction, given, taken, accepted, hits]
    moves [Palm]
    helpers [Drone, Zone, Platform]
}

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    let x = axis(0);
    let y = axis(1);
    let summon = pressed(button::SPECIAL) != 0;
    let dismiss = summon && input(button::DODGE) != 0;
    let strike = pressed(button::ATTACK) != 0;
    let mut count = 0;
    if summon {
        consume(button::SPECIAL);
    }
    // A fresh Dodge with Special dismisses helpers instead of evading.
    // A held Dodge has no new edge for the guest to consume.
    if dismiss && pressed(button::DODGE) != 0 {
        consume(button::DODGE);
    }
    let mut i = 0;
    while i < 32 {
        let generation = helper(i, 0);
        let kind = helper(i, 1);
        let age = helper(i, 2);
        if dismiss {
            if kind != 0 {
                direct(i, generation, -1, 0., 0., 0);
            }
        } else if kind == 0 {
            if summon {
                if y > 0.6 || (x.abs() < 0.5 && y >= -0.6 && i < 2) {
                    direct(i, generation, helpers::Drone, 0., 0., 0);
                } else if y < -0.6 && i == 31 {
                    direct(i, generation, helpers::Platform, 150., 0., 0);
                } else if y >= -0.6 && x.abs() >= 0.5 && i == 30 {
                    direct(i, generation, helpers::Zone, x * 620., 0., 1);
                }
            }
        } else if kind == helpers::Drone {
            // Opposite phases keep the first pair apart. Each extra
            // drone gets its own period and responds to the same edge.
            let period = 18 + i;
            let drift = if ((age / period + i) & 1) == 0 { 90. } else { -90. };
            direct(i, generation, 0, x * 680., y * 540. + drift, strike as i32);
            count += 1;
        } else if kind == helpers::Zone {
            direct(i, generation, 0, zone_direction() * 620., 0., (age % 18 < 5) as i32);
        } else {
            direct(i, generation, 0, if age % 120 < 60 { 150. } else { -150. }, 0., 0);
        }
        i += 1;
    }
    if strike && count > 0 {
        consume(button::ATTACK);
    }
    write_i32(words::drone, count);
    write_i32(words::zone, helper(0, 0));
    write_i32(words::platform, helper(0, 2));
    if summon && !dismiss && x.abs() >= 0.5 && helper(30, 1) == 0 {
        write_i32(words::direction, (x * 100.) as i32);
    }
}

fn zone_direction() -> f32 {
    if { read_i32(words::direction) } < 0 { -1. } else { 1. }
}

#[unsafe(no_mangle)]
pub extern "C" fn contact(defending: i32, _shot: i32, _damage: f32) {
    write_i32(words::given + defending, read_i32(words::given + defending).wrapping_add(1));
}

#[unsafe(no_mangle)]
pub extern "C" fn outcome(_: i32, _result: i32) {
    write_i32(words::accepted, read_i32(words::accepted).wrapping_add(1));
}

#[unsafe(no_mangle)]
pub extern "C" fn hit_given(_: f32) {
    write_i32(words::hits, read_i32(words::hits).wrapping_add(1));
}
