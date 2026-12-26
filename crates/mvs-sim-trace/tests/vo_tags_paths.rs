//! Comp_Actor_VO's VO_TagContainer (`fighter/match_side.rs` set_attack_vo_tags / set_help_vo_tags /
//! vo_tags_latent): the tag a hit puts in, the 1 s RetriggerableDelay that takes it out, and the pick it moves.

use mvs_sim::fighter::match_side;
use mvs_sim_trace::harness;

/// The first hit of bot-ffa-a that puts a tag in with one victim: the tag is that victim's, a later hit of the same
/// attacker sets the delay back, and the tags are out 1 s after the last.
#[test]
fn a_hit_puts_the_victims_enemy_tag_in_for_one_second() {
    let Some(mut h) = harness::at_baseline("bot-ffa-a", 0) else { return };
    let all: Vec<_> = (0..h.w.players.len()).map(|i| h.fighter(i)).collect();
    let damage = |h: &harness::Harness| all.iter().map(|&f| h.w.fighter(f).stats.damage).collect::<Vec<_>>();
    let (attacker, tag) = loop {
        let was = damage(&h);
        let idle: Vec<_> = all.iter().copied().filter(|&f| h.w.fighter(f).vo.vo_tags.is_empty()).collect();
        h.step_recorded();
        let now = damage(&h);
        let hurt: Vec<_> = (0..all.len()).filter(|&i| now[i] > was[i]).map(|i| all[i]).collect();
        let hit = idle.into_iter().find(|&f| !h.w.fighter(f).vo.vo_tags.is_empty());
        if let (Some(f), &[victim]) = (hit, &hurt[..]) {
            break (f, match_side::vo_tag_enemy(&h.w, victim).to_owned());
        }
    };
    assert_eq!(h.w.fighter(attacker).vo.vo_tags, vec![tag]);
    let mut last_hit = h.frame_index();
    loop {
        let was = h.w.fighter(attacker).vo.vo_enemy_delay;
        h.step_recorded();
        let vo = &h.w.fighter(attacker).vo;
        if vo.vo_enemy_delay > was {
            last_hit = h.frame_index();
        }
        if vo.vo_tags.is_empty() {
            break;
        }
        assert!(h.frame_index() - last_hit < 60, "the tag never went out: {:?}", vo.vo_tags);
    }
    // FDelayAction 1.0 on fround(1/60) steps, the hit's frame counted.
    assert_eq!(h.frame_index() - last_hit, 60 - 1);
}

/// No trace match is known to reach SetHelpVOTags with a VO post inside its second: the help tag goes in, a second
/// call retriggers the delay, and the "friend" tag goes out 1 s after the last.
#[test]
fn a_hit_on_an_ally_puts_its_friend_tag_in_and_retriggers() {
    let Some(mut h) = harness::at_baseline("bot-ffa-a", 100) else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    match_side::set_help_vo_tags(&mut h.w, a, b);
    let tag = h.w.fighter(a).vo.vo_tags.clone();
    eprintln!("help tag {tag:?}");
    assert_eq!(tag.len(), 1);
    for _ in 0..30 {
        h.step_recorded();
    }
    match_side::set_help_vo_tags(&mut h.w, a, b);
    assert_eq!(h.w.fighter(a).vo.vo_tags, tag, "AddUnique: no second copy");
    let mut n = 0;
    while !h.w.fighter(a).vo.vo_tags.is_empty() {
        h.step_recorded();
        n += 1;
        assert!(n < 120, "the friend tag never went out");
    }
    // Set outside a step here, so the first count is the next step's: 60 steps.
    assert_eq!(n, 60);
}
