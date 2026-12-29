//! Rick's PolymorphGrenade changes a wall jump's reach. Only the diagonal trace gives him a lateral push.

use mvs_sim::combat::buffs::spawn_buff;
use mvs_sim::fighter::{cap_half, cap_radius, moves, set_grounded};
use mvs_sim::input::NO_INPUT;
use mvs_sim::math::narrow;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

#[test]
fn enlarged_rick_pushes_off_when_the_diagonal_reaches_the_ledge() {
    let player = |name: &str| MatchPlayer { character: Some(name.to_owned()), bot: false, ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("rick"), player("shaggy")], ..MatchSetup::default() };
    for (depth, push) in [(0.5, 0.0), (1.0, 600.0)] {
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        for _ in 0..120 {
            h.step(&[NO_INPUT; 2]);
        }
        let f = h.fighter(0);
        set_grounded(&mut h.w, f, false);
        let height = cap_half(&h.w, f);
        let buff = h.w.lit("Buff_Enlarge_C");
        spawn_buff(&mut h.w, f, buff, 3.75, Some(1), Some(f), true, None).expect("Rick enlarges himself");
        assert!(cap_half(&h.w, f) > height);

        let right = narrow(h.w.stage.ground.right);
        let top = narrow(h.w.stage.ground.top);
        let reach = cap_radius(&h.w, f) + 30.0;
        let fi = h.w.fighter_mut(f);
        fi.body.facing_dir = -1.0;
        fi.body.x = right + reach + 5.0;
        fi.body.y = top - height * depth;
        assert!(!moves::try_wall_jump(&mut h.w, f), "beyond the enlarged reach");

        // BaseFighter @62087-62248. At one capsule half height below the ledge, the diagonal hits
        // the wall just below its lip. At half that depth only the horizontal trace hits (@63158).
        h.w.fighter_mut(f).body.x = right + reach - 10.0;
        assert!(moves::try_wall_jump(&mut h.w, f));
        let impulse = h.w.fighter(f).moves.net.as_ref().expect("wall jump impulse");
        assert!(impulse.vy > 0.0);
        assert_eq!(impulse.vx, push, "lateral push at depth {depth}");
    }
}
