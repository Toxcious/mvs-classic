(module
  (import "mvs_mode_v1" "object" (func $object (param i32 i32) (result i32)))
  (import "mvs_mode_v1" "setting" (func $setting (param i32) (result i32)))
  (import "mvs_mode_v1" "read_i32" (func $read (param i32) (result i32)))
  (import "mvs_mode_v1" "write_i32" (func $write (param i32 i32)))
  (import "mvs_mode_v1" "score" (func $score (param i32 i32)))
  (memory (export "memory") 1 1)
  (func (export "tick") (local $team i32) (local $ticks i32)
    ;; Each team keeps its own progress across a contested or empty tick.
    (local.set $team (call $object (i32.const 0) (i32.const 4)))
    (if (i32.ge_s (local.get $team) (i32.const 0))
      (then
        (local.set $ticks (i32.add (call $read (local.get $team)) (i32.const 1)))
        (if (i32.ge_u (local.get $ticks) (call $setting (i32.const 0)))
          (then
            (call $score (local.get $team) (i32.const 1))
            (local.set $ticks (i32.const 0))))
        (call $write (local.get $team) (local.get $ticks))))))
