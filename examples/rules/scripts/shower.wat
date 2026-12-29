(module
  (import "mvs_mutator_v1" "input" (func $input (param i32) (result i32)))
  (import "mvs_mutator_v1" "setting" (func $setting (param i32) (result i32)))
  (import "mvs_mutator_v1" "effect" (func $effect (param i32 i32 i32)))
  (memory (export "memory") 1 1)
  (func (export "tick")
    ;; At the chosen interval, warn about a fall on each side of the centre.
    (if (i32.eqz (i32.rem_u (call $input (i32.const 0)) (call $setting (i32.const 0))))
      (then
        (call $effect (i32.const 0) (i32.const -180) (i32.const 0))
        (call $effect (i32.const 0) (i32.const 180) (i32.const 0))))))
