//! The allowlist: every name a script can use, with its documentation page.
//!
//! Nothing reaches the engine except through [`Registrar`], which accepts only
//! names listed in [`EXPOSED`]. Each entry's page in
//! `docs/user-guide/scripting-api/` is embedded here, so a missing page does
//! not compile, and `script api` serves the same text to agents.

use std::path::Path;

use anyhow::{ensure, Context, Result};
use rhai::packages::{
    BasicArrayPackage, BasicBlobPackage, BasicMapPackage, BasicMathPackage, CorePackage,
    LogicPackage, MoreStringPackage, Package,
};
use rhai::{Engine, FuncRegistration, RhaiNativeFunc};
use serde_json::json;

use pcbcraft_domain::overlay::{COLOR_NAMES, MARK_KINDS, STYLE_KEYS};

use super::guide::{self, Link};
use crate::commands::output::Outcome;
use crate::commands::tools;

/// What kind of name an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One function per registry tool. The members are the tool names.
    Tools,
    /// A Rust type a script holds. The members are its methods and properties.
    Type,
    Function,
    /// A value in the script's scope.
    Constant,
    /// A Rhai built-in whose output pcbcraft redirects.
    Builtin,
    /// A plain map or array that Rust reads. The members are its keys or kinds.
    MapShape,
    /// Rhai's own library, turned on package by package. The members are the packages.
    Packages,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::Type => "type",
            Self::Function => "function",
            Self::Constant => "constant",
            Self::Builtin => "built-in",
            Self::MapShape => "map shape",
            Self::Packages => "packages",
        }
    }
}

pub enum Members {
    None,
    Listed(&'static [&'static str]),
    /// The registry tools that scripts can call.
    Tools,
    /// The colour names `Color` accepts.
    Colors,
    /// One drawing method per mark kind, then [`IMAGE_MEMBERS`].
    Image,
}

/// The `Image` members besides one drawing method per mark kind.
const IMAGE_MEMBERS: &[&str] = &[
    "draw", "width", "height", "frame", "to_px", "to_mm", "overlay", "scale", "save", "artifact",
];

pub struct Page {
    pub file: &'static str,
    pub text: &'static str,
}

pub struct Exposed {
    pub name: &'static str,
    pub kind: Kind,
    pub summary: &'static str,
    pub page: Page,
    pub members: Members,
}

impl Exposed {
    pub fn members(&self) -> Vec<&'static str> {
        match self.members {
            Members::None => Vec::new(),
            Members::Listed(names) => names.to_vec(),
            Members::Tools => script_tools().map(|tool| tool.name).collect(),
            Members::Colors => COLOR_NAMES.iter().map(|(name, _)| *name).collect(),
            Members::Image => MARK_KINDS.iter().chain(IMAGE_MEMBERS).copied().collect(),
        }
    }
}

macro_rules! page {
    ($file:literal) => {
        Page {
            file: $file,
            text: include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../docs/user-guide/scripting-api/",
                $file
            )),
        }
    };
}

/// `docs/user-guide/scripting-api/README.md`, the index `script api` prints.
pub const INDEX: Page = page!("README.md");

/// Tools that are not functions in a script. A script cannot start a script.
const NOT_IN_SCRIPTS: &[&str] = &["script_run"];

pub fn script_tools() -> impl Iterator<Item = &'static crate::commands::Tool> {
    tools()
        .iter()
        .filter(|tool| !NOT_IN_SCRIPTS.contains(&tool.name))
}

/// Rhai packages scripts get. Time and bit fields are left out.
pub const PACKAGES: &[&str] = &[
    "CorePackage",
    "LogicPackage",
    "BasicMathPackage",
    "BasicArrayPackage",
    "BasicBlobPackage",
    "BasicMapPackage",
    "MoreStringPackage",
];

/// Operators that say more than those of Rhai. They are described with the
/// language.
pub const OPERATORS: &[&str] = &["==", "!="];

pub static EXPOSED: &[Exposed] = &[
    Exposed {
        name: "tools",
        kind: Kind::Tools,
        summary: "Every MCP tool except script_run, as a function of the same name that takes a map of its arguments.",
        page: page!("tools.md"),
        members: Members::Tools,
    },
    Exposed {
        name: "Board",
        kind: Kind::Type,
        summary: "The board as it was when the script opened it, asked with methods.",
        page: page!("Board.md"),
        members: Members::Listed(&[
            "path",
            "layers",
            "outline",
            "parts",
            "nets",
            "part",
            "pad",
            "pads",
            "shapes",
            "texts",
            "rules",
            "check",
            "find_free",
            "find_place",
            "via_places",
            "escape",
            "nearest",
            "is_occupied",
            "distance",
            "clearance_3d",
            "picture",
            "unrouted",
            "impedance",
            "current",
            "inductance",
            "heat",
            "fields",
            "draft",
        ]),
    },
    Exposed {
        name: "board",
        kind: Kind::Function,
        summary: "Open the project's board, or the board of another file, as a Board.",
        page: page!("Board.md"),
        members: Members::None,
    },
    Exposed {
        name: "Shape",
        kind: Kind::Type,
        summary: "One pad, track, via, pour, or other shape from Board.shapes.",
        page: page!("Shape.md"),
        members: Members::Listed(&[
            "source",
            "layer",
            "ref",
            "pad",
            "net",
            "id",
            "ends",
            "segments",
            "width",
            "blocks",
            "clearanceMm",
            "at",
            "window",
            "occupied",
            "clearance",
            "to_map",
            "to_string",
        ]),
    },
    Exposed {
        name: "Draft",
        kind: Kind::Type,
        summary: "Proposed tracks, vias, moved parts, and removed tracks over a Board. It never writes to KiCad files; apply() moves it into a running KiCad.",
        page: page!("Draft.md"),
        members: Members::Listed(&[
            "track", "via", "stitch", "route", "autoroute", "improve", "fix_corners", "widen", "keepout", "zone", "text", "line", "set_text", "erase", "move", "move_all", "find_place", "arrange", "via_places", "unroute", "undo", "remove", "attempt", "variants", "reject",
            "choose", "attempts", "report", "items", "summary", "refill", "picture", "verify",
            "as_board", "apply",
        ]),
    },
    Exposed {
        name: "Schematic",
        kind: Kind::Type,
        summary: "All sheets of the schematic as they were when the script opened them, asked with methods.",
        page: page!("Schematic.md"),
        members: Members::Listed(&[
            "path",
            "sheets",
            "variants",
            "parts",
            "nets",
            "part",
            "pins",
            "net",
            "symbol",
            "find_symbol",
            "find_footprint",
            "problems",
            "picture",
            "circuit",
            "draft",
        ]),
    },
    Exposed {
        name: "schematic",
        kind: Kind::Function,
        summary: "Open the project's schematic, or that of another file, as a Schematic.",
        page: page!("Schematic.md"),
        members: Members::None,
    },
    Exposed {
        name: "SchematicDraft",
        kind: Kind::Type,
        summary: "Parts, groups, sheets, and connections to add to a Schematic. pcbcraft draws the lines, labels, and frames, and saves the sheets once KiCad has checked them.",
        page: page!("SchematicDraft.md"),
        members: Members::Listed(&[
            "sheet",
            "group",
            "place",
            "move",
            "set",
            "variant",
            "delete",
            "connect",
            "net",
            "power",
            "source",
            "disconnect",
            "no_connect",
            "text",
            "set_text",
            "refresh_symbol",
            "clear",
            "sweep",
            "undo",
            "remove",
            "items",
            "summary",
            "report",
            "picture",
            "verify",
            "as_schematic",
            "apply",
        ]),
    },
    Exposed {
        name: "Circuit",
        kind: Kind::Type,
        summary: "A few parts of the schematic with a source and a load, to simulate with ngspice: hot plug, inrush, the damping of a filter.",
        page: page!("Circuit.md"),
        members: Members::Listed(&[
            "resistor",
            "capacitor",
            "inductor",
            "bead",
            "diode",
            "mosfet",
            "voltage",
            "current",
            "load",
            "set",
            "remove",
            "without",
            "disturb",
            "parts",
            "nets",
            "gaps",
            "netlist",
            "transient",
            "impedance",
            "gain",
        ]),
    },
    Exposed {
        name: "circuit",
        kind: Kind::Function,
        summary: "Make an empty Circuit. Schematic.circuit makes one with parts of the schematic.",
        page: page!("Circuit.md"),
        members: Members::None,
    },
    Exposed {
        name: "Transient",
        kind: Kind::Type,
        summary: "Voltages and currents over time, from Circuit.transient.",
        page: page!("Transient.md"),
        members: Members::Listed(&["time", "signal", "at", "crossings", "energy", "points", "chart"]),
    },
    Exposed {
        name: "chart",
        kind: Kind::Function,
        summary: "Draw lines over each other as an Image: variants of a circuit, or an impedance over frequency.",
        page: page!("chart.md"),
        members: Members::None,
    },
    Exposed {
        name: "Artifact",
        kind: Kind::Type,
        summary: "A file a command made, held in memory: CSV, JSON, PNG, PDF, or zip.",
        page: page!("Artifact.md"),
        members: Members::Listed(&[
            "name",
            "media_type",
            "size",
            "text",
            "bytes",
            "save",
            "rename",
        ]),
    },
    Exposed {
        name: "Image",
        kind: Kind::Type,
        summary: "A PNG of the board with marks drawn on it in board millimetres.",
        page: page!("Image.md"),
        members: Members::Image,
    },
    Exposed {
        name: "read_image",
        kind: Kind::Function,
        summary: "Read a PNG relative to the project directory as an Image without a board frame.",
        page: page!("Image.md"),
        members: Members::None,
    },
    Exposed {
        name: "artifact",
        kind: Kind::Function,
        summary: "Make an Artifact from a name and text or a Blob.",
        page: page!("Artifact.md"),
        members: Members::None,
    },
    Exposed {
        name: "ARGS",
        kind: Kind::Constant,
        summary: "The key=value arguments of the run, as a map.",
        page: page!("run.md"),
        members: Members::None,
    },
    Exposed {
        name: "cwd",
        kind: Kind::Function,
        summary: "The project directory the script runs in.",
        page: page!("run.md"),
        members: Members::None,
    },
    Exposed {
        name: "elapsed",
        kind: Kind::Function,
        summary: "Seconds since the run began.",
        page: page!("run.md"),
        members: Members::None,
    },
    Exposed {
        name: "time_left",
        kind: Kind::Function,
        summary: "Seconds until the time limit ends the run.",
        page: page!("run.md"),
        members: Members::None,
    },
    Exposed {
        name: "emit",
        kind: Kind::Function,
        summary: "Return a value, an Artifact, or an image from the run.",
        page: page!("run.md"),
        members: Members::None,
    },
    Exposed {
        name: "print",
        kind: Kind::Builtin,
        summary: "Write a line to the run's output.",
        page: page!("run.md"),
        members: Members::None,
    },
    Exposed {
        name: "debug",
        kind: Kind::Builtin,
        summary: "Write a value and its position to the run's output.",
        page: page!("run.md"),
        members: Members::None,
    },
    Exposed {
        name: "read_text",
        kind: Kind::Function,
        summary: "Read a UTF-8 file relative to the project directory.",
        page: page!("files.md"),
        members: Members::None,
    },
    Exposed {
        name: "read_blob",
        kind: Kind::Function,
        summary: "Read a file relative to the project directory as a Blob.",
        page: page!("files.md"),
        members: Members::None,
    },
    Exposed {
        name: "write_text",
        kind: Kind::Function,
        summary: "Write text to a file relative to the project directory.",
        page: page!("files.md"),
        members: Members::None,
    },
    Exposed {
        name: "parse_csv",
        kind: Kind::Function,
        summary: "Rows of a CSV as maps keyed by the header.",
        page: page!("data.md"),
        members: Members::None,
    },
    Exposed {
        name: "to_csv",
        kind: Kind::Function,
        summary: "CSV text from an array of maps.",
        page: page!("data.md"),
        members: Members::None,
    },
    Exposed {
        name: "to_json",
        kind: Kind::Function,
        summary: "JSON text from an array or a map.",
        page: page!("data.md"),
        members: Members::None,
    },
    Exposed {
        name: "bounds",
        kind: Kind::Function,
        summary: "The bounding window of an Outline.",
        page: page!("geometry.md"),
        members: Members::None,
    },
    Exposed {
        name: "centre",
        kind: Kind::Function,
        summary: "The centre of an Outline's bounding window, as a Point.",
        page: page!("geometry.md"),
        members: Members::None,
    },
    Exposed {
        name: "parse_value",
        kind: Kind::Function,
        summary: "A component value such as 4k7, 100nF, or 1/16W as a number in SI units.",
        page: page!("electrical.md"),
        members: Members::None,
    },
    Exposed {
        name: "Point",
        kind: Kind::MapShape,
        summary: "A board position [x, y] in millimetres.",
        page: page!("Point.md"),
        members: Members::None,
    },
    Exposed {
        name: "Outline",
        kind: Kind::MapShape,
        summary: "A shape's area as geometry_dump prints it: a circle or a filled path.",
        page: page!("Outline.md"),
        members: Members::Listed(&["circle", "filled"]),
    },
    Exposed {
        name: "Length",
        kind: Kind::MapShape,
        summary: "A distance on a picture: 0.2 or \"0.2mm\" is millimetres, \"3px\" is pixels.",
        page: page!("Length.md"),
        members: Members::None,
    },
    Exposed {
        name: "Color",
        kind: Kind::MapShape,
        summary: "A colour: #rgb, #rrggbb, #rrggbbaa, or a name.",
        page: page!("Color.md"),
        members: Members::Colors,
    },
    Exposed {
        name: "Style",
        kind: Kind::MapShape,
        summary: "How a mark is drawn: color, width, fill, opacity, dash, text_size.",
        page: page!("Style.md"),
        members: Members::Listed(STYLE_KEYS),
    },
    Exposed {
        name: "Mark",
        kind: Kind::MapShape,
        summary: "One drawn mark as a map with a kind, for Image.draw.",
        page: page!("Mark.md"),
        members: Members::Listed(MARK_KINDS),
    },
    Exposed {
        name: "ToolError",
        kind: Kind::MapShape,
        summary: "The map a failed tool throws: tool, code, message, and output.",
        page: page!("ToolError.md"),
        members: Members::Listed(&["tool", "code", "message", "output"]),
    },
    Exposed {
        name: "rhai",
        kind: Kind::Packages,
        summary: "The Rhai language and the library packages that are turned on.",
        page: page!("language.md"),
        members: Members::Listed(PACKAGES),
    },
];

/// The entry named `name`.
pub fn entry(name: &str) -> Option<&'static Exposed> {
    EXPOSED.iter().find(|entry| entry.name == name)
}

/// The constant `name`, checked against the allowlist.
pub fn constant(name: &'static str) -> &'static str {
    require(name, &[Kind::Constant]);
    name
}

fn require(name: &str, kinds: &[Kind]) -> &'static Exposed {
    match entry(name) {
        Some(entry) if kinds.contains(&entry.kind) => entry,
        _ => panic!("'{name}' is not a {kinds:?} on the script allowlist"),
    }
}

/// The only way to put a name on a script engine.
pub struct Registrar<'e> {
    engine: &'e mut Engine,
}

impl<'e> Registrar<'e> {
    pub fn new(engine: &'e mut Engine) -> Self {
        Self { engine }
    }

    /// The Rhai packages listed under `rhai`.
    pub fn packages(&mut self) {
        for name in require("rhai", &[Kind::Packages]).members() {
            let module = match name {
                "CorePackage" => CorePackage::new().as_shared_module(),
                "LogicPackage" => LogicPackage::new().as_shared_module(),
                "BasicMathPackage" => BasicMathPackage::new().as_shared_module(),
                "BasicArrayPackage" => BasicArrayPackage::new().as_shared_module(),
                "BasicBlobPackage" => BasicBlobPackage::new().as_shared_module(),
                "BasicMapPackage" => BasicMapPackage::new().as_shared_module(),
                "MoreStringPackage" => MoreStringPackage::new().as_shared_module(),
                other => panic!("no Rhai package {other}"),
            };
            self.engine.register_global_module(module);
        }
    }

    pub fn function<
        A: 'static,
        const N: usize,
        const X: bool,
        R: Clone + 'static,
        const F: bool,
    >(
        &mut self,
        name: &'static str,
        func: impl RhaiNativeFunc<A, N, X, R, F> + 'static,
    ) {
        let entry = require(name, &[Kind::Function]);
        FuncRegistration::new(name)
            .with_comments([format!("/// {}", entry.summary)])
            .register_into_engine(self.engine, func);
    }

    /// An operator for two types that Rhai has none for.
    pub fn operator<
        A: 'static,
        const N: usize,
        const X: bool,
        R: Clone + 'static,
        const F: bool,
    >(
        &mut self,
        name: &'static str,
        func: impl RhaiNativeFunc<A, N, X, R, F> + 'static,
    ) {
        assert!(
            OPERATORS.contains(&name),
            "'{name}' is not a listed operator"
        );
        FuncRegistration::new(name).register_into_engine(self.engine, func);
    }

    /// One registry tool. `name` must be a member of `tools`.
    pub fn tool<A: 'static, const N: usize, const X: bool, R: Clone + 'static, const F: bool>(
        &mut self,
        name: &'static str,
        description: &str,
        func: impl RhaiNativeFunc<A, N, X, R, F> + 'static,
    ) {
        if !require("tools", &[Kind::Tools]).members().contains(&name) {
            panic!("'{name}' is not a script tool");
        }
        FuncRegistration::new(name)
            .with_comments([format!("/// {description}")])
            .register_into_engine(self.engine, func);
    }

    pub fn type_<T: Clone + 'static>(&mut self, name: &'static str) {
        require(name, &[Kind::Type]);
        self.engine.register_type_with_name::<T>(name);
    }

    pub fn method<A: 'static, const N: usize, const X: bool, R: Clone + 'static, const F: bool>(
        &mut self,
        type_name: &'static str,
        member: &'static str,
        func: impl RhaiNativeFunc<A, N, X, R, F> + 'static,
    ) {
        self.member(type_name, member);
        FuncRegistration::new(member).register_into_engine(self.engine, func);
    }

    /// A property: `value.member` calls `func`.
    pub fn getter<A: 'static, const N: usize, const X: bool, R: Clone + 'static, const F: bool>(
        &mut self,
        type_name: &'static str,
        member: &'static str,
        func: impl RhaiNativeFunc<A, N, X, R, F> + 'static,
    ) {
        self.member(type_name, member);
        FuncRegistration::new_getter(member).register_into_engine(self.engine, func);
    }

    fn member(&self, type_name: &str, member: &str) {
        if !require(type_name, &[Kind::Type])
            .members()
            .contains(&member)
        {
            panic!("'{member}' is not listed as a member of {type_name}");
        }
    }
}

/// `script api`: the index, one entry's page with its signatures, one tool, or a
/// page of the guide. `json` returns the allowlist as data instead.
pub fn describe(cwd: &Path, object: Option<&str>, json: bool) -> Result<Outcome> {
    let Some(object) = object else {
        return if json {
            entries_json(cwd, &EXPOSED.iter().collect::<Vec<_>>())
        } else {
            Ok(Outcome::text(INDEX.text))
        };
    };
    let link = Link::of(object);
    let guide = link.page();
    let section = |text| {
        guide::section(text, link.anchor.expect("section requested"))
            .with_context(|| format!("no section in '{object}'"))
    };
    if let Some(tool) = script_tools().find(|tool| tool.name == link.name) {
        if let Some(anchor) = link.anchor {
            ensure!(!json, "'{object}' selects a Markdown section");
            let text = tool_page(tool);
            let (body, _) = guide::section(&text, anchor)
                .with_context(|| format!("no section in '{object}'"))?;
            return Ok(Outcome::text(body));
        }
        return if json {
            Outcome::json(tool_json(tool))
        } else {
            Ok(Outcome::text(tool_page(tool)))
        };
    }
    let own: Vec<&Exposed> = match entry(link.name) {
        _ if link.is_to_guide && guide.is_some() => Vec::new(),
        Some(entry) => vec![entry],
        None => EXPOSED.iter().filter(|own| link.is(&own.page)).collect(),
    };
    let Some(first) = own.first() else {
        let page = guide.or(link.is(&INDEX).then_some(&INDEX));
        let page = page.with_context(|| unknown(object))?;
        ensure!(!json, "{} is a page of text, so it has no json", page.file);
        return Ok(Outcome::text(if link.anchor.is_some() {
            section(page.text)?.0
        } else {
            page.text
        }));
    };
    ensure!(
        !json || link.anchor.is_none(),
        "'{object}' selects a Markdown section"
    );
    if json {
        return entries_json(cwd, &own);
    }
    let (page, heading) = if link.anchor.is_some() {
        let (page, title) = section(first.page.text)?;
        (page, Some(title))
    } else {
        (first.page.text, None)
    };
    let mut text = page.to_string();
    if first.kind == Kind::Tools {
        if heading.is_some() {
            return Ok(Outcome::text(text));
        }
        text.push_str("\n## Tool arguments\n");
        for tool in script_tools() {
            text.push('\n');
            text.push_str(&tool_page(tool));
        }
        return Ok(Outcome::text(text));
    }
    let signatures = super::signatures(cwd);
    let found: Vec<String> = own
        .iter()
        .flat_map(|entry| signatures_of(entry, &signatures))
        .filter(|signature| {
            heading.is_none_or(|title| {
                let member = title.split('(').next().unwrap_or(title);
                let name = signature.split(['(', ' ']).next().unwrap_or(signature);
                if member.starts_with('.') {
                    name.strip_suffix(member).is_some()
                } else {
                    name == member
                }
            })
        })
        .collect();
    if !found.is_empty() {
        text.push_str("\n## Signatures\n\n```text\n");
        for signature in found {
            text.push_str(&signature);
            text.push('\n');
        }
        text.push_str("```\n");
    }
    Ok(Outcome::text(text))
}

fn unknown(object: &str) -> String {
    let names: Vec<&str> = EXPOSED.iter().map(|entry| entry.name).collect();
    format!(
        "no script object '{object}'. Known: {}, the name of a tool, a type of test, or a page of the guide: {}",
        names.join(", "),
        guide::names().collect::<Vec<_>>().join(", ")
    )
}

fn entries_json(cwd: &Path, entries: &[&Exposed]) -> Result<Outcome> {
    let signatures = super::signatures(cwd);
    let entries = entries.iter().map(|entry| {
        json!({
            "name": entry.name,
            "kind": entry.kind.label(),
            "summary": entry.summary,
            "page": entry.page.file,
            "members": entry.members(),
            "signatures": signatures_of(entry, &signatures),
        })
    });
    Outcome::json(entries.collect())
}

/// The signatures that belong to `entry`: its own name, or its members. Two
/// types can have a member of the same name, so a type's are told by its name.
fn signatures_of(entry: &Exposed, signatures: &[String]) -> Vec<String> {
    let mut names = entry.members();
    names.push(entry.name);
    let owner = format!("{}.", entry.name);
    signatures
        .iter()
        .filter(|signature| names.contains(&function_name(signature)))
        .map(|signature| readable(signature))
        .filter(|signature| match entry.kind {
            Kind::Type => signature.starts_with(&owner),
            _ => true,
        })
        .collect()
}

/// A Rhai signature in script terms: Rust result and container types become
/// the Rhai type names, unnamed parameters lose their `_:`, and a method or
/// property is written on its type, for example `Artifact.save(string) -> string`.
pub fn readable(signature: &str) -> String {
    const RESULT: &str = "core::result::Result<";
    const ERROR: &str = ",alloc::boxed::Box<rhai::types::error::EvalAltResult>>";
    let mut text = signature.to_string();
    while let Some(start) = text.find(RESULT) {
        let Some(end) = text[start..].find(ERROR).map(|end| start + end) else {
            break;
        };
        let inner = text[start + RESULT.len()..end].to_string();
        text.replace_range(start..end + ERROR.len(), &inner);
    }
    for (rust, rhai) in [
        ("alloc::collections::btree::map::BTreeMap<smartstring::SmartString<smartstring::config::LazyCompact>,rhai::types::dynamic::Dynamic>", "map"),
        ("alloc::vec::Vec<rhai::types::dynamic::Dynamic>", "array"),
        ("alloc::vec::Vec<u8>", "blob"),
        ("alloc::string::String", "string"),
        ("rhai::types::dynamic::Dynamic", "value"),
        ("types::dynamic::Dynamic", "value"),
        ("rhai::types::fn_ptr::FnPtr", "function"),
        ("types::fn_ptr::FnPtr", "function"),
        ("_: ", ""),
    ] {
        text = text.replace(rust, rhai);
    }
    let (call, returns) = text.split_once(" -> ").unwrap_or((&text, ""));
    let name = call.split('(').next().unwrap_or_default();
    let params = call[name.len()..]
        .trim_start_matches('(')
        .trim_end_matches(')');
    let mut params: Vec<&str> = params
        .split(", ")
        .filter(|param| !param.is_empty())
        .collect();
    let call = match params.first().and_then(|first| first.strip_prefix("&mut ")) {
        Some(owner) => {
            let owner = owner.to_string();
            params.remove(0);
            match name.strip_prefix("get$") {
                Some(property) => format!("{owner}.{property}"),
                None => format!("{owner}.{name}({})", params.join(", ")),
            }
        }
        None => format!("{name}({})", params.join(", ")),
    };
    if returns.is_empty() || returns == "()" {
        call
    } else {
        format!("{call} -> {returns}")
    }
}

/// `parse_csv` of `parse_csv(text: &str) -> Array`, and `name` of the getter `get$name(..)`.
pub fn function_name(signature: &str) -> &str {
    let name = signature.split('(').next().unwrap_or_default();
    name.strip_prefix("get$").unwrap_or(name)
}

fn tool_page(tool: &crate::commands::Tool) -> String {
    let mut text = format!("### {}\n\n{}\n\n", tool.name, tool.description);
    let schema = &tool.input_schema;
    let required: Vec<&str> = schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str())
        .collect();
    let properties = schema["properties"].as_object();
    let mut any = false;
    for (name, property) in properties.into_iter().flatten() {
        if name == "cwd" {
            continue;
        }
        any = true;
        let kind = property["type"].as_str().unwrap_or("value");
        let mut line = format!("- `{name}` ({kind}");
        if required.contains(&name.as_str()) {
            line.push_str(", required");
        }
        line.push(')');
        if let Some(values) = property["enum"].as_array() {
            let values: Vec<String> = values.iter().map(|value| value.to_string()).collect();
            line.push_str(&format!(" one of {}", values.join(", ")));
        }
        if let Some(description) = property["description"].as_str() {
            line.push_str(&format!(": {description}"));
        }
        text.push_str(&line);
        text.push('\n');
    }
    if !any {
        text.push_str("No arguments.\n");
    }
    text
}

fn tool_json(tool: &crate::commands::Tool) -> serde_json::Value {
    let mut schema = tool.input_schema.clone();
    if let Some(properties) = schema["properties"].as_object_mut() {
        properties.remove("cwd");
    }
    if let Some(required) = schema["required"].as_array_mut() {
        required.retain(|item| item != "cwd");
    }
    serde_json::json!({
        "name": tool.name,
        "kind": "tool",
        "summary": tool.description,
        "arguments": schema,
    })
}
