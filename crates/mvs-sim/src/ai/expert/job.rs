//! A decision as a resumable job: made from the world of tick `t`, advanced by each think from `t` on by at most
//! [`STEPS_PER_THINK`] simulated ticks, so it is done by the think of `t + REACTION - 1` and no think carries the
//! whole budget. The job holds everything it reads (its worlds, its trees, the plans queued over its delay, its
//! random stream), so it runs on a worker thread as well as inline (`worker`); how far each think takes it is a count of
//! ticks, never a clock.

use super::plan::{self, Plan, Queued};
use super::score;
use super::{BUDGET, HORIZON, Lead, MAX_CANDIDATES, REACTION, copy_bot, copy_bots, copy_world, queued_input, step};
use super::{actions, features};
use crate::Real;
use crate::ai::bt::BtBot;
use crate::fighter::FighterId;
use crate::input::InputState;
use crate::math;
use crate::rng::Rng;
use crate::world::World;

/// The simulated ticks a think advances a job by: the budget spread over the reaction delay.
pub const STEPS_PER_THINK: i32 = (BUDGET + REACTION - 1) / REACTION;
/// Up to this many points are added to each candidate's score from the job's random stream, so near-equal
/// candidates are picked at random and the bot cannot be farmed by one fixed answer.
const TIE_NOISE: Real = 1.0;
/// Off the stage the tie noise is wider, so near-equal routes back vary from one recovery to the next (a route that
/// loses a stock is far outside it).
const RECOVER_NOISE: Real = 4.0;
/// A candidate's score under two guesses: this much of the worse and the rest of the better.
const WORSE: Real = 1.0;
/// The attacker guess is played where it can matter: the bot off stage or in hitstun, or the target within this.
const ATTACK_GUESS_X: Real = 700.0;
const ATTACK_GUESS_Y: Real = 500.0;

/// The worse guess counts in full, so the first score plus the exact
/// tie noise is an upper bound. Ties keep the earlier plan. The teacher
/// needs the actual scores even for plans that cannot win.
fn can_skip_attacker(first: Real, noise: Real, best: Option<(Real, Plan)>, all_scores: bool) -> bool {
    WORSE == 1.0 && !all_scores && best.is_some_and(|(score, _)| first + noise <= score)
}

#[test]
fn the_bound_includes_the_tie_draw_and_preserves_teacher_scores() {
    let best = Some((10., Plan::Tree { len: 1 }));
    assert!(!can_skip_attacker(8., 1., None, false));
    assert!(can_skip_attacker(8., 1., best, false));
    assert!(can_skip_attacker(9., 1., best, false));
    assert!(!can_skip_attacker(9., 1.25, best, false));
    assert!(!can_skip_attacker(8., 1., best, true));
    assert!(!can_skip_attacker(Real::NAN, 1., best, false));
}

/// Where a job is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    /// The delay's tick `t + k` comes next.
    Delay {
        k: i32,
    },
    /// Candidate `c`'s tick `k` comes next.
    Candidate {
        c: usize,
        /// The guess: 0 the Hard trees, 1 the attacker.
        g: i32,
        k: i32,
    },
    Done,
}

/// A decision under way.
#[derive(Clone)]
pub struct Job {
    /// The tick the decision is made from and the bot's fighter.
    pub t: i32,
    me: Option<FighterId>,
    phase: Phase,
    /// The plans queued over the delay, as they were at `t`.
    queue: Vec<Queued>,
    /// The inputs of tick `t` (the bot's and the stand-ins').
    first: Vec<InputState>,
    /// `world`: the world the job steps; `base`: the world at the plan's first tick, each candidate's start.
    world: Option<World>,
    base: Option<World>,
    /// The trees of the run that steps, and at `base`.
    mine: Option<BtBot>,
    others: Vec<Option<BtBot>>,
    base_mine: Option<BtBot>,
    base_others: Vec<Option<BtBot>>,
    cands: Vec<Plan>,
    inputs: Vec<InputState>,
    before: score::Before,
    best: Option<(Real, Plan)>,
    pub rng: Rng,
    /// Who picks the candidates.
    lead: Lead,
    /// The simulated ticks a think advances the job by.
    limit: i32,
    /// The teacher's exact candidate scores, without tie noise.
    pub scores: Vec<Real>,
    /// Set: at the base, the job is copied into `taught` for the teacher (`Expert::teach`).
    teach: bool,
    pub taught: Option<Box<Job>>,
    /// The network's input and outputs at the base (net-led), and its scratch.
    pub features: Vec<Real>,
    net_out: Vec<Real>,
    net_scratch: Vec<Real>,
    /// The view at the base.
    pub view: Option<plan::View>,
    /// The guesses this decision plays (1 or 2) and the candidate's score under the first.
    guesses: i32,
    first_score: Real,
    /// The rollout's bot pressed an attack in the air with its target out of reach.
    far: bool,
    /// A test's seam (`Expert::fail_decisions`): the job panics at its next advance.
    pub boom: bool,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job").field("t", &self.t).field("phase", &self.phase).finish_non_exhaustive()
    }
}

impl Job {
    pub fn new() -> Job {
        Job {
            t: 0,
            me: None,
            phase: Phase::Done,
            queue: Vec::new(),
            first: Vec::new(),
            world: None,
            base: None,
            mine: None,
            others: Vec::new(),
            base_mine: None,
            base_others: Vec::new(),
            cands: Vec::new(),
            inputs: Vec::new(),
            before: score::Before::default(),
            best: None,
            rng: Rng::new(0),
            lead: Lead::Shortlist,
            limit: STEPS_PER_THINK,
            scores: Vec::new(),
            teach: false,
            taught: None,
            features: Vec::new(),
            net_out: Vec::new(),
            net_scratch: Vec::new(),
            view: None,
            guesses: 1,
            first_score: 0.0,
            far: false,
            boom: false,
        }
    }

    /// The job made again for a decision at tick `t` (its memory reused): `w` the world of `t` with the stand-ins'
    /// thinks of `t` made, `first` the inputs of `t` by slot, `bot` the bot's tree after its think of `t`.
    #[allow(clippy::too_many_arguments)] // the decision's whole input, taken once
    pub fn start(
        &mut self,
        t: i32,
        slot: usize,
        w: &World,
        first: &[InputState],
        bot: &BtBot,
        stand_ins: &[Option<BtBot>],
        queue: &[Queued],
        rng: &Rng,
        lead: &Lead,
        teach: bool,
    ) {
        self.t = t;
        self.me = Some(super::fighter_at(w, slot).expect("the bot's slot"));
        self.phase = Phase::Delay { k: 0 };
        self.queue.clear();
        self.queue.extend_from_slice(queue);
        self.first.clear();
        self.first.extend_from_slice(first);
        copy_world(&mut self.world, w);
        copy_bot(&mut self.mine, Some(bot));
        copy_bots(&mut self.others, stand_ins);
        self.best = None;
        self.rng = Rng::new(rng.s);
        self.lead.clone_from(lead);
        self.limit = STEPS_PER_THINK;
        self.scores.clear();
        self.teach = teach;
        self.taught = None;
        self.view = None;
    }

    /// The job's candidates from the base on made every action of the list (`actions::ACTIONS`), each played once
    /// (an action whose plan another before it has is not played again), with no budget: the teacher's run. Called
    /// on a job copied at its base (`taught`); `run` then plays it to its end.
    pub fn teach_all(&mut self) {
        let v = self.view.expect("at the base");
        actions::plans(v.t, v.s, &mut self.cands);
        let mut distinct: Vec<Plan> = Vec::with_capacity(self.cands.len());
        for p in &self.cands {
            if !distinct.contains(p) {
                distinct.push(*p);
            }
        }
        self.cands = distinct;
        self.scores.clear();
        self.limit = i32::MAX;
        self.teach = false;
        self.best = None;
    }

    /// The hand-made shortlist at the base into `out`.
    pub fn shortlist_at_base(&self, out: &mut Vec<Plan>) {
        plan::shortlist(self.base.as_ref().expect("at the base"), self.me.expect("started"), MAX_CANDIDATES, out);
    }

    /// The candidates played (`teach_all`'s distinct plans, or the decision's).
    pub fn cands(&self) -> &[Plan] {
        &self.cands
    }

    /// Advanced to its end with no budget.
    pub fn run(&mut self) {
        self.limit = i32::MAX;
        self.advance_inner(true);
    }

    pub fn done(&self) -> bool {
        self.phase == Phase::Done
    }

    /// The decision, once done.
    pub fn plan(&self) -> Plan {
        self.best.map_or(Plan::Tree { len: 1 }, |(_, p)| p)
    }

    /// One think's share: at most [`STEPS_PER_THINK`] simulated ticks. The steps that cost no tick (the base kept, a
    /// candidate scored) are taken past the share, so a whole budget ends within `REACTION` thinks.
    pub fn advance(&mut self) {
        self.advance_inner(false);
    }

    fn advance_inner(&mut self, all_scores: bool) {
        assert!(!self.boom, "a test's look-ahead failure");
        let mut steps = 0;
        loop {
            match self.phase {
                Phase::Done => return,
                Phase::Delay { k } => {
                    let w = self.world.as_mut().expect("started");
                    if k >= REACTION || w.flow.match_over {
                        self.at_base();
                        continue;
                    }
                    if steps >= self.limit {
                        return;
                    }
                    if k == 0 {
                        super::step_by_fighter(w, &self.first);
                    } else {
                        let mine = self.mine.as_mut().expect("started");
                        let tree = mine.think_tree(w, self.me.expect("started"));
                        let input = queued_input(&self.queue, self.t + k, tree, w, self.me.expect("started"));
                        step(w, self.me.expect("started"), input, &mut self.others, &mut self.inputs, None);
                    }
                    steps += 1;
                    self.phase = Phase::Delay { k: k + 1 };
                }
                Phase::Candidate { c, g, k } => {
                    let w = self.world.as_mut().expect("started");
                    if k >= HORIZON || w.flow.match_over {
                        let raw = score::score(w, &self.before, self.me.expect("started"), self.far);
                        self.far = false;
                        // Peek without advancing the stream until this candidate
                        // finishes. Each plan consumes exactly one draw either way.
                        let off = self.view.is_some_and(|v| v.situation == plan::Situation::OffStage);
                        let mut rng = self.rng.clone();
                        let noise = rng.next() * if off { RECOVER_NOISE } else { TIE_NOISE };
                        let next = if g + 1 < self.guesses && !can_skip_attacker(raw, noise, self.best, all_scores) {
                            self.first_score = raw;
                            Phase::Candidate { c, g: g + 1, k: 0 }
                        } else {
                            let s = if g == 0 {
                                raw
                            } else {
                                let (lo, hi) = (math::min(self.first_score, raw), math::max(self.first_score, raw));
                                WORSE * lo + (1.0 - WORSE) * hi
                            };
                            if all_scores {
                                self.scores.push(s);
                            }
                            self.rng = rng;
                            let s = s + noise;
                            if self.best.is_none_or(|(b, _)| s > b) {
                                self.best = Some((s, self.cands[c]));
                            }
                            if c + 1 < self.cands.len() {
                                Phase::Candidate { c: c + 1, g: 0, k: 0 }
                            } else {
                                Phase::Done
                            }
                        };
                        if next != Phase::Done {
                            copy_world(&mut self.world, self.base.as_ref().expect("the base"));
                            copy_bot(&mut self.mine, self.base_mine.as_ref());
                            copy_bots(&mut self.others, &self.base_others);
                        }
                        self.phase = next;
                        continue;
                    }
                    if steps >= self.limit {
                        return;
                    }
                    let mine = self.mine.as_mut().expect("started");
                    let tree = mine.think_tree(w, self.me.expect("started"));
                    let me = self.me.expect("started");
                    let chase = if matches!(self.cands[c], Plan::Chase { .. }) {
                        plan::chase(w, me, k)
                    } else {
                        InputState::default()
                    };
                    let input = self.cands[c].input(k, tree, chase);
                    self.far |= input.attack && plan::air_out_of_reach(w, me);
                    step(w, me, input, &mut self.others, &mut self.inputs, (g == 1).then_some(k));
                    steps += 1;
                    self.phase = Phase::Candidate { c, g, k: k + 1 };
                }
            }
        }
    }

    /// The delay is stepped: the world and the trees kept as every candidate's start, the shortlist made.
    fn at_base(&mut self) {
        let w = self.world.as_ref().expect("started");
        copy_world(&mut self.base, w);
        copy_bot(&mut self.base_mine, self.mine.as_ref());
        copy_bots(&mut self.base_others, &self.others);
        let me = self.me.expect("started");
        let v = plan::view(w, me);
        self.view = Some(v);
        if self.teach || matches!(self.lead, Lead::Net(_)) {
            features::features(w, me, &v, &mut self.features);
        }
        match &self.lead {
            Lead::Shortlist => plan::shortlist(w, me, MAX_CANDIDATES, &mut self.cands),
            Lead::Net(net) => {
                net.run(&self.features, &mut self.net_out, &mut self.net_scratch);
                net_shortlist(&self.net_out, v.t, v.s, MAX_CANDIDATES, &mut self.cands);
            }
        }
        self.before.take(w);
        let near = v.target.is_some_and(|e| {
            let (o, m) = (&w.fighter(e).body, &w.fighter(me).body);
            (o.x - m.x).abs() < ATTACK_GUESS_X && (o.y - m.y).abs() < ATTACK_GUESS_Y
        });
        let danger = matches!(v.situation, plan::Situation::OffStage | plan::Situation::Hitstun);
        self.guesses = if near || danger { super::GUESSES } else { 1 };
        self.far = false;
        self.phase = Phase::Candidate { c: 0, g: 0, k: 0 };
        if self.teach {
            let mut t = Box::new(self.clone());
            t.teach = false;
            self.taught = Some(t);
        }
    }
}

/// The network-led shortlist into `out` (cleared first): "what the tree does" first, then the actions the network
/// (`scores`, by action) rates best, best first (the lower index on a tie), each plan once, at most `max` in all.
pub fn net_shortlist(scores: &[Real], t: Real, s: Real, max: usize, out: &mut Vec<Plan>) {
    out.clear();
    let tree = actions::plan_of(actions::Action::Tree, t, s);
    out.push(tree);
    let mut order: Vec<usize> = (0..actions::COUNT.min(scores.len())).collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    for i in order {
        if out.len() >= max {
            break;
        }
        let p = actions::plan_of(actions::ACTIONS[i], t, s);
        if !out.contains(&p) {
            out.push(p);
        }
    }
}

/// Force both guesses on the same position, including candidates the first
/// guess rules out. The teacher also needs a score for every losing plan.
#[test]
fn skipping_losing_guesses_preserves_the_plan_and_random_stream() {
    use crate::setup::{MatchPlayer, MatchSetup, TeamStyle};
    use std::sync::Arc;
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no developer store: skipped");
        return;
    };
    let data = Arc::new(mvs_data::GameData::load(&store, &["shaggy"], "treehouse").unwrap());
    let trees = Arc::new(data.bot_trees.clone());
    let players = (0..2)
        .map(|team| MatchPlayer { character: Some("shaggy".into()), team: Some(team), ..Default::default() })
        .collect();
    let setup = MatchSetup { team_style: TeamStyle::OneVsOne, players, ..Default::default() };
    let mut world = World::new(data, 77, &setup).unwrap();
    world.bot_trees = Some(trees.clone());
    let bot = BtBot::match_bot(5, &trees, 3);
    let others = [None, Some(BtBot::match_bot(6, &trees, 3))];
    let mut job = Job::new();
    job.start(0, 0, &world, &[InputState::default(); 2], &bot, &others, &[], &Rng::new(1), &Lead::Shortlist, false);
    job.at_base();
    job.guesses = 2;
    let mut saved = false;
    for seed in 1..=4 {
        let mut fast = job.clone();
        fast.rng = Rng::new(seed);
        let mut full = fast.clone();
        full.run();
        assert_eq!(full.scores.len(), full.cands.len());
        let mut shares = 0;
        while !fast.done() {
            fast.advance();
            shares += 1;
            assert!(shares <= REACTION);
        }
        assert_eq!(fast.plan(), full.plan());
        assert_eq!(fast.rng, full.rng);
        saved |= shares * STEPS_PER_THINK < 2 * HORIZON * i32::try_from(full.cands.len()).unwrap();
    }
    assert!(saved);
}
