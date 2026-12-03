//! One function per CLI command. The MCP server calls the same functions.

use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use clap::ValueEnum;

use self::args::{
    BoardProfile, OutputFormat, ALTERNATIVES_FORMATS, DISTANCE_FORMATS, DUMP_FORMATS,
    NET_CLASS_FORMATS,
};
use self::geometry::GeometryKind;
use self::output::CommandOutput;

pub mod args;
pub mod board;
pub mod components;
pub mod export;
pub mod geometry;
pub mod mcp;
pub mod net;
pub mod output;
pub mod parts;
pub mod skills;
pub mod tests_cmd;

pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
    pub call: fn(&Value) -> CommandOutput,
    /// Field names of the argument struct, for the schema congruence test.
    #[cfg(test)]
    fields: fn() -> &'static [&'static str],
    /// Deserializes arguments without running the command.
    #[cfg(test)]
    parses: fn(&Value) -> Result<(), String>,
}

/// Builds a [`Tool`] whose arguments deserialize into the type named in `run`.
macro_rules! tool {
    (
        name: $name:literal,
        description: $description:expr,
        input_schema: $schema:expr,
        run: |$cwd:ident, $args:ident: $ty:ty| $body:expr $(,)?
    ) => {
        Tool {
            name: $name,
            description: $description,
            input_schema: $schema,
            call: |value| invoke(value, |$cwd: &Path, $args: $ty| $body),
            #[cfg(test)]
            fields: tests::field_names::<$ty>,
            #[cfg(test)]
            parses: |value| {
                serde_json::from_value::<$ty>(value.clone())
                    .map(drop)
                    .map_err(|err| err.to_string())
            },
        }
    };
}

pub fn tools() -> &'static [Tool] {
    use std::sync::OnceLock;
    static TOOLS: OnceLock<Vec<Tool>> = OnceLock::new();
    TOOLS.get_or_init(registry).as_slice()
}

fn registry() -> Vec<Tool> {
    let files = json!({
        "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file."},
        "output": {"type": "string", "description": "Output file. Use - for stdout where the command allows it."},
        "schematic": {"type": "string"},
        "board": {"type": "string"}
    });
    let directory = json!({
        "directory": {"type": "string", "description": "Directory of JSON files. Defaults to tests/pcbcraft."}
    });
    vec![
        tool! {
            name: "board_setup",
            description: "Raise KiCad board rules to a JLCPCB, PCBWay, or custom JSON profile, or pass profile show to print the current rules. A write checks the files with kicad-cli and restores them if they do not load.",
            input_schema: schema(
                json!({
                    "profile": {"type": "string", "enum": profile_names(), "description": "jlcpcb, pcbway, custom, or show. show prints the current board rules and does not write files."},
                    "file": {"type": "string", "description": "JSON profile. Required when profile is custom."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file."},
                    "mask": {"type": "string", "description": "Solder-mask color. Defaults to green."}
                }),
                &["profile"],
            ),
            run: |cwd, args: args::BoardSetupArgs| board::setup(cwd, &args),
        },
        tool! {
            name: "board_net_classes_list",
            description: "List the net classes in the KiCad project, with the patterns and assignments that put nets in them.",
            input_schema: schema(
                json!({
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file."},
                    "format": format_property(NET_CLASS_FORMATS, "human or json. Defaults to human. text is an older name for human.")
                }),
                &[],
            ),
            run: |cwd, args: args::NetClassListArgs| board::net_classes_list(cwd, &args),
        },
        tool! {
            name: "board_net_classes_add",
            description: "Add a net class to the KiCad project. Lengths are millimetres, for example 0.2 or 0.2mm; an omitted length comes from Default. pattern adds net name patterns that assign nets to the class. An existing name is refused unless replace is true, which changes only the given fields and adds the new patterns.",
            input_schema: schema(
                json!({
                    "name": {"type": "string", "description": "Class name, for example Power."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file."},
                    "clearance": length("Copper clearance."),
                    "track_width": length("Track width."),
                    "via_diameter": length("Via pad diameter."),
                    "via_drill": length("Via drill."),
                    "microvia_diameter": length("Microvia pad diameter."),
                    "microvia_drill": length("Microvia drill."),
                    "diff_pair_width": length("Differential pair track width."),
                    "diff_pair_gap": length("Differential pair gap."),
                    "diff_pair_via_gap": length("Differential pair via gap."),
                    "pattern": {"type": "array", "items": {"type": "string"}, "description": "Net name patterns that put nets in the class, for example [\"VBUS*\", \"+5V\"]. * is any run of characters and ? is one. Patterns already on the class are kept."},
                    "priority": {"type": "integer", "description": "Lower numbers win when several classes match a net. Defaults to after the last class."},
                    "replace": {"type": "boolean", "description": "Change an existing class. Fields not given are kept."}
                }),
                &["name"],
            ),
            run: |cwd, args: args::NetClassAddArgs| board::net_classes_add(cwd, &args),
        },
        tool! {
            name: "board_net_classes_remove",
            description: "Remove a net class from the KiCad project. Default cannot be removed. A class still named by net patterns or assignments is refused unless force is true, which removes those too.",
            input_schema: schema(
                json!({
                    "name": {"type": "string", "description": "Class name."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file."},
                    "force": {"type": "boolean", "description": "Also remove the net patterns and assignments that name the class."}
                }),
                &["name"],
            ),
            run: |cwd, args: args::NetClassRemoveArgs| board::net_classes_remove(cwd, &args),
        },
        tool! {
            name: "export_bom",
            description: "Write a JLCPCB-shaped bill of materials.",
            input_schema: schema(files.clone(), &[]),
            run: |cwd, args: args::FileArgs| export::bom(cwd, &args),
        },
        tool! {
            name: "export_pos",
            description: "Write the raw KiCad position file.",
            input_schema: schema(files.clone(), &[]),
            run: |cwd, args: args::FileArgs| export::pos(cwd, &args),
        },
        tool! {
            name: "export_cpl",
            description: "Correct rotation and offset, then write the five JLCPCB columns.",
            input_schema: schema(
                json!({
                    "input": {"type": "string", "description": "A project, a board, or an existing position CSV."},
                    "output": {"type": "string"},
                    "bom": {"type": "string"},
                    "local": {"type": "string"},
                    "db": {"type": "string"},
                    "corrections": {"type": "array", "items": {"type": "string"}},
                    "update": {"type": "boolean"},
                    "cache_dir": {"type": "string"},
                    "dry_run": {"type": "boolean"},
                    "quiet": {"type": "boolean"},
                    "schematic": {"type": "string"},
                    "board": {"type": "string"}
                }),
                &[],
            ),
            run: |cwd, args: args::CplArgs| export::cpl(cwd, &args),
        },
        tool! {
            name: "export_gerbers",
            description: "Write Gerbers and drill files into a zip.",
            input_schema: schema(files.clone(), &[]),
            run: |cwd, args: args::FileArgs| export::gerbers(cwd, &args),
        },
        tool! {
            name: "export_drawing",
            description: "Write a 2D drawing on one A4 page.",
            input_schema: schema(
                json!({
                    "input": {"type": "string"},
                    "output": {"type": "string"},
                    "side": {"type": "string", "description": "side or back. Omit it to put both faces on one page."},
                    "full": {"type": "boolean", "description": "Full color for the selected face."},
                    "board": {"type": "string"}
                }),
                &[],
            ),
            run: |cwd, args: args::DrawingArgs| export::drawing(cwd, &args),
        },
        tool! {
            name: "export_2d",
            description: "Write a square PNG of the orthographic 3D view.",
            input_schema: schema(
                json!({
                    "input": {"type": "string"},
                    "board": {"type": "string"},
                    "symbol": {"type": "string", "description": "Footprint reference to frame, for example J1."},
                    "side": {"type": "string", "description": "front or back. Defaults to front."},
                    "around_space": {"type": "string", "description": "Extra space around the symbol. Defaults to 5mm. Requires symbol."},
                    "width": {"type": "integer", "description": "Square image side in pixels. Defaults to 1024."},
                    "output": {"type": "string"}
                }),
                &[],
            ),
            run: |cwd, args: args::TwoDArgs| export::two_d(cwd, &args),
        },
        tool! {
            name: "tests_run",
            description:
                "Run the JSON tests. Exit code 1 is a failure and 2 is a schema or setup error.",
            input_schema: schema(
                json!({
                    "directory": {"type": "string", "description": "Directory of JSON files. Defaults to tests/pcbcraft."},
                    "name": {"type": "string", "description": "One test file, without an extension. This is not a subtest."},
                    "group": {"type": "string", "description": "Run the files named under tests.groups in pcbcraft.yaml. Not together with name."},
                    "junit_xml": {"type": "string", "description": "Write a JUnit XML report to this path. Relative to cwd. The console output stays."}
                }),
                &[],
            ),
            run: |cwd, args: args::RunArgs| tests_cmd::run(cwd, &args, false),
        },
        tool! {
            name: "tests_list",
            description: "List the tests in the directory, then the types this program can run.",
            input_schema: schema(directory.clone(), &[]),
            run: |cwd, args: args::TestsDir| tests_cmd::list(cwd, &args),
        },
        tool! {
            name: "tests_init_defaults",
            description: "Write erc-test, drc-test, and availability-test when they are missing.",
            input_schema: schema(directory.clone(), &[]),
            run: |cwd, args: args::TestsDir| tests_cmd::init_defaults(cwd, &args),
        },
        tool! {
            name: "tests_init_type",
            description:
                "Write one test file. Requires a type and a file name without an extension.",
            input_schema: schema(
                json!({
                    "type_name": {"type": "string", "description": "Validator type."},
                    "name": {"type": "string", "description": "File name without an extension."},
                    "directory": {"type": "string", "description": "Directory of JSON files. Defaults to tests/pcbcraft."}
                }),
                &[],
            ),
            run: |cwd, args: args::InitTypeArgs| tests_cmd::init_type(cwd, &args),
        },
        tool! {
            name: "tests_single_run",
            description: "Run one test type from a spec object. Does not write a file. Exit code 1 is a failure and 2 is a schema or setup error.",
            input_schema: schema(
                json!({
                    "type_name": {"type": "string", "description": "Validator type, for example ERCValidator."},
                    "spec": {
                        "type": "object",
                        "description": "Test spec. The same object a test file stores under spec. project is relative to cwd.",
                        "additionalProperties": true
                    }
                }),
                &["type_name", "spec"],
            ),
            run: |cwd, args: args::SingleRunArgs| tests_cmd::single_run(cwd, &args, false),
        },
        tool! {
            name: "parts_alternatives",
            description: "Search supplier catalogs from a YAML spec.",
            input_schema: schema(
                json!({
                    "spec": {"type": "string"},
                    "limit": {"type": "integer", "description": "Defaults to 10."},
                    "include_out_of_stock": {"type": "boolean"},
                    "basic": {"type": "boolean"},
                    "format": format_property(ALTERNATIVES_FORMATS, "human prints a report, yaml the same data. Defaults to human. text is an older name for human.")
                }),
                &["spec"],
            ),
            run: |cwd, args: args::AltArgs| parts::alternatives(cwd, &args),
        },
        tool! {
            name: "parts_search",
            description: "Search the JLCPCB assembly catalog by keyword and product attributes. Results are JSON.",
            input_schema: schema(
                json!({
                    "supplier": {"type": "string", "description": "jlcpcb"},
                    "query": {"type": "string", "description": "Keyword, for example resistor or STM32F103C8T6."},
                    "params": {"type": "string", "description": "JSON file of product attributes. Relative paths are resolved from cwd. The same object as attributes."},
                    "param": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Attributes as key=value, for example [\"Resistance=10kΩ\"]. Repeat a key to OR those values."
                    },
                    "attributes": {
                        "type": "object",
                        "description": "Product attributes. Each value is a string or a list of strings. package and manufacturer filter those fields. Any other key is a catalog attribute in the catalog's own spelling, for example {\"Resistance\":\"10kΩ\",\"Tolerance\":\"±1%\"}. A list is OR. Different keys are AND.",
                        "additionalProperties": {
                            "anyOf": [
                                {"type": "string"},
                                {"type": "array", "items": {"type": "string"}}
                            ]
                        }
                    },
                    "limit": {"type": "integer", "description": "Maximum hits. Defaults to 10. At most 50."},
                    "include_out_of_stock": {"type": "boolean"},
                    "basic": {"type": "boolean", "description": "Basic parts only."}
                }),
                &["supplier", "query"],
            ),
            run: |cwd, args: args::SearchArgs| parts::search(cwd, &args),
        },
        tool! {
            name: "parts_download_model",
            description: "Download EasyEDA footprints and STEP models for LCSC numbers into a local KiCad library.",
            input_schema: schema(
                json!({
                    "lcsc": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "LCSC numbers, for example [\"C2040\"]."
                    },
                    "library": {
                        "type": "string",
                        "description": "Directory that will contain EasyEDA.pretty and EasyEDA.3dshapes. Defaults to .pcbcraft under cwd."
                    },
                    "project": {
                        "type": "string",
                        "description": "KiCad project file. When set, its sibling fp-lib-table gains the EasyEDA library."
                    }
                }),
                &["lcsc"],
            ),
            run: |cwd, args: args::DownloadArgs| parts::download(cwd, &args, false),
        },
        tool! {
            name: "parts_download_datasheet",
            description: "Download an LCSC datasheet and write it as markdown with local images.",
            input_schema: schema(
                json!({
                    "supplier": {"type": "string", "description": "lcsc"},
                    "part": {"type": "string", "description": "LCSC number, for example C55266."},
                    "output_dir": {"type": "string", "description": "Directory for datasheet.md, datasheet.pdf, images, and extra. Relative paths are resolved from cwd."}
                }),
                &["supplier", "part", "output_dir"],
            ),
            run: |cwd, args: args::DatasheetArgs| parts::download_datasheet(cwd, &args),
        },
        tool! {
            name: "components_sync",
            description: "Fetch LCSC and PCBWay cards for parts on the schematic.",
            input_schema: schema(
                json!({
                    "input": {"type": "string"},
                    "refresh": {"type": "boolean"}
                }),
                &[],
            ),
            run: |cwd, args: args::SyncArgs| components::sync(cwd, &args),
        },
        tool! {
            name: "components_show",
            description: "Print one catalog card from the local database as JSON.",
            input_schema: schema(
                json!({
                    "part": {"type": "string", "description": "LCSC or PCBWay catalog number, for example C12345."},
                    "input": {"type": "string"}
                }),
                &["part"],
            ),
            run: |cwd, args: args::ShowArgs| components::show(cwd, &args),
        },
        tool! {
            name: "net_dump",
            description: "Print the graph and pin list of one net.",
            input_schema: schema(
                json!({
                    "name": {"type": "string"},
                    "project": {"type": "string"}
                }),
                &["name"],
            ),
            run: |cwd, args: args::NetDumpArgs| net::dump(cwd, &args),
        },
        tool! {
            name: "geometry_dump",
            description: "Print outlines on the whole board, or inside a window.",
            input_schema: schema(
                json!({
                    "window": {"type": "string", "description": "XMIN-XMAXxYMIN-YMAX, for example 0-50x0-40."},
                    "all": {"type": "boolean"},
                    "detailed": {"type": "boolean"},
                    "detailed_precision": {"type": "number", "description": "Sampling step in millimetres. Defaults to 0.01."},
                    "layer": {"type": "array", "items": {"type": "string"}, "description": "Layers to keep, for example [\"F.Cu\"]. Edge.Cuts and drills are always kept. Omit it to keep every layer."},
                    "format": format_property(DUMP_FORMATS, "json or png. Defaults to json."),
                    "output": {"type": "string", "description": "JSON defaults to stdout. PNG defaults to pcb-geometry.png."},
                    "board": {"type": "string"},
                    "input": {"type": "string"}
                }),
                &[],
            ),
            run: |cwd, args: geometry::DumpArgs| geometry::run(cwd, GeometryKind::Dump(args)),
        },
        tool! {
            name: "geometry_is_occupied",
            description: "Report whether a point is inside a blocking area.",
            input_schema: schema(
                json!({
                    "x": {"type": "number"},
                    "y": {"type": "number"},
                    "size": {"type": "number", "description": "Side of the square around the point, in millimetres. Defaults to 10."},
                    "detailed": {"type": "boolean"},
                    "detailed_precision": {"type": "number", "description": "Defaults to 0.01."},
                    "layer": {"type": "array", "items": {"type": "string"}, "description": "Layers that count, for example [\"F.Cu\"]. Edge.Cuts and drills always count. Omit it to count every layer."},
                    "board": {"type": "string"},
                    "input": {"type": "string"}
                }),
                &["x", "y"],
            ),
            run: |cwd, args: geometry::OccupiedArgs| geometry::run(cwd, GeometryKind::IsOccupied(args)),
        },
        tool! {
            name: "geometry_find_symbol",
            description: "Print the shapes of one footprint placed on the board.",
            input_schema: schema(
                json!({
                    "reference": {"type": "string", "description": "Footprint reference, for example U1."},
                    "board": {"type": "string"},
                    "input": {"type": "string"}
                }),
                &["reference"],
            ),
            run: |cwd, args: geometry::FindSymbolArgs| geometry::run(cwd, GeometryKind::FindSymbol(args)),
        },
        tool! {
            name: "geometry_get_distance_between",
            description: "Report the edge-to-edge gap and centre-to-centre distance between two footprints, with every object that sits within a radius of each. Pass format json for the same numbers as JSON.",
            input_schema: schema(
                json!({
                    "symbol1": {"type": "string", "description": "Footprint reference, for example R1."},
                    "symbol2": {"type": "string", "description": "The other footprint reference, for example R2."},
                    "neighbours_dist": {"type": "string", "description": "Radius around each footprint whose objects are listed, for example 2mm. Defaults to 2mm."},
                    "format": format_property(DISTANCE_FORMATS, "human or json. Defaults to human. text is an older name for human."),
                    "board": {"type": "string"},
                    "input": {"type": "string"}
                }),
                &["symbol1", "symbol2"],
            ),
            run: |cwd, args: geometry::DistanceArgs| geometry::run(cwd, GeometryKind::GetDistanceBetween(args)),
        },
        tool! {
            name: "skills_install",
            description: "Write the skills bundled in this binary into .cursor/skills/pcbcraft or .claude/skills/pcbcraft. global writes them in the home directory.",
            input_schema: schema(
                json!({
                    "target": {"type": "string", "enum": ["cursor", "claude"], "description": "cursor writes .cursor/skills/pcbcraft. claude writes .claude/skills/pcbcraft."},
                    "global": {"type": "boolean", "description": "Write into the home directory: ~/.cursor/skills/pcbcraft or ~/.claude/skills/pcbcraft. Omit it to write into the project."}
                }),
                &["target"],
            ),
            run: |cwd, args: args::InstallSkillsArgs| skills::install(cwd, &args),
        },
    ]
}

fn invoke<T, F>(value: &Value, run: F) -> CommandOutput
where
    T: DeserializeOwned,
    F: FnOnce(&Path, T) -> CommandOutput,
{
    let (cwd, rest) = match split_cwd(value) {
        Ok(pair) => pair,
        Err(output) => return output,
    };
    match serde_json::from_value(rest) {
        Ok(args) => run(&cwd, args),
        Err(err) => CommandOutput::error(2, format!("{err}\n")),
    }
}

fn split_cwd(value: &Value) -> Result<(PathBuf, Value), CommandOutput> {
    let Some(object) = value.as_object() else {
        return Err(CommandOutput::error(2, "arguments must be an object\n"));
    };
    let Some(cwd) = object.get("cwd") else {
        return Err(CommandOutput::error(2, "cwd is required\n"));
    };
    let Some(text) = cwd.as_str() else {
        return Err(CommandOutput::error(2, "cwd must be a string\n"));
    };
    let path = PathBuf::from(text);
    if !path.is_absolute() {
        return Err(CommandOutput::error(2, "cwd must be an absolute path\n"));
    }
    if !path.is_dir() {
        return Err(CommandOutput::error(
            2,
            format!("cwd is not a directory: {}\n", path.display()),
        ));
    }
    let mut rest = object.clone();
    rest.remove("cwd");
    Ok((path, Value::Object(rest)))
}

/// Allowed `format` values. `text` is listed beside `human` for older callers.
fn format_property(allowed: &[OutputFormat], description: &str) -> Value {
    let mut names = allowed.iter().map(|f| f.name()).collect::<Vec<_>>();
    if allowed.contains(&OutputFormat::Human) {
        names.push("text");
    }
    json!({"type": "string", "enum": names, "description": description})
}

fn length(description: &str) -> Value {
    json!({"type": "string", "description": format!("{description} Millimetres, for example 0.2 or 0.2mm.")})
}

fn profile_names() -> Vec<String> {
    BoardProfile::value_variants()
        .iter()
        .filter_map(|profile| profile.to_possible_value())
        .map(|value| value.get_name().to_string())
        .collect()
}

fn schema(mut properties: Value, extra_required: &[&str]) -> Value {
    properties.as_object_mut().expect("schema").insert(
        "cwd".into(),
        json!({
            "type": "string",
            "description": "Absolute project directory. Relative paths and pcbcraft.yaml are resolved from here."
        }),
    );
    let mut required = vec!["cwd".to_string()];
    required.extend(extra_required.iter().copied().map(str::to_string));
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

#[cfg(test)]
mod tests {
    use super::tools;
    use serde::de::{DeserializeOwned, Error as _, Visitor};
    use serde_json::{json, Map, Value};
    use std::collections::BTreeSet;

    /// Field names serde derived for `T`, read from its `deserialize_struct` call.
    /// Skipped fields are absent, which is what MCP can reach.
    pub(super) fn field_names<T: DeserializeOwned>() -> &'static [&'static str] {
        struct Probe<'a>(&'a mut &'static [&'static str]);

        impl<'de> serde::Deserializer<'de> for Probe<'_> {
            type Error = serde::de::value::Error;

            fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
                Err(Self::Error::custom("arguments must be a struct"))
            }

            fn deserialize_struct<V: Visitor<'de>>(
                self,
                _: &'static str,
                fields: &'static [&'static str],
                _: V,
            ) -> Result<V::Value, Self::Error> {
                *self.0 = fields;
                Err(Self::Error::custom("probe only"))
            }

            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
                bytes byte_buf option unit unit_struct newtype_struct seq tuple
                tuple_struct map enum identifier ignored_any
            }
        }

        let mut fields: &'static [&'static str] = &[];
        let _ = T::deserialize(Probe(&mut fields));
        fields
    }

    fn sample(property: &Value) -> Value {
        if let Some(first) = property["enum"]
            .as_array()
            .and_then(|values| values.first())
        {
            return first.clone();
        }
        match property["type"].as_str() {
            Some("string") => json!("x"),
            Some("boolean") => json!(true),
            Some("integer") => json!(1),
            Some("number") => json!(1.5),
            Some("array") => json!([sample(&property["items"])]),
            Some("object") => json!({}),
            other => panic!("no sample for type {other:?}"),
        }
    }

    #[test]
    fn every_tool_schema_matches_its_argument_struct() {
        for tool in tools() {
            let name = tool.name;
            let schema = &tool.input_schema;
            assert_eq!(schema["additionalProperties"], false, "{name}");
            let mut properties = schema["properties"].as_object().unwrap().clone();
            assert!(properties.remove("cwd").is_some(), "{name} has no cwd");

            let in_schema = properties
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>();
            let in_struct = (tool.fields)().iter().copied().collect::<BTreeSet<_>>();
            assert_eq!(
                in_schema, in_struct,
                "{name}: schema properties vs struct fields"
            );

            let required = schema["required"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item.as_str().unwrap())
                .filter(|item| *item != "cwd")
                .collect::<Vec<_>>();
            for item in &required {
                assert!(
                    properties.contains_key(*item),
                    "{name}: required {item} is not a property"
                );
            }

            let full = properties
                .iter()
                .map(|(key, property)| (key.clone(), sample(property)))
                .collect::<Map<_, _>>();
            let parsed = (tool.parses)(&Value::Object(full.clone()));
            assert!(parsed.is_ok(), "{name}: every property set: {parsed:?}");

            let minimal = full
                .iter()
                .filter(|(key, _)| required.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect::<Map<_, _>>();
            let parsed = (tool.parses)(&Value::Object(minimal));
            assert!(
                parsed.is_ok(),
                "{name}: only the required properties: {parsed:?}"
            );

            for (key, property) in &properties {
                for value in property["enum"].as_array().into_iter().flatten() {
                    let mut one = full.clone();
                    one.insert(key.clone(), value.clone());
                    let parsed = (tool.parses)(&Value::Object(one));
                    assert!(parsed.is_ok(), "{name}: {key} = {value}: {parsed:?}");
                }
            }
        }
    }

    #[test]
    fn a_format_outside_the_listed_values_is_refused_over_mcp() {
        for tool in tools() {
            let Some(format) = tool.input_schema["properties"].get("format") else {
                continue;
            };
            assert!(format["enum"].is_array(), "{} lists no formats", tool.name);
            let mut args = tool.input_schema["properties"]
                .as_object()
                .unwrap()
                .iter()
                .filter(|(key, _)| *key != "cwd")
                .map(|(key, property)| (key.clone(), sample(property)))
                .collect::<Map<_, _>>();
            args.insert("format".into(), json!("xml"));
            assert!(
                (tool.parses)(&Value::Object(args)).is_err(),
                "{}",
                tool.name
            );
        }
    }

    #[test]
    fn every_tool_has_a_description_and_tests_run_rejects_an_empty_directory() {
        let tools = tools();
        assert!(tools.iter().any(|tool| tool.name == "tests_run"));
        assert!(tools.iter().any(|tool| tool.name == "tests_single_run"));
        assert!(tools.iter().any(|tool| tool.name == "parts_search"));
        assert!(tools.iter().all(|tool| tool.name != "mcp"));
        for tool in tools {
            assert!(
                !tool.description.trim().is_empty(),
                "{} has an empty description",
                tool.name
            );
            assert!(tool.input_schema["required"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item == "cwd"));
        }
        let dir = std::env::temp_dir().join(format!(
            "pcbcraft-mcp-empty-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let run = tools.iter().find(|tool| tool.name == "tests_run").unwrap();
        assert!(run.input_schema["properties"]
            .as_object()
            .unwrap()
            .contains_key("group"));
        let output = (run.call)(&json!({
            "cwd": dir.display().to_string(),
            "directory": dir.display().to_string()
        }));
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert!(output.stderr.contains("no JSON"), "{}", output.stderr);

        let missing = (run.call)(&json!({}));
        assert_eq!(missing.code, 2);
        assert!(missing.stderr.contains("cwd is required"));

        let relative = (run.call)(&json!({"cwd": "tests"}));
        assert_eq!(relative.code, 2);
        assert!(relative.stderr.contains("absolute"));

        let unknown = (run.call)(&json!({
            "cwd": dir.display().to_string(),
            "nope": true
        }));
        assert_eq!(unknown.code, 2, "{}", unknown.stderr);

        let search = tools
            .iter()
            .find(|tool| tool.name == "parts_search")
            .unwrap();
        let bad_supplier = (search.call)(&json!({
            "cwd": dir.display().to_string(),
            "supplier": "pcbway",
            "query": "resistor"
        }));
        assert_eq!(bad_supplier.code, 1, "{}", bad_supplier.stderr);
        assert!(
            bad_supplier.stderr.contains("jlcpcb"),
            "{}",
            bad_supplier.stderr
        );
        let bare = (search.call)(&json!({
            "cwd": dir.display().to_string(),
            "supplier": "jlcpcb",
            "query": "resistor",
            "attributes": {"Resistance": 10000}
        }));
        assert_eq!(bare.code, 1, "{}", bare.stderr);
        assert!(bare.stderr.contains("bare number"), "{}", bare.stderr);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tests_single_run_rejects_a_spec_without_a_project_and_writes_nothing() {
        let tools = tools();
        let single = tools
            .iter()
            .find(|tool| tool.name == "tests_single_run")
            .unwrap();
        let required = single.input_schema["required"].as_array().unwrap();
        assert!(required.iter().any(|item| item == "cwd"));
        assert!(required.iter().any(|item| item == "type_name"));
        assert!(required.iter().any(|item| item == "spec"));
        assert_eq!(single.input_schema["additionalProperties"], false);

        let dir = std::env::temp_dir().join(format!(
            "pcbcraft-single-run-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let output = (single.call)(&json!({
            "cwd": dir.display().to_string(),
            "type_name": "ERCValidator",
            "spec": {}
        }));
        assert_eq!(output.code, 2, "{}{}", output.stdout, output.stderr);
        let text = format!("{}{}", output.stdout, output.stderr);
        assert!(text.contains("ERCValidator"), "{text}");
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
