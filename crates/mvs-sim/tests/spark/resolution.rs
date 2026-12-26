//! Resolution is independent of credited damage and survives resimulation.
use super::{build, replay, spark, words};
use mvs_sim::{InputState, combat::defense};

#[test]
#[ignore = "needs MVS_STORE"]
fn resolution_flags_reach_both_teams_through_rollback() {
    let code = wat::parse_str(
        r#"(module
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "start_move" (func $move (param i32)))
        (import "mvs_v1" "event" (func $event (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "before_control")
            (if (call $pressed (i32.const 0)) (then (call $move (i32.const 4))))
            (if (call $pressed (i32.const 1)) (then (call $move (i32.const 3)))))
        (func (export "contact") (param i32 i32 f32)
            (if (call $event (i32.const 9)) (then unreachable)))
        (func $save (param i32) (call $write (local.get 0) (call $event (i32.const 9))))
        (func (export "hit_given") (param f32) (call $save (i32.const 1)))
        (func (export "hit_taken") (param f32) (call $save (i32.const 1)))
        (func (export "outcome") (param i32 i32) (call $save (i32.const 0)))
        (func (export "team_outcome") (param i32 i32 i32) (call $save (i32.const 0))))"#,
    )
    .unwrap();
    let base = build(4, spark::RELAY, &code);
    for (flags, amount, max_hits, temporary, damage) in [
        (1 | 32, 0., 0., 0., true),
        (1 | 4, 50., 0., 0., true),
        (1 | 4 | 8, 50., 2., 0., true),
        (1 | 8 | 32, 1., 0., 0., true),
        (1 | 16 | 32, 0., 0., 50., false),
        (1 | 16 | 32, 0., 0., 1., true),
        (1 | 2, 0., 0., 0., false),
    ] {
        let mut w = base.clone();
        let vic = w.players[1];
        let shot = flags & 2 != 0;
        for (i, x) in [0., if shot { 260. } else { 94. }, -800., -500.].into_iter().enumerate() {
            let f = w.players[i];
            let b = &mut w.fighter_mut(f).body;
            b.x = x;
            b.prev_x = x;
            b.facing_dir = 1.;
        }
        if amount > 0. {
            let pack = defense::ArmorPack { amount, max_hits, dmg_res: 1., ..Default::default() };
            defense::add_armor_pack(&mut w, vic, &pack);
        }
        if temporary > 0. {
            let kind = w.fighter(vic).ch;
            defense::add_temp_health_pack(&mut w, vic, kind, temporary, false, 0.);
        }
        w.fighter_mut(vic).invuln.projectile_armor = shot;
        for tick in 0..40 {
            let mut inputs = [InputState::default(); 4];
            inputs[0].attack = tick == 0 && !shot;
            inputs[0].special = tick == 0 && shot;
            replay(&mut w, |w| {
                w.step(&inputs);
                w.events.clear();
            });
            if words(&w, 0)[0] != 0 {
                break;
            }
        }
        for i in 0..4 {
            assert_eq!(words(&w, i)[0], flags, "player {i}");
            assert_eq!(words(&w, i)[1], if damage && i < 2 { flags } else { 0 });
        }
        assert_eq!(w.fighter(vic).stats.damage > 0., damage);
    }
}
