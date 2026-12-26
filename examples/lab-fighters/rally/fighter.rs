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
    words [plays, meter, ready, volley_cast, bonus, cast, volley_victim, shot_cast, shot_victim, shot_sequence, shot_creator, shot_attacker]
    moves [Serve, Volley, Drive, Lob]
}

const SERVE: i32 = moves::Serve;
const VOLLEY: i32 = moves::Volley;
const DRIVE: i32 = moves::Drive;
const LOB: i32 = moves::Lob;
const PLAYS: i32 = words::plays;
const POINTS: i32 = words::meter;
const READY: i32 = words::ready;

#[unsafe(no_mangle)]
pub extern "C" fn before_control() {
    let active = input(field::ACTIVE_MOVE);
    if active == VOLLEY {
        write_i32(words::volley_cast, input(field::CAST));
        if input(field::SECTION) == 1 && move_frame() >= 9.0 && read_i32(PLAYS) == 3 {
            branch_move(if axis(1) > 0.5 { LOB } else { DRIVE });
            write_i32(PLAYS, 0);
            write_i32(READY, 0);
            write_i32(words::bonus, read_i32(POINTS));
            write_i32(POINTS, 0);
        }
    } else if active < 0 && input(field::AIRBORNE) == 0 {
        if pressed(button::SPECIAL) != 0 {
            start_move(SERVE);
            consume(button::SPECIAL);
            write_i32(READY, 1 - read_i32(READY));
            write_i32(PLAYS, 0);
        } else if pressed(button::ATTACK) != 0 && read_i32(READY) != 0 {
            start_move(VOLLEY);
            consume(button::ATTACK);
            write_i32(PLAYS, (read_i32(PLAYS) + 1).min(3));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn contact(defending: i32, _: i32, damage: f32) {
    if defending == 0 && event(impact::KIND) == 1 && matches!(event(impact::MOVE), DRIVE | LOB) {
        set_damage(damage + 2. * read_i32(words::bonus) as f32);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn hit_given(_: f32) {
    match (event(impact::KIND), event(impact::MOVE), event(impact::ROW)) {
        (1, VOLLEY, 0) => {
            let cast = event(impact::CAST);
            if read_i32(POINTS) == 0 || read_i32(words::cast) != cast {
                write_i32(POINTS, (read_i32(POINTS) + 1).min(3));
                write_i32(words::cast, cast);
            }
            write_i32(words::volley_victim, event(impact::VICTIM));
        }
        (2, SERVE, 0) => {
            write_i32(words::shot_cast, event(impact::CAST));
            write_i32(words::shot_victim, event(impact::VICTIM));
            write_i32(words::shot_sequence, event(impact::SEQUENCE));
            write_i32(words::shot_creator, event(impact::CREATOR));
            write_i32(words::shot_attacker, event(impact::ATTACKER));
        }
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn hit_taken(_: f32) {
    if event(impact::KIND) == 2
        && event(impact::ATTACKER) != event(impact::CREATOR)
        && event(impact::CREATOR) == event(impact::VICTIM)
    {
        write_i32(words::shot_cast, event(impact::CAST));
        write_i32(words::shot_victim, event(impact::VICTIM));
        write_i32(words::shot_sequence, event(impact::SEQUENCE));
        write_i32(words::shot_creator, event(impact::CREATOR));
        write_i32(words::shot_attacker, event(impact::ATTACKER));
    }
}
