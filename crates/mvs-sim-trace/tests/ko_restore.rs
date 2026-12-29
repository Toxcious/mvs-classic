//! MarkTeleportProjectile binds the fighter it sticks to, including a team mate.

use mvs_sim::chars::arya::knife::{attached_to, listed_knife};
use mvs_sim::fighter::control::pick_attack;
use mvs_sim::fighter::{FighterId, active_montage_name, actor_y, moves::recall_move};
use mvs_sim::input::{Btn, Dir, InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim_trace::harness::{self, Harness};

const SIDE: InputState = InputState { x: 1.0, special: true, ..NO_INPUT };

fn ring_out(h: &mut Harness, f: FighterId) {
    let y = actor_y(&h.w, f);
    let far = h.w.stage.blast_outer.right + 500.0;
    recall_move(&mut h.w, f, far, y);
    h.step(&[NO_INPUT; 4]);
    assert!(h.w.fighter(f).life.dead > 0.0);
}

/// OnExitedArena @493 destroys the dagger before the next input can choose the dash.
/// Arya still has her cooldown attack on that input.
#[test]
fn arya_cannot_dash_to_a_fighter_who_just_rang_out() {
    for team in [1, 0] {
        let player = |character: &str, team| MatchPlayer {
            character: Some(character.to_owned()),
            team: Some(team),
            ..MatchPlayer::default()
        };
        let setup = MatchSetup {
            team_style: TeamStyle::TwoVsTwo,
            players: vec![player("arya", 0), player("shaggy", team), player("batman", 1 - team), player("superman", 1)],
            rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
            ..MatchSetup::default()
        };
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        for _ in 0..150 {
            h.step(&[NO_INPUT; 4]);
        }
        let (arya, mark, other) = (h.fighter(0), h.fighter(1), h.fighter(3));
        for (f, x) in [(arya, -300.0), (mark, 200.0), (h.fighter(2), -1000.0), (other, 1000.0)] {
            let b = &mut h.w.fighter_mut(f).body;
            b.x = x;
            b.prev_x = x;
        }
        h.step(&[SIDE, NO_INPUT, NO_INPUT, NO_INPUT]);
        for _ in 0..60 {
            h.step(&[NO_INPUT; 4]);
        }
        let id = listed_knife(&h.w, arya).expect("live dagger");
        assert_eq!(attached_to(h.w.actors.projectiles.get(id).expect("dagger")), Some(mark));

        ring_out(&mut h, other);
        assert_eq!(listed_knife(&h.w, arya), Some(id));
        let dash = pick_attack(&mut h.w, arya, Btn::Special, Dir::Fwd, Dir::Fwd, None).expect("dagger dash");
        assert_eq!(h.w.names.str(dash.montage), "Arya_MoveToEnemy_montage");

        ring_out(&mut h, mark);
        h.step(&[SIDE, NO_INPUT, NO_INPUT, NO_INPUT]);
        let next = active_montage_name(&h.w, arya).expect("side special");
        assert_eq!(h.w.names.str(next), "Arya_Attack_Special_Forward_Montage2", "target team {team}");
        assert!(listed_knife(&h.w, arya).is_none());
    }
}
