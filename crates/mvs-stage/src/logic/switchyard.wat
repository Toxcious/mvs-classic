;; Switchyard. Objects in declaration order: span, left lift, right lift, switch, sweep.
(module
  (import "mvs_stage_v1" "input" (func $input (param i32) (result i32)))
  (import "mvs_stage_v1" "event" (func $event (param i32 i32) (result i32)))
  (import "mvs_stage_v1" "object" (func $object (param i32 i32) (result i32)))
  (import "mvs_stage_v1" "read_i32" (func $read (param i32) (result i32)))
  (import "mvs_stage_v1" "write_i32" (func $write (param i32 i32)))
  (import "mvs_stage_v1" "move" (func $move (param i32 i32 i32)))
  (import "mvs_stage_v1" "rotate" (func $rotate (param i32 i32)))
  (import "mvs_stage_v1" "enable" (func $enable (param i32 i32)))
  (import "mvs_stage_v1" "phase" (func $phase (param i32)))
  (import "mvs_stage_v1" "signal" (func $signal (param i32)))
  (memory (export "memory") 1 1)

  ;; Both lifts follow a 320-tick cycle. During the fold the left lift slides in.
  (func $lifts (param $t i32) (param $age i32) (param $running i32)
    (local $y i32) (local $x i32)
    (local.set $y (i32.rem_u (local.get $t) (i32.const 320)))
    (if (i32.gt_u (local.get $y) (i32.const 160))
      (then (local.set $y (i32.sub (i32.const 320) (local.get $y)))))
    (local.set $y (i32.mul (local.get $y) (i32.const 2)))
    (if (local.get $running)
      (then
        (if (i32.lt_u (local.get $age) (i32.const 75))
          (then (local.set $x (i32.mul (local.get $age) (i32.const 2))))
          (else
            (if (i32.lt_u (local.get $age) (i32.const 225))
              (then
                (local.set $x (i32.const 150))
                (if (i32.gt_u (local.get $age) (i32.const 150))
                  (then (local.set $x
                    (i32.mul (i32.sub (i32.const 225) (local.get $age)) (i32.const 2)))))))))))
    (call $move (i32.const 1) (local.get $x) (local.get $y))
    (call $move (i32.const 2) (i32.const 0) (i32.sub (i32.const 0) (local.get $y))))

  (func (export "tick")
    (local $t i32) (local $phase i32) (local $age i32) (local $i i32) (local $sweep i32) (local $n i32)
    (local.set $t (call $input (i32.const 0)))
    (local.set $phase (call $input (i32.const 3)))
    (local.set $age (i32.sub (local.get $t) (call $read (i32.const 0))))
    (call $lifts (local.get $t) (local.get $age) (local.get $phase))

    ;; A hazard-free game still runs both lifts and the switch.
    (if (call $input (i32.const 2))
      (then
        (local.set $sweep (i32.rem_u (local.get $t) (i32.const 480)))
        (if (i32.ge_u (local.get $sweep) (i32.const 360))
          (then
            (if (i32.eq (local.get $sweep) (i32.const 360))
              (then (call $signal (i32.const 4)) (call $enable (i32.const 4) (i32.const 1))))
            (call $move (i32.const 4)
              (i32.mul (i32.sub (local.get $sweep) (i32.const 420)) (i32.const 16)) (i32.const 0))))
        (if (i32.eqz (local.get $sweep)) (then (call $enable (i32.const 4) (i32.const 0))))))

    ;; One warning even when two fighters hit the switch together.
    (if (i32.eqz (local.get $phase))
      (then
        (local.set $n (call $input (i32.const 6)))
        (loop $scan
          (if (i32.ge_u (local.get $i) (local.get $n)) (then return))
          (if (i32.ge_u (local.get $i) (i32.const 96)) (then return))
          (if (i32.and
              (i32.eq (call $event (local.get $i) (i32.const 0)) (i32.const 3))
              (i32.eq (call $event (local.get $i) (i32.const 1)) (i32.const 3)))
            (then
              (call $write (i32.const 0) (local.get $t))
              (call $phase (i32.const 1))
              (call $signal (i32.const 1))
              return))
          (local.set $i (i32.add (local.get $i) (i32.const 1)))
          (br $scan))))
    (if (i32.eq (local.get $age) (i32.const 45)) (then (call $phase (i32.const 2))))
    (if (i32.and (i32.gt_u (local.get $age) (i32.const 45)) (i32.le_u (local.get $age) (i32.const 105)))
      (then (call $rotate (i32.const 0) (i32.mul (i32.sub (local.get $age) (i32.const 45)) (i32.const 150)))))
    (if (i32.eq (local.get $age) (i32.const 106))
      (then
        (call $enable (i32.const 0) (i32.const 0))
        (call $rotate (i32.const 0) (i32.const 0))
        (call $phase (i32.const 3))
        (call $signal (i32.const 2))))
    ;; Occupancy remains readable when the span has no collision.
    (if (i32.and (i32.ge_u (local.get $age) (i32.const 225))
              (i32.eqz (call $object (i32.const 0) (i32.const 6))))
      (then
        (call $enable (i32.const 0) (i32.const 1))
        (call $phase (i32.const 0))
        (call $signal (i32.const 3)))))
)
