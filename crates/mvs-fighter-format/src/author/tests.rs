//! Source-level invariants that the compiled simulation never sees.
use super::*;

fn inline(source: &str) -> Result<Table, String> {
    let main = Source { label: "fighter.toml".into(), text: source.to_string() };
    let (_, moves) = lower(main, source.parse().unwrap(), 0, None, true, false)?;
    Ok(moves.parse().unwrap())
}

#[test]
fn shared_parts_keep_order_and_local_overrides() {
    let out = inline(
        r#"
format=2
[hit_properties.light]
damage=4.25
angle=32
[cancel_groups]
escape=[{target="@dodge"}, {target="Tap"}]
[[moves]]
name="Tap"
hits=[{properties="light", angle=50}]
cancels=[{group="escape", window="active"}, {target="@jump"}]
"#,
    )
    .unwrap();
    let row = &out["moves"][0];
    assert_eq!(row["hits"][0]["damage"].as_str(), Some("4.25"));
    assert_eq!(row["hits"][0]["angle"].as_integer(), Some(50));
    assert_eq!(row["cancels"][0]["target"].as_str(), Some("@dodge"));
    assert_eq!(row["cancels"][1]["window"].as_str(), Some("active"));
    assert_eq!(row["cancels"][2]["target"].as_str(), Some("@jump"));
}

#[test]
fn relative_times_keep_units_and_reject_cycles() {
    let out = inline(
        r#"
format=2
[[moves]]
name="Tap"
windows={start_up=[0,5],active=["start_up.end","active.start+3"]}
frames="active.end+10"
[[moves]]
name="Hold"
windows={wind=["0ms","83.125ms"],active=["wind.end","wind.end+0.001ms"]}
"#,
    )
    .unwrap();
    assert_eq!(out["moves"][0]["frames"].as_integer(), Some(18));
    assert_eq!(out["moves"][1]["windows"]["active"][1].as_str(), Some("83.126ms"));
    let bad = inline("format=2\n[[moves]]\nname='Tap'\nwindows={wind=[0,'wind.end']}").unwrap_err();
    assert!(bad.contains("fighter.toml:4: window cycle"), "{bad}");
}

#[test]
fn bindings_preserve_slots_and_point_to_the_stale_name() {
    let source = "[script]\nmoves=[\n'Tap',\n'Burst'\n]";
    let files = [Source { label: "fighter.toml".into(), text: source.into() }];
    let bindings = source.parse::<Table>().unwrap()["script"]["moves"].clone();
    let rows = |s: &str| {
        let mut rows = Vec::new();
        collect(&mut s.parse::<Table>().unwrap(), "moves", 0, &files, &mut rows).unwrap();
        rows
    };
    let ordered =
        order(&files, "moves", rows("moves=[{name='Burst'},{name='Tap'}]"), Some(bindings.clone()), true).unwrap();
    assert_eq!(ordered[0].value["name"].as_str(), Some("Tap"));
    let err = order(&files, "moves", rows("moves=[{name='Tap'}]"), Some(bindings), true).err().unwrap();
    assert!(err.contains("fighter.toml:4:") && err.contains("Burst"), "{err}");
}

#[test]
fn unknown_references_and_unsupported_schema_fail_at_source() {
    for (field, expected) in [
        ("hits=[{properties='oops'}]", "unknown hit properties"),
        ("cancels=[{group='oops'}]", "unknown cancel group"),
        ("cancels=[{target='oops'}]", "unknown cancel target"),
    ] {
        let error = inline(&format!("format=2\n[[moves]]\nname='Tap'\n{field}")).unwrap_err();
        assert!(error.contains(&format!("fighter.toml:4: {expected}")), "{error}");
    }
    assert!(header_text("format=1").unwrap_err().contains("expected format = 2"));
    assert!(header_text("format=2\nrequires=[]").unwrap_err().contains("fighter.toml:2:"));
}

#[test]
fn discovery_defers_moves_and_never_coerces_nonfinite_values_to_null() {
    assert!(header_text("format=2\nmoves=42\n[hit_properties]\nlight=3").is_ok());
    assert!(header_text("format=2\nspeed=nan").unwrap_err().contains("fighter.toml:2:"));
}

#[test]
fn variant_only_accepts_the_authors_changes() {
    let text = "format=2\n[variant]\nbase='original'\n";
    let header: serde_json::Value = serde_json::from_slice(&header_text(text).unwrap()).unwrap();
    assert_eq!(header["variant"]["base"], "original");
    assert_eq!(header["moves"], false);
    for (field, value) in [("moves", "[]"), ("speed", "600"), ("simulation", "1"), ("script", "{}")] {
        let bad = text.replace("[variant]", &format!("{field}={value}\n[variant]"));
        let why = header_text(&bad).unwrap_err();
        assert!(why.contains(field) && why.contains("variant"), "{why}");
    }
}

#[test]
fn simulation_owns_the_gameplay_fields() {
    let text = "format=2\nid='mod.test.full'\nversion=1\nname='Test'\nsimulation=1\n";
    let value: serde_json::Value = serde_json::from_slice(&header_text(text).unwrap()).unwrap();
    assert_eq!(value["simulation"], 1);
    assert_eq!(value["moves"], false);
    assert!(inline(text).unwrap().is_empty());
    for version in ["2", "1.0", "true", "'../other.json'"] {
        assert!(header_text(&format!("format=2\nsimulation={version}")).unwrap_err().contains("simulation = 1"));
    }
    for field in ["moves", "helpers", "timelines", "guards", "speed", "state", "effects", "rig", "bindings", "samples"]
    {
        let err = header_text(&format!("{text}{field}=[]")).unwrap_err();
        assert!(err.contains(field) && err.contains("simulation"), "{err}");
    }
}

#[test]
fn simulation_keeps_attack_bindings_in_the_header_and_checks_the_same_wasm_signature() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters/spark/fighter.toml");
    let source = format!("simulation=1\npresentation=1\n{}", fs::read_to_string(&path).unwrap());
    let main = Source { label: "fighter.toml".into(), text: source.clone() };
    let (manifest, moves) = lower(main, source.parse().unwrap(), 0, None, true, false).unwrap();
    assert_eq!(header_text(&source).unwrap(), manifest);
    assert!(moves.is_empty());
    let value: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
    assert_eq!(value["moves"], false);
    assert_eq!(value["script"]["moves"], serde_json::json!(["Tap", "Burst"]));
    assert_eq!(value["script"]["meter"]["word"], 17);
    let names = serde_json::from_value(value["bindings"].clone()).unwrap();
    let guest = script(&path).unwrap();
    crate::check_names(&path, &guest, &names).unwrap();
    let stale = source.replace("\"Tap\", \"Burst\"", "\"Burst\", \"Tap\"");
    let value: serde_json::Value = serde_json::from_slice(&header_text(&stale).unwrap()).unwrap();
    let names = serde_json::from_value(value["bindings"].clone()).unwrap();
    assert!(crate::check_names(&path, &guest, &names).unwrap_err().contains("script.moves"));
}

#[test]
fn simulation_scripts_need_no_moves_and_reject_short_bindings() {
    let text = "format=2\nsimulation=1\n[script]\nabi=1\nwords=['count']\nreset='stock'\n";
    let value: serde_json::Value = serde_json::from_slice(&header_text(text).unwrap()).unwrap();
    assert!(value["script"].get("moves").is_none());
    assert_eq!(value["bindings"], serde_json::json!({"words": "words=count,"}));
    assert!(inline(text).unwrap().is_empty());
    assert!(header_text("format=2\nsimulation=1\nscript=[]").unwrap_err().contains("[script]"));
    assert!(header_text(&text.replace("abi=1", "abi=2")).unwrap_err().contains("script.abi"));
    assert!(header_text(&text.replace("stock", "never")).unwrap_err().contains("script.reset"));
    for key in ["helpers", "timelines"] {
        let err = header_text(&format!("{text}{key}=[]")).unwrap_err();
        assert!(err.contains(&format!("script.{key}")) && err.contains("simulation"), "{err}");
    }
    for bad in ["false", "[1]", "['']", "['Tap','Tap']", "['A,B']", r#"["A\rB"]"#] {
        let err = header_text(&format!("{text}moves={bad}")).unwrap_err();
        assert!(err.contains("fighter.toml:7:"), "{err}");
    }
}

#[test]
fn presentation_requires_full_simulation_and_a_supported_version() {
    let source = "format=2\nsimulation=1\npresentation=1";
    assert!(header_text(source).is_ok());
    assert!(header_text("format=2\npresentation=1").unwrap_err().contains("requires simulation"));
    for version in ["0", "2", "true", "'../path'"] {
        let s = format!("format=2\nsimulation=1\npresentation={version}");
        assert!(header_text(&s).unwrap_err().contains("expected presentation = 1"));
    }
}

#[test]
fn simulation_siblings_are_bounded_and_deferred() {
    let dir = std::env::temp_dir().join(format!("mvs-simulation-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("fighter.toml");
    let json = dir.join("simulation.json");
    let samples = dir.join("samples.bin");
    fs::write(&file, "format=2\nsimulation=1").unwrap();
    let (manifest, moves) = load(&file).unwrap();
    assert_eq!(header(&file).unwrap(), manifest);
    assert!(moves.is_empty());
    let wasm = dir.join("fighter.wasm");
    assert!(script(&file).unwrap_err().contains("fighter.wasm"));
    fs::create_dir(&wasm).unwrap();
    assert!(script(&file).unwrap_err().contains("regular file"));
    fs::remove_dir(&wasm).unwrap();
    fs::File::create(&wasm).unwrap().set_len((1 << 20) + 1).unwrap();
    assert!(script(&file).unwrap_err().contains("1 MiB"));
    fs::remove_file(wasm).unwrap();
    assert!(simulation(&file).unwrap_err().contains("simulation.json"));
    fs::File::create(&json).unwrap().set_len((12 << 20) + 1).unwrap();
    assert!(simulation(&file).unwrap_err().contains("12 MiB"));
    fs::write(&json, "{}\n").unwrap();
    fs::create_dir(&samples).unwrap();
    assert!(simulation(&file).unwrap_err().contains("regular file"));
    fs::remove_dir(&samples).unwrap();
    fs::File::create(&samples).unwrap().set_len((112 << 20) + 1).unwrap();
    assert!(simulation(&file).unwrap_err().contains("112 MiB"));
    fs::write(&samples, [0, 0, 0, 128]).unwrap();
    assert_eq!(simulation(&file).unwrap(), (b"{}".to_vec(), vec![0, 0, 0, 128]));
    let view = dir.join("presentation.json");
    assert!(presentation(&file).unwrap_err().contains("presentation.json"));
    fs::write(&view, []).unwrap();
    assert!(presentation(&file).is_err());
    fs::write(&view, b"{}\n").unwrap();
    assert_eq!(presentation(&file).unwrap(), b"{}");
    fs::File::create(&view).unwrap().set_len(2 * 1024 * 1024 + 1).unwrap();
    assert!(presentation(&file).unwrap_err().contains("2 MiB"));
    fs::remove_file(view).unwrap();
    let game = dir.join("gameplay");
    fs::create_dir(&game).unwrap();
    let map = dir.join("files.toml");
    fs::write(&map, "'simulation.json'='gameplay/data.json'\n'samples.bin'='gameplay/tracks.bin'").unwrap();
    assert!(simulation(&file).is_err());
    fs::rename(&json, game.join("data.json")).unwrap();
    fs::rename(&samples, game.join("tracks.bin")).unwrap();
    assert_eq!(simulation(&file).unwrap(), (b"{}".to_vec(), vec![0, 0, 0, 128]));
    fs::rename(game.join("data.json"), &json).unwrap();
    fs::rename(game.join("tracks.bin"), &samples).unwrap();
    fs::remove_dir(&game).unwrap();
    fs::remove_file(map).unwrap();
    let moves = dir.join("moves");
    fs::create_dir(&moves).unwrap();
    assert!(load(&file).unwrap_err().contains("moves directory"));
    fs::remove_dir(moves).unwrap();
    for p in [file, json, samples] {
        fs::remove_file(p).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn script_order_applies_to_helpers_tracks_and_forms() {
    let source = r#"
format=2
helpers = [{name="First",tag="A"}, {name="Next",tag="B"}]
timelines = [{name="Slow",tag="A"}, {name="Stop",tag="B"}]
moves = [{name="Tap"}]
[script]
words = ["meter"]
moves = ["Tap"]
helpers = ["Next","First"]
timelines = ["Stop","Slow"]
forms = [{name="Tall",scale=1.5},{name="Short",scale=1.0}]
form_order = ["Short","Tall"]
"#;
    let out = inline(source).unwrap();
    for field in ["timelines", "helpers"] {
        assert_eq!(out[field][0]["tag"].as_str(), Some("B"));
        assert!(out[field][0].get("name").is_none());
    }
    let json: serde_json::Value = serde_json::from_slice(&header_text(source).unwrap()).unwrap();
    assert_eq!(json["script"]["forms"][0]["scale"], 1.0);
    assert!(json["script"].get("moves").is_none());
}

#[test]
fn split_sources_resolve_by_name_and_discover_without_reading_fragments() {
    let root = std::env::temp_dir().join(format!("mvs-format-test-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let main = root.join("fighter.toml");
    let moves = root.join("moves");
    fs::create_dir(&moves).unwrap();
    let left = moves.join("a.toml");
    let right = moves.join("z.toml");
    let source = "format=2\n[script]\nwords=['gain']\nmoves=['Tap','Burst']";
    fs::write(&main, source).unwrap();
    fs::write(&left, "[effects]\n[[moves]]\nname='Burst'").unwrap();
    fs::write(&right, ";").unwrap();
    let discovered = header(&main).unwrap();
    assert_eq!(discovered, header_text(source).unwrap());
    assert!(load(&main).unwrap_err().contains("moves/z.toml:1:"));
    fs::write(&right, "[effects]\n[[moves]]\nname='Tap'").unwrap();
    assert!(load(&main).unwrap_err().contains("moves/z.toml:1: effects already declared"));
    fs::write(&right, "[air_specials]\n[[moves]]\nname='Tap'").unwrap();
    let (header, moves_text) = load(&main).unwrap();
    fs::remove_file(main).unwrap();
    fs::remove_file(left).unwrap();
    fs::remove_file(right).unwrap();
    fs::remove_dir(moves).unwrap();
    fs::remove_dir(root).unwrap();
    let out = moves_text.parse::<Table>().unwrap();
    assert_eq!(header, discovered);
    assert!(out.contains_key("effects") && out.contains_key("air_specials"));
    assert_eq!(out["moves"][0]["name"].as_str(), Some("Tap"));
}

#[test]
fn spark_reordering_keeps_the_module_contract() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters/spark/fighter.toml");
    let header = fs::read_to_string(&path).unwrap();
    let moves = fs::read_to_string(path.parent().unwrap().join("moves/main.toml")).unwrap();
    let (tap, burst) = moves.split_at(moves.rfind("[[moves]]").unwrap());
    assert_eq!(
        inline(&format!("{header}\n{tap}\n{burst}")).unwrap(),
        inline(&format!("{header}\n{burst}\n{tap}")).unwrap()
    );
    let renamed = inline(&format!("{header}\n{tap}\n{}", burst.replace("Burst", "Other"))).unwrap_err();
    let line = header.lines().position(|s| s.starts_with("moves =")).unwrap() + 1;
    assert!(renamed.contains(&format!("fighter.toml:{line}:")) && renamed.contains("Burst"), "{renamed}");
    let guest = fs::read(path.with_extension("wasm")).unwrap();
    let fields: serde_json::Value = serde_json::from_slice(&super::header(&path).unwrap()).unwrap();
    let mut names = serde_json::from_value(fields["bindings"].clone()).unwrap();
    crate::check_names(&path, &guest, &names).unwrap();
    names.insert("moves".into(), "moves=Burst,Tap,".into());
    let err = crate::check_names(&path, &guest, &names).unwrap_err();
    assert!(err.contains(&format!("fighter.toml:{line}:")) && err.contains("script.moves"), "{err}");
}
