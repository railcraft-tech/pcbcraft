use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use rhai::Dynamic;
use serde_json::json;

use super::api::{function_name, Kind, EXPOSED, INDEX};
use super::{convert, run, signatures, Limits, Request, Session};
use crate::commands::output::{
    Artifact, Frontend, MediaType, Outcome, Product, ScratchDir, Target,
};
use crate::commands::tools;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/two-resistors");
const PAGES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/user-guide/scripting-api"
);

fn board() -> ScratchDir {
    let dir = ScratchDir::new("script-test");
    for file in ["board.kicad_pcb", "board.kicad_pro"] {
        std::fs::copy(Path::new(FIXTURE).join(file), dir.join(file)).unwrap();
    }
    dir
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
    let mut expected = BTreeSet::new();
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
        if value.is::<Artifact>() || value.is::<super::values::Image>() {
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
    let session = Session::new(Path::new("/"), Frontend::Mcp, None);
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
            text: String::new(),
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
        operations: 10_000,
        ..Limits::default()
    };
    let loops = script_with(&dir, "loop {}", limits);
    assert_eq!(loops.code, 1);
    assert!(loops.notes.contains("operations"), "{}", loops.notes);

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
            csv: to_csv(rows, ["Comment"]),
            centre: centre(pad),
            inside: bounds(pad).xMin < centre(pad)[0],
        }
        "#,
    ));
    let value = data(&items[0]);
    assert_eq!(value["ohms"], 4700.0);
    assert!((value["farads"].as_f64().unwrap() - 1e-7).abs() < 1e-15);
    assert_eq!(value["csv"], "Comment\n4k7\n100nF\n");
    assert_eq!(value["centre"].as_array().unwrap().len(), 2);
    assert_eq!(value["inside"], true);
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
    assert!(unknown.unwrap_err().to_string().contains("Artifact"));
    let json = super::describe(&dir, None, true).unwrap();
    assert_eq!(data(&json.product).as_array().unwrap().len(), EXPOSED.len());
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

const GUIDES: &[&str] = &[
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/user-guide/scripting.md"
    ),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dist/.skills/pcbcraft-scripting/SKILL.md"
    ),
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
    let session = std::rc::Rc::new(Session::new(&dir, Frontend::Mcp, None));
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

fn run_examples(only_with: &[&str]) {
    let dir = board();
    for page in GUIDES {
        for (source, needs) in examples(page) {
            if needs.iter().map(String::as_str).collect::<Vec<_>>() != only_with {
                continue;
            }
            let output = script(&dir, &source).deliver(Frontend::Mcp);
            assert_eq!(output.code, 0, "{page}:\n{source}\n{}", output.stderr);
        }
    }
}

#[test]
fn the_board_examples_in_the_guide_and_the_skill_run() {
    run_examples(&[]);
}

/// Needs `kicad-cli`: `cargo test -p pcbcraft -- --ignored kicad_examples`.
#[test]
#[ignore = "needs kicad-cli"]
fn the_kicad_examples_in_the_guide_and_the_skill_run() {
    run_examples(&["kicad-cli"]);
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
fn a_failed_test_run_reports_through_the_tool_error() {
    let dir = board();
    let items = emitted(script(
        &dir,
        r#"
        let error = ();
        try {
            tests_single_run(#{ type_name: "JLCPCBDFM", spec: #{ project: "board.kicad_pro" } })
        } catch (err) { error = err }
        error
        "#,
    ));
    let error = data(&items[0]);
    assert_eq!(error["code"], 1);
    assert!(
        error["output"].as_str().unwrap().contains("annular-ring"),
        "{error}"
    );
    assert!(
        error["message"].as_str().unwrap().contains("annular-ring"),
        "{error}"
    );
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
