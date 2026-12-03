//! The Gauntlet's draft overlay and end screen: the input read into the run's choices, the layout's hits, and the
//! words every card of the catalogue has. The drawing needs the dev store's fonts and is checked by the app's picture.

use mvs_sim::modes::gauntlet::catalogue::{CARDS, CardId, Rarity};
use mvs_sim::modes::gauntlet::{CardView, Choice, DraftView, ShopSlotView, ShopView, Stock};
use mvs_ui::menu::custom_text as words;
use mvs_ui::menu::gauntlet::{Draft, End, EndAsk, Shop, ShopTarget, Target, end_layout, hit, layout, shop_layout};
use mvs_ui::menu::input::{MenuInput, MenuPad};

const SIZE: [u32; 2] = [1920, 1080];

fn card(id: u16, rarity: Rarity) -> Option<CardView> {
    Some(CardView { id: CardId(id), level: 1, rarity, ..Default::default() })
}

fn view(cards: [Option<CardView>; 3], rerolls: u32, banishes: u32) -> DraftView {
    DraftView { cards, rerolls, banishes, skip_gold: 10, floor: None }
}

fn three() -> DraftView {
    view([card(1, Rarity::Common), card(13, Rarity::Epic), card(29, Rarity::Legendary)], 2, 1)
}

fn key(key: &'static str) -> MenuInput {
    MenuInput::Key { key, down: true, repeat: false, player: 0, keyboard: 0 }
}

fn pad(buttons: u32) -> MenuInput {
    MenuInput::Pad { pad: 0, player: 0, state: MenuPad { axes: [0.0; 4], buttons } }
}

fn center(r: [f64; 4]) -> (f64, f64) {
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

#[test]
fn keys_choose_and_take_a_card() {
    let mut d = Draft::default();
    let v = three();
    assert_eq!(d.frame(&[key("Right"), key("Right"), key("Right")], &v, SIZE), []);
    assert_eq!(d.focus(), Target::Card(2), "the focus stops at the last card");
    assert_eq!(d.frame(&[key("Left"), key("Enter")], &v, SIZE), [Choice::Pick(1)]);
    assert_eq!(d.frame(&[key("SpaceBar")], &v, SIZE), [Choice::Pick(1)]);
}

#[test]
fn the_buttons_ask_by_key_and_a_count_of_none_asks_nothing() {
    let mut d = Draft::default();
    assert_eq!(d.frame(&[key("R"), key("S")], &three(), SIZE), [Choice::Reroll, Choice::Skip]);
    assert_eq!(d.frame(&[key("R")], &view(three().cards, 0, 0), SIZE), [], "no reroll left");
    assert_eq!(d.frame(&[key("B")], &view(three().cards, 0, 0), SIZE), [], "no banish left");
    assert!(!d.banishing());
}

#[test]
fn a_banish_asks_for_the_card_then_banishes_it() {
    let mut d = Draft::default();
    let v = three();
    assert_eq!(d.frame(&[key("B")], &v, SIZE), []);
    assert!(d.banishing());
    assert_eq!(d.frame(&[key("Right"), key("Enter")], &v, SIZE), [Choice::Banish(1)]);
    assert!(!d.banishing(), "once");
    // (a banish asked for and cancelled)
    d.frame(&[key("B"), key("B"), key("Enter")], &v, SIZE);
    assert!(!d.banishing());
    assert_eq!(d.frame(&[key("Enter")], &v, SIZE), [Choice::Pick(1)]);
}

#[test]
fn an_empty_place_is_skipped_and_never_taken() {
    let mut d = Draft::default();
    let v = view([card(1, Rarity::Common), None, card(5, Rarity::Common)], 1, 1);
    assert_eq!(d.frame(&[key("Right")], &v, SIZE), []);
    assert_eq!(d.focus(), Target::Card(2), "past the empty place");
    let only = view([None, None, card(5, Rarity::Rare)], 1, 1);
    let mut d = Draft::default();
    assert_eq!(d.frame(&[key("Enter")], &only, SIZE), [Choice::Pick(2)], "the focus starts on a card there");
}

#[test]
fn up_and_down_move_between_the_cards_and_the_buttons() {
    let mut d = Draft::default();
    let v = three();
    d.frame(&[key("Right"), key("Down")], &v, SIZE);
    assert_eq!(d.focus(), Target::Banish);
    d.frame(&[key("Right")], &v, SIZE);
    assert_eq!(d.focus(), Target::Skip);
    assert_eq!(d.frame(&[key("Enter")], &v, SIZE), [Choice::Skip]);
    d.frame(&[key("Up")], &v, SIZE);
    assert_eq!(d.focus(), Target::Card(2));
}

#[test]
fn a_pad_reads_its_presses_not_what_it_held_on_arrival() {
    let mut d = Draft::default();
    let v = three();
    // (A held since before the draft opened: no pick)
    assert_eq!(d.frame(&[pad(1)], &v, SIZE), []);
    assert_eq!(d.frame(&[pad(1)], &v, SIZE), [], "held, not pressed again");
    assert_eq!(d.frame(&[pad(0)], &v, SIZE), []);
    assert_eq!(d.frame(&[pad(1)], &v, SIZE), [Choice::Pick(0)]);
    assert_eq!(d.frame(&[pad(0), pad(1 << 15), pad(1 << 15 | 1)], &v, SIZE), [Choice::Pick(1)]);
    // X rerolls, Y skips, LB asks for a banish and B cancels it
    assert_eq!(d.frame(&[pad(0), pad(1 << 2), pad(0), pad(1 << 3)], &v, SIZE), [Choice::Reroll, Choice::Skip]);
    d.frame(&[pad(0), pad(1 << 4)], &v, SIZE);
    assert!(d.banishing());
    d.frame(&[pad(0), pad(1 << 1)], &v, SIZE);
    assert!(!d.banishing());
}

#[test]
fn the_mouse_hovers_and_clicks_cards_and_buttons() {
    let r = layout(SIZE);
    let v = three();
    let mut d = Draft::default();
    let (x, y) = center(r[2]);
    assert_eq!(hit(SIZE, x, y), Some(Target::Card(2)));
    assert_eq!(hit(SIZE, 2.0, 2.0), None);
    let click =
        |p: (f64, f64)| [MenuInput::MouseMove { x: p.0, y: p.1 }, MenuInput::MouseButton { button: 0, down: true }];
    assert_eq!(d.frame(&click((x, y)), &v, SIZE), [Choice::Pick(2)]);
    assert_eq!(d.frame(&click(center(r[3])), &v, SIZE), [Choice::Reroll]);
    assert_eq!(d.frame(&click(center(r[5])), &v, SIZE), [Choice::Skip]);
    // (a click off every part, and a right click, do nothing)
    assert_eq!(d.frame(&click((2.0, 2.0)), &v, SIZE), []);
    assert_eq!(d.frame(&[MenuInput::MouseButton { button: 2, down: true }], &v, SIZE), []);
    // (hovering moves the focus)
    d.frame(&[MenuInput::MouseMove { x: center(r[0]).0, y: center(r[0]).1 }], &v, SIZE);
    assert_eq!(d.focus(), Target::Card(0));
}

#[test]
fn the_layout_keeps_its_parts_apart_on_any_canvas() {
    for size in [[1280, 720], [1920, 1080], [2560, 1080], [1000, 1000]] {
        let rects = layout(size);
        for (i, a) in rects.iter().enumerate() {
            assert!(
                a[0] >= 0.0 && a[1] >= 0.0 && a[0] + a[2] <= f64::from(size[0]) && a[1] + a[3] <= f64::from(size[1])
            );
            for b in &rects[i + 1..] {
                let apart = a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1];
                assert!(apart, "{size:?}: {a:?} and {b:?}");
            }
        }
    }
}

#[test]
fn the_end_page_asks_again_change_or_back() {
    let mut e = End::default();
    assert_eq!(e.focus(), EndAsk::Again);
    assert_eq!(e.frame(&[key("Right"), key("Enter")], SIZE), Some(EndAsk::Change));
    assert_eq!(e.frame(&[key("Right"), key("Enter")], SIZE), Some(EndAsk::Back));
    let r = end_layout(SIZE);
    let (x, y) = center(r[0]);
    let input = [MenuInput::MouseMove { x, y }, MenuInput::MouseButton { button: 0, down: true }];
    assert_eq!(e.frame(&input, SIZE), Some(EndAsk::Again));
    assert_eq!(e.frame(&[pad(1 << 1)], SIZE), None, "a button held on arrival");
    assert_eq!(e.frame(&[pad(0), pad(1 << 1)], SIZE), Some(EndAsk::Back));
}

fn slot(stock: Stock, price: u32, bought: bool, affordable: bool) -> ShopSlotView {
    ShopSlotView { stock, card: None, price, bought, affordable }
}

fn shop() -> ShopView {
    ShopView {
        slots: [
            slot(Stock::Reroll, 30, false, true),
            slot(Stock::Banish, 40, true, false),
            slot(Stock::Heal, 25, false, false),
            slot(Stock::SecondWind, 120, false, true),
            slot(Stock::Reroll, 60, false, true),
        ],
    }
}

#[test]
fn the_shop_buys_what_is_there_and_the_gold_allows_and_continues() {
    let mut s = Shop::default();
    let v = shop();
    let at = |s: &mut Shop, input: &[MenuInput]| s.frame(input, Some(&v), SIZE);
    assert_eq!(at(&mut s, &[key("Enter")]), [Choice::Buy(0)]);
    // (a bought slot and a slot past the gold buy nothing)
    assert_eq!(at(&mut s, &[key("Right"), key("Enter")]), []);
    assert_eq!(at(&mut s, &[key("Right"), key("Enter")]), []);
    assert_eq!(at(&mut s, &[key("Right"), key("Enter")]), [Choice::Buy(3)]);
    // (the focus stops at the last slot; Down goes to Continue)
    at(&mut s, &[key("Right"), key("Right")]);
    assert_eq!(s.focus(), ShopTarget::Slot(4));
    assert_eq!(at(&mut s, &[key("Down"), key("Enter")]), [Choice::Continue]);
    assert_eq!(at(&mut s, &[key("Up")]), []);
    assert_eq!(s.focus(), ShopTarget::Slot(4));
    assert_eq!(at(&mut s, &[key("C")]), [Choice::Continue]);
}

#[test]
fn the_shop_mouse_and_the_pad_and_a_shop_with_no_slots() {
    let (slots, button) = shop_layout(SIZE);
    let v = shop();
    let mut s = Shop::default();
    let click =
        |p: (f64, f64)| [MenuInput::MouseMove { x: p.0, y: p.1 }, MenuInput::MouseButton { button: 0, down: true }];
    assert_eq!(s.frame(&click(center(slots[3])), Some(&v), SIZE), [Choice::Buy(3)]);
    assert_eq!(s.frame(&click(center(slots[1])), Some(&v), SIZE), [], "sold");
    assert_eq!(s.frame(&click(center(button)), Some(&v), SIZE), [Choice::Continue]);
    // (a pad: A buys, Y continues; a button held on arrival is no press)
    let mut p = Shop::default();
    assert_eq!(p.frame(&[pad(1)], Some(&v), SIZE), []);
    assert_eq!(p.frame(&[pad(0), pad(1)], Some(&v), SIZE), [Choice::Buy(0)]);
    assert_eq!(p.frame(&[pad(0), pad(1 << 3)], Some(&v), SIZE), [Choice::Continue]);
    // (no shop view: only Continue is there)
    let mut n = Shop::default();
    assert_eq!(n.frame(&click(center(slots[0])), None, SIZE), []);
    assert_eq!(n.frame(&[key("Enter")], None, SIZE), [Choice::Continue]);
}

#[test]
fn the_shop_layout_keeps_its_slots_apart_on_any_canvas() {
    for size in [[1280, 720], [1920, 1080], [2560, 1080], [1000, 1000]] {
        let (slots, b) = shop_layout(size);
        let all: Vec<[f64; 4]> = slots.iter().copied().chain([b]).collect();
        for (i, a) in all.iter().enumerate() {
            assert!(a[0] >= 0.0 && a[0] + a[2] <= f64::from(size[0]) && a[1] + a[3] <= f64::from(size[1]));
            for o in &all[i + 1..] {
                let apart = a[0] + a[2] <= o[0] || o[0] + o[2] <= a[0] || a[1] + a[3] <= o[1] || o[1] + o[3] <= a[1];
                assert!(apart, "{size:?}: {a:?} and {o:?}");
            }
        }
    }
}

/// Every card of the catalogue has a name and a one-line effect of the port's own words.
#[test]
fn every_card_has_its_words() {
    for c in CARDS {
        let name = words::gauntlet_card_name(c.key);
        assert_ne!(name, c.key, "{}: no name", c.key);
        let effect = words::gauntlet_card_effect(c.key);
        assert!(!effect.is_empty(), "{}: no effect", c.key);
        assert!(effect.len() <= 60, "{}: an effect of {} characters is no line", c.key, effect.len());
    }
}

#[test]
fn the_banked_picks_line_counts_the_picks_after_this_one() {
    assert_eq!(words::gauntlet_picks(1), "");
    assert_eq!(words::gauntlet_picks(2), "1 more pick banked");
    assert_eq!(words::gauntlet_picks(3), "2 more picks banked");
}

#[test]
fn every_name_the_ui_shows_has_its_word() {
    use mvs_sim::modes::gauntlet::{Elite, Event, Theme};
    for e in [
        Event::ItemRain,
        Event::BombRain,
        Event::ProjectileParty,
        Event::BlackHole,
        Event::IceRink,
        Event::Wind,
        Event::RisingLava,
        Event::LowGravity,
        Event::Featherweight,
        Event::Ghosts,
        Event::Flood,
    ] {
        assert_ne!(words::gauntlet_event_name(e.key()), e.key(), "{}", e.key());
    }
    for e in Elite::ALL {
        assert!(!words::gauntlet_tier_name(e.key()).is_empty(), "{}", e.key());
    }
    for t in [Theme::Horde, Theme::Swarm, Theme::GiantPair] {
        assert_ne!(words::gauntlet_theme_name(t.key()), t.key(), "{}", t.key());
    }
    for k in ["reroll", "banish", "heal", "second_wind"] {
        assert_ne!(words::gauntlet_stock_name(k), k);
        assert!(!words::gauntlet_stock_effect(k).is_empty(), "{k}");
    }
    assert_eq!(words::gauntlet_floor(Rarity::Rare), "CHEST: Rare or better");
    assert_eq!(words::gauntlet_level(2, 3), "Level 2 / 3");
    assert_eq!(words::gauntlet_clock(125.9), "2:05");
}
