use super::*;

#[test]
fn a_choice_reads_back_from_its_bytes() {
    let all = [
        Choice::Pick(0),
        Choice::Pick(2),
        Choice::Reroll,
        Choice::Banish(1),
        Choice::Skip,
        Choice::Buy(4),
        Choice::Continue,
    ];
    for c in all {
        assert_eq!(Choice::of_bytes(c.to_bytes()), Some(c), "{c:?}");
    }
    // (the bytes are stable: a recorded run reads them back)
    assert_eq!(Choice::Pick(1).to_bytes(), [0, 1]);
    assert_eq!(Choice::Continue.to_bytes(), [5, 0]);
    assert_eq!(Choice::of_bytes([6, 0]), None);
    assert_eq!(Choice::of_bytes([1, 3]), None);
}

#[test]
fn the_setup_is_a_crowd_mode_with_the_player_alone() {
    let s = setup(MatchPlayer { bot: true, ..MatchPlayer::default() }, vec!["shaggy".into()]);
    assert_eq!(s.players.len(), 1);
    assert!(!s.players[0].bot);
    assert_eq!(s.mode, Some(MatchMode::Gauntlet { cast: vec!["shaggy".into()] }));
    assert!(crowd::in_setup(&s));
    assert_eq!(s.mode.as_ref().map(MatchMode::cast), Some(&["shaggy".to_owned()][..]));
}

#[test]
fn xp_per_level_climbs_by_two() {
    assert_eq!((xp_next(0), xp_next(1), xp_next(5)), (3, 5, 13));
}
