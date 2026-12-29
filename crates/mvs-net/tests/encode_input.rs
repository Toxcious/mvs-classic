//! The input codec against the oracle's golden vectors (`encode-input.json`): the same
//! bytes both ways, and `decode(encode(i))` equal to `canon_input(i)` with its sticks clamped at the wire
//! (`wire_axis`; the vectors hold out-of-range and non-finite sticks on purpose), and the sticks to the oracle's own
//! decode clamped the same, bit for bit. The vectors are the oracle's at 22 bytes: the port's 4 more (the right
//! stick's Y) are zero with no Y (the oracle's fixture widener).

use mvs_net::codec::{decode, encode, same_input};
use mvs_protocol::vectors;
use mvs_sim::InputState;
use mvs_sim::input::{AttackBtn, Btn, Dir, Order, canon_input, wire_axis};
use serde_json::Value;

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("hex")).collect()
}

fn bits(s: &str) -> f64 {
    f64::from_bits(u64::from_be_bytes(unhex(s).try_into().expect("8 bytes")))
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

fn press(v: &Value) -> AttackBtn {
    if v == "attack" { AttackBtn::Attack } else { AttackBtn::Special }
}

fn btn(v: &Value) -> Btn {
    match v.as_str().expect("a button") {
        "attack" => Btn::Attack,
        "special" => Btn::Special,
        "jump" => Btn::Jump,
        "dodge" => Btn::Dodge,
        _ => Btn::Item,
    }
}

const DIRS: [Dir; 10] = [
    Dir::Up,
    Dir::Down,
    Dir::Fwd,
    Dir::Back,
    Dir::Neutral,
    Dir::Default,
    Dir::FwdUp,
    Dir::FwdDown,
    Dir::BackUp,
    Dir::BackDown,
];

/// The vector's input (sticks from their f64 bits, since JSON loses -0).
fn input_of(v: &Value) -> InputState {
    let b = &v["bits"];
    let u8_of = |k: &str| v.get(k).map(|n| u8::try_from(n.as_u64().expect("a number")).expect("a byte"));
    InputState {
        x: mvs_sim::math::narrow(bits(b["x"].as_str().expect("x bits"))),
        y: mvs_sim::math::narrow(bits(b["y"].as_str().expect("y bits"))),
        attack: flag(v, "attack"),
        special: flag(v, "special"),
        jump: flag(v, "jump"),
        dodge: flag(v, "dodge"),
        jump_local: flag(v, "jumpLocal"),
        item: flag(v, "item"),
        order: v.get("order").map(|o| {
            let list = o.as_array().expect("an order");
            let mut order = Order { len: u8::try_from(list.len()).expect("a length"), ..Order::default() };
            for (n, k) in list.iter().enumerate().take(5) {
                order.btns[n] = Some(btn(k));
            }
            order.len = order.len.min(5);
            order
        }),
        down_btn: flag(v, "downBtn"),
        atk_dir: u8_of("atkDir").map(|d| DIRS[usize::from(d)]),
        force_dir: u8_of("forceDir"),
        force_press: v.get("forcePress").map(press),
        other_force_dir: None,
        other_force: false,
        force_release: v.get("forceRelease").map(press),
        release_both: false,
        force: flag(v, "force"),
        neutral_evade: flag(v, "neutralEvade"),
        taunt: u8_of("taunt"),
        taunt_held: flag(v, "tauntHeld"),
        rsx: b.get("rsx").map(|s| mvs_sim::math::narrow(bits(s.as_str().expect("rsx bits")))),
        rsy: None,
        axis: flag(v, "axis"),
        call_x: flag(v, "callX"),
        call_y: flag(v, "callY"),
    }
}

/// Equal, the sticks by their bits (a NaN is not equal to itself; a clamped stick never is one).
fn same_bits(a: &InputState, b: &InputState) -> bool {
    let bits = |i: &InputState| (i.x.to_bits(), i.y.to_bits(), i.rsx.map(f32::to_bits), i.rsy.map(f32::to_bits));
    let (mut a2, mut b2) = (*a, *b);
    (a2.x, a2.y, a2.rsx, a2.rsy, b2.x, b2.y, b2.rsx, b2.rsy) = (0.0, 0.0, None, None, 0.0, 0.0, None, None);
    bits(a) == bits(b) && a2 == b2
}

#[test]
fn two_directions_share_the_input_header_without_changing_single_direction_packets() {
    let order = Order { len: 2, btns: [Some(Btn::Special), Some(Btn::Attack), None, None, None], ..Order::default() };
    let one = InputState {
        attack: true,
        special: true,
        force_press: Some(AttackBtn::Attack),
        force_dir: Some(0),
        force: true,
        force_release: Some(AttackBtn::Special),
        order: Some(order),
        rsx: Some(-1.0),
        rsy: Some(0.0),
        ..InputState::default()
    };
    let old = encode(&one);
    assert_eq!(&old[..6], &[0x38, 0x48, 0x42, 1, 0x80, 0x90]);
    assert_eq!(decode(&old), one);
    let mut both = one;
    both.set_press_dir(AttackBtn::Special, 3, true);
    both.release(AttackBtn::Attack);
    let wire = encode(&both);
    assert_eq!(&wire[..6], &[0x38, 0xc8, 0x43, 1, 0x80, 0x9c]);
    assert_eq!(wire[6..], old[6..]);
    assert_eq!(decode(&wire), both);
    assert!(!same_input(&one, &both));
}

#[test]
fn encode_input_vectors() {
    let Some(v) = vectors::read("encode-input.json") else { return };
    let cases = v["cases"].as_array().expect("cases");
    for (n, c) in cases.iter().enumerate() {
        let i = input_of(&c["input"]);
        let wire = encode(&i);
        assert_eq!(wire.to_vec(), unhex(c["bytes"].as_str().expect("bytes")), "case {n}: the bytes");
        let back = decode(&wire);
        let canon = canon_input(&i);
        let mut clamped = canon;
        clamped.x = wire_axis(canon.x);
        clamped.y = wire_axis(canon.y);
        clamped.rsx = canon.rsx.map(wire_axis);
        clamped.rsy = canon.rsy.map(wire_axis);
        assert!(same_bits(&back, &clamped), "case {n}: decode(encode(i)) is canon_input(i) clamped");
        // The sticks as the oracle decoded them, clamped the same, to the bit (-0 and float32 rounding).
        let want = &c["decoded"]["bits"];
        let oracle = |k: &str| {
            let b = u64::from_str_radix(want[k].as_str().expect(k), 16).expect("hex");
            #[allow(clippy::cast_possible_truncation)] // the oracle's float32 value, widened
            let v = f64::from_bits(b) as f32;
            f64::from(wire_axis(v)).to_bits()
        };
        assert_eq!(f64::from(back.x).to_bits(), oracle("x"), "case {n}: x bits");
        assert_eq!(f64::from(back.y).to_bits(), oracle("y"), "case {n}: y bits");
        if want.get("rsx").is_some() {
            assert_eq!(back.rsx.map(|r| f64::from(r).to_bits()), Some(oracle("rsx")), "case {n}: rsx bits");
        }
        assert!(same_input(&i, &canon), "case {n}: an input and its canon are the same on the wire");
    }
    eprintln!("encode-input: {} cases", cases.len());
}
