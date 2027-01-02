use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use rhai::Dynamic;
use serde_json::json;

use super::api::{function_name, Kind, EXPOSED, INDEX, OPERATORS};
use super::{convert, run, signatures, Clock, Limits, Request, Session, DEFAULT_TIMEOUT};
use crate::commands::output::{
    Artifact, Frontend, MediaType, Outcome, Product, ScratchDir, Target,
};
use crate::commands::tools;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/two-resistors");
const SHEETS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/small-schematic"
);
const FIELDS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fields");
/// A board with its schematic, which has a sub-sheet.
const PROJECT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crosscheck");
const PAGES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/user-guide/scripting-api"
);

fn board() -> ScratchDir {
    copy_of(FIXTURE)
}

/// Its via has 0.08 mm of copper around the hole. JLCPCB wants 0.10 mm.
fn board_with_a_thin_via() -> ScratchDir {
    let dir = board();
    let path = dir.join("board.kicad_pcb");
    let text = std::fs::read_to_string(&path).unwrap();
    let old = "(via (at 26 22) (size 0.6)";
    assert!(text.contains(old));
    std::fs::write(&path, text.replace(old, "(via (at 26 22) (size 0.38)")).unwrap();
    dir
}

/// Four layers with a stackup, a pair, two lines of 50 ohms, a supply through
/// vias, and a mistake: a track in the ground plane, across the way of CLK.
fn lines() -> ScratchDir {
    copy_of(FIELDS)
}

fn copy_of(fixture: &str) -> ScratchDir {
    let dir = ScratchDir::new("script-test");
    for file in ["board.kicad_pcb", "board.kicad_pro"] {
        std::fs::copy(Path::new(fixture).join(file), dir.join(file)).unwrap();
    }
    dir
}

/// A project with three sheets and its own symbols.
fn sheets() -> ScratchDir {
    whole(SHEETS)
}

/// A copy of every file of a fixture.
fn whole(fixture: &str) -> ScratchDir {
    let dir = ScratchDir::new("script-sheets");
    for entry in std::fs::read_dir(fixture).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
    }
    dir
}

/// A board with its schematic, whose sheets the installed KiCad has saved
/// again: a draft takes none of an older KiCad.
fn project() -> ScratchDir {
    let dir = whole(PROJECT);
    for sheet in ["board.kicad_sch", "channel.kicad_sch"] {
        let program = std::env::var("KICAD_CLI").unwrap_or("kicad-cli".into());
        let upgraded = std::process::Command::new(program)
            .args(["sch", "upgrade", "--force"])
            .arg(dir.join(sheet))
            .output()
            .expect("kicad-cli is installed");
        assert!(upgraded.status.success(), "{upgraded:?}");
    }
    dir
}

/// Libraries with these footprints, so a test does not need those of KiCad.
fn footprints(project: &Path, ids: &[&str]) {
    let mut table = String::from("(fp_lib_table (version 7)");
    for id in ids {
        let (library, name) = id.split_once(':').unwrap();
        let folder = project.join(format!("{library}.pretty"));
        std::fs::create_dir_all(&folder).unwrap();
        let pads = ["1", "2"].map(|number| {
            format!("(pad \"{number}\" smd rect (at {number} 0) (size 0.5 0.5) (layers \"F.Cu\"))")
        });
        let text = format!(
            "(footprint \"{name}\" (version 20241229) (layer \"F.Cu\") {})",
            pads.concat()
        );
        std::fs::write(folder.join(format!("{name}.kicad_mod")), text).unwrap();
        table += &format!(
            "(lib (name \"{library}\") (type \"KiCad\") (uri \"${{KIPRJMOD}}/{library}.pretty\"))"
        );
    }
    std::fs::write(project.join("fp-lib-table"), table + ")").unwrap();
}

fn script(cwd: &Path, source: &str) -> Outcome {
    script_with(cwd, source, Limits::default())
}

fn script_with(cwd: &Path, source: &str, limits: Limits) -> Outcome {
    run(
        cwd,
        Request {
            source: source.into(),
            imports: cwd.to_path_buf(),
            args: serde_json::Map::new(),
            limits,
            output_dir: None,
            frontend: Frontend::Mcp,
        },
    )
}

#[test]
fn a_failing_script_keeps_its_error_after_many_tool_notes() {
    let dir = board_with_a_thin_via();
    let response = script(
        &dir,
        r#"for attempt in 0..500 {
    tests_single_run(#{ type_name: "JLCPCBDFM", spec: #{ project: "board.kicad_pro" } });
}
throw "BOOM";"#,
    )
    .deliver(Frontend::Mcp);
    assert_eq!(response.code, 1, "{}", response.stderr);
    assert!(response.stderr.contains("Additional notes omitted."));
    assert!(response.stderr.contains("BOOM"));
    assert!(response.stderr.contains("line 4"));
}

fn emitted(outcome: Outcome) -> Vec<Product> {
    assert_eq!(outcome.code, 0, "{}", outcome.notes);
    match outcome.product {
        Product::Many(items) => items,
        _ => panic!("a script returns its emitted products"),
    }
}

fn data(product: &Product) -> &serde_json::Value {
    match product {
        Product::Data { value, .. } => value,
        other => panic!("not data: {other:?}"),
    }
}

// The allowlist.

#[test]
fn the_engine_exposes_exactly_the_allowlist() {
    let dir = board();
    let registered: BTreeSet<String> = signatures(&dir)
        .iter()
        .map(|signature| function_name(signature).to_string())
        .collect();
    let operators = OPERATORS.iter().map(|name| name.to_string());
    let mut expected: BTreeSet<String> = operators.collect();
    for entry in EXPOSED {
        match entry.kind {
            Kind::Function => {
                expected.insert(entry.name.to_string());
            }
            Kind::Tools | Kind::Type => {
                expected.extend(entry.members().iter().map(|name| name.to_string()));
            }
            Kind::Constant | Kind::Builtin | Kind::MapShape | Kind::Packages => {}
        }
    }
    assert_eq!(registered, expected);
}

#[test]
#[should_panic(expected = "not a [Function] on the script allowlist")]
fn a_name_outside_the_allowlist_cannot_be_registered() {
    let mut engine = rhai::Engine::new_raw();
    super::api::Registrar::new(&mut engine).function("undocumented", || 1_i64);
}

#[test]
fn every_tool_but_script_run_is_a_script_function_with_a_valid_name() {
    let tools_entry = EXPOSED
        .iter()
        .find(|entry| entry.kind == Kind::Tools)
        .unwrap();
    let members = tools_entry.members();
    for tool in tools() {
        assert_eq!(
            members.contains(&tool.name),
            tool.name != "script_run",
            "{}",
            tool.name
        );
        let call = format!("{}(#{{}})", tool.name);
        assert!(
            rhai::Engine::new_raw().compile(call).is_ok(),
            "{}",
            tool.name
        );
    }
}

/// Every value a command can produce reaches a script as a plain Rhai value or an allowlisted type.
#[test]
fn only_plain_values_and_allowlisted_types_reach_a_script() {
    fn check(value: &Dynamic) {
        if value.is::<Artifact>()
            || value.is::<super::values::Image>()
            || value.is::<super::board::Board>()
            || value.is::<super::board::Shape>()
            || value.is::<super::draft::Draft>()
        {
            return;
        }
        if let Some(map) = value.read_lock::<rhai::Map>() {
            return map.values().for_each(check);
        }
        if let Some(array) = value.read_lock::<rhai::Array>() {
            return array.iter().for_each(check);
        }
        let plain = ["()", "bool", "i64", "f64", "string", "blob"];
        assert!(plain.contains(&value.type_name()), "{}", value.type_name());
    }
    let session = Session::new(
        Path::new("/"),
        Frontend::Mcp,
        None,
        Clock::start(DEFAULT_TIMEOUT),
    );
    let artifact = Artifact {
        name: "x.csv".into(),
        media: MediaType::Csv,
        bytes: Arc::from(b"a\n".to_vec()),
        frame: None,
    };
    let products = vec![
        Product::Nothing,
        Product::Text("report".into()),
        Product::Data {
            value: Box::new(json!({"a": [1, 2.5, "s", null, true, {"b": []}]})),
            text: Some(String::new()),
            compact: None,
        },
        Product::File {
            artifact: Box::new(artifact.clone()),
            target: Target::Default("/never/written.csv".into()),
        },
        Product::Many(vec![Product::Text("t".into())]),
        Product::File {
            artifact: Box::new(Artifact {
                name: "x.png".into(),
                media: MediaType::Png,
                ..artifact
            }),
            target: Target::Inline,
        },
    ];
    for product in products {
        check(&convert::into_script(&session, product).unwrap());
    }
}

// The documentation.

fn has_heading(page: &str, name: &str) -> bool {
    page.lines().any(|line| {
        let text = line.trim_start_matches('#');
        text.len() < line.len()
            && text
                .split_whitespace()
                .next()
                .is_some_and(|word| word.trim_matches('`') == name)
    })
}

#[test]
fn every_entry_is_documented() {
    for entry in EXPOSED {
        let page = entry.page.text;
        assert!(
            has_heading(page, entry.name),
            "{} has no heading in {}",
            entry.name,
            entry.page.file
        );
        for member in entry.members() {
            let documented = match entry.kind {
                Kind::Type => page.contains(&format!("### .{member}")),
                Kind::Tools => page.contains(&format!("\n## {member}\n")),
                _ => page.contains(&format!("| `{member}` |")),
            };
            assert!(
                documented,
                "{}.{member} is not documented in {}",
                entry.name, entry.page.file
            );
        }
    }
}

#[test]
fn every_page_is_reachable() {
    let mut pages: BTreeSet<&str> = EXPOSED.iter().map(|entry| entry.page.file).collect();
    pages.insert(INDEX.file);
    for file in std::fs::read_dir(PAGES).unwrap() {
        let name = file.unwrap().file_name().to_string_lossy().to_string();
        assert!(pages.contains(name.as_str()), "{name} belongs to no entry");
    }
    for entry in EXPOSED {
        assert!(
            INDEX.text.contains(&format!("({}", entry.page.file)),
            "the index does not link {}",
            entry.page.file
        );
        assert!(
            INDEX.text.contains(&format!("`{}`", entry.name)),
            "the index does not name {}",
            entry.name
        );
    }
}

// Runs.

#[test]
fn a_tool_returns_data_by_default_and_text_when_asked() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let report = geometry_get_distance_between(#{ symbol1: "R1", symbol2: "R2" });
        emit(report.symbols ?? report.keys());
        geometry_get_distance_between(#{ symbol1: "R1", symbol2: "R2", format: "human" })
        "#,
    ));
    assert!(data(&items[0]).is_array(), "{:?}", items[0]);
    match &items[1] {
        Product::Text(text) => assert!(text.contains("R1"), "{text}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_file_comes_back_as_an_artifact_and_nothing_is_written() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let png = geometry_dump(#{ format: "png", window: "15-25x15-25" });
        let file = png.artifact();
        emit(#{ name: file.name, type: file.media_type, big: file.size > 1000, framed: type_of(png.frame) == "map" });
        png
        "#,
    ));
    assert_eq!(
        data(&items[0]),
        &json!({"name": "pcb-geometry.png", "type": "png", "big": true, "framed": true})
    );
    assert!(matches!(
        &items[1],
        Product::File { target: Target::Inline, artifact } if artifact.media == MediaType::Png
    ));
    assert!(!dir.join("pcb-geometry.png").exists());
}

#[test]
fn an_artifact_is_a_path_for_a_tool_that_reads_a_file() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let project = artifact("copy.kicad_pro", read_text("board.kicad_pro"));
        board_net_classes_list(#{ input: project })
        "#,
    ));
    assert!(data(&items[0])["classes"].is_array(), "{:?}", items[0]);
}

#[test]
fn a_failed_tool_throws_a_tool_error_the_script_can_catch() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let error = ();
        try { geometry_find_symbol(#{ reference: "R9" }) } catch (err) { error = err }
        error
        "#,
    ));
    let error = data(&items[0]);
    assert_eq!(error["tool"], "geometry_find_symbol");
    assert_eq!(error["code"], 1);
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("no footprint 'R9'"),
        "{error}"
    );

    let uncaught = script(&dir, r#"geometry_find_symbol(#{ reference: "R9" })"#);
    assert_eq!(uncaught.code, 1);
    assert!(
        uncaught.notes.contains("no footprint 'R9'"),
        "{}",
        uncaught.notes
    );
    assert!(uncaught.notes.contains("line 1"), "{}", uncaught.notes);
}

#[test]
fn cwd_and_unknown_keys_are_refused() {
    let dir = board();
    let cwd = script(&dir, r#"geometry_dump(#{ cwd: "/" })"#);
    assert_eq!(cwd.code, 1);
    assert!(
        cwd.notes.contains("cwd is set by the script run"),
        "{}",
        cwd.notes
    );
    let unknown = script(&dir, r#"geometry_dump(#{ nope: 1 })"#);
    assert_eq!(unknown.code, 1);
    assert!(unknown.notes.contains("nope"), "{}", unknown.notes);
}

#[test]
fn limits_stop_a_runaway_script_and_eval_is_off() {
    let dir = board();
    let limits = Limits {
        timeout: std::time::Duration::from_millis(200),
        ..Limits::default()
    };
    let slow = script_with(&dir, "loop {}", limits);
    assert_eq!(slow.code, 1);
    assert!(slow.notes.contains("timed out"), "{}", slow.notes);

    let eval = script(&dir, r#"eval("1")"#);
    assert_eq!(eval.code, 2, "{}", eval.notes);
    let clock = script(&dir, "timestamp()");
    assert_eq!(clock.code, 1, "{}", clock.notes);
}

#[test]
fn a_script_can_stop_itself_before_the_time_limit_does() {
    let dir = board();
    let limits = Limits {
        timeout: std::time::Duration::from_millis(400),
        ..Limits::default()
    };
    let source = "
        let rounds = 0;
        while time_left() > 0.2 { rounds += 1; }
        #{ rounds: rounds, sum: elapsed() + time_left() }
    ";
    let value = emitted(script_with(&dir, source, limits));
    let value = data(&value[0]);
    assert!(value["rounds"].as_i64().unwrap() > 0, "{value}");
    assert!(
        (value["sum"].as_f64().unwrap() - 0.4).abs() < 0.01,
        "{value}"
    );
}

#[test]
fn a_reserved_word_says_how_to_write_it() {
    let dir = board();
    let dotted = script(&dir, "if ARGS.go == true { 1 }");
    assert_eq!(dotted.code, 2);
    assert!(
        dotted.notes.contains("'go' is a reserved keyword")
            && dotted.notes.contains(r#"map["go"]"#)
            && dotted.notes.contains(r##"#{ "go": 1 }"##),
        "{}",
        dotted.notes
    );
    // What the message and the page recommend works.
    let quoted = r##"let m = #{ "go": 1, "package": 2 }; m["go"] + m["package"]"##;
    assert_eq!(data(&emitted(script(&dir, quoted))[0]), &json!(3));
}

#[test]
fn only_what_a_script_names_itself_lies_beside_the_board() {
    let dir = board();
    let run_into = |output_dir: Option<&str>| {
        let request = Request {
            source: r#"write_text("own.txt", "1"); artifact("emitted.txt", "2")"#.into(),
            imports: dir.to_path_buf(),
            args: serde_json::Map::new(),
            limits: Limits::default(),
            output_dir: output_dir.map(|name| dir.join(name)),
            frontend: Frontend::Cli,
        };
        let output = run(&dir, request).deliver(Frontend::Cli);
        assert_eq!(output.code, 0, "{}", output.stderr);
        output.stderr
    };
    let said = run_into(None);
    let own = dir.join(".pcbcraft/output");
    assert!(said.contains(&own.join("emitted.txt").display().to_string()));
    assert!(own.join("emitted.txt").is_file() && dir.join("own.txt").is_file());
    assert!(!dir.join("emitted.txt").exists());
    let ignored = std::fs::read_to_string(dir.join(".pcbcraft/.gitignore")).unwrap();
    assert!(ignored.contains("/output/\n"), "{ignored}");
    run_into(Some("pictures"));
    for name in ["own.txt", "emitted.txt"] {
        assert!(dir.join("pictures").join(name).is_file(), "{name}");
    }
}

#[test]
fn a_number_beside_a_text_that_looks_the_same_is_noted() {
    let dir = board();
    let run_with = |source: &str, args: serde_json::Value| {
        let serde_json::Value::Object(args) = args else {
            panic!("arguments are a map");
        };
        let request = Request {
            source: source.into(),
            imports: dir.to_path_buf(),
            args,
            limits: Limits::default(),
            output_dir: None,
            frontend: Frontend::Mcp,
        };
        let outcome = run(&dir, request);
        let notes = outcome.notes.clone();
        (data(&emitted(outcome)[0]).clone(), notes)
    };
    let source = r#"
        let save = ARGS.save ?? "0";
        let found = [];
        for i in 0..3 { found.push(save == "1"); }
        found.push(save != "1");
        found.push(["1"].contains(save));
        found + [save == 1, save == "auto"]
    "#;
    let (found, notes) = run_with(source, json!({"save": 1}));
    // The answers are those of Rhai.
    assert_eq!(
        found,
        json!([false, false, false, true, false, true, false])
    );
    let lines: Vec<&str> = notes.lines().map(|line| &line[..7]).collect();
    assert_eq!(lines, ["line 4:", "line 5:", "line 6:"], "{notes}");
    assert!(
        notes.contains(r#"the number 1 is not equal to the text "1""#),
        "{notes}"
    );
    assert!(!notes.contains("auto"), "{notes}");
    let (found, notes) = run_with(source, json!({"save": "1"}));
    assert_eq!(found, json!([true, true, true, false, true, false, false]));
    assert_eq!(notes, "");
    let (_, notes) = run_with(r#"ARGS.all == "true""#, json!({"all": true}));
    assert!(notes.contains("the boolean true"), "{notes}");
}

/// The page lists every word that Rhai refuses after a dot, and only those.
#[test]
fn the_page_lists_the_reserved_words() {
    let page = std::fs::read_to_string(Path::new(PAGES).join("language.md")).unwrap();
    let section = page.split("## Reserved words").nth(1).unwrap();
    let list = section
        .lines()
        .find(|line| line.starts_with("`as`"))
        .unwrap();
    let words: Vec<&str> = list
        .split(['`', ',', ' ', '.'])
        .filter(|word| !word.is_empty())
        .collect();
    let engine = rhai::Engine::new_raw();
    for word in &words {
        assert!(engine.compile(format!("m.{word}")).is_err(), "{word}");
    }
    for word in [
        "exit", "begin", "end", "each", "then", "unless", "when", "where", "type", "class", "net",
        "layer", "value", "part", "name", "at", "ref", "to", "from",
    ] {
        assert!(engine.compile(format!("m.{word}")).is_ok(), "{word}");
    }
    assert!(words.len() > 50, "{}", words.len());
}

#[test]
fn helpers_read_csv_values_and_outlines() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let rows = parse_csv("Designator,Comment\nR1,4k7\nR2,100nF\n");
        let r1 = geometry_find_symbol(#{ reference: "R1", outlines: true });
        let pad = r1.layers["F.Cu"][0].occupied;
        #{
            ohms: parse_value(rows[0].Comment),
            farads: parse_value(rows[1].Comment),
            others: [parse_value("5ms"), parse_value("10 kHz")],
            csv: to_csv(rows, ["Comment"]),
            centre: centre(pad),
            inside: bounds(pad).xMin < centre(pad)[0],
        }
        "#,
    ));
    let value = data(&items[0]);
    assert_eq!(value["ohms"], 4700.0);
    assert!((value["farads"].as_f64().unwrap() - 1e-7).abs() < 1e-15);
    assert_eq!(value["others"], json!([0.005, 10e3]));
    assert_eq!(value["csv"], "Comment\n4k7\n100nF\n");
    assert_eq!(value["centre"].as_array().unwrap().len(), 2);
    assert_eq!(value["inside"], true);
}

#[test]
fn arrays_and_maps_become_json_with_all_that_is_in_them() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let pad = board().shapes(#{ source: "pad", ref: "R1", layer: "F.Cu" })[0];
        #{
            array: [1, 2.5, "a\"b", (), true, [#{ x: 1 }]].to_json(),
            map: #{ b: [1, 2], a: #{ c: () } }.to_json(),
            again: parse_json([1, #{ x: 2 }].to_json())[1].x,
            pads: parse_json([pad].to_json())[0].layer,
            inside: parse_json(#{ pad: pad }.to_json()).pad.layer,
            empty: [[].to_json(), #{}.to_json()],
        }
        "#,
    ));
    let value = data(&items[0]);
    assert_eq!(value["array"], r#"[1,2.5,"a\"b",null,true,[{"x":1}]]"#);
    assert_eq!(value["map"], r#"{"a":{"c":null},"b":[1,2]}"#);
    assert_eq!(value["again"], 2);
    assert_eq!(value["pads"], "F.Cu");
    assert_eq!(value["inside"], "F.Cu");
    assert_eq!(value["empty"], json!(["[]", "{}"]));
}

#[test]
fn printed_lines_come_first_and_emitted_files_get_unique_names() {
    let dir = board();
    let outcome = script(
        &dir,
        r#"
        print("hello");
        emit(artifact("a.txt", "one"));
        emit(artifact("a.txt", "two"));
        "#,
    );
    let output = outcome.deliver(Frontend::Mcp);
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert_eq!(output.stdout, "hello\none\ntwo");
    let items = emitted(script(
        &dir,
        r#"emit(artifact("a.txt", "one")); emit(artifact("a.txt", "two"));"#,
    ));
    let names: Vec<&str> = items
        .iter()
        .map(|item| match item {
            Product::File { artifact, .. } => artifact.name.as_str(),
            _ => "",
        })
        .collect();
    assert_eq!(names, ["a.txt", "a-2.txt"]);
}

#[test]
fn script_api_prints_pages_and_tools() {
    let dir = board();
    let index = super::describe(&dir, None, false)
        .unwrap()
        .deliver(Frontend::Cli);
    assert!(
        index.stdout.starts_with("# Scripting API"),
        "{}",
        index.stdout
    );
    let artifact = super::describe(&dir, Some("Artifact"), false)
        .unwrap()
        .deliver(Frontend::Cli);
    assert!(
        artifact.stdout.contains("## Signatures"),
        "{}",
        artifact.stdout
    );
    assert!(artifact.stdout.contains("save("), "{}", artifact.stdout);
    let tool = super::describe(&dir, Some("export_2d"), false)
        .unwrap()
        .deliver(Frontend::Cli);
    assert!(tool.stdout.contains("`symbol` (string)"), "{}", tool.stdout);
    let unknown = super::describe(&dir, Some("nothing"), false);
    let unknown = unknown.unwrap_err().to_string();
    assert!(
        unknown.contains("Artifact") && unknown.contains("kicad"),
        "{unknown}"
    );
    let json = super::describe(&dir, None, true).unwrap();
    assert_eq!(data(&json.product).as_array().unwrap().len(), EXPOSED.len());
}

#[test]
fn links_of_the_pages_lead_to_the_guide() {
    let dir = board();
    let page = |object: &str| {
        let page = super::describe(&dir, Some(object), false);
        page.unwrap().deliver(Frontend::Cli).stdout
    };
    for own in ["kicad", "kicad.md"] {
        assert!(page(own).starts_with("# KiCad"), "{own}");
    }
    assert!(page("../kicad.md#saving-a-schematic").starts_with("### Saving a schematic"));
    // Two pages have this name.
    assert!(page("../geometry.md").contains("## Finding a symbol"));
    assert!(page("geometry").contains("Outline.bounds") || page("geometry").contains("bounds("));
    let apply = page("Draft.md#applyargs");
    assert!(apply.starts_with("### .apply(args)") && apply.contains("Draft.apply("));
    assert!(super::describe(&dir, Some("Draft.md#unknown"), false).is_err());
    // The page of several names, with the signatures of all of them.
    let run = page("run");
    assert!(run.contains("emit(value)") && run.contains("cwd() -> string"));
    assert_eq!(page("README.md"), super::api::INDEX.text);
    let data = super::describe(&dir, Some("kicad"), true);
    assert!(data.unwrap_err().to_string().contains("no json"));

    // Every page is there, and every link leads to one.
    let guide = Path::new(PAGES).parent().unwrap();
    for file in std::fs::read_dir(guide).unwrap() {
        let file = file.unwrap().file_name().to_string_lossy().to_string();
        if file.ends_with(".md") && file != "README.md" {
            page(&format!("../{file}"));
        }
    }
    for kind in pcbcraft_application::validate::known_types() {
        assert!(page(kind).starts_with(&format!("# {kind}")), "{kind}");
    }
    for entry in EXPOSED {
        for link in entry.page.text.split("](").skip(1) {
            let link = link.split(')').next().unwrap_or_default();
            if link.contains(".md") && !link.contains("://") {
                assert!(
                    super::describe(&dir, Some(link), false).is_ok(),
                    "{link} on {}",
                    entry.page.file
                );
            }
        }
    }
}

#[test]
fn section_links_in_the_guide_and_skills_match_headings() {
    fn check(folder: &Path) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                check(&path);
                continue;
            }
            if path.extension().and_then(|ext| ext.to_str()) != Some("md") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for link in text
                .split("](")
                .skip(1)
                .filter_map(|rest| rest.split_once(')').map(|(link, _)| link))
            {
                let Some((file, anchor)) = link.split_once('#') else {
                    continue;
                };
                if link.contains("://") || anchor.chars().any(char::is_whitespace) {
                    continue;
                }
                let target = if file.is_empty() {
                    path.clone()
                } else if file.ends_with(".md") {
                    folder.join(file)
                } else {
                    continue;
                };
                let contents = std::fs::read_to_string(&target)
                    .unwrap_or_else(|err| panic!("{} links to {link}: {err}", path.display()));
                assert!(
                    super::guide::section(&contents, anchor).is_some(),
                    "{} links to {link}",
                    path.display()
                );
            }
        }
    }

    check(Path::new(PAGES).parent().unwrap());
    check(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/.skills"));
}

#[test]
fn signatures_read_in_script_terms() {
    use super::api::readable;
    assert_eq!(
        readable("save(_: &mut Artifact, _: string) -> core::result::Result<alloc::string::String,alloc::boxed::Box<rhai::types::error::EvalAltResult>>"),
        "Artifact.save(string) -> string"
    );
    assert_eq!(
        readable("get$size(_: &mut Artifact) -> i64"),
        "Artifact.size -> i64"
    );
    assert_eq!(
        readable("emit(_: types::dynamic::Dynamic) -> core::result::Result<(),alloc::boxed::Box<rhai::types::error::EvalAltResult>>"),
        "emit(value)"
    );
    assert_eq!(readable("cwd() -> string"), "cwd() -> string");
}

#[test]
fn a_marker_drawn_on_a_pad_lands_inside_it() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r##"
        let img = geometry_dump(#{ format: "png", window: "18-22x18-22" });
        let pad = geometry_find_symbol(#{ reference: "R1", outlines: true }).layers["F.Cu"][0];
        let at = centre(pad.occupied);
        img.marker(at, 1, #{ color: "#123456", text_size: "40px" });
        img.label(img.to_mm([4, 4]), "R1", #{ color: "white" });
        let before = img.width;
        img.scale(512);
        emit(#{ px: img.to_px(at), back: img.to_mm(img.to_px(at)), at: at, before: before, after: img.width });
        img
        "##,
    ));
    let probe = data(&items[0]);
    let (x, y) = (
        probe["px"][0].as_f64().unwrap(),
        probe["px"][1].as_f64().unwrap(),
    );
    assert!((probe["back"][0].as_f64().unwrap() - probe["at"][0].as_f64().unwrap()).abs() < 1e-9);
    assert!(probe["before"].as_i64().unwrap() > 512, "{probe}");
    assert_eq!(probe["after"], 512, "{probe}");
    let Product::File { artifact, .. } = &items[1] else {
        panic!("an image");
    };
    let decoder = png::Decoder::new(&artifact.bytes[..]);
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).unwrap();
    // Drawn before the shrink, the 40 px marker is still 40 px: its disc
    // reaches 20 px left of the centre, where the digit does not.
    let at = |dx: f64| {
        let index = ((y as u32 * info.width + (x + dx) as u32) * 4) as usize;
        [pixels[index], pixels[index + 1], pixels[index + 2]]
    };
    assert_eq!(at(-20.0), [0x12, 0x34, 0x56], "the marker disc at {x},{y}");
}

#[test]
fn drawing_refuses_unknown_style_keys_and_bad_points() {
    let dir = board();
    let style = script(
        &dir,
        r#"let img = geometry_dump(#{ format: "png" }); img.line([0, 0], [1, 1], #{ colour: "red" })"#,
    );
    assert_eq!(style.code, 1);
    assert!(
        style.notes.contains("colour is not a style key"),
        "{}",
        style.notes
    );
    let point = script(
        &dir,
        r#"let img = geometry_dump(#{ format: "png" }); img.line(1, [1, 1])"#,
    );
    assert_eq!(point.code, 1);
    assert!(point.notes.contains("from is a point"), "{}", point.notes);
}

// Examples in the guide, the skill, and the API pages.

macro_rules! pages {
    ($($path:literal),* $(,)?) => {
        &[$(concat!(env!("CARGO_MANIFEST_DIR"), "/../../", $path)),*]
    };
}

const GUIDES: &[&str] = pages![
    "docs/user-guide/scripting.md",
    "docs/user-guide/spice.md",
    "docs/user-guide/ghdl.md",
    "docs/user-guide/fields.md",
    "docs/user-guide/stackups.md",
    "docs/user-guide/parts.md",
    "dist/.skills/pcbcraft-scripting/SKILL.md",
    "dist/.skills/pcbcraft-spice/SKILL.md",
    "dist/.skills/pcbcraft-spice/recipes.md",
    "dist/.skills/pcbcraft-ghdl/SKILL.md",
    "dist/.skills/pcbcraft-ghdl/models.md",
    "dist/.skills/pcbcraft-fields/SKILL.md",
    "dist/.skills/pcbcraft-fields/signals.md",
    "dist/.skills/pcbcraft-fields/power.md",
    "dist/.skills/pcbcraft-fields/elmer.md",
    "dist/.skills/pcbcraft-fields/openems.md",
];

/// The ```rhai blocks of a page, with what their `// needs:` first line asks for.
fn examples(path: &str) -> Vec<(String, Vec<String>)> {
    let text = std::fs::read_to_string(path).unwrap();
    text.split("```rhai\n")
        .skip(1)
        .map(|block| {
            let source = block.split("```").next().unwrap().to_string();
            let needs = source
                .lines()
                .next()
                .and_then(|line| line.strip_prefix("// needs:"))
                .map(|list| {
                    list.split(',')
                        .map(|need| need.trim().to_string())
                        .collect()
                })
                .unwrap_or_default();
            (source, needs)
        })
        .collect()
}

fn api_pages() -> Vec<String> {
    std::fs::read_dir(PAGES)
        .unwrap()
        .map(|entry| entry.unwrap().path().display().to_string())
        .collect()
}

#[test]
fn every_documented_example_compiles() {
    let dir = board();
    let session = std::rc::Rc::new(Session::new(
        &dir,
        Frontend::Mcp,
        None,
        Clock::start(DEFAULT_TIMEOUT),
    ));
    let engine = super::engine::build(&session, &Limits::default(), &dir, None);
    let pages: Vec<String> = GUIDES
        .iter()
        .map(|page| page.to_string())
        .chain(api_pages())
        .collect();
    let mut count = 0;
    for page in &pages {
        for (source, _) in examples(page) {
            count += 1;
            if let Err(err) = engine.compile(&source) {
                panic!("{page}: {err}\n{source}");
            }
        }
    }
    assert!(count > 15, "{count} examples");
}

/// Runs the examples that need exactly these things, each on a project as it is
/// in the repository, and says how many there were.
fn run_some_examples<'a>(pages: impl IntoIterator<Item = &'a str>, only_with: &[&str]) -> usize {
    let has = |needs: &[&str]| only_with.iter().any(|need| needs.contains(need));
    let mut limits = Limits::default();
    if has(&["openems"]) {
        // A gap in a plane rings, and then a run takes minutes.
        limits.timeout = std::time::Duration::from_secs(600);
    }
    let mut count = 0;
    for page in pages {
        for (source, needs) in examples(page) {
            if needs.iter().map(String::as_str).collect::<Vec<_>>() != only_with {
                continue;
            }
            let dir = if has(&["schematic"]) {
                sheets()
            } else if has(&["project"]) {
                project()
            } else if has(&["planes", "elmer", "openems"]) {
                lines()
            } else {
                board()
            };
            let output = script_with(&dir, &source, limits.clone()).deliver(Frontend::Mcp);
            assert_eq!(output.code, 0, "{page}:\n{source}\n{}", output.stderr);
            count += 1;
        }
    }
    count
}

fn run_examples<'a>(pages: impl IntoIterator<Item = &'a str>, only_with: &[&str]) {
    let count = run_some_examples(pages, only_with);
    assert!(count > 0, "no example needs {only_with:?}");
}

/// What an example can need, in this order, and a test runs it. Planes are those of
/// the board with fast lines. A project is a board with its schematic. The last one takes the network, so nothing runs it.
const NEEDS: [&[&str]; 13] = [
    &[],
    &["planes"],
    &["schematic"],
    &["kicad-cli"],
    &["kicad-cli", "schematic"],
    &["kicad-cli", "project"],
    &["ngspice"],
    &["ngspice", "schematic"],
    &["ghdl"],
    &["elmer"],
    &["openems"],
    &["elmer", "openems"],
    &["kicad-cli", "schematic", "network"],
];

#[test]
fn every_example_needs_what_a_test_has() {
    for page in GUIDES
        .iter()
        .map(|page| page.to_string())
        .chain(api_pages())
    {
        for (source, needs) in examples(&page) {
            let needs: Vec<&str> = needs.iter().map(String::as_str).collect();
            assert!(NEEDS.contains(&&*needs), "{page}: {needs:?}\n{source}");
        }
    }
}

/// The guides, and what is about schematics alone.
fn pages_with_sheets() -> impl Iterator<Item = &'static str> {
    let pages = [
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../dist/.skills/pcbcraft-schematic/SKILL.md"
        ),
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/user-guide/scripting-api/Schematic.md"
        ),
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/user-guide/scripting-api/SchematicDraft.md"
        ),
    ];
    GUIDES.iter().copied().chain(pages)
}

#[test]
fn the_board_examples_in_the_guide_and_the_skill_run() {
    run_examples(GUIDES.iter().copied(), &[]);
}

#[test]
fn the_schematic_examples_run() {
    run_examples(pages_with_sheets(), &["schematic"]);
}

#[test]
fn the_examples_with_planes_run() {
    run_examples(pages_with_programs(), &["planes"]);
}

/// Needs `kicad-cli`: `cargo test -p pcbcraft -- --ignored kicad_examples`.
#[test]
#[ignore = "needs kicad-cli"]
fn the_kicad_examples_in_the_guide_and_the_skill_run() {
    run_examples(pages_with_programs(), &["kicad-cli"]);
}

#[test]
#[ignore = "needs kicad-cli"]
fn the_schematic_kicad_examples_run() {
    run_examples(pages_with_sheets(), &["kicad-cli", "schematic"]);
}

#[test]
#[ignore = "needs kicad-cli"]
fn the_kicad_examples_with_a_board_and_its_schematic_run() {
    run_examples(GUIDES.iter().copied(), &["kicad-cli", "project"]);
}

/// The pages about simulated circuits.
const CIRCUITS: [&str; 3] = [
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/user-guide/scripting-api/chart.md"
    ),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/user-guide/scripting-api/Circuit.md"
    ),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/user-guide/scripting-api/Transient.md"
    ),
];

#[test]
#[ignore = "needs ngspice"]
fn the_ngspice_examples_run() {
    let pages = || GUIDES.iter().copied().chain(CIRCUITS);
    run_examples(pages(), &["ngspice"]);
    run_examples(pages(), &["ngspice", "schematic"]);
}

/// The guides, and the page with the questions that take a program.
fn pages_with_programs() -> impl Iterator<Item = &'static str> {
    let own = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/user-guide/scripting-api/Board.md"
    );
    GUIDES.iter().copied().chain([own])
}

#[test]
#[ignore = "needs ghdl"]
fn the_ghdl_examples_run() {
    run_examples(GUIDES.iter().copied(), &["ghdl"]);
}

#[test]
#[ignore = "needs elmer"]
fn the_elmer_examples_run() {
    run_examples(pages_with_programs(), &["elmer"]);
}

/// Some minutes.
#[test]
#[ignore = "needs openems and elmer"]
fn the_openems_examples_run() {
    run_examples(pages_with_programs(), &["openems"]);
    run_some_examples(pages_with_programs(), &["elmer", "openems"]);
}

#[test]
fn the_report_in_the_guide_is_the_one_of_its_example() {
    let page = super::describe(&board(), Some("SchematicDraft"), false).unwrap();
    let page = page.deliver(Frontend::Cli).stdout;
    let (example, after) = page.split_once("```text\n").unwrap();
    let wanted = after.split("```").next().unwrap();
    let example = example.rsplit("```rhai\n").next().unwrap();
    let source = example.split("```").next().unwrap();
    let project = sheets();
    footprints(
        &project,
        &[
            "LED_SMD:LED_0603_1608Metric",
            "Resistor_SMD:R_0603_1608Metric",
        ],
    );
    let output = script(&project, source).deliver(Frontend::Cli).stdout;
    assert!(output.contains(wanted), "{output}");
}

// Findings of the review.

#[test]
fn deep_recursion_within_the_limits_does_not_overflow_a_small_caller_stack() {
    let dir = board();
    let nested = format!("{}f(n - 1){}", "(1 + ".repeat(20), ")".repeat(20));
    let source = format!("fn f(n) {{ if n == 0 {{ 0 }} else {{ 1 + {nested} }} }} f(62)");
    let cwd = dir.to_path_buf();
    // An MCP blocking thread has a 2 MiB stack; the script must not use it.
    let outcome = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || script(&cwd, &source))
        .unwrap()
        .join()
        .expect("the caller thread survives");
    assert!(outcome.code == 0 || outcome.code == 1, "{}", outcome.notes);
}

#[test]
fn a_failed_test_run_is_an_answer_with_its_findings() {
    let dir = board_with_a_thin_via();
    let outcome = script(
        &dir,
        r#"
        let run = tests_single_run(#{ type_name: "JLCPCBDFM", spec: #{ project: "board.kicad_pro" } });
        #{ ok: run.ok, vias: run.findings.filter(|f| f.subtest == "via-diameter") }
        "#,
    );
    assert!(
        outcome.notes.contains("[tests_single_run] 1 of"),
        "{}",
        outcome.notes
    );
    let items = emitted(outcome);
    let run = data(&items[0]);
    assert_eq!(run["ok"], false);
    let via = &run["vias"][0];
    assert_eq!(via["test"], "JLCPCBDFM");
    assert_eq!(via["severity"], "error");
    assert_eq!(via["unit"], "mm");
    assert!(
        via["value"].as_f64().unwrap() < via["limit"].as_f64().unwrap(),
        "{via}"
    );
}

#[test]
fn an_export_whose_lists_do_not_match_still_gives_its_file() {
    let dir = board();
    for (name, text) in [
        (
            "pos.csv",
            "Ref,Val,Package,PosX,PosY,Rot,Side\nQ1,X,SOT-23,1,2,0,top\n",
        ),
        ("bom.csv", "Designator,LCSC Part #\nR1,C1\n"),
        ("db.csv", "pattern,rotation\n^SOT-23,-90\n"),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let outcome = script(
        &dir,
        r#"parse_csv(export_cpl(#{ input: "pos.csv", bom: "bom.csv", db: "db.csv" }))"#,
    );
    assert!(
        outcome.notes.contains("placed, but not in the BOM: Q1"),
        "{}",
        outcome.notes
    );
    assert_eq!(data(&emitted(outcome)[0])[0]["Designator"], "Q1");
}

#[test]
fn a_test_run_that_cannot_start_throws() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let error = ();
        try {
            tests_single_run(#{ type_name: "EMCValidator", spec: #{ project: "board.kicad_pro", nope: 1 } })
        } catch (err) { error = err }
        error
        "#,
    ));
    let error = data(&items[0]);
    assert_eq!(error["code"], 2, "{error}");
    assert!(
        error["message"].as_str().unwrap().contains("nope"),
        "{error}"
    );
}

#[test]
fn a_failed_test_run_reports_through_the_tool_error() {
    let dir = board_with_a_thin_via();
    let items = emitted(script(
        &dir,
        r#"
        let error = ();
        try {
            tests_single_run(#{
                type_name: "JLCPCBDFM", spec: #{ project: "board.kicad_pro" }, format: "human",
            })
        } catch (err) { error = err }
        error
        "#,
    ));
    let error = data(&items[0]);
    assert_eq!(error["code"], 1);
    assert!(
        error["output"].as_str().unwrap().contains("via-diameter"),
        "{error}"
    );
    assert!(
        error["message"].as_str().unwrap().contains("via-diameter"),
        "{error}"
    );
}

#[test]
fn a_function_that_uses_its_own_object_says_how_to_write_it() {
    let dir = board();
    let outcome = script(&dir, "let b = board();\nb.parts.map(|p| b.part(p.ref).at)");
    assert_eq!(outcome.code, 1);
    assert!(
        outcome.notes.contains("take the list first"),
        "{}",
        outcome.notes
    );
    let items = emitted(script(
        &dir,
        "let b = board(); let parts = b.parts; parts.map(|p| b.part(p.ref).at)",
    ));
    assert_eq!(data(&items[0]).as_array().unwrap().len(), 3);
}

#[test]
fn an_error_inside_a_script_function_shows_its_message() {
    let dir = board();
    let outcome = script(
        &dir,
        "fn find() { geometry_find_symbol(#{ reference: \"R9\" }) }\nfind()",
    );
    assert_eq!(outcome.code, 1);
    assert!(
        outcome.notes.contains("no footprint 'R9'"),
        "{}",
        outcome.notes
    );
    let first = outcome.notes.lines().next().unwrap_or_default();
    assert!(!first.contains("#{"), "{}", outcome.notes);
    assert!(first.contains("(line 1, column"), "{}", outcome.notes);
    assert!(
        outcome.notes.contains("called from line 2: find()"),
        "{}",
        outcome.notes
    );
}

#[test]
fn file_functions_and_imports_stay_inside_the_project() {
    let dir = board();
    for source in [
        r#"read_text("/etc/hostname")"#,
        r#"read_blob("../board.kicad_pcb")"#,
        r#"write_text("../x.txt", "x")"#,
        r#"artifact("a.txt", "x").save("/tmp/x.txt")"#,
        r#"import "../lib" as lib; 1"#,
    ] {
        let outcome = script(&dir, source);
        assert_eq!(outcome.code, 1, "{source}: {}", outcome.notes);
        assert!(
            outcome.notes.contains("inside the project")
                || outcome.notes.contains("inside the script"),
            "{source}: {}",
            outcome.notes
        );
    }
    assert_eq!(
        script(&dir, r#"read_text("board.kicad_pro").len() > 0"#).code,
        0
    );
}

#[test]
fn artifact_names_never_name_a_directory() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        emit(artifact("../up.txt", "a"));
        emit(artifact("/abs/path.csv", "b").rename("sub/renamed.json"));
        emit([artifact("x.txt", "c"), artifact("x.txt", "d")]);
        "#,
    ));
    let names: Vec<(&str, MediaType)> = items
        .iter()
        .map(|item| match item {
            Product::File { artifact, .. } => (artifact.name.as_str(), artifact.media),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        names,
        [
            ("up.txt", MediaType::Text),
            ("renamed.json", MediaType::Json),
            ("x.txt", MediaType::Text),
            ("x-2.txt", MediaType::Text)
        ]
    );
}

#[test]
fn output_dir_writes_emitted_files_and_mcp_still_returns_them() {
    let dir = board();
    let outcome = run(
        &dir,
        Request {
            source: r#"geometry_dump(#{ format: "png", window: "18-22x18-22" })"#.into(),
            imports: dir.to_path_buf(),
            args: serde_json::Map::new(),
            limits: Limits::default(),
            output_dir: Some(dir.join("out")),
            frontend: Frontend::Mcp,
        },
    );
    let output = outcome.deliver(Frontend::Mcp);
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert_eq!(output.images.len(), 1);
    assert!(dir.join("out/pcb-geometry.png").is_file());
    assert!(!dir.join("pcb-geometry.png").exists());
}

#[test]
fn output_dir_gets_what_a_script_writes() {
    let dir = board();
    std::fs::write(dir.join("rules.txt"), "of the project").unwrap();
    let source = r#"
        let before = read_text("rules.txt");
        write_text("rules.txt", "of the script");
        geometry_dump(#{ format: "png", window: "18-22x18-22" }).save("pictures/a.png");
        [before, read_text("rules.txt"), read_image("pictures/a.png").width > 0]
    "#;
    let outcome = run(
        &dir,
        Request {
            source: source.into(),
            imports: dir.to_path_buf(),
            args: serde_json::Map::new(),
            limits: Limits::default(),
            output_dir: Some(dir.join("out")),
            frontend: Frontend::Mcp,
        },
    );
    let output = outcome.deliver(Frontend::Mcp);
    assert_eq!(output.code, 0, "{}", output.stderr);
    let answer: serde_json::Value = serde_json::from_str(&output.stdout).unwrap();
    let expected = serde_json::json!(["of the project", "of the script", true]);
    assert_eq!(answer, expected);
    assert!(dir.join("out/pictures/a.png").is_file());
    let kept = std::fs::read_to_string(dir.join("rules.txt")).unwrap();
    assert_eq!(kept, "of the project");
}

#[test]
fn overlay_takes_an_integer_opacity() {
    let dir = board();
    let outcome = script(
        &dir,
        r#"let a = geometry_dump(#{ format: "png", window: "18-22x18-22" }); a.overlay(a, 1); ()"#,
    );
    assert_eq!(outcome.code, 0, "{}", outcome.notes);
}

#[test]
fn a_cancelled_call_stops_its_script() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let dir = board();
    let flag = Arc::new(AtomicBool::new(false));
    let setter = Arc::clone(&flag);
    let started = std::time::Instant::now();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        setter.store(true, Ordering::Relaxed);
    });
    let outcome = super::with_cancel(flag, || script(&dir, "let n = 0; loop { n += 1; }"));
    assert_eq!(outcome.code, 1);
    assert!(
        outcome.notes.contains("cancelled by the client"),
        "{}",
        outcome.notes
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

// The board object.

/// Each pair is a method's answer and the answer of the tool it is named after.
#[test]
fn a_board_answers_like_the_tools() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let b = board();
        let all = board_summary();
        emit([b.parts, all.footprints]);
        emit([b.nets, all.nets]);
        emit([b.layers, all.copperLayers]);
        emit([b.outline, all.outline]);
        emit([b.part("R1"), geometry_find_symbol(#{ reference: "R1" })]);
        emit([b.rules("SIG"), board_rules(#{ net: "SIG" })]);
        emit([
            b.check(#{ net: "SIG", layer: "F.Cu", track: [[20, 20], [22.5, 20]], width: 0.2 }),
            geometry_check(#{ net: "SIG", layer: "F.Cu", track: ["20,20", "22.5,20"], width: 0.2 }),
        ]);
        emit([
            b.check(#{ net: "GND", via: [25, 25.5], diameter: 0.6, drill: 0.3 }),
            geometry_check(#{ net: "GND", via: "25,25.5", diameter: 0.6, drill: 0.3 }),
        ]);
        emit([
            b.find_free(#{ near: [20, 20], size: [3, 2.5], ignore: "R1", count: 2 }),
            geometry_find_free(#{ near: "20,20", size: "3x2.5", ignore: ["R1"], count: 2 }),
        ]);
        emit([
            b.is_occupied([20, 20], #{ layer: "F.Cu", size: 5 }),
            geometry_is_occupied(#{ x: 20, y: 20, layer: ["F.Cu"], size: 5 }),
        ]);
        emit([
            b.distance("R1", "R2", #{ neighbours_dist: 3.5, all_objects: true }),
            geometry_get_distance_between(#{
                symbol1: "R1", symbol2: "R2", neighbours_dist: "3.5", all_objects: true
            }),
        ]);
        let window = #{ xMin: 18, xMax: 22.5, yMin: 18, yMax: 22 };
        let drawn = b.picture(#{ window: window, layer: "F.Cu", labels: true });
        let tool = geometry_dump(#{
            format: "png", output: "inline", window: "18-22.5x18-22", layer: ["F.Cu"], labels: true
        });
        emit([drawn.frame, tool.frame]);
        emit([drawn.width, tool.width]);
        "#,
    ));
    assert_eq!(items.len(), 13);
    for item in &items {
        let pair = data(item).as_array().unwrap();
        assert!(!pair[0].is_null());
        assert_eq!(pair[0], pair[1]);
    }
}

#[test]
fn shapes_are_filtered_and_become_maps_when_they_leave_the_script() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let b = board();
        let pads = b.shapes(#{ source: "pad", net: "SIG", layer: "F.Cu" });
        let pad = pads[0];
        let same = geometry_dump(#{ layer: ["F.Cu"], net: ["SIG"] }).layers["F.Cu"]
            .find(|s| s.source == "pad" && s.ref == pad.ref && s.pad == pad.pad);
        emit([pad.occupied, same.occupied]);
        emit([pad.clearance, same.clearance]);
        emit([pad.clearanceMm, same.clearanceMm]);
        emit([pad.at, b.pad(pad.ref, pad.pad).at]);
        emit([pad.at, centre(same.occupied)]);
        emit([pad.window, bounds(same.occupied)]);
        emit([pads.len(), b.pads("SIG").len()]);
        emit([pads.map(|p| p.ref + "." + p.pad), b.pads("SIG").map(|p| p.ref + "." + p.pad)]);
        same.layer = "F.Cu";
        emit([#{ found: [pad] }, #{ found: [same] }]);
        emit([b.pad(pad.ref, pad.pad).at, b.pad(pad.ref, parse_int(pad.pad)).at]);
        emit([
            b.shapes().len(),
            b.shapes(#{ blocks: true }).len() + b.shapes(#{ blocks: false }).len(),
        ]);
        emit([pad.width, ()]);
        emit(`${pad}`);
        pads
        "#,
    ));
    // `centre` and `bounds` do not round to a nanometre as the board does.
    fn same(left: &serde_json::Value, right: &serde_json::Value) -> bool {
        use serde_json::Value;
        match (left, right) {
            (Value::Number(a), Value::Number(b)) => {
                (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-6
            }
            (Value::Array(a), Value::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
            }
            (Value::Object(a), Value::Object(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .all(|(key, a)| b.get(key).is_some_and(|b| same(a, b)))
            }
            _ => left == right,
        }
    }
    let (text, rest) = (&items[12], &items[..12]);
    for item in rest {
        let pair = data(item).as_array().unwrap();
        assert!(same(&pair[0], &pair[1]), "{} is not {}", pair[0], pair[1]);
    }
    let Product::Text(text) = text else {
        panic!("{text:?}")
    };
    assert!(
        text.starts_with("pad R") && text.contains(" SIG F.Cu at "),
        "{text}"
    );
    assert_eq!(data(&items[13])[0]["net"], "SIG", "an array of shapes");
}

#[test]
fn a_board_stays_as_it_was_opened() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r##"
        let b = board();
        let rules = b.rules("SIG");
        let changed = read_text("board.kicad_pcb");
        changed.replace(`"R2"`, `"R77"`);
        write_text("board.kicad_pcb", changed);
        let later = board().parts.map(|p| p.ref);
        write_text("board.kicad_pro", "{}");
        let error = ();
        try { b.unrouted() } catch (err) { error = err.message }
        emit([b.parts.map(|p| p.ref), ["R1", "R2", "R3"]]);
        emit([later, ["R1", "R3", "R77"]]);
        emit([b.rules("SIG"), rules]);
        emit([type_of(b.distance("R1", "R2")), "map"]);
        emit([error.contains("open it again"), true]);
        "##,
    ));
    for item in &items {
        let pair = data(item).as_array().unwrap();
        assert_eq!(pair[0], pair[1]);
    }
}

#[test]
fn a_board_member_fails_like_a_tool() {
    let dir = board();
    for (call, message) in [
        (r#"b.part("R9")"#, "Board.part: no footprint 'R9'"),
        (r#"b.pad("R1", 7)"#, "Board.pad: no pad on R1 '7'"),
        (
            r#"b.pads("sig")"#,
            "Board.pads: no net with copper 'sig'; did you mean 'SIG'?",
        ),
        (
            r#"b.shapes(#{ source: "pads" })"#,
            "Board.shapes: no source 'pads'",
        ),
        (r#"b.shapes(#{ nets: "SIG" })"#, "unknown field `nets`"),
        (
            r#"b.shapes(#{ window: #{ xMin: 1 } })"#,
            "a window map has xMin",
        ),
        (r#"b.check(#{ net: "SIG", via: [1] })"#, "a point is [x, y]"),
        (
            r#"b.check(#{ net: "SIG", via: [1, 1], input: "x" })"#,
            "the board is open",
        ),
        (r#"b.escape("R1", 7)"#, "Board.escape: no pad on R1 '7'"),
        (
            r#"b.escape("R1", 1)"#,
            "no track width is given, and the net class of the project has none",
        ),
        (
            r#"b.escape("R1", #{ via: [20, 20] })"#,
            "Board.escape: invalid type",
        ),
        (
            r#"b.nearest("SIG", [21, 24], #{ source: "edge" })"#,
            "ask for pad, track, via, zone, or graphic",
        ),
        (r#"b.picture(#{ format: "json" })"#, "always a PNG"),
        (
            r#"b.picture(#{ layer: "F.Cu", layers: ["B.Cu"] })"#,
            "or layers for one of each",
        ),
        (
            r#"b.picture(#{ layers: ["F.CU"] })"#,
            "did you mean 'F.Cu'?",
        ),
        (r#"b.picture(#{ before: true })"#, "unknown field `before`"),
        (r#"b.picture(#{ color: "part" })"#, "unknown variant `part`"),
        (r#"board("nothing.kicad_pcb")"#, "nothing.kicad_pcb"),
    ] {
        let items = emitted(script(
            &dir,
            &format!("let b = board(); let e = (); try {{ {call} }} catch (err) {{ e = err }} e"),
        ));
        let error = data(&items[0]);
        assert_eq!(error["code"], 1, "{call}");
        assert!(
            error["message"].as_str().unwrap().contains(message),
            "{call}: {error}"
        );
        assert!(
            error["message"]
                .as_str()
                .unwrap()
                .starts_with(error["tool"].as_str().unwrap()),
            "{error}"
        );
    }
}

// Drafts.

/// Each pair is what the script found and what it should be.
fn assert_pairs(dir: &Path, source: &str, count: usize) {
    let items = emitted(script(dir, source));
    assert_eq!(items.len(), count);
    for (index, item) in items.iter().enumerate() {
        let pair = data(item).as_array().unwrap();
        assert_eq!(pair[0], pair[1], "pair {index}");
    }
}

#[test]
fn proposed_copper_sees_what_was_proposed_before() {
    let dir = board();
    let file = dir.join("board.kicad_pcb");
    let saved = std::fs::read(&file).unwrap();
    let names = || {
        let mut names: Vec<_> = std::fs::read_dir(&*dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name != ".pcbcraft") // the geometry cache
            .collect();
        names.sort();
        names
    };
    let listed = names();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        let sig = d.track(#{
            net: "SIG", layer: "F.Cu", width: 0.25,
            points: [[19.175, 20], [19.175, 18.5], [23.175, 18.5], [23.175, 20]]
        });
        emit([[sig.ok, sig.added, sig.id], [true, true, 1]]);
        // The board alone has room for it, the draft does not.
        let across = [[21, 17], [21, 19]];
        emit([b.check(#{ net: "GND", layer: "F.Cu", track: across, width: 0.25 }).ok, true]);
        let blocked = d.track(#{ net: "GND", layer: "F.Cu", points: across, width: 0.25 });
        emit([[blocked.ok, blocked.added, blocked.id], [false, false, ()]]);
        emit([blocked.violations[0].draft, 1]);
        emit([d.items().len(), 1]);
        let sum = d.summary("SIG");
        emit([[sum.ok, sum.lengthMm, sum.vias, sum.looseEnds, sum.verified], [true, 6.12132, 0, [], ()]]);
        // Copies go their own ways, and a function gets one.
        let other = d;
        let forced = other.track(#{ net: "GND", layer: "F.Cu", points: across, width: 0.25, force: true });
        emit([[forced.ok, forced.added, other.summary().ok, d.summary().ok], [false, true, false, true]]);
        fn change(draft) { draft.undo(); draft.items().len() }
        emit([[change(d), d.items().len(), other.items().len()], [0, 1, 2]]);
        other.remove(1);
        emit([other.items().map(|item| item.id), [2]]);
        emit([[other.undo(), other.undo(), other.items()], [2, (), []]]);
        emit([d.items()[0].points[1], [19.175, 19.25]]);
        // Right angles are cut, and the other modes are there when asked for.
        let slanted = [[14.0, 14.0], [18.0, 15.0]];
        let run = |angle| {
            let t = b.draft();
            t.track(#{ net: "GND", layer: "F.Cu", points: slanted, width: 0.25, angle: angle }).candidate.points
        };
        emit([run.call(45), [[14.0, 14.0], [17.0, 14.0], [18.0, 15.0]]]);
        emit([run.call(90), [[14.0, 14.0], [18.0, 14.0], [18.0, 15.0]]]);
        emit([run.call("free"), slanted]);
        "#,
        14,
    );
    assert_eq!(
        std::fs::read(&file).unwrap(),
        saved,
        "the board is untouched"
    );
    assert_eq!(names(), listed, "and nothing is written beside it");
}

#[test]
fn a_pad_says_whether_it_can_be_left_and_what_is_in_the_way() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let ask = #{ width: 0.25, via: #{ diameter: 0.6, drill: 0.3 }, layers: "F.Cu" };
        let part = b.escape("R1", ask);
        emit([[part.ok, part.closed, part.pads.len()], [true, 0, 2]]);
        emit([b.escape("R1", 1, ask).connected, true]);
        // A fence of GND around R1.1, with an opening on the left that is
        // 0.53 wide. A track needs 0.25 and twice 0.15.
        let d = b.draft();
        d.unroute("SIG");
        d.track(#{
            net: "GND", layer: "F.Cu", width: 0.25, angle: "free", force: true,
            points: [[18.2, 19.61], [18.2, 19], [20.15, 19], [20.15, 21], [18.2, 21], [18.2, 20.39]],
        });
        let fenced = d.as_board();
        let closed = fenced.escape("R1", 1, ask);
        emit([[closed.ok, closed.connected, closed.layers], [false, false, []]]);
        let place = closed.blocked[0];
        emit([[place.way, place.kind, place.layer, place.at], ["track", "track", "F.Cu", [18.2, 20.0]]]);
        emit([[place.missingMm, place.fitsWidth, place.fixed], [0.01, 0.23, false]]);
        let hit = place.violations[0];
        emit([[hit.net, hit.gapMm, hit.requiredMm, hit.layers], ["GND", 0.14, 0.15, ["F.Cu"]]]);
        emit([fenced.escape("R1", ask).pads[0].pad, "1"]);
        // A thinner track, or a via.
        let thin = fenced.escape("R1", "1", ask + #{ width: 0.23 });
        emit([d.track(thin.track).ok, true]);
        let both = ask + #{ layers: ["F.Cu", "B.Cu"] };
        let beside = fenced.escape("R1", 1, both);
        emit([[beside.ok, beside.viaInPadHelps], [false, true]]);
        let below = fenced.escape("R1", 1, both + #{ via_in_pad: true });
        emit([[below.ok, below.viaInPad, below.viaLayers], [true, true, ["B.Cu"]]]);
        emit([d.via(below.via).ok, true]);
        "#,
        11,
    );
}

#[test]
fn a_custom_rule_holds_in_every_answer() {
    let dir = board();
    let rules = r#"(version 1)
        (rule "front only" (layer B.Cu) (condition "A.NetName == 'SIG'")
            (constraint disallow track))
        (rule "no vias" (condition "A.NetName == 'SIG'") (constraint disallow via))
        (rule "short" (condition "A.NetName == 'SIG'") (constraint length (max 5mm)))"#;
    std::fs::write(dir.join("board.kicad_dru"), rules).unwrap();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let track = #{ net: "SIG", layer: "B.Cu", track: [[20, 23], [22, 23]], width: 0.25 };
        let below = b.check(track);
        emit([[below.ok, below.violations[0].rule], [false, "disallow"]]);
        emit([below.violations[0].customRule, "front only"]);
        emit([below.unreadRules.map(|own| own.rule), ["short"]]);
        emit([b.check(track + #{ net: "GND" }).violations.filter(|v| v.rule == "disallow"), []]);
        let free = b.find_free(#{ near: [20, 20], net: "SIG", diameter: 0.6, drill: 0.3 });
        emit([[free.free, free.forbidden], [[], [#{ what: "via", rule: "no vias" }]]]);
        let custom = b.rules("SIG").custom;
        emit([[custom.trackLayers, custom.vias], [["F.Cu"], false]]);
        "#,
        6,
    );
}

#[test]
fn a_place_for_a_part_is_one_that_a_move_takes() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let d = board().draft();
        d.unroute(#{ part: "R1" });
        let found = d.find_place("R1", #{ near: [20, 17], rotation: [0, 90], count: 2 });
        let told = d.find_place("R1", #{ over_tracks: true, reach: #{ width: 0.25, diameter: 0.6, drill: 0.3 }, count: 1 });
        let place = told.places[0];
        if place.ways.is_empty() || place.crosses.len() != 0 { throw place.to_json(); }
        try { d.find_place("R1", #{ reach: #{ net: "SIG" } }); throw "a net is no way"; }
        catch (err) { if !`${err}`.contains("without net") { throw err; } }
        emit([found.places.len(), 2]);
        for place in found.places {
            let trial = d;
            emit([trial.move("R1", #{ at: place.at, rotation: place.rotation }).ok, true]);
        }
        emit([d.items().filter(|own| own.kind == "move"), []]);
        // A box says which tracks are in it.
        let boxed = board().find_free(#{ near: [21, 20], size: [1, 0.5], ignore: ["R1", "R2"] });
        emit([type_of(boxed.free[0].crosses), "array"]);
        "#,
        5,
    );
}

#[test]
fn many_parts_get_better_places_in_one_step() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        let answer = d.arrange(#{
            parts: ["R1", #{ ref: "R3", rotation: [0, 90], within: 4 }],
            wishes: [
                #{ ref: "R3.1", near: [29, 28], within: 0.5 },
                #{ ref: "R1", near: [0, 0], within: 1 },
            ],
            within: 2,
        });
        emit([[answer.ok, answer.added, answer.outside], [true, true, []]]);
        emit([answer.wishes.map(|wish| [wish.ref, wish.pad, wish.ok]), [["R3", "1", true], ["R1", (), false]]]);
        emit([answer.parts.map(|part| part.ref), ["R1", "R3"]]);
        let moves = answer.parts.map(|part| #{ ref: part.ref, at: part.at, rotation: part.rotation });
        emit([b.draft().move_all(moves).ok, true]);
        emit([answer.wishes[1].distanceMm < answer.wishes[1].beforeMm, true]);
        d.undo();
        emit([d.items(), []]);
        "#,
        6,
    );
}

#[test]
fn the_nearest_copper_and_a_via_beside_a_point() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let near = b.nearest("SIG", [21, 26]);
        emit([[near.len(), near[0].source, near[0].at, near[0].distanceMm], [5, "track", [21.0, 24.0], 1.875]]);
        let pad = b.nearest("GND", [21, 26], #{ source: "pad", layer: "F.Cu", count: 1 });
        emit([pad.map(|row| [row.ref, row.pad, row.layers]), [["R1", "2", ["F.Cu"]]]]);
        let d = b.draft();
        let size = #{ width: 0.25, diameter: 0.6, drill: 0.3 };
        // GND is a pour on B.Cu, and SIG has tracks on F.Cu only.
        let gnd = d.stitch(#{ net: "GND", near: [21, 24] } + size);
        emit([[gnd.ok, gnd.added, gnd.id, gnd.track, gnd.distanceMm > 0.5], [true, true, 1, (), true]]);
        let sig = d.stitch(#{ net: "SIG", near: [21, 25] } + size);
        emit([[sig.ok, sig.track.ok, sig.track.id], [true, true, 3]]);
        emit([d.summary("SIG").looseEnds, []]);
        d.undo();
        emit([d.items().len(), 1]);
        let none = d.stitch(#{ net: "SIG", near: [35, 15] } + size);
        emit([[none.ok, none.added, none.why], [false, false, "nothing of the net to connect it to within 2 mm"]]);
        // R1.2 is on F.Cu, and the via reaches the pour on B.Cu.
        let pad = d.stitch(#{ from: "R1.2" } + size);
        emit([[pad.ok, pad.net, "joins" in pad, "joins" in gnd], [true, "GND", true, false]]);
        "#,
        8,
    );
}

#[test]
fn a_moved_part_is_seen_by_every_question() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        let onto = d.move("R1", #{ at: [22, 20] });
        emit([[onto.ok, onto.added], [false, false]]);
        emit([onto.violations.some(|v| v.rule == "courtyard-overlap" && v.ref == "R2"), true]);
        let away = d.move("R1", #{ at: [20, 27], rotation: 90 });
        emit([[away.ok, away.id, away.side], [true, 1, "front"]]);
        let moved = d.as_board();
        emit([moved.pad("R1", 1).at, [20.0, 27.825]]);
        emit([moved.part("R1").rotation, 90.0]);
        emit([b.pad("R1", 1).at, [19.175, 20.0]]);
        emit([d.items()[0].from, #{ at: [20.0, 20.0], rotation: 0.0, side: "front" }]);
        // The old place is free, and the new pads can be reached.
        emit([moved.is_occupied([20, 20], #{ layer: "F.CrtYd" }).occupied, false]);
        let reach = d.track(#{ net: "SIG", layer: "F.Cu", width: 0.25, points: [[20, 27.825], [22, 27.825]] });
        emit([reach.connects.some(|c| c.ref == "R1" && c.pad == "1"), true]);
        // On the back it is seen from behind, so its pads change places only
        // up and down.
        let back = d.move("R1", #{ side: "back" });
        emit([[back.ok, back.side, back.at], [true, "back", [20.0, 27.0]]]);
        let there = d.as_board();
        emit([[there.part("R1").side, there.pad("R1", 1).layers], ["back", ["B.Cu"]]]);
        "#,
        11,
    );
}

#[test]
fn tracks_and_drawn_lines_say_where_they_end_on_a_draft_too() {
    let dir = board();
    let path = dir.join("board.kicad_pcb");
    let text = std::fs::read_to_string(&path).unwrap();
    let (text, end) = text.split_at(text.rfind(')').unwrap());
    let line = r#"(gr_line (start 12 13) (end 12 15.5) (stroke (width 0.15)) (layer "Dwgs.User") (uuid "line"))"#;
    std::fs::write(&path, format!("{text}{line}{end}")).unwrap();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        let gnd = b.shapes(#{ net: "GND", source: "track" })[0];
        emit([gnd.ends, [[24.825, 20.0], [26.0, 22.0]]]);
        // All that comes after the old track moves to another place in the list.
        d.unroute("SIG");
        d.track(#{ net: "SIG", layer: "F.Cu", width: 0.25, angle: "free", points: [[19.175, 20], [19.175, 17], [23.175, 17]] });
        let now = d.as_board();
        let same = now.shapes(#{ net: "GND", source: "track" })[0];
        emit([[same.id, same.ends], [gnd.id, gnd.ends]]);
        let via = |board| board.shapes(#{ net: "GND", source: "via" }).map(|one| one.id);
        emit([via.call(now), via.call(b)]);
        emit([now.nearest("GND", [26, 22], #{ source: "via" })[0].id, via.call(b)[0]]);
        let added = now.shapes(#{ net: "SIG", source: "track" });
        emit([added.map(|one| one.id), [(), ()]]);
        emit([added.map(|one| one.ends), [[[19.175, 20.0], [19.175, 17.0]], [[19.175, 17.0], [23.175, 17.0]]]]);
        for board in [b, now] {
            let line = board.shapes(#{ source: "graphic", layer: "Dwgs.User" })[0];
            emit([[line.id, line.ends, line.segments], ["line", [[12.0, 13.0], [12.0, 15.5]], ()]]);
        }
        let edge = b.shapes(#{ source: "edge" })[0];
        emit([[edge.ends, edge.segments.len()], [(), 4]]);
        emit([edge.segments[0], #{ kind: "line", from: [10.0, 10.0], to: [40.0, 10.0] }]);
        "#,
        10,
    );
}

#[test]
fn a_removed_track_makes_room_for_another_way() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        let tracks = |draft, net| draft.as_board().shapes(#{ net: net, source: "track" }).len();
        // Straight through the track of SIG.
        let across = #{ net: "GND", layer: "F.Cu", width: 0.25, points: [[21, 23], [21, 27]] };
        emit([d.track(across).ok, false]);
        let old = d.unroute(#{ at: [21, 24] });
        emit([[old.ok, old.id, old.tracks, old.vias, old.lengthMm], [true, 1, 3, 0, 12.0]]);
        emit([[old.nets, old.stays, tracks.call(d, "SIG")], [["SIG"], [], 0]]);
        emit([d.track(across).ok, true]);
        // The same connection on the other side of both parts.
        let other = d.track(#{ net: "SIG", layer: "F.Cu", width: 0.25,
            points: [[19.175, 20], [19.175, 17], [23.175, 17], [23.175, 20]] });
        emit([other.connects.map(|c| c.ref + "." + c.pad), ["R1.1", "R2.1"]]);
        let sum = d.summary("SIG");
        emit([sum.removed, #{ tracks: 3, vias: 0, lengthMm: 12.0 }]);
        // The via at the end of a track goes with it.
        emit([d.unroute(#{ pad: "R2.2" }).vias, 1]);
        emit([d.unroute("SIG").added, false]);
        emit([d.items().map(|item| item.kind), ["unroute", "track", "track", "unroute"]]);
        // Taken back, the old track is there again, and across the new one.
        d.remove(1);
        emit([[tracks.call(d, "SIG") > 3, d.summary().ok], [true, false]]);
        "#,
        10,
    );
}

#[test]
fn a_draft_finds_the_way_for_a_net() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        d.unroute("SIG");
        // From pad to pad, on the front.
        let one = d.route(#{ net: "SIG", width: 0.25, vias: false, layers: ["F.Cu"] });
        emit([[one.ok, one.vias, one.missing, one.outOfTime], [true, 0, [], false]]);
        emit([one.widthsMm.keys(), ["0.25"]]);
        emit([d.items().len() > 1 && d.summary("SIG").ok, true]);
        // It is there already.
        let again = d.route(#{ net: "SIG", width: 0.25, vias: false });
        emit([[again.ok, again.added, again.connected], [true, false, 0]]);
        // One step to take back, whatever it is made of.
        d.undo();
        emit([d.items().map(|item| item.kind), ["unroute"]]);
        let two = d.route(#{ net: "SIG", from: "R1.1", to: "R2.1", width: 0.25, vias: false });
        emit([[two.ok, two.connected], [true, 1]]);
        // Without time it stops, and says so.
        d.undo();
        let none = d.route(#{ net: "SIG", width: 0.25, vias: false, time: 0 });
        emit([[none.ok, none.outOfTime], [false, true]]);
        "#,
        7,
    );
}

#[test]
fn many_nets_take_the_sizes_of_their_class() {
    let dir = board_with_sizes();
    assert_pairs(
        &dir,
        r#"
        let d = board().draft();
        d.unroute("SIG");
        let answer = d.autoroute(#{ nets: ["SIG"], time: 20 });
        emit([[answer.ok, answer.connected, answer.open], [true, ["SIG"], []]]);
        emit([answer.widthsMm.keys(), ["0.3"]]);
        emit([d.summary().ok, true]);
        "#,
        3,
    );
}

#[test]
fn a_draft_has_keepouts_of_its_own_and_new_zones() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        let corners = [[18, 17], [22, 17], [22, 19], [18, 19]];
        let closed = d.keepout(#{ layer: "F.Cu", points: corners, temporary: true });
        emit([[closed.added, closed.id, closed.layers], [true, 1, ["F.Cu"]]]);
        let track = #{ net: "SIG", layer: "F.Cu", width: 0.25, points: [[19.175, 20], [19.175, 18]] };
        let answer = d.track(track);
        emit([[answer.added, answer.violations[0].rule], [false, "keepout"]]);
        let size = #{ near: [20, 18], net: "SIG", diameter: 0.6, drill: 0.3 };
        let free = d.as_board().find_free(size).free.map(|place| place.at);
        emit([free.filter(|at| at[1] > 16.8 && at[1] < 19.2 && at[0] > 17.8 && at[0] < 22.2), []]);
        d.remove(1);
        emit([d.track(track).added, true]);
        // The rest of the settings comes from the zones that are there.
        let zone = d.zone(#{ net: "SIG", layer: "B.Cu", points: corners, priority: 3 });
        emit([[zone.added, zone.priority, zone.layers], [true, 3, ["B.Cu"]]]);
        let filled = d.summary().zones[0];
        emit([[filled.change, filled.net, filled.filled[0].layer], [zone.id, "SIG", "B.Cu"]]);
        emit([b.draft(d.items()).items() == d.items(), true]);
        "#,
        7,
    );
}

#[test]
fn a_draft_prints_moves_hides_and_erases_texts() {
    let dir = board();
    assert_pairs(
        &dir,
        r##"
        let b = board();
        let own = b.texts(#{ ref: "R1" });
        emit([own.map(|text| [text.field, text.text, text.hidden]), [["Reference", "R1", false], ["Value", "10k", true]]]);
        let d = b.draft();
        let note = d.text("SIG", #{ at: [30, 27], height: 0.8, stroke: 0.12, align: "left" });
        emit([[note.added, note.covers, note.layer], [true, [], "F.SilkS"]]);
        d.line(#{ points: [[30, 28], [32, 28], [32, 29]] });
        let hidden = d.set_text("R1.Reference", #{ hidden: true });
        emit([[hidden.textId, hidden.hidden], [own[0].textId, true]]);
        let after = d.as_board();
        emit([after.texts(#{ hidden: true, layer: "F.SilkS" }).map(|text| text.ref), ["R1"]]);
        let at = b.pad("R2", 1).at;
        let covered = d.set_text("R2.Reference", #{ at: at }).covers;
        emit([covered.filter(|one| one.what == "pad")[0].pad, "1"]);
        emit([b.draft(d.items()).items() == d.items(), true]);
        d.undo();
        d.undo();
        emit([d.summary().prints.map(|one| one.kind), ["text", "line"]]);
        let refused = "";
        try { d.erase(own[0].textId); } catch (err) { refused = err.message; }
        emit([refused.contains("Hide it with set_text"), true]);
        "##,
        8,
    );
}

#[test]
fn signals_get_vias_of_ground_beside_theirs() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        let size = #{ diameter: 0.6, drill: 0.3, width: 0.25 };
        d.via(#{ net: "SIG", at: [21, 22], diameter: 0.6, drill: 0.3 });
        let done = d.stitch(#{ beside: "SIG", radius: 1.5 } + size);
        emit([[done.ok, done.added, done.net, done.missing], [true, true, "GND", []]]);
        emit([d.stitch(#{ beside: true, radius: 1.5 } + size).added, false]);
        d.undo();
        emit([d.items().len(), 1]);
        let near = d.stitch(#{ beside: true, radius: 0.5 } + size);
        emit([[near.ok, near.missing[0].net, near.missing[0].at], [false, "SIG", [21.0, 22.0]]]);
        let t = b.draft();
        t.unroute("SIG");
        let way = #{ net: "SIG", return_vias: 1.0, layers: ["F.Cu"] } + size;
        emit([t.route(way).returnVias.missing, []]);
        "#,
        5,
    );
}

#[test]
fn a_run_of_the_router_has_wishes_of_its_own() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let d = board().draft();
        d.unroute("SIG");
        let size = #{ net: "SIG", width: 0.25, diameter: 0.6, drill: 0.3 };
        let place = #{ at: [20, 20], radius: 0.5, factor: 3 };
        let wishes = [
            #{ spacing: #{ "SI*": 0.3 } }, #{ avoid_pours: true }, #{ avoid_pours: false },
            #{ cost: #{ bend: 0.5, via: 3, layers: #{ "B.Cu": 2 }, avoid: [place] } },
        ];
        for wish in wishes {
            let answer = d.route(size + wish);
            emit([[answer.ok, answer.connected], [true, 2]]);
            d.undo();
        }
        "#,
        4,
    );
}

#[test]
fn a_draft_leads_ends_to_pads_and_cuts_corners_off() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let d = board().draft();
        d.unroute("SIG");
        // From beside the middle of a pad, with a right angle.
        let pad = d.as_board().pads("SIG")[0];
        let x = pad.at[0];
        let y = pad.at[1];
        let line = [[x + 0.05, y + 0.05], [x + 0.05, y - 2], [x + 3, y - 2]];
        let track = #{ net: "SIG", layer: "F.Cu", width: 0.25, points: line, angle: "free" };
        d.track(track + #{ force: true, snap: true });
        emit([d.items()[1].points[0], pad.at]);
        let answer = d.fix_corners(#{ nets: ["SIG"] });
        emit([[answer.ok, answer.fixed.len(), answer.fixed[0].degrees], [true, 1, 90.0]]);
        d.undo();
        emit([d.fix_corners(#{ angle: 120 }).fixed, []]);
        "#,
        3,
    );
}

/// The board with widths and vias in its net class, for the router.
fn board_with_sizes() -> ScratchDir {
    let dir = board();
    let file = dir.join("board.kicad_pro");
    let mut project: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    project["net_settings"]["classes"] = json!([{
        "name": "Default", "clearance": 0.2, "track_width": 0.3, "via_diameter": 0.6,
        "via_drill": 0.3
    }]);
    std::fs::write(&file, project.to_string()).unwrap();
    dir
}

#[test]
fn a_draft_makes_room_for_what_is_open() {
    let dir = board_with_sizes();
    assert_pairs(
        &dir,
        r#"
        let d = board().draft();
        d.unroute("SIG");
        let answer = d.improve(#{ nets: "SIG", within: 0.5, time: 20 });
        emit([[answer.ok, answer.open], [true, []]]);
        emit([[answer.before.missing - answer.after.missing, answer.steps[0].did], [2, "route"]]);
        emit([d.improve(#{ nets: "SIG" }).steps, []]);
        let told = "";
        try { d.improve(#{ push: false }); } catch (err) { told = err.message; }
        emit([told.contains("push"), true]);
        "#,
        4,
    );
}

#[test]
fn a_draft_widens_the_tracks_of_a_net() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let d = board().draft();
        let answer = d.widen(#{ net: "SIG", to: 0.4, layers: "F.Cu" });
        emit([[answer.added, answer.ids.len() > 0], [true, true]]);
        emit([d.items().filter(|item| item.kind == "track").all(|item| item.width > 0.25), true]);
        emit([d.summary().ok, true]);
        d.undo();
        emit([d.items(), []]);
        "#,
        4,
    );
}

#[test]
fn a_draft_starts_from_the_items_of_another() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        d.unroute("SIG");
        d.via(#{ net: "SIG", at: [19.175, 18], diameter: 0.6, drill: 0.3 });
        d.track(#{ net: "SIG", layer: "F.Cu", width: 0.25, points: [[19.175, 20], [19.175, 18]] });
        d.move_all([#{ ref: "R3", rotation: 90 }], #{ force: true });
        d.remove(2);
        // Through JSON, as from a file.
        let again = b.draft(parse_json(#{ items: d.items() }.to_json()).items);
        emit([again.items() == d.items(), true]);
        emit([again.summary() == d.summary(), true]);
        emit([again.items().map(|item| item.id), [1, 3, 4]]);
        // Numbers go on after the last one.
        emit([again.via(#{ net: "SIG", at: [19.175, 18], diameter: 0.6, drill: 0.3 }).id, 5]);
        // The moves of a list can be given again.
        let moves = d.items().filter(|item| item.kind == "move");
        let answer = b.draft().move_all(moves, #{ force: true });
        emit([[answer.added, answer.parts[0].ref, answer.parts[0].rotation], [true, "R3", 90.0]]);
        "#,
        5,
    );
}

#[test]
fn a_draft_can_have_rules_that_the_project_does_not_have() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let strict = b.draft(#{ rules: #{ min_hole_clearance: 0.5, classes: #{ Default: #{ track_width: 0.3 } } } });
        // Both are 0.3 mm from the hole.
        let via = #{ net: "GND", at: [22.55, 23], diameter: 0.6, drill: 0.3 };
        emit([b.draft().via(via).ok, true]);
        let violation = strict.via(via).violations[0];
        emit([[violation.rule, violation.requiredMm], ["hole-clearance", 0.5]]);
        // Questions and rules of the board with the draft on it are by them too.
        let own = strict.as_board();
        emit([own.rules("GND").minimums.hole_clearance, 0.5]);
        emit([own.rules("GND").rules.track_width, #{ mm: 0.3, from: "Default" }]);
        emit([own.check(#{ net: "GND", via: via.at, diameter: 0.6, drill: 0.3 }).ok, false]);
        emit([b.rules("GND").minimums.hole_clearance, 0.25]);
        // They go on with the items, and the last word is that of the argument.
        let items = strict.items();
        emit([b.draft(items).summary().ownRules, strict.summary().ownRules]);
        let other = b.draft(#{ items: items, rules: #{ min_hole_clearance: 0.4 } });
        emit([other.summary().ownRules.map(|own| own.mm), [0.4, 0.3]]);
        "#,
        8,
    );
}

#[test]
fn a_board_and_a_draft_say_how_many_places_for_a_via_a_pad_has() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let sizes = #{ width: 0.2, via: #{ diameter: 0.6, drill: 0.3 } };
        let bare = sizes + #{ tracks: false };
        let before = b.via_places(bare);
        emit([before.total.pads > 0 && before.pads.len() == before.total.pads, true]);
        emit([b.via_places(bare + #{ limit: 1 }).pads, [before.pads[0]]]);
        let d = b.draft();
        emit([d.via_places(bare), before]);
        d.move("R1", #{ at: [22, 17], force: true });
        let after = d.via_places(bare);
        emit([after == before, false]);
        emit([d.as_board().via_places(bare), after]);
        // A larger via has no more places than a small one.
        let large = b.via_places(bare + #{ via: #{ diameter: 1.2, drill: 0.6 } });
        emit([large.pads[0].places <= before.pads[0].places, true]);
        // In a picture it takes the same options, or true.
        emit([b.picture(#{ width: 400, via_places: bare }).width, 400]);
        emit([d.picture(#{ width: 400, via_places: sizes }).width, 400]);
        let wrong = "";
        try { b.picture(#{ via_places: "R1" }); } catch(err) { wrong = `${err}`; }
        emit([wrong.contains("a map with the keys"), true]);
        "#,
        9,
    );
}

#[test]
fn a_draft_is_drawn_where_it_changes_the_board() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        d.track(#{ net: "SIG", layer: "F.Cu", width: 0.25, points: [[19.175, 20], [19.175, 17]] });
        let img = d.picture();
        let low = img.to_mm([0, 0]);
        let high = img.to_mm([img.width, img.height]);
        emit([low[0] < 19.0 && low[1] < 17.0, high[0] > 19.4 && high[1] > 20.0, high[0] - low[0] < 15.0]);
        let part = d.picture(#{ around: "R3" });
        emit([part.to_mm([0, 0])[0] > 25.0]);
        let window = #{ xMin: 17, xMax: 22, yMin: 16, yMax: 21 };
        emit(d.picture(#{ window: window }));
        emit(d.as_board().picture(#{ window: window }));
        "#,
    ));
    assert_eq!(*data(&items[0]), json!([true, true, true]));
    assert_eq!(*data(&items[1]), json!([true]));
    let png = |product: &Product| match product {
        Product::File { artifact, .. } => Arc::clone(&artifact.bytes),
        other => panic!("{other:?}"),
    };
    assert_ne!(png(&items[2]), png(&items[3]), "the proposal is marked");
}

#[test]
fn a_sheet_has_a_picture_of_each_layer_before_and_after() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        d.track(#{ net: "SIG", layer: "F.Cu", width: 0.25, points: [[19.175, 20], [19.175, 17]] });
        let window = #{ xMin: 17, xMax: 22, yMin: 16, yMax: 21 };
        let both = #{ window: window, layers: ["F.Cu", "B.Cu"], width: 800 };
        let one = d.picture(#{ window: window, layer: "F.Cu", width: 390 });
        let sheet = d.picture(both);
        // Two square pictures and a title above them.
        emit([[sheet.width > 780, sheet.height > one.height, sheet.height < 2 * one.height], [true, true, true]]);
        let change = d.picture(both + #{ before: true });
        emit([change.height > 2 * one.height, true]);
        // The legend is below, and the positions are those of the board.
        let nets = b.picture(#{ window: window, layer: "F.Cu", color: "net", width: 390 });
        emit([[nets.height > one.height, nets.to_mm([0, 0]) == one.to_mm([0, 0])], [true, true]]);
        "#,
        3,
    );
}

#[test]
fn a_draft_member_fails_like_a_tool() {
    let dir = board();
    for (call, message) in [
        (
            r#"d.track(#{ net: "sig", layer: "F.Cu", points: [[1, 1], [2, 2]] })"#,
            "did you mean 'SIG'?",
        ),
        (
            r#"d.track(#{ net: "SIG", layer: "F.Cu", points: [[1, 1], [2, 2]], angle: 30 })"#,
            "angle is 45, 90, or",
        ),
        (
            r#"d.track(#{ net: "SIG", layer: "F.Cu", track: [[1, 1], [2, 2]] })"#,
            "unknown field `track`",
        ),
        (r#"d.via(#{ net: "SIG", at: [1] })"#, "a point is [x, y]"),
        (
            r#"d.stitch(#{ net: "GND" })"#,
            "a pad with `from`, or signals",
        ),
        (
            r#"d.stitch(#{ beside: true, near: [20, 20] })"#,
            "leave out `near`",
        ),
        (
            r#"d.stitch(#{ net: "GND", from: "R1.2" })"#,
            "the net is that of the pad",
        ),
        (r#"d.stitch(#{ from: "R1.9" })"#, "no pad on R1 '9'"),
        (r#"d.move("R9", #{ at: [1, 1] })"#, "no footprint 'R9'"),
        (r#"d.move("R1", #{})"#, "give at, rotation, or side"),
        (r#"d.move("R1", #{ side: "top" })"#, "unknown variant `top`"),
        (
            r#"d.move_all([#{ ref: "R1" }])"#,
            "R1: give at, rotation, or side",
        ),
        (r#"d.move_all([])"#, "at least one part"),
        (r#"d.arrange(#{ parts: [] })"#, "at least one part"),
        (
            r#"d.arrange(#{ parts: ["R1", "R1"] })"#,
            "R1 is in the list twice",
        ),
        (
            r#"d.arrange(#{ parts: ["R1"], wishes: [#{ ref: "R3", near: "R1.1", within: 1 }] })"#,
            "no part among those that may move 'R3'",
        ),
        (
            r#"d.arrange(#{ parts: [#{ ref: "R1", near: [1, 1] }] })"#,
            "parts: unknown field `near`",
        ),
        (
            r#"board().draft(#{ rules: #{ hole_clearance: 0.2 } })"#,
            "no rule 'hole_clearance'; did you mean 'min_hole_clearance'?",
        ),
        (
            r#"board().draft(#{ rule: #{ min_clearance: 0.2 } })"#,
            "unknown field `rule`",
        ),
        (
            r#"board().draft(#{ rules: #{ classes: #{ Defalt: #{ clearance: 0.2 } } } })"#,
            "did you mean 'Default'?",
        ),
        (
            r#"board().draft([#{ kind: "via", net: "sig", at: [1, 1] }])"#,
            "Board.draft: change 1: no net 'sig'",
        ),
        (r#"d.route("sig")"#, "did you mean 'SIG'?"),
        (
            r#"d.route(#{ vias: false })"#,
            "Draft.route: net is missing",
        ),
        (r#"d.route("SIG")"#, "no track width is given"),
        (
            r#"d.route(#{ net: "SIG", from: "R1", width: 0.2 })"#,
            "'R1' is not a pad",
        ),
        (
            r#"d.route(#{ net: "SIG", from: "R2.2", width: 0.2, vias: false })"#,
            "R2.2 is not a pad of SIG",
        ),
        (
            r#"d.route(#{ net: "SIG", width: 0.2, vias: false, layers: ["F.CU"] })"#,
            "no copper layer 'F.CU'",
        ),
        (
            r#"d.autoroute(#{ nets: ["SIG"], width: 0.2 })"#,
            "autoroute takes nets, and the sizes of their net classes",
        ),
        (r#"d.route(#{ nets: ["SIG"] })"#, "route takes one net"),
        (r#"d.autoroute(#{ keep: ["sig"] })"#, "did you mean 'SIG'?"),
        (
            r#"d.autoroute(#{ avoid_pours: "sig" })"#,
            "did you mean 'SIG'?",
        ),
        (
            r#"d.autoroute(#{ spacing: #{ "USB_*": 0.5 } })"#,
            "no net that matches 'USB_*'",
        ),
        (
            r#"d.route(#{ net: "SIG", width: 0.2, vias: false, bundles: [["SIG", "USB_*"]] })"#,
            "no net that matches 'USB_*'",
        ),
        (
            r#"d.route(#{ net: "SIG", width: 0.2, vias: false, bundles: [["SIG"]], pitch: 0.4 })"#,
            "needs two nets",
        ),
        (
            r#"d.route(#{ net: "SIG", width: 0.2, cost: #{ layers: #{ "F.Cu": 0.5 } } })"#,
            "make the others dearer",
        ),
        (
            r#"d.route(#{ net: "SIG", width: 0.2, cost: #{ bends: 2 } })"#,
            "unknown field `bends`",
        ),
        (
            r#"d.keepout(#{ points: [[1, 1], [2, 1], [2, 2]] })"#,
            "say temporary: true",
        ),
        (
            r#"d.zone(#{ net: "SIG", points: [[1, 1], [2, 1], [2, 2]] })"#,
            "a zone needs a layer",
        ),
        (r#"d.unroute("sig")"#, "did you mean 'SIG'?"),
        (r#"d.unroute(#{})"#, "say what to remove"),
        (
            r#"d.unroute(#{ pad: "R1.7" })"#,
            "Draft.unroute: no pad on R1 '7'",
        ),
        (r#"d.unroute(#{ at: [35, 35] })"#, "the nearest is"),
        ("d.remove(4)", "Draft.remove: no change '4'"),
        (r#"d.summary("sig")"#, "Draft.summary: no net 'sig'"),
        (
            r#"d.picture(#{ around: "R9" })"#,
            "Draft.picture: no net or footprint 'R9'",
        ),
        ("d.verify()", "the draft has no changes to check"),
        (
            r#"d.attempt("a", |t| { t.via(#{ net: "sig", at: [1, 1] }) })"#,
            "Draft.via: no net 'sig'",
        ),
        (r#"d.attempt("a", || 5)"#, "takes the draft: |t|"),
        (
            r#"d.attempt("a", |t| { t = board().draft(); })"#,
            "put another draft in place",
        ),
        (
            r#"d.attempt("a", |t| { t = 5; })"#,
            "put another draft in place",
        ),
        (
            r#"d.attempt("a", #{ join: "SIG" }, |t| {})"#,
            "unknown field `join`",
        ),
        (
            r#"d.attempt("a", #{ joins: "sig" }, |t| {})"#,
            "did you mean 'SIG'?",
        ),
        ("d.variants(#{ a: 5 })", "'a' is not a function"),
        (r#"d.reject("no")"#, "outside of attempt"),
        (r#"d.choose("a")"#, "Draft.choose: no attempt 'a'"),
        (
            r#"d.picture(#{ attempts: 1 })"#,
            "attempts is true or false",
        ),
        ("d.as_board().draft()", "copy the draft instead"),
        ("d.as_board().unrouted()", "use verify() of the draft"),
    ] {
        let items = emitted(script(
            &dir,
            &format!(
                "let d = board().draft(); let e = (); try {{ {call} }} catch (err) {{ e = err }} e"
            ),
        ));
        let error = data(&items[0]);
        assert_eq!(error["code"], 1, "{call}");
        let text = error["message"].as_str().unwrap();
        assert!(text.contains(message), "{call}: {error}");
        assert!(text.starts_with(error["tool"].as_str().unwrap()), "{error}");
    }
}

#[test]
fn a_schematic_answers_a_script() {
    let dir = sheets();
    let items = emitted(script(
        &dir,
        r#"
        let s = schematic();
        emit(s.parts.map(|part| `${part.ref} ${part.value} ${part.sheet}`));
        emit(s.net("SENSE"));
        emit(s.pins("U2").filter(|pin| pin.net == ()).len());
        emit(s.symbol("Device:LED").pins.map(|pin| `${pin.name} ${pin.way}`));
        emit([s.problems(), s.path.ends_with("board.kicad_sch"), schematic("board.kicad_pro").parts.len()]);
        "#,
    ));
    assert_eq!(
        *data(&items[0]),
        json!([
            "C1 10uF /Power/",
            "C2 22uF /Power/",
            "C3 100nF /MCU/",
            "J1 5 V /Power/",
            "R1 10k /MCU/",
            "R2 4k7 /MCU/",
            "U1 LDO 3.3 V /Power/",
            "U2 MCU /MCU/"
        ])
    );
    assert_eq!(
        *data(&items[1]),
        json!({
            "net": "/MCU/SENSE",
            "pins": ["R1.2", "R2.1", "U2.4"],
            "sheets": ["/MCU/"],
            "isGlobal": false
        })
    );
    assert_eq!(*data(&items[2]), json!(6));
    assert_eq!(*data(&items[3]), json!(["K left", "A right"]));
    assert_eq!(*data(&items[4]), json!([[], true, 8]));
}

#[test]
fn a_schematic_draft_is_a_value_and_a_list_of_steps() {
    let dir = sheets();
    let items = emitted(script(
        &dir,
        r#"
        let d = schematic().draft();
        d.group("Reset button", #{ sheet: "MCU" });
        d.place("R3", #{ symbol: "Device:R", value: "10k", at: [0, 0] });
        let other = d;
        other.power("+3V3", "R3.1");
        other.net("NRST", ["R3.2", "U2.~{RST}"]);
        emit([d.items().len(), other.items().len(), d.summary().openPins, other.summary().ok]);
        emit(other);
        let drawn = other.as_schematic();
        emit([drawn.net("NRST").pins, drawn.part("R3").group, other.undo(), other.summary().openPins]);
        "#,
    ));
    assert_eq!(*data(&items[0]), json!([2, 4, ["R3.1", "R3.2"], true]));
    let steps = data(&items[1]).as_array().unwrap();
    assert_eq!(steps.len(), 4);
    assert_eq!(
        (&steps[3]["kind"], &steps[3]["pins"]),
        (&json!("net"), &json!(["R3.2", "U2.~{RST}"]))
    );
    assert_eq!(
        *data(&items[2]),
        json!([["R3.2", "U2.3"], "Reset button", 4, ["R3.2"]])
    );
}

#[test]
fn a_step_that_others_need_stays() {
    let dir = sheets();
    let outcome = script(
        &dir,
        r#"
        let d = schematic().draft();
        d.sheet("Status");
        d.place("D1", #{ symbol: "Device:LED", at: [30, 30] });
        d.remove(1);
        "#,
    );
    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .notes
            .contains("SchematicDraft.remove: step 1, sheet Status, stays: step 2, place D1"),
        "{}",
        outcome.notes
    );
}

#[test]
fn a_schematic_member_fails_like_a_tool() {
    let dir = sheets();
    for (call, message) in [
        (
            r#"schematic("missing.kicad_sch")"#,
            "schematic: missing schematic",
        ),
        (r#"s.part("R9")"#, "Schematic.part: no part 'R9'; known:"),
        (r#"s.net("sense")"#, "did you mean '/MCU/SENSE'?"),
        (r#"s.symbol("Devise:R")"#, "did you mean 'Device'?"),
        (r#"s.picture(#{ page: "Power" })"#, "unknown field `page`"),
        (
            r#"d.place("R9", #{ symbol: "Device:R", at: [0, 0] })"#,
            "SchematicDraft.place: say on which sheet",
        ),
        (
            r#"d.place("R9", #{ symbol: "Device:R", sheet: "MCU" })"#,
            "say where with at: [x, y], or with from",
        ),
        (r#"d.connect("C1.1")"#, "connect needs two pins or more"),
        (r#"d.connect(5)"#, "pins are texts such as"),
        (
            r#"d.connect("C1.1", "C1.2")"#,
            "C1.1 is on +5V, and C1.2 is on GND",
        ),
        (
            r#"d.text("note", #{})"#,
            "SchematicDraft.text: missing field `at`",
        ),
        (r#"d.group("a", #{ name: "b" })"#, "name is given twice"),
        ("d.remove(9)", "the draft has no step 9"),
        ("d.as_schematic().draft()", "copy the draft instead"),
        (
            r#"d.apply(#{ onerrors: "keep" })"#,
            "unknown field `onerrors`",
        ),
        ("d.apply()", "the draft has no steps to apply"),
        ("d.verify()", "the draft has no steps to check"),
    ] {
        let source = format!("let s = schematic(); let d = s.draft(); {call}");
        let outcome = script(&dir, &source);
        assert_eq!(outcome.code, 1, "{call}");
        assert!(outcome.notes.contains(message), "{call}: {}", outcome.notes);
    }
}

/// Needs `kicad-cli`.
#[test]
#[ignore = "needs kicad-cli"]
fn a_schematic_draft_is_saved_and_taken_back() {
    let dir = sheets();
    let text = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
    let files = ["board.kicad_sch", "mcu.kicad_sch", "power.kicad_sch"];
    let before = files.map(text);
    let items = emitted(script(
        &dir,
        r#"
        let d = schematic().draft();
        d.sheet("Status");
        d.group("Status LED");
        d.place("D1", #{ symbol: "Device:LED", value: "green", at: [0, 0], rotation: 90 });
        d.place("R3", #{ symbol: "Device:R", value: "1k", pin: "2", from: "D1.A", by: [0, -4] });
        d.connect("D1.A", "R3.2");
        d.power("GND", "D1.K");
        // Nothing is on the other side of R3 yet, which is an error for KiCad.
        let refused = d.apply();
        emit([refused.ok, refused.takenBack, refused.check.appeared[0].rule]);
        d.net("LED", ["R3.1", "U2.PA1"]);
        let tried = kicad_schematic_apply(#{ changes: d, dry_run: true });
        emit([tried.ok, tried.saved, schematic().sheets.len()]);
        let done = d.apply(#{ name: "Status LED" });
        emit([done.ok, done.saved, done.name, kicad_status().schematic.ok]);
        emit(schematic().net("LED").pins);
        "#,
    ));
    assert_eq!(*data(&items[0]), json!([false, true, "pin_not_connected"]));
    assert_eq!(*data(&items[1]), json!([true, false, 3]));
    assert_eq!(*data(&items[2]), json!([true, true, "Status LED", true]));
    assert_eq!(*data(&items[3]), json!(["R3.1", "U2.5"]));
    assert!(text("status.kicad_sch").is_some());
    assert_eq!(text("power.kicad_sch"), before[2], "it has no change");

    let back = emitted(script(
        &dir,
        r#"kicad_resolve(#{ decision: "take_back", document: "schematic" })"#,
    ));
    assert_eq!(data(&back[0])["takenBack"], true);
    assert_eq!(files.map(text), before);
    assert_eq!(text("status.kicad_sch"), None);
}

#[test]
fn an_attempt_keeps_all_of_it_or_nothing() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let b = board();
        let d = b.draft();
        let base = #{ net: "SIG", layer: "F.Cu", width: 0.25 };
        let line = |points| { let args = base; args.points = points; args };
        // The second piece crosses a pad of GND: the first one goes too.
        let r = d.attempt("through R1", |t| {
            t.track(line.call([[19.175, 20], [19.175, 18]]));
            try { t.track(line.call([[19.175, 18], [20.825, 20]])); } catch { print("caught"); }
            throw "never reached";
        });
        emit([[r.ok, r.result, r.blockedAt], [false, "blocked", 2]]);
        emit([r.obstacles[0].what, "pad R1.2 (GND)"]);
        emit([d.items().len(), 0]);
        // A function of the script works on a copy and gives it back.
        fn up(t, args) { t.track(args); t }
        let r = d.attempt("up", |t| { t = up(t, line.call([[19.175, 20], [19.175, 18]])); });
        emit([[r.result, r.pieces, d.items().len()], ["kept", 1, 1]]);
        let r = d.attempt("up and through", |t| { t = up(t, line.call([[19.175, 18], [20.825, 20]])); });
        emit([[r.result, d.items().len()], ["blocked", 1]]);
        let r = d.attempt("own rule", |t| {
            t.track(line.call([[19.175, 18], [23.175, 18]]));
            if t.summary("SIG").lengthMm > 5.0 { t.reject("too long"); }
        });
        emit([[r.result, r.reason, d.items().len()], ["rejected", "too long", 1]]);
        // A loop makes each try at once, and the best is chosen later.
        for x in [27.0, 25.0, 26.0] {
            d.attempt(`x=${x}`, #{ keep: false }, |t| { t.track(line.call([[19.175, 18], [x, 18]])); });
        }
        emit([d.items().len(), 1]);
        emit([[d.choose().name, d.choose("up").name], ["up", "up"]]);
        emit([d.choose("x=25.0").result, "kept"]);
        emit([d.attempts().map(|one| one.result), ["blocked", "kept", "blocked", "rejected", "fits", "kept", "fits"]]);
        emit([d.report().contains("On the draft: 2."), true]);
        // A draft that leaves the script is the list of its changes.
        emit([#{ draft: d }, #{ draft: d.items() }]);
        "#,
        12,
    );
}

#[test]
fn variants_start_from_the_same_state() {
    let dir = board();
    assert_pairs(
        &dir,
        r#"
        let d = board().draft();
        let line = |points| #{ net: "SIG", layer: "F.Cu", width: 0.25, points: points };
        let from = [19.175, 20];
        let rows = d.variants(#{ joins: "SIG" }, #{
            a: |t| { t.track(line.call([from, [19.175, 17], [27, 17], [29.416637, 30.583363]])); },
            b: |t| { t.track(line.call([from, [19.175, 27], [29.416637, 30.583363]])); },
            c: |t| { t.track(line.call([from, [15, 20]])); },
        });
        emit([rows.map(|row| row.result), ["fits", "fits", "not joined"]]);
        emit([d.items().len(), 0]);
        let best = d.choose();
        emit([[best.name, d.summary("SIG").joined.byTracks], ["b", true]]);
        let plain = d.picture();
        let all = d.picture(#{ attempts: true });
        emit([plain.width != all.width || plain.height != all.height, true]);
        "#,
        4,
    );
}

/// `Image.width` is not on the page of `Shape`, which has a `width` too.
#[test]
fn a_type_page_lists_only_its_own_signatures() {
    let dir = board();
    let page = super::describe(&dir, Some("Shape"), false)
        .unwrap()
        .deliver(Frontend::Cli);
    let signatures = page.stdout.split("## Signatures").nth(1).unwrap();
    assert!(signatures.contains("Shape.width"), "{signatures}");
    assert!(!signatures.contains("Image."), "{signatures}");
    let page = super::describe(&dir, Some("Board"), false)
        .unwrap()
        .deliver(Frontend::Cli);
    let signatures = page.stdout.split("## Signatures").nth(1).unwrap();
    assert!(
        signatures.contains("Board.shapes(map) -> array"),
        "{signatures}"
    );
}

// Simulated circuits.

#[test]
fn a_circuit_is_a_value_and_says_what_it_leaves_out() {
    let dir = sheets();
    let items = emitted(script(
        &dir,
        r#"
        let c = schematic().circuit(["C3", "R2"]);
        let other = c;
        other.set("C3", #{ value: "50nF", esr: 0.005 });
        other.remove("R2");
        emit(c.parts);
        emit(other);
        emit([c.nets, other.gaps()]);
        other.voltage("V1", ["+3V3", "GND"], 3.3);
        emit(other.netlist(#{ time: "1us" }));
        "#,
    ));
    assert_eq!(
        *data(&items[0]),
        json!([
            {"name": "C3", "kind": "capacitor", "nets": ["+3V3", "GND"], "value": 100e-9},
            {"name": "R2", "kind": "resistor", "nets": ["/MCU/SENSE", "GND"], "value": 4700.0},
        ])
    );
    assert_eq!(
        *data(&items[1]),
        json!([{"name": "C3", "kind": "capacitor", "nets": ["+3V3", "GND"], "value": "50nF", "esr": 0.005}])
    );
    assert_eq!(
        *data(&items[2]),
        json!([
            ["+3V3", "GND", "/MCU/SENSE"],
            ["on +3V3 but not in the circuit: C2, U1, U2"]
        ])
    );
    match &items[3] {
        Product::Text(text) => assert!(text.contains("vs2 n1 0 DC 3.3e0\n"), "{text}"),
        other => panic!("not text: {other:?}"),
    }
}

#[test]
fn a_chart_is_an_image() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let line = |name, height| #{ name: name, points: [[0, 0.0], [1e-3, height], [2e-3, 0.5]] };
        let args = #{ x: "Time, s", y: "Voltage, V", levels: #{ "limit": 5 } };
        let own = chart([line.call("a", 1.0), line.call("b", 3.0)], args);
        emit(own.width);
        emit(own);
        try { chart([line.call("a", 1.0)], #{ log: "y" }); } catch (err) { emit([err.tool, err.message]); }
        "#,
    ));
    assert_eq!(*data(&items[0]), json!(1200));
    let failed = data(&items[2]);
    assert_eq!(failed[0], "chart");
    assert!(
        failed[1].as_str().unwrap().contains("logarithmic"),
        "{failed}"
    );
}

#[test]
fn a_circuit_member_fails_like_a_tool() {
    let dir = sheets();
    for (source, tool, message) in [
        (
            r#"schematic().circuit(["U1"])"#,
            "Schematic.circuit",
            "only R, C, L, and FB",
        ),
        (
            r#"schematic().circuit(["C33"])"#,
            "Schematic.circuit",
            "no part 'C33'",
        ),
        (
            r#"circuit(#{ gnd: "0V" })"#,
            "circuit",
            "unknown field `gnd`",
        ),
        (
            r#"circuit().resistor("R1", ["A"], 1)"#,
            "Circuit.resistor",
            "between two nets",
        ),
        (
            r#"circuit().resistor("R1", ["A", "GND"], "1uF")"#,
            "Circuit.resistor",
            "R1: value",
        ),
        (
            r#"circuit().set("R1", #{ value: 1 })"#,
            "Circuit.set",
            "no part 'R1'",
        ),
        (
            r#"circuit().transient(#{ time: 1 })"#,
            "Circuit.transient",
            "has no parts",
        ),
        (
            r#"circuit().transient(#{ tme: 1 })"#,
            "Circuit.transient",
            "unknown field `tme`",
        ),
        (
            r#"let c = circuit(); c.capacitor("C1", ["A", "GND"], 1e-6); c.impedance("A", #{ from: 1, to: 10 })"#,
            "Circuit.impedance",
            "no direct current can flow between A and GND",
        ),
    ] {
        let caught = format!("try {{ {source}; }} catch (e) {{ emit([e.tool, e.message]); }}");
        let items = emitted(script(&dir, &caught));
        let error = data(&items[0]);
        assert_eq!(error[0], tool, "{source}: {error}");
        assert!(
            error[1].as_str().unwrap().contains(message),
            "{source}: {error}"
        );
    }
}

/// Circuits whose solution is known: `cargo test -p pcbcraft ngspice -- --ignored`.
#[test]
#[ignore = "needs ngspice"]
fn ngspice_finds_what_is_known() {
    let dir = board();
    let outcome = script(
        &dir,
        r#"
        // R and C.
        let c = circuit();
        c.voltage("V1", ["in", "GND"], #{ step: [0, 5] });
        c.resistor("R1", ["in", "out"], "1k");
        c.capacitor("C1", ["out", "GND"], "1u");
        let t = c.transient(#{ time: "20ms" });
        let e = 2.718281828;
        emit([t.at("out", "1ms"), 5.0 * (1.0 - 1.0 / e)]);
        emit([t.crossings("out", 2.5)[0].time, 0.00069315]);
        emit([t.energy("R1"), 1.25e-5]);
        emit([t.energy("C1"), 1.25e-5]);
        emit([t.energy("V1"), -2.5e-5]);
        // A ringing R, L, and C.
        let c = circuit();
        c.voltage("V1", ["in", "GND"], #{ step: [0, 12] });
        c.inductor("L1", ["in", "out"], #{ value: "1uH", resistance: "0.1Ω" });
        c.capacitor("C1", ["out", "GND"], "10uF");
        let damping = 0.05 * 10.0.sqrt();
        let over = (-3.14159265 * damping / (1.0 - damping * damping).sqrt()).exp();
        emit([c.transient(#{ time: "100us" }).signal("out").max, 12.0 * (1.0 + over)]);
        // At the resonance the gain is 1 / (2 z sqrt(1 - z²)).
        let sweep = #{ from: "10kHz", to: "100kHz", points: 1000 };
        let peak = 1.0 / (2.0 * damping * (1.0 - damping * damping).sqrt());
        emit([c.gain("V1", "out", sweep).max.db, 20.0 * peak.log()]);
        let low = c.impedance("out", #{ from: 1, to: 10 }).min;
        emit([low.ohm, 0.1]);
        // A capacitor that keeps a converter running.
        let c = circuit();
        c.capacitor("C1", ["v", "GND"], #{ value: "470uF", start: 12 });
        c.load("X", ["v", "GND"], #{ power: "6W", above: 5 });
        let t = c.transient(#{ time: "10ms" });
        emit([t.crossings("v", 8)[0].time, 470e-6 * (144.0 - 64.0) / 12.0]);
        // A bead has about its ohms at 100 MHz, and those of its winding at rest.
        // The parallel ways: 1/600 S, and 1/1200 S less those of 0.6 pF.
        let c = circuit();
        c.bead("FB1", ["a", "GND"], #{ value: "600R", resistance: "0.4Ω" });
        let sweep = #{ from: "99.9MHz", to: "100.1MHz", points: 1000 };
        emit([c.impedance("a", sweep).max.ohm, 578.7]);
        emit([c.impedance("a", #{ from: 1, to: 10 }).min.ohm, 0.4]);
        // Diodes: a clamp, and one that conducts.
        let c = circuit();
        c.current("I1", ["GND", "v"], 10);
        c.resistor("R1", ["v", "GND"], "1M");
        c.diode("D1", ["GND", "v"], #{ forward: 0.9, at: 1, breakdown: 26.7, clamp: 38.9, clamp_at: 15.4 });
        emit([c.transient(#{ time: 1 }).at("v", 0.5), 26.7 + 10.0 * (38.9 - 26.7) / 15.4]);
        c.remove("D1");
        c.diode("D1", ["v", "GND"], #{ forward: 3, at: 10 });
        emit([c.transient(#{ time: 1 }).at("v", 0.5), 3.0]);
        // A MOSFET that is on, and one in saturation: 2.5 A/V² from 50 mΩ at 8 V over the threshold.
        let c = circuit();
        let fet = #{ channel: "n", threshold: 2, resistance: "50mΩ", at: 10 };
        c.mosfet("Q1", #{ drain: "d", gate: "g", source: "GND" }, fet);
        c.voltage("V1", ["g", "GND"], 10);
        c.current("I1", ["GND", "d"], 1);
        emit([c.transient(#{ time: 1 }).at("d", 0.5), 8.0 - (64.0 - 0.8).sqrt()]);
        c.remove("I1");
        c.voltage("V2", ["d", "GND"], 10);
        c.set("V1", #{ value: 3 });
        emit([c.transient(#{ time: 1 }).at("I(Q1)", 0.5), 1.25]);
        // The current into the gate and the capacitance to the drain make the slope.
        let c = circuit();
        c.voltage("V1", ["v", "GND"], 10);
        c.resistor("R1", ["v", "d"], "1M");
        fet.ciss = "200pF";
        fet.crss = "100pF";
        c.mosfet("Q1", #{ drain: "d", gate: "g", source: "GND" }, fet);
        c.resistor("R2", ["g", "GND"], "100G");
        c.current("I1", ["GND", "g"], #{ step: [0, "1uA"] });
        let t = c.transient(#{ time: "2ms" });
        emit([t.crossings("d", 2)[0].time - t.crossings("d", 8)[0].time, 6e-4]);
        // Against reverse polarity: through the diode first, then through the channel.
        let c = circuit();
        c.voltage("V1", ["in", "GND"], #{ step: [0, 12], rise: "1ms" });
        c.mosfet("Q1", #{ drain: "in", gate: "GND", source: "out" }, #{ channel: "p", threshold: 2, resistance: "50mΩ", at: 10 });
        c.resistor("R1", ["out", "GND"], 12);
        let t = c.transient(#{ time: "2ms" });
        // The end at the higher voltage is the one that counts, so 10 V over the threshold.
        emit([t.signal(["in", "out"]).last, 10.0 - (100.0 - 2.0 * 11.96 / 12.0 / 2.5).sqrt()]);
        // 0.8 V at 1 A, of which 5 mV are resistance, are 0.727 V at 90 mA.
        emit([t.at("out", "0.15ms"), 1.8 - 0.727]);
        c.set("V1", #{ step: [0, -12], rise: "1ms" });
        if c.transient(#{ time: "2ms" }).signal("out").min < -0.01 { throw "it conducts backwards"; }
        // A capacitor that loses by the voltage: 7.5 uC bring it to 10 V, and 11.25 uC to
        // 20 V. What went in comes out again.
        let c = circuit();
        c.capacitor("bent", ["v", "GND"], #{ value: "1uF", keeps: #{ "20V": 0.25, "0V": 1, "10V": 0.5 }, esr: 0 });
        c.resistor("leak", ["v", "GND"], "1G");
        c.current("I1", ["GND", "v"], #{ points: [[0, 0], ["1us", "1mA"], ["15ms", "1mA"], ["15.002ms", "-1mA"]] });
        let t = c.transient(#{ time: "40ms" });
        emit([t.crossings("v", 10)[0].time, 7.5e-3]);
        emit([t.crossings("v", 20)[0].time, 11.25e-3]);
        emit([t.crossings("v", 10)[1].time, 22.5e-3]);
        emit([t.crossings("v", -10)[0].time, 37.5e-3]);
        // It may begin with a voltage, and then has the charge of it.
        let c2 = c;
        c2.set("bent", #{ start: 10 });
        c2.set("I1", #{ value: "1mA" });
        emit([c2.transient(#{ time: "10ms" }).crossings("v", 20)[0].time, 3.75e-3]);
        // Over frequency it is as it is at its voltage: 0.25 uF at 20 V, 0.75 uF at 5 V.
        c.remove("I1");
        c.voltage("V1", ["far", "GND"], 20);
        c.resistor("R1", ["far", "v"], "1M");
        let at = #{ from: 1000, to: 1001 };
        emit([c.impedance("v", at).max.ohm, 1.0 / (6.2831853 * 1000.0 * 0.25e-6)]);
        c.set("V1", #{ value: 5 });
        emit([c.impedance("v", at).max.ohm, 1.0 / (6.2831853 * 1000.0 * 0.75e-6)]);
        // Something that has no voltage across it is named.
        c.capacitor("idle", ["v", "other"], #{ value: "1nF", keeps: #{ "0V": 1, "10V": 0.5 }, esr: 0 });
        c.resistor("R2", ["other", "v"], "1M");
        c.impedance("v", at);
        c.set("V1", #{ value: 0 });
        try { c.impedance("v", at); throw "it took capacitors without a voltage"; }
        catch (err) { if !`${err.message}`.contains("bent, idle would count in full") { throw err; } }
        "#,
    );
    let gap = "- no ESR: C1\n";
    assert_eq!(outcome.notes.matches(gap).count(), 1, "{}", outcome.notes);
    for note in [
        "- the voltage goes beyond the 20 V up to which the capacitance is known: bent.",
        "- no voltage across it at rest, so all of its capacitance: idle\n",
    ] {
        assert!(outcome.notes.contains(note), "{}", outcome.notes);
    }
    let items = emitted(outcome);
    assert_eq!(items.len(), 25);
    for (index, item) in items.iter().enumerate() {
        let pair = data(item);
        let (found, wanted) = (pair[0].as_f64().unwrap(), pair[1].as_f64().unwrap());
        let share = (found - wanted).abs() / wanted.abs();
        assert!(share < 2e-3, "{index}: {found} is not {wanted}");
    }
}

/// Ports with a clamp and two ceramic capacitors that nearly nothing damps. A
/// large current goes from one part to another here in no time.
#[test]
#[ignore = "needs ngspice"]
fn ngspice_does_not_give_up_on_a_pulse() {
    let outcome = script(
        &board(),
        r#"
        let given_up = [];
        for level in [["surge", "2kV"], ["esd", "8kV"], ["burst", "4kV"]] { for farads in [1e-9, 1e-7] {
        for henries in [0.05e-9, 0.3e-9, 0.7e-9, 3e-9] { for supply in [(), 18] { for turned in [false, true] { for both in [false, true] {
        for keeps in [(), #{ "0V": 1, "10V": 0.6, "25V": 0.2 }] {
            // What is lost under voltage matters where there is one.
            if keeps != () && supply == () { continue; }
            let c = circuit();
            c.capacitor("C1", ["VIN", "GND"], #{ value: farads, esr: "5mΩ", esl: "1nH" });
            c.capacitor("C2", ["VIN", "GND"], #{ value: "500nF", keeps: keeps, esr: "5mΩ", esl: "1nH" });
            let clamp = #{ breakdown: 26.7, clamp: 38.9, clamp_at: 5.1 };
            if both { clamp.both_ways = true; } else { clamp.forward = 0.9; clamp.at = 1; }
            c.diode("D1", ["foot", "VIN"], clamp);
            c.inductor("way", ["foot", "GND"], #{ value: henries, resistance: 0 });
            let what = #{ kind: level[0], level: level[1], turned: turned };
            if supply != () { what.supply = supply; }
            // A whole burst takes some seconds, so only a few circuits get one.
            if level[0] == "burst" && (henries > 0.1e-9 || turned || keeps != ()) { what.pulses = 3; }
            if both { c.resistor("leak", ["VIN", "GND"], "1M"); }
            let look = c.disturb(["VIN", "GND"], what);
            try { c.transient(#{ time: look.time, step: look.step }); }
            catch (err) { given_up.push([level[0], farads, henries, supply, turned, both, keeps, err.message]); }
        } } } } } } }
        emit(given_up);
        "#,
    );
    assert_eq!(*data(&emitted(outcome)[0]), json!([]));
}
