//! A switch must process simultaneous hits once and remain open while the rebuild area is occupied.

use super::*;
use mvs_script::{Budget, Interface, WorldCommand, WorldView, compile_world};

#[test]
fn switchyard_uses_the_moving_support_and_waits_for_clearance() {
    let program = compile_world(switchyard_script(), Interface::Stage).unwrap();
    let mut words = vec![0; 1024];
    let mut view = WorldView {
        objects: vec![[0; 8]; switchyard().objects.len()],
        events: vec![[3, 3, 0, 0, 0, 0, 0, 0], [3, 3, 1, 0, 0, 0, 0, 0]],
        ..WorldView::default()
    };
    let mut poses = Vec::new();
    let mut signals = Vec::new();
    let mut phases = Vec::new();
    for tick in 1..=270 {
        view.tick = tick;
        view.objects[0][6] = i32::from(tick < 255);
        for command in program.tick(&view, &mut words, &mut Budget::default()).unwrap() {
            match command {
                WorldCommand::Phase(p) => {
                    view.phase = p;
                    phases.push(p);
                }
                WorldCommand::Signal(n) => signals.push(n),
                WorldCommand::Rotate { object: 0, centidegrees } => poses.push(centidegrees),
                WorldCommand::Enable { object: 0, active: true } => assert_eq!(tick, 255),
                WorldCommand::Enable { object: 4, active: true } => panic!("a hazard with hazards off"),
                _ => {}
            }
        }
        view.events.clear();
    }
    assert!(poses.contains(&4500));
    assert_eq!(phases, [1, 2, 3, 0]);
    assert_eq!(signals, [1, 2, 3]);
    view.hazards = true;
    view.tick = 360;
    let sweep = program.tick(&view, &mut words, &mut Budget::default()).unwrap();
    assert!(sweep.contains(&WorldCommand::Signal(4)));
    assert!(sweep.contains(&WorldCommand::Enable { object: 4, active: true }));
}

#[test]
fn malformed_rules_and_conflicting_terrain_are_rejected_at_load() {
    let layout = crate::Layout::read(crate::SHIPPED_FILES[0]).unwrap();
    let mut logic = Logic {
        objects: vec![Object { name: "door".into(), zone: Some([10, 20, 30, 40]), ..Default::default() }],
        rules: vec![],
    };
    logic.rules.push(Rule {
        when: Trigger::Enter,
        source: Some("door".into()),
        phase: None,
        actions: vec![Action::Timer { object: "door".into(), ticks: 60 }],
    });
    assert!(logic.validate(&layout).is_ok());
    logic.rules[0].when = Trigger::Broken;
    assert!(logic.validate(&layout).is_err(), "an indestructible door can never break");
    logic.rules[0].when = Trigger::Enter;
    logic.rules[0].source = Some("missing".into());
    assert!(logic.validate(&layout).is_err());
    logic.rules[0].source = Some("door".into());
    logic.objects[0].solid = Some(999);
    assert!(logic.validate(&layout).is_err());
    logic.objects[0].solid = None;
    logic.objects[0].effect = Some(Effect::Damage { damage: 1, knockback: 50, direction: [0, 1] });
    assert!(logic.validate(&layout).is_err(), "only hazard objects can inflict damage");
    logic.objects[0].hazard = true;
    assert!(logic.validate(&layout).is_ok());
    logic.objects.push(logic.objects[0].clone());
    assert!(logic.validate(&layout).is_err(), "names must be unique");
}
