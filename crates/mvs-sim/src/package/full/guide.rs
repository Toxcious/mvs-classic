//! Compile the public role declarations and exercise the callback as written.
use super::{decisions::Rules, objects::Objects};
use mvs_script::{Budget, Phase, View};
use serde::Deserialize;

#[derive(Deserialize)]
struct Example {
    objects: Objects,
    decisions: Rules,
}

fn block<'a>(doc: &'a str, lang: &str) -> &'a str {
    doc.split_once(lang).unwrap().1.split_once("```").unwrap().0
}

#[test]
fn actor_guide_binds_both_demo_roles_and_chooses_one_action() {
    let doc = include_str!("../../../../../docs/fighter-format/actors.md");
    let source = block(doc, "```json");
    let sample: Example = serde_json::from_str(source).unwrap();
    let mut data = crate::package::body("mod.test.guide", Default::default());
    sample.objects.install(&mut data).unwrap();
    sample.decisions.install(&mut data).unwrap();
    let excerpt = block(doc, "```wat");
    let module = wat::parse_str(format!(
        r#"(module {excerpt}
        (memory (export "memory") 1 1)
        (func (export "before_control"))
        (func (export "hit_given") (param f32)))"#
    ))
    .unwrap();
    let program = mvs_script::compile(&module).unwrap();
    for (role, kind, word, want) in [(0, 9, 0, Some(0)), (1, 3, 0, Some(0)), (1, 3, 1, Some(1)), (1, 9, 1, None)] {
        let phase = Phase::Actor { role, kind, slot: 0, generation: 0 };
        let mut fields = [0; 32];
        fields[12] = word;
        let view = View { actor: Some(fields), ..Default::default() };
        let commands = program.with_view(0, phase, &mut [], &mut Budget::default(), &mut [], (None, view)).unwrap();
        assert_eq!(commands.act, want);
    }
}
