//! One function per CLI command. The MCP server calls the same functions.

use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use clap::ValueEnum;

use self::args::{
    BoardProfile, OutputFormat, ALTERNATIVES_FORMATS, DISTANCE_FORMATS, DUMP_FORMATS,
    EVIDENCE_FORMATS, NET_CLASS_FORMATS, NET_DUMP_FORMATS, SCRIPT_API_FORMATS, SCRIPT_LIST_FORMATS,
    SPICE_FORMATS, TESTS_FORMATS,
};
use self::geometry::GeometryKind;
use self::output::Outcome;
use self::programs::Simulator;

pub mod args;
pub mod board;
pub(crate) mod board_picture;
pub mod components;
pub mod elmer;
pub mod evidence;
pub mod export;
pub mod footprint;
pub mod geometry;
pub mod ghdl;
pub mod kicad;
pub mod marks;
pub mod mcp;
pub mod net;
pub mod openems;
pub mod output;
pub mod panel;
pub mod parts;
pub mod programs;
pub mod project;
pub mod providers;
pub mod report;
pub mod schematic;
pub mod script;
pub mod skills;
pub mod spice;
pub mod stackup;
pub mod tests_cmd;

pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
    /// Parses the arguments, `cwd` included, and runs the command. Nothing is delivered yet.
    pub run: fn(&Value) -> Outcome,
    /// The program without which it can do nothing. MCP does not list it then.
    pub needs: Option<Simulator>,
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
        $(needs: $needs:expr,)?
        run: |$cwd:ident, $args:ident: $ty:ty| $body:expr $(,)?
    ) => {
        Tool {
            name: $name,
            description: $description,
            input_schema: $schema,
            run: |value| invoke(value, |$cwd: &Path, $args: $ty| $body),
            needs: { None$(.or(Some($needs)))? },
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
    let variant = json!({"type": "string", "description": "A variant of KiCad 10, by its name. Omit it for the usual way to fit the board."});
    let files = json!({
        "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
        "output": {"type": "string", "description": "Output file, relative to cwd. Omit it for the default name next to the project. - prints a text file, and inline returns the file in the response."},
        "schematic": {"type": "string", "description": "The .kicad_sch file, when it is not next to the project file."},
        "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
    });
    let mut in_variant = files.clone();
    in_variant["variant"] = variant.clone();
    let use_fallback = json!({
        "type": "array",
        "items": {"type": "string"},
        "description": "Order a spare part from the symbol field LCSC-Fallback, for example [\"SW1\", \"SW2=C318884\"]: a reference alone takes the best one. Give export_bom and export_cpl the same list, because the turn of a part belongs to its number."
    });
    let directory = json!({
        "directory": {"type": "string", "description": "Directory of JSON files. Defaults to tests/pcbcraft."}
    });
    vec![
        tool! {
            name: "board_summary",
            description: "Read the saved board's outline, copper layers and file status. For orientation use overview: true. For footprint references and net names use limit and follow nextOffset while the board stays unchanged. Without either option returns the full lists. Unsaved KiCad edits are not included. Millimetres in board coordinates, Y downward.",
            input_schema: schema(
                json!({
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."},
                    "overview": {"type": "boolean", "description": "Return counts instead of the footprint and net lists. Cannot be combined with limit."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum entries per list on this page."},
                    "offset": {"type": "integer", "minimum": 0, "description": "Zero-based start for both lists. Requires limit."}
                }),
                &[],
            ),
            run: |cwd, args: geometry::SummaryArgs| geometry::summary(cwd, &args),
        },
        tool! {
            name: "board_unrouted",
            description: "What is left to route: every connection KiCad's DRC reports as missing, grouped by net, with both ends (ref, pad, layers, at) and the straight-line distance. Pours count as connections and are refilled first, so this is the ratsnest pcbnew shows. unrouted is the total; 0 means the board is routed. Takes as long as a DRC, several seconds.",
            input_schema: schema(
                json!({
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &[],
            ),
            run: |cwd, args: geometry::UnroutedArgs| geometry::unrouted(cwd, &args),
        },
        tool! {
            name: "board_rules",
            description: "The rules that hold for one net, before you route it: clearance, track width, via, microvia, and differential pair sizes, each with the net class it comes from; the classes and the patterns that put the net in them; and the board minimums. Millimetres. Between two nets the larger clearance holds. belowMinimum marks a class size the DRC would refuse. customRules true means the project has .kicad_dru rules, which win over all of that: custom says on which layers tracks are allowed, whether vias are, each rule about the net with the last one winning, and under unread the rules pcbcraft cannot follow.",
            input_schema: schema(
                json!({
                    "net": {"type": "string", "description": "Net name as KiCad writes it, for example GND or /USB_P. An unknown name is answered with the closest ones."},
                    "format": format_property(NET_CLASS_FORMATS, "human or json. Defaults to human."),
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &["net"],
            ),
            run: |cwd, args: geometry::NetRulesArgs| geometry::net_rules(cwd, &args),
        },
        tool! {
            name: "kicad_status",
            description: "Whether changes can go into the board now. savesTo says where: KiCad when it is open in a running KiCad, or file when nobody has it open. ok true: ready, and an open board has no unsaved edits. Otherwise problem says what to do, usually something the user does in KiCad. Also every running KiCad with its version and open files. Plan with the geometry tools first; they need no KiCad. schematic says the same for the sheets, which need no running KiCad: ok true means that kicad_schematic_apply can save them. The schematic editor of KiCad 10 has to be closed for that; live true means that KiCad 11 has it open and will show the change.",
            input_schema: schema(
                json!({
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &[],
            ),
            run: |cwd, args: kicad::StatusArgs| kicad::status(cwd, &args),
        },
        tool! {
            name: "kicad_apply",
            description: "Move a finished draft into the board, as the last step of a change: into the KiCad that has it open, or into the file when nobody has it open (savesTo in the answer). Plan first with a draft in script_run: a check there takes 1 to 2 ms and names what is in the way, while KiCad takes a track across a foreign pad without a word and needs seconds of DRC to notice. Sends everything as one undo step, fills the zones, compares KiCad's DRC with the one before, and saves the board when it is no worse. Otherwise on_errors decides. ok true: confirmed and saved. takenBack true: the board is as before, go back to the draft. kept true: the change waits and is not saved; end it with kicad_resolve. A board that KiCad has open without its API is refused. In a script, apply() of a draft does the same.",
            input_schema: schema(
                json!({
                    "changes": {"type": "array", "items": {"type": "object", "additionalProperties": true}, "description": "All changes of the draft, exactly as its items() returns them: {kind: \"track\", net, layer, width, points}, {kind: \"via\", net, at, diameter, drill}, {kind: \"move\", ref, at, rotation, side}, {kind: \"zone\", net, layers, points, priority} for a new copper zone, only while no KiCad has the board open, and {kind: \"unroute\", ids} for old tracks and vias to remove, in board millimetres. {kind: \"rules\"} is what the draft was checked by; it is checked here too and changes no rule of the project. A size left out comes from the net class, and a move keeps what is left out. locked: true on a move or an unroute also changes what is locked in KiCad, when the user agreed. Instead of ids, unroute takes net, pad (\"R1.2\"), part, or at with net and layer."},
                    "name": {"type": "string", "description": "Name of the undo step in KiCad, for example \"SIG on F.Cu\". Made from the changes when left out."},
                    "on_errors": {"type": "string", "enum": kicad::ON_ERRORS, "description": "When KiCad's DRC gets worse: take_back removes the change again, keep leaves it in the editor, or beside a file that is not open, without saving. Defaults to kicad.on_errors in pcbcraft.yaml, otherwise take_back."},
                    "force": {"type": "boolean", "description": "Send a draft that breaks pcbcraft's rules and let KiCad's DRC decide. For places that KiCad allows and pcbcraft does not."},
                    "dry_run": {"type": "boolean", "description": "Check everything up to KiCad's nets, and change nothing."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &["changes"],
            ),
            run: |cwd, args: kicad::ApplyArgs| kicad::apply(cwd, &args),
        },
        tool! {
            name: "kicad_schematic_apply",
            description: "Save a finished draft of the schematic, as the last step of a change. Plan first with schematic().draft() in script_run: it draws the lines, labels, and frames, refuses what overlaps, and shows pictures. KiCad checks a copy: its netlist has to be that of the draft, and its ERC no worse than before. Then the sheets are saved, all or none. Otherwise on_errors decides. ok true: confirmed and saved. takenBack true: the project is as before, go back to the draft. kept true: the change waits in a copy; end it with kicad_resolve and document schematic. The schematic editor of KiCad 10 has to be closed, and the user opens it again to see the change. That of KiCad 11 may stay open when everything in it is saved, and shows the change at once. In a script, apply() of a schematic draft does the same.",
            input_schema: schema(
                json!({
                    "changes": {"type": "array", "items": {"type": "object", "additionalProperties": true}, "description": "All steps of the draft, exactly as its items() returns them, each with its kind: sheet, group, place, move, set, variant, delete, clear, sweep, connect, net, power, source, disconnect, no_connect, text, or set_text, and the arguments that the method of that name takes. Places are in steps of 1.27 mm."},
                    "name": {"type": "string", "description": "What the change is called, for example \"USB input\". Made from the steps when left out."},
                    "on_errors": {"type": "string", "enum": kicad::ON_ERRORS, "description": "When KiCad finds new errors or other connections than the draft: take_back drops the change, keep leaves it in a copy that can be opened in KiCad. Defaults to kicad.on_errors in pcbcraft.yaml, otherwise take_back."},
                    "accept": {"type": "array", "items": {"type": "string", "enum": kicad::READING_RULES}, "description": "Rules for reading that the draft may break, as rule in violations names them, for example [\"near\"] on a sheet that is as dense already. All others still hold."},
                    "force": {"type": "boolean", "description": "Save a draft however hard it is to read. Only when the user accepted that; accept is enough for one kind of violation."},
                    "dry_run": {"type": "boolean", "description": "Let KiCad check a copy, and save nothing."},
                    "input": {"type": "string", "description": "A .kicad_pro or .kicad_sch file. Defaults to the project in cwd."}
                }),
                &["changes"],
            ),
            run: |cwd, args: kicad::SchematicApplyArgs| kicad::schematic_apply(cwd, &args),
        },
        tool! {
            name: "kicad_update_pcb",
            description: "Bring the board in line with the schematic, as Tools > Update PCB from Schematic does it in KiCad: adds new parts in rows below the board, exchanges footprints, and updates references, values, fields, marks such as dnp, and the nets of pads. Copper of a net that only got a new name goes along. Without apply it only says what would change; look at it first: summary counts it, change has values, footprints, and nets, and fields what is only written in the parts. With apply KiCad checks a copy, and the file is written when its DRC finds no new errors; missing connections do not count, because new parts have none. Otherwise on_errors decides, as for kicad_apply: takenBack true or kept true. For a board that is open in KiCad it can only tell; there the user does it with the menu. ok false: problems says what is in the way. refresh gives parts the present footprint of the library, for example after a library footprint was corrected, and footprint gives another one to a part that is only on the board. padSettings names what was set on the pads of these parts by hand, such as a solid connection to a zone, and whether they kept it: after kept false look whether the board still needs it. Afterwards place the new parts and route with a draft in script_run.",
            input_schema: schema(
                json!({
                    "apply": {"type": "boolean", "description": "Write the board. Defaults to false: only say what would change."},
                    "by_reference": {"type": "boolean", "description": "Take a part of the board with the same reference for the one of the schematic, when no part has its symbol. For a part that was deleted in the schematic and drawn again."},
                    "delete_extra": {"type": "boolean", "description": "Delete the parts that the schematic does not have. Locked ones stay, and those marked as not in the schematic. Look at extra in the answer without it first."},
                    "delete_copper": {"type": "boolean", "description": "Delete the tracks, vias, and zones of nets that no pad has any more. Locked ones stay, and those in a group. Look at oldNets in the answer without it first."},
                    "refresh": {"type": "array", "items": {"type": "string"}, "description": "Parts that get their footprint from the library anew, by reference, for example [\"J6\"]. Place, side, angle, and texts stay, and so does what was set on the pads, see padSettings."},
                    "reset_pads": {"type": "boolean", "description": "Take the pads of the parts in refresh as the library has them, without what was set on them on the board. For a footprint that was corrected by taking such a setting out of it."},
                    "title": {"type": "boolean", "description": "Take over the title block of the main sheet: title, revision, date, company, and comments. The Gerber job file has the revision from the board. Without it, titleBlock and a note say what differs."},
                    "footprint": {"type": "array", "items": {"type": "string"}, "description": "Another footprint for parts that are only on the board, such as a hole without a symbol: REF=LIBRARY:NAME, for example [\"H3=MountingHole:MountingHole_3.2mm_M3\"]. In place of the reference the id of the part works too. Place, side, and angle stay. A part with a symbol gets its footprint in the schematic."},
                    "on_errors": {"type": "string", "enum": kicad::ON_ERRORS, "description": "When KiCad's DRC finds new errors: take_back leaves the board as it was, keep lets the update wait beside the file until kicad_resolve. Defaults to kicad.on_errors in pcbcraft.yaml, otherwise take_back."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &[],
            ),
            run: |cwd, args: kicad::UpdatePcbArgs| kicad::update_pcb(cwd, &args),
        },
        tool! {
            name: "kicad_resolve",
            description: "End a change that kicad_apply or kicad_schematic_apply left open (kept true): save it with its errors, or take it back. Save only what the user accepted. Edits that a person made are never removed, and saved only with edits. For the schematic, take_back also undoes the change that was saved last, as long as nobody saved these sheets since.",
            input_schema: schema(
                json!({
                    "decision": {"type": "string", "enum": kicad::DECISIONS, "description": "save, or take_back."},
                    "document": {"type": "string", "enum": kicad::DOCUMENTS, "description": "Which change: the one on the board, or the one of the schematic. Defaults to board."},
                    "edits": {"type": "boolean", "description": "With save: save the board as it is in KiCad, with everything a person edited there and did not save, also when no change waits. kicad_status lists it under differences. Only when the user agreed."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &["decision"],
            ),
            run: |cwd, args: kicad::ResolveArgs| kicad::resolve(cwd, &args),
        },
        tool! {
            name: "project_new",
            description: "Make a new KiCad project: an empty schematic, an empty board with two copper layers, and the rules and the net class that KiCad gives to a new project. Answers with the three files. Writes nothing when one of them is there already. Then give the board its layers with stackup_apply and the rules of the fabricator with board_setup, draw the schematic with schematic().draft() in script_run, and bring its parts into the board with kicad_update_pcb.",
            input_schema: schema(
                json!({
                    "name": {"type": "string", "description": "Name of the project, or a path from cwd that ends in it, such as boards/amplifier. Folders on the way are made."}
                }),
                &["name"],
            ),
            run: |cwd, args: project::ProjectNewArgs| project::new(cwd, &args),
        },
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
            description: "List the net classes in the KiCad project, with the patterns and assignments that put nets in them, and the nets of the board that more than one class claims, with the one that wins.",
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
            description: "Add a net class to the KiCad project. Lengths are millimetres, for example 0.2 or 0.2mm; an omitted length comes from Default. pattern adds net name patterns that assign nets to the class. An existing name is refused unless replace is true, which changes only the given fields and adds the new patterns. The answer says how many nets of the board each pattern catches, and warns about nets that match only through their sheet path, unconnected pins, and nets where another class wins.",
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
            name: "stackup_list",
            description: "The stackups that a factory makes for a number of layers and a thickness: name, whether it is the default of an order, whether it costs an extra fee (null: unknown), and every sheet from the front to the back with thickness, material, and permittivity. note says when it cannot be ordered. What is left out comes from the board. asked is the day the factory gave the answer; it is kept for 7 days. Then put one into the board with stackup_apply, and ask impedance_calculate how wide the tracks have to be on it.",
            input_schema: schema(
                json!({
                    "provider": {"type": "string", "enum": providers::FACTORIES, "description": "Whose stackups."},
                    "layers": {"type": "integer", "description": "Copper layers. Defaults to those of the board."},
                    "thickness": {"type": "number", "description": "Thickness of the finished board in millimetres. Defaults to that of the board, or 1.6."},
                    "outer_oz": {"type": "number", "description": "Copper outside in ounces. Defaults to that of the board, or 1."},
                    "inner_oz": {"type": "number", "description": "Copper inside in ounces. Defaults to that of the board, or 0.5."},
                    "refresh": {"type": "boolean", "description": "Ask the provider again instead of using answers of the last 7 days."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd, if there is one."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &["provider"],
            ),
            run: |cwd, args: stackup::StackupListArgs| stackup::list(cwd, &args),
        },
        tool! {
            name: "stackup_apply",
            description: "Write a stackup of a factory into the board file, as Board Setup > Physical Stackup does it in KiCad: thickness, material, and permittivity of every sheet, copper, and the thickness of the board. Mask, silkscreen, and finish stay. Everything that calculates an impedance reads it from there. A board with fewer copper layers gets the missing ones as empty inner layers, and one with more loses the last inner ones when nothing is on them; otherwise the answer says what is there. See layers and layersBefore. KiCad reads a copy first, and the board is written only when it lists the same sheets. A board that KiCad has open is refused: close it there first. backup is the board from before. The order has to name the stackup too: see order in the answer.",
            input_schema: schema(
                json!({
                    "name": {"type": "string", "description": "Name of the stackup from stackup_list, for example JLC04161H-7628."},
                    "provider": {"type": "string", "enum": providers::FACTORIES, "description": "Whose stackup it is."},
                    "vias": {"type": "string", "enum": ["filled-capped", "open"], "description": "Also write into the board whether its vias are filled and capped, which vias in solder pads need. Without it that stays as it is. The order has to ask for it too, and it can cost more."},
                    "refresh": {"type": "boolean", "description": "Ask the provider again instead of using answers of the last 7 days."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &["name", "provider"],
            ),
            run: |cwd, args: stackup::StackupApplyArgs| stackup::apply(cwd, &args),
        },
        tool! {
            name: "impedance_calculate",
            description: "Before routing: how wide a track or a pair has to be for an impedance (ohms), or which impedance a width has (width). Without a board too. provider says who calculates, and no other one stands in for it: jlcpcb is JLCPCB's own calculator, asked over the network with nothing but the cross-section, so its answers are those of the page; elmer solves the field on this computer. For each stackup: widthMm in steps of 0.01 mm, ohms of exactly this width, exactWidthMm, the planes it counts on with distance, permittivity, and nets of their zones, netClass with the arguments for board_net_classes_add, and warnings: narrower than the factory makes or the rules allow, or no plane there. leftOut says what was assumed. Without stackup it takes that of the board. For tracks that are on the board already use b.impedance(net) in script_run.",
            input_schema: schema(
                json!({
                    "provider": {"type": "string", "enum": providers::CALCULATORS, "description": "Who calculates."},
                    "ohms": {"type": "number", "description": "Look for the width that has this impedance, for example 50. Of a pair, between its tracks, for example 90. Pass this or width."},
                    "width": {"type": "number", "description": "Say which impedance this width has, in millimetres."},
                    "pair": {"type": "boolean", "description": "The line is a differential pair. Needs gap."},
                    "gap": {"type": "number", "description": "Between the two tracks of a pair, in millimetres."},
                    "ground_gap": {"type": "number", "description": "To ground on the same layer on both sides of the line, in millimetres. Without it there is none near. A pour closer than about twice the distance to the plane counts."},
                    "layer": {"type": "string", "description": "The layer of the line. Defaults to F.Cu."},
                    "above": {"type": "string", "description": "The plane above the line, for example In1.Cu. Defaults to the next layer."},
                    "below": {"type": "string", "description": "The plane below the line. Defaults to the next layer. Pass it when the next layer has no plane there."},
                    "stackup": {"type": "array", "items": {"type": "string"}, "description": "Stackups to compare, by their names in stackup_list, and board for that of the board. Defaults to that of the board."},
                    "layers": {"type": "integer", "description": "In place of stackup: calculate every stackup of the provider for this number of copper layers that costs no extra fee."},
                    "thickness": {"type": "number", "description": "With layers: thickness of the finished board in millimetres."},
                    "outer_oz": {"type": "number", "description": "With layers: copper outside in ounces."},
                    "inner_oz": {"type": "number", "description": "With layers: copper inside in ounces."},
                    "epsilon": {"type": "string", "description": "Permittivity of the insulation: material for that of each sheet, or one number for all, for example 4.3. Defaults to 4.3 for jlcpcb, as on its page, and to material for elmer. Pass the same to both to compare them."},
                    "refresh": {"type": "boolean", "description": "Ask the provider again instead of using answers of the last days."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd, if there is one."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &["provider"],
            ),
            run: |cwd, args: stackup::ImpedanceArgs| stackup::impedance(cwd, &args),
        },
        tool! {
            name: "panel_make",
            description: "Make a panel: rows x columns copies of a board in one piece, with rails, fiducials, tooling holes, and tabs with rows of holes (cut: tabs) or V-cuts, as a KiCad board of its own beside the board, which is only read. First ask whether one is needed: JLCPCB makes panels of rectangular boards itself from the files of one board. A panel of your own is for other outlines, for tabs, which its economic assembly asks for, for other fabricators, and for different boards in one order. The tabs go where no part, copper, or hole is near, at the same places on every copy. Nets are called B2/GND and parts R1_B2 in the panel, the silkscreen stays, and pours are frozen as they are on the board. drc.new is what KiCad's DRC finds on the panel and not on the board, with the copies it is on; with a new error nothing is written unless on_errors is keep. fabricator.breaks names limits that the panel does not keep, overEdge the parts that reach over an edge with something beside it. Then run the commands in next: the exports work on the project of the panel. After a change of the board make the panel anew with the same arguments, and never edit it. Several boards in input make a panel of different boards: they need the same layers, thickness, and stackup, or the panel is refused with what differs. The copies are numbered through all boards, copies in the answer says which is of which, and the fabricator may take more for it (fabricator.cost).",
            input_schema: schema(
                json!({
                    "rows": for_each_board(json!({"type": "integer", "minimum": 1}), "Copies of a board from top to bottom. A panel of one board needs it. Different boards are there once each without it.", "[2, \"relay:1\"]"),
                    "columns": for_each_board(json!({"type": "integer", "minimum": 1}), "Copies of a board from left to right, as rows.", "[2, \"relay:1\"]"),
                    "outside": for_each_board(json!({"type": "string", "enum": ["top", "bottom", "left", "right"]}), "The side of the boards that is at both ends of the panel, for example the one with the connector: boards in the other half are turned by 180°. Use it when only one side can have tabs, with that side here and in tab_sides, or when a part reaches over a side. With the side across from it the connectors face each other. Without it all boards lie the same way.", "[\"relay:right\"]"),
                    "cut": {"type": "string", "enum": ["tabs", "v-cut"], "description": "How the boards come apart. tabs (default): milled around, held by tabs with rows of holes. v-cut: scored in straight lines, only for rectangular boards with sharp corners."},
                    "gap": {"type": "number", "description": "Between two boards and to the rails, in millimetres. Defaults to 2. With V-cuts there is none."},
                    "rails": {"type": "string", "enum": ["frame", "top-bottom", "left-right", "none"], "description": "Where the rails are. Defaults to frame with tabs, and to top-bottom with V-cuts."},
                    "rail_width": {"type": "number", "description": "Width of the rails in millimetres. Defaults to 5."},
                    "tab_width": {"type": "number", "description": "Width of a tab in millimetres. Defaults to 5, which is five holes and the least that JLCPCB takes."},
                    "tab_sides": {"type": "array", "items": {"type": "string"}, "description": "The sides of a board that have tabs, for example [\"left\"], when parts that must not bend are at the others: auto, all, top-bottom, left-right, top, bottom, left, or right. auto (default) takes two sides for a board up to 30 mm when they hold everything, and all four for a larger one. Every board has to hang on a rail, or on a board that does, and between two boards there is a tab only where both have one: with left alone that is a panel of one column. Otherwise the panel is refused, with the pieces it would fall into. With different boards, one of them has its own with its name in front: \"relay:left\"."},
                    "tab_at": {"type": "array", "items": {"type": "string"}, "description": "Instead of tab_sides: where the tabs are, for example [\"left=104.5\", \"top-bottom=120\"]. X on the board for the top and the bottom, Y for the left and the right, as in tabs.onEachBoard of the answer. A place on something is refused. With different boards: \"relay:left=104.5\"."},
                    "marks": {"type": "boolean", "description": "Put three fiducials and four tooling holes into the rails. Defaults to true."},
                    "fab": {"type": "string", "enum": ["jlcpcb", "pcbway"], "description": "Whose limits the answer compares the panel with. Defaults to jlcpcb."},
                    "output": {"type": "string", "description": "The .kicad_pcb file of the panel. Defaults to panel/<board>-panel.kicad_pcb beside the board, with the names of all boards. A file that is no panel of pcbcraft is never written over."},
                    "on_errors": {"type": "string", "enum": ["refuse", "keep"], "description": "What to do when the DRC finds errors that the board does not have. refuse (default) writes nothing."},
                    "dry_run": {"type": "boolean", "description": "Check everything and write nothing."},
                    "input": {"anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}], "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd. A list of them makes a panel of different boards, which are called by the names of their files. Or the name of a panel under panels in pcbcraft.yaml, which has the same keys as this tool; other arguments then replace what it says."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file. Only for a panel of one board."}
                }),
                &[],
            ),
            run: |cwd, args: panel::PanelMakeArgs| panel::make(cwd, args),
        },
        tool! {
            name: "export_bom",
            description: "Write a JLCPCB-shaped bill of materials.",
            input_schema: {
                let mut properties = in_variant.clone();
                properties["use_fallback"] = use_fallback.clone();
                schema(properties, &[])
            },
            run: |cwd, args: args::BomArgs| export::bom(cwd, &args),
        },
        tool! {
            name: "export_pos",
            description: "Write the raw KiCad position file.",
            input_schema: schema(in_variant.clone(), &[]),
            run: |cwd, args: args::FileArgs| export::pos(cwd, &args),
        },
        tool! {
            name: "export_cpl",
            description: "Write the five-column JLCPCB CPL (Designator, Mid X, Mid Y, Layer, Rotation): the KiCad positions with JLCPCB's rotation database applied, then the project's own corrections, which win. Pass the project or a fresh position file, never a CPL this command wrote: the bottom would be mirrored again.",
            input_schema: schema(
                json!({
                    "input": {"type": "string", "description": "A project, a board, or an existing KiCad position CSV. Defaults to the project in cwd."},
                    "output": {"type": "string", "description": "Output CSV, relative to cwd. Defaults to <project>-cpl.csv. - prints it, and inline returns it in the response."},
                    "bom": {"type": "string", "description": "A JLCPCB BOM CSV to read footprints from, when input is a position CSV. With a project the BOM is exported."},
                    "variant": variant,
                    "use_fallback": use_fallback,
                    "local": {"type": "string", "description": "The project's corrections.yaml: transformations by lcsc, ref, or footprint, with x and y in millimetres and rotation in degrees. They are applied last and win. Defaults to the file that pcbcraft.yaml names under export as corrections. Its format is in the user guide, exporting.md."},
                    "db": {"type": "string", "description": "A rotation database CSV to use instead of the downloaded JLCPCB one."},
                    "corrections": {"type": "array", "items": {"type": "string"}, "description": "More CSV files in the rotation database's format, laid over it in order."},
                    "update": {"type": "boolean", "description": "Download the rotation database again instead of using the cached copy."},
                    "cache_dir": {"type": "string", "description": "Where the downloaded rotation database is kept. Defaults to $XDG_CACHE_HOME/pcbcraft or ~/.cache/pcbcraft."},
                    "dry_run": {"type": "boolean", "description": "Print the corrections it would make and write nothing."},
                    "verbose": {"type": "boolean", "description": "Name every changed part in the report. Without it, those that a rule has turned, and a count of the others."},
                    "quiet": {"type": "boolean", "description": "Leave out the report of the corrections made."},
                    "schematic": {"type": "string", "description": "The .kicad_sch file, when it is not next to the project file."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &[],
            ),
            run: |cwd, args: args::CplArgs| export::cpl(cwd, &args),
        },
        tool! {
            name: "export_gerbers",
            description: "Write Gerbers and drill files into a zip.",
            input_schema: schema(in_variant.clone(), &[]),
            run: |cwd, args: args::FileArgs| export::gerbers(cwd, &args),
        },
        tool! {
            name: "export_evidence",
            description: "Run the tests and write down what came out, for the user's own technical documentation: every test that failed, warned, was skipped, has no result, or found nothing, with values and limits, the names and SHA-256 of the files, the versions of the programs, and the time. Writes a page (Markdown), a chart for each curve that a test judged, and the same as data (JSON), from one run. Exit code 0 means that the record is written, also when tests failed: read the counts in the notes. It is no proof that a product meets a law or a standard; never call it one. The skill pcbcraft-evidence says how to use it.",
            input_schema: schema(
                json!({
                    "directory": {"type": "string", "description": "Directory of JSON files. Defaults to tests/pcbcraft."},
                    "name": {"type": "string", "description": "One test file, without an extension. The record names the others as not run."},
                    "group": {"type": "string", "description": "Only the files named under tests.groups in pcbcraft.yaml. Not together with name. The record names the others as not run."},
                    "output": {"type": "string", "description": "Where the record goes, relative to cwd and without an ending. Defaults to <project>-evidence, which gives <project>-evidence.md and <project>-evidence.json. With .md or .json at the end only that file is written. - and inline return the page, or the data with format json."},
                    "format": format_property(EVIDENCE_FORMATS, "human writes only the page, json only the data. Omit it for both.")
                }),
                &[],
            ),
            run: |cwd, args: args::EvidenceArgs| evidence::export(cwd, &args),
        },
        tool! {
            name: "export_report",
            description: "Set Markdown files as one PDF on A4 that a customer or a laboratory can read: a title, a table of contents with pages, bookmarks, numbered pages, tables whose head comes again on each page, and PNG pictures with their caption. Give a review that you wrote first and the page of export_evidence behind it, each begins a new page. What it can set: headings, paragraphs, bold, italic, code, nested lists, check boxes, quotes as call-outs, blocks of code, tables with pictures and <br> in their cells, and links to the web. Name a picture relative to its Markdown file, as ![caption](charts/vin.png). A picture that is missing or no PNG is an error with file and line, and nothing is written. Read the notes: they name letters that the font does not have, such as coloured emoji, and lines with other HTML, which stays as text.",
            input_schema: schema(
                json!({
                    "files": {"type": "array", "items": {"type": "string"}, "minItems": 1, "description": "The Markdown files, relative to cwd, in the order in which they stand in the report."},
                    "output": {"type": "string", "description": "Output PDF, relative to cwd. Defaults to the first file with the ending .pdf, beside it."},
                    "title": {"type": "string", "description": "The title on the first page and in the header. Defaults to the first heading of the first file."}
                }),
                &["files"],
            ),
            run: |cwd, args: args::ReportArgs| report::export(cwd, &args),
        },
        tool! {
            name: "export_drawing",
            description: "Write a 2D drawing of the board on one A4 PDF page: the front above the back, or one face.",
            input_schema: schema(
                json!({
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "output": {"type": "string", "description": "Output PDF, relative to cwd. Defaults to <project>-drawing.pdf."},
                    "side": {"type": "string", "enum": ["front", "back", "side"], "description": "front or back. Omit it to put both faces on one page. side is an older name for front."},
                    "full": {"type": "boolean", "description": "Full color for the selected face."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &[],
            ),
            run: |cwd, args: args::DrawingArgs| export::drawing(cwd, &args),
        },
        tool! {
            name: "export_2d",
            description: "Write a square PNG of KiCad's orthographic 3D view of one face, or framed on one footprint. The picture carries a board-millimetre frame, so marks are placed in board coordinates.",
            input_schema: schema(
                json!({
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."},
                    "symbol": {"type": "string", "description": "Footprint reference to frame, for example J1."},
                    "side": {"type": "string", "enum": ["front", "back"], "description": "front or back. Defaults to the side of the footprint with symbol, and to front without it."},
                    "around_space": {"type": "string", "description": "Extra space around the symbol. Defaults to 5mm. Requires symbol."},
                    "width": {"type": "integer", "description": "Square image side in pixels. Defaults to 1024."},
                    "variant": {"type": "string", "description": "A variant of KiCad 10, by its name. Parts that it leaves out are not in the picture."},
                    "mark": marks_property(),
                    "labels": {"type": "boolean", "description": "Name every part on the picture."},
                    "grid": {"type": "number", "description": "Draw a grid with this many millimetres between lines, numbered along the top and left edge. Use it to read positions off the picture."},
                    "highlight": {"type": "array", "items": {"type": "string"}, "description": "Nets drawn in blue over the faded picture, for example [\"/USB_P\"]."},
                    "output": {"type": "string", "description": "Output file. inline returns the PNG in the response as an image."}
                }),
                &[],
            ),
            run: |cwd, args: args::TwoDArgs| export::two_d(cwd, &args),
        },
        tool! {
            name: "tests_run",
            description:
                "Run the JSON tests. Exit code 1 is a failure and 2 is a setup error, or a test file that cannot run (broken); the others ran.",
            input_schema: schema(
                json!({
                    "directory": {"type": "string", "description": "Directory of JSON files. Defaults to tests/pcbcraft."},
                    "name": {"type": "string", "description": "One test file, without an extension. This is not a subtest."},
                    "group": {"type": "string", "description": "Run the files named under tests.groups in pcbcraft.yaml. Not together with name."},
                    "junit_xml": {"type": "string", "description": "Write a JUnit XML report to this path. Relative to cwd. The console output stays."},
                    "baseline": {"type": "string", "description": "Report only findings that are not in this baseline file, relative to cwd, and count the new, known, and gone ones. Known failures do not fail the run. Use it after an edit to see what the edit broke."},
                    "save_baseline": {"type": "string", "description": "Save the findings of this run to this file, relative to cwd, for a later baseline. Test types that did not run keep their entries."},
                    "summary": {"type": "boolean", "description": "Return JSON counts and a short sample of findings. Takes precedence over format."},
                    "report_json": {"type": "string", "description": "Save the full JSON report to a new file, relative to cwd, during this run. Combine with summary for large reports."},
                    "format": format_property(TESTS_FORMATS, "human prints a report that cuts long lists. json gives every finding as data: test, subtest, severity, message, and where known net, ref, at [x, y] in mm, value, limit, and unit. Defaults to human.")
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
                    "directory": {"type": "string", "description": "Directory of JSON files. Defaults to tests/pcbcraft."},
                    "group": {"type": "string", "description": "The group in pcbcraft.yaml that gets the test, in place of those of its type."}
                }),
                &[],
            ),
            run: |cwd, args: args::InitTypeArgs| tests_cmd::init_type(cwd, &args),
        },
        tool! {
            name: "tests_single_run",
            description: "Run one test type from a spec object. Exit code 1 is a failure and 2 is a schema or setup error.",
            input_schema: schema(
                json!({
                    "type_name": {"type": "string", "description": "Validator type, for example ERCValidator."},
                    "spec": {
                        "type": "object",
                        "description": "Test spec. The same object a test file stores under spec, or the whole of such a file. project is relative to cwd.",
                        "additionalProperties": true
                    },
                    "baseline": {"type": "string", "description": "Report only findings that are not in this baseline file, relative to cwd, and count the new, known, and gone ones. Known failures do not fail the run. Use it after an edit to see what the edit broke."},
                    "save_baseline": {"type": "string", "description": "Save the findings of this run to this file, relative to cwd, for a later baseline. Test types that did not run keep their entries."},
                    "summary": {"type": "boolean", "description": "Return JSON counts and a short sample of findings. Takes precedence over format."},
                    "report_json": {"type": "string", "description": "Save the full JSON report to a new file, relative to cwd, during this run. Combine with summary for large reports."},
                    "format": format_property(TESTS_FORMATS, "human prints a report that cuts long lists. json gives every finding as data: test, subtest, severity, message, and where known net, ref, at [x, y] in mm, value, limit, and unit. Defaults to human.")
                }),
                &["type_name", "spec"],
            ),
            run: |cwd, args: args::SingleRunArgs| tests_cmd::single_run(cwd, &args, false),
        },
        tool! {
            name: "parts_alternatives",
            description: "Search LCSC and PCBWay for alternatives to the parts listed in a YAML spec, one block per item.",
            input_schema: schema(
                json!({
                    "spec": {"type": "string", "description": "YAML file of items, relative to cwd. Each item names its supplier and that supplier's parameters; the skill's reference.md lists them."},
                    "limit": {"type": "integer", "description": "Hits per item. Defaults to 10."},
                    "include_out_of_stock": {"type": "boolean", "description": "Keep parts with no stock."},
                    "basic": {"type": "boolean", "description": "JLCPCB basic and preferred parts only."},
                    "format": format_property(ALTERNATIVES_FORMATS, "human prints a report, yaml the same data. Defaults to human. text is an older name for human.")
                }),
                &["spec"],
            ),
            run: |cwd, args: args::AltArgs| parts::alternatives(cwd, &args),
        },
        tool! {
            name: "parts_search",
            description: "Search the JLCPCB assembly catalog by keyword and product attributes. Results are JSON. The catalog does not say whether a value is a typical one or a limit, such as the DC resistance of a coil: compare two parts by their datasheets.",
            input_schema: schema(
                json!({
                    "supplier": {"type": "string", "description": "jlcpcb"},
                    "query": {"type": "string", "description": "Keyword, for example resistor or STM32F103C8T6, or the number of one part, such as C2040."},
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
                    "include_out_of_stock": {"type": "boolean", "description": "Keep parts with no stock."},
                    "basic": {"type": "boolean", "description": "Basic and preferred parts only: those with no loading fee in JLCPCB's Economic assembly."}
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
                    },
                    "models_only": {
                        "type": "boolean",
                        "description": "Write only the STEP files, for models that a project lost, and leave its footprints as they are."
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
            description: "Fetch the LCSC and PCBWay catalog cards, with electrical parameters, of every part number on the schematic into .pcbcraft/components.sqlite3. The electrical tests read them.",
            input_schema: schema(
                json!({
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "refresh": {"type": "boolean", "description": "Fetch every part again, not only the ones the database lacks."}
                }),
                &[],
            ),
            run: |cwd, args: args::SyncArgs| components::sync(cwd, &args),
        },
        tool! {
            name: "components_show",
            description: "Print one catalog card from the local database as JSON. Its stock and price are of the day `fetchedAt`; parts_search has those of now.",
            input_schema: schema(
                json!({
                    "part": {"type": "string", "description": "LCSC or PCBWay catalog number, for example C12345."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."}
                }),
                &["part"],
            ),
            run: |cwd, args: args::ShowArgs| components::show(cwd, &args),
        },
        tool! {
            name: "footprint_compare",
            description: "Compare a footprint with the one it was made from, both from the libraries of the project and of KiCad: pads that were added, are gone, are elsewhere, or have another size or hole, and other drawings.",
            input_schema: schema(
                json!({
                    "copy": {"type": "string", "description": "The footprint that was changed, as Library:Name."},
                    "original": {"type": "string", "description": "The one it was made from, as Library:Name."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."}
                }),
                &["copy", "original"],
            ),
            run: |cwd, args: args::FootprintCompareArgs| footprint::compare(cwd, &args),
        },
        tool! {
            name: "footprint_export",
            description: "Write the footprints of the board into a library of the project, one file for each name, and register the library in fp-lib-table. For a board whose libraries are not there, or whose footprints were changed on it. They are as in a library: on the front, not turned, without nets and references. footprints lists each with the parts that have it. Where parts have the same name and another drawing, most of them decide, and notes names the others. A footprint that the library has already is not written again; when it is drawn in another way there, nothing is written at all. The schematic still has the old names: set footprint for each part with a schematic draft, then kicad_update_pcb. A new library is a folder NAME.pretty beside the project file.",
            input_schema: schema(
                json!({
                    "library": {"type": "string", "description": "Name of the library: one of the project, or a new one."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &["library"],
            ),
            run: |cwd, args: args::FootprintExportArgs| footprint::export(cwd, &args),
        },
        tool! {
            name: "net_dump",
            description: "Print one net: its track widths, its routed length by copper layer (track centrelines, without via height) and via count, every pin on it from the schematic, the pin-to-pin joins along tracks and vias, and the pins no track or via reaches (a pour is not a join, so a pin tied only by a zone is listed there too). board_summary lists the net names.",
            input_schema: schema(
                json!({
                    "name": {"type": "string", "description": "Net name as KiCad writes it, for example GND or /USB_P. An unknown name is answered with the closest ones."},
                    "project": {"type": "string", "description": "A .kicad_pro file. Defaults to the project in cwd."},
                    "format": format_property(NET_DUMP_FORMATS, "human prints the joins, json the pins and joins as data. Defaults to human.")
                }),
                &["name"],
            ),
            run: |cwd, args: args::NetDumpArgs| net::dump(cwd, &args),
        },
        tool! {
            name: "geometry_dump",
            description: "Print the blocking outlines (copper with its clearance, courtyards, holes, keepouts, the board edge) of the whole board or a window, as JSON or a PNG. Millimetres in board coordinates, Y downward. A whole board is megabytes of JSON: narrow it with window, layer, or net, use format png, or read it inside script_run.",
            input_schema: schema(
                json!({
                    "window": {"type": "string", "description": "XMIN-XMAXxYMIN-YMAX in board millimetres, for example 0-50x0-40."},
                    "all": {"type": "boolean", "description": "Also include silk, fab, mask, paste, and text, which do not block."},
                    "detailed": {"type": "boolean", "description": "Add a sampled points list beside each outline."},
                    "detailed_precision": {"type": "number", "description": "Sampling step in millimetres. Defaults to 0.01."},
                    "layer": {"type": "array", "items": {"type": "string"}, "description": "Layers to keep, for example [\"F.Cu\"]. Edge.Cuts and drills are always kept. Omit it to keep every layer."},
                    "net": {"type": "array", "items": {"type": "string"}, "description": "Nets to keep, for example [\"GND\"]. The board outline is always kept. Omit it to keep every net."},
                    "format": format_property(DUMP_FORMATS, "json or png. Defaults to json."),
                    "mark": marks_property(),
                    "labels": {"type": "boolean", "description": "Name every part on the picture. Needs format png."},
                    "grid": {"type": "number", "description": "Draw a grid with this many millimetres between lines, numbered along the top and left edge. Use it to read positions off the picture. Needs format png."},
                    "width": {"type": "integer", "description": "Width of the picture in pixels. Omit it for one as large as is useful. Needs format png."},
                    "color": {"type": "string", "enum": ["layer", "net"], "description": "What the copper of the picture has a colour for. net names the nets with most copper and leaves clearances out: best with one layer. Defaults to layer. Needs format png."},
                    "highlight": {"type": "array", "items": {"type": "string"}, "description": "Nets drawn in blue over the faded picture, for example [\"/USB_P\"]. Needs format png."},
                    "output": {"type": "string", "description": "JSON defaults to stdout. PNG defaults to pcb-geometry.png. inline returns the file in the response: a PNG as an image."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."}
                }),
                &[],
            ),
            run: |cwd, args: geometry::DumpArgs| geometry::run(cwd, GeometryKind::Dump(args)),
        },
        tool! {
            name: "geometry_is_occupied",
            description: "Report whether a point is inside a blocking area, what blocks it (blockedBy), and how far the free space reaches left, right, up, and down. Coordinates are millimetres in the board file, Y downward, as pcbnew shows them. A point outside the board outline is blocked by the edge.",
            input_schema: schema(
                json!({
                    "x": {"type": "number", "description": "X in board millimetres."},
                    "y": {"type": "number", "description": "Y in board millimetres. Y grows downward."},
                    "size": {"type": "number", "description": "Side of the square around the point, in millimetres. The free-space rays stop at its edge. Defaults to 10."},
                    "nearby": {"type": "boolean", "description": "Add the shapes inside the square under nearby. They are most of the reply; leave it off unless you need the outlines."},
                    "detailed": {"type": "boolean", "description": "With nearby, add a sampled points list beside each outline."},
                    "detailed_precision": {"type": "number", "description": "Sampling step in millimetres for detailed. Defaults to 0.01."},
                    "layer": {"type": "array", "items": {"type": "string"}, "description": "Layers that count, for example [\"F.Cu\"]. Edge.Cuts and drills always count. Omit it to count every layer."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."}
                }),
                &["x", "y"],
            ),
            run: |cwd, args: geometry::OccupiedArgs| geometry::run(cwd, GeometryKind::IsOccupied(args)),
        },
        tool! {
            name: "geometry_find_symbol",
            description: "Describe one footprint placed on the board: its anchor (at), rotation in degrees, side (front or back), footprint and value, the courtyard and whole-footprint windows, and a pads table with each pad's net, layers, centre, and size. Millimetres in board coordinates, Y downward. outlines adds every shape.",
            input_schema: schema(
                json!({
                    "reference": {"type": "string", "description": "Footprint reference, for example U1. An unknown one is answered with the closest references."},
                    "outlines": {"type": "boolean", "description": "Add every shape of the footprint under layers, in the same form as geometry_dump. Large for a big part."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."}
                }),
                &["reference"],
            ),
            run: |cwd, args: geometry::FindSymbolArgs| geometry::run(cwd, GeometryKind::FindSymbol(args)),
        },
        tool! {
            name: "geometry_get_distance_between",
            description: "Report the edge-to-edge gap (courtyard to courtyard) and centre-to-centre distance between two footprints, and the parts, keepouts, and board edge within a radius of each, grouped as same side, opposite side, both sides (through objects), and inner layers. Millimetres in board coordinates, Y downward. Pass format json for the same numbers as JSON.",
            input_schema: schema(
                json!({
                    "symbol1": {"type": "string", "description": "Footprint reference, for example R1."},
                    "symbol2": {"type": "string", "description": "The other footprint reference, for example R2."},
                    "neighbours_dist": {"type": "string", "description": "Radius around each footprint whose objects are listed, for example 2mm. Defaults to 2mm."},
                    "all_objects": {"type": "boolean", "description": "List tracks, vias, pours, and free holes among the neighbours too. Long on a dense board."},
                    "format": format_property(DISTANCE_FORMATS, "human or json. Defaults to human. text is an older name for human."),
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."}
                }),
                &["symbol1", "symbol2"],
            ),
            run: |cwd, args: geometry::DistanceArgs| geometry::run(cwd, GeometryKind::GetDistanceBetween(args)),
        },
        tool! {
            name: "geometry_check",
            description: "May I put this here? Checks a via or a track that is not on the board yet, for its net, against copper, holes, keepouts, the board edge, and the board minimums. ok is the answer; violations names each rule broken, the other object, gapMm, requiredMm, and at. connects lists same-net copper it would touch. Pours of other nets are refilled around new copper, so they are listed under cutsPours and do not count against it. narrowGaps lists gaps to copper of the same net that are too narrow to be etched; they do not count either. Sizes left out come from the net class. The .kicad_dru rules of the project count too: customRule names the one that is broken, and unreadRules those about this copper that only a DRC checks. Millimetres in board coordinates, Y downward.",
            input_schema: schema(
                json!({
                    "net": {"type": "string", "description": "Net the new copper belongs to, for example GND."},
                    "via": {"type": "string", "description": "Centre of a new through via, as \"X,Y\". Give via or track."},
                    "track": {"type": "array", "items": {"type": "string"}, "description": "Corners of a new track in order, each \"X,Y\", at least two, for example [\"10,20\", \"15,20\", \"15,25\"]. Needs layer."},
                    "layer": {"type": "string", "description": "Copper layer of the track, for example F.Cu."},
                    "width": {"type": "number", "description": "Track width in millimetres. Defaults to the net class."},
                    "diameter": {"type": "number", "description": "Via diameter in millimetres. Defaults to the net class."},
                    "drill": {"type": "number", "description": "Via drill in millimetres. Defaults to the net class."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &["net"],
            ),
            run: |cwd, args: geometry::CheckArgs| geometry::run(cwd, GeometryKind::Check(args)),
        },
        tool! {
            name: "geometry_find_free",
            description: "The nearest places to a point where a via of a net, or a part of a given size, fits. For a via (net) every rule of geometry_check holds there. For a part (size) its courtyard clears the courtyards, pads, holes, and keepouts of that face and stays inside the board; tracks and vias under it do not count against a place, since they can be routed again, and crosses lists them with their net; coversPrint lists the silkscreen there. For a part that is on the board, find_place in a script checks its own pads too. free is sorted by distance and empty when nothing fits within radius. For a via almost then says why: the places at which least is missing, with inTheWay, what each breaks and by how much. Millimetres in board coordinates, Y downward.",
            input_schema: schema(
                json!({
                    "near": {"type": "string", "description": "Where to look around, as \"X,Y\"."},
                    "net": {"type": "string", "description": "Look for a via of this net. Give net or size."},
                    "diameter": {"type": "number", "description": "Via diameter in millimetres. Defaults to the net class."},
                    "drill": {"type": "number", "description": "Via drill in millimetres. Defaults to the net class."},
                    "size": {"type": "string", "description": "Courtyard of the part as it lies on the board, WIDTHxHEIGHT in millimetres, for example 2.4x1.2."},
                    "side": {"type": "string", "enum": ["front", "back"], "description": "Face of the part. Defaults to front."},
                    "ignore": {"type": "array", "items": {"type": "string"}, "description": "Parts that do not count, for example the one being moved, [\"C6\"]."},
                    "radius": {"type": "number", "description": "How far from the point to look, in millimetres. Defaults to 5."},
                    "step": {"type": "number", "description": "Distance between tried places, in millimetres. Defaults to 0.1."},
                    "count": {"type": "integer", "description": "Places returned at most. Defaults to 5."},
                    "almost": {"type": "integer", "description": "Also name so many places at which a via nearly fits, with what is in the way. Defaults to 3 when nothing is free, and to 0 otherwise."},
                    "input": {"type": "string", "description": "A .kicad_pro, .kicad_sch, or .kicad_pcb file. Defaults to the project in cwd."},
                    "board": {"type": "string", "description": "The .kicad_pcb file, when it is not next to the project file."}
                }),
                &["near"],
            ),
            run: |cwd, args: geometry::FindFreeArgs| geometry::run(cwd, GeometryKind::FindFree(args)),
        },
        tool! {
            name: "script_run",
            description: "Run a Rhai script in cwd. Every other tool of this server is a script function with the same name that takes a map of its arguments without cwd, for example export_2d(#{symbol: \"J1\"}). File exports return an Artifact and write nothing unless output is given. emit(value) or the last expression returns data, text, or files; PNGs come back as images. Only the names script_api lists exist: call script_api first, and script_api with object for one page. To change the board or the schematic, plan a draft here, with board().draft() or schematic().draft(), and finish it with its apply() once, as the last step.",
            input_schema: schema(
                json!({
                    "file": {"type": "string", "description": "Script file, relative to cwd. Pass one of file, source, and name."},
                    "source": {"type": "string", "description": "Script source. Pass one of file, source, and name."},
                    "name": {"type": "string", "description": "A script named under scripts in pcbcraft.yaml. script_list lists them."},
                    "arg": {"type": "array", "items": {"type": "string"}, "description": "key=value pairs, available as ARGS.key. A value that parses as JSON keeps its type."},
                    "timeout": {"type": "integer", "description": "Wall-clock limit in seconds. Defaults to 300."},
                    "output_dir": {"type": "string", "description": "Also write emitted files into this directory, relative to cwd. write_text and save write there too."}
                }),
                &[],
            ),
            run: |cwd, args: args::ScriptRunArgs| script::run(cwd, &args, output::Frontend::Mcp),
        },
        tool! {
            name: "script_list",
            description: "List the scripts named under scripts in pcbcraft.yaml, which script_run runs by name.",
            input_schema: schema(
                json!({
                    "format": format_property(SCRIPT_LIST_FORMATS, "human prints one line per script, json the same as data. Defaults to human.")
                }),
                &[],
            ),
            run: |cwd, args: args::ScriptListArgs| script::list(cwd, &args),
        },
        tool! {
            name: "script_api",
            description: "Document the scripting API of script_run. Without object, the index of every name a script can use. With object, that page and its signatures; object may also be a tool name, a type of test, or a page of the user guide.",
            input_schema: schema(
                json!({
                    "object": {"type": "string", "description": "An allowlist name such as Artifact or tools, a tool name such as export_2d, a type of test such as PortImmunity with all keys of its spec, or a page of the user guide such as geometry, kicad, or scripting. A link as the pages have it works too."},
                    "format": format_property(SCRIPT_API_FORMATS, "human prints the page, json the allowlist entries. Defaults to human.")
                }),
                &[],
            ),
            run: |cwd, args: args::ScriptApiArgs| script::api(cwd, &args),
        },
        tool! {
            name: "spice_run",
            description: "The last resort for a simulation: run a netlist that you wrote yourself with ngspice. First try script_run with schematic().circuit(...) or circuit(), which takes the parts and values from the schematic and says what it leaves out (skill pcbcraft-spice, script_api with object Circuit). Use this only for what a Circuit has no part or question for: bipolar transistors, op-amps and other subcircuits, a manufacturer's .model, .lib, .dc, .op, .noise, .tf, .control. It knows nothing of the schematic. ngspice gets the netlist as it is. Every line counts, there is no title line. Files that it includes are relative to its file, or to cwd. Returns each analysis with max, min, first, and last of each signal, what ngspice complained about under messages, and what commands printed under printed.",
            input_schema: schema(
                json!({
                    "file": {"type": "string", "description": "Netlist file, relative to cwd. Pass one of file and netlist."},
                    "netlist": {"type": "string", "description": "The netlist, for example \"V1 in 0 AC 1\\nR1 in out 1k\\nC1 out 0 100n\\n.ac dec 20 10 1Meg\". M is milli, Meg is mega. Node 0 is ground. Pass one of file and netlist."},
                    "signal": {"type": "array", "items": {"type": "string"}, "description": "Signals to return, for example [\"v(out)\", \"i(v1)\"]. Omit it for all but those inside subcircuits; after 20 the others are only named. The current of other parts needs .options savecurrents and is called i(@r1[i])."},
                    "points": {"type": "integer", "description": "Add about this many points of each curve, with every peak: [time, value], and over frequency [hertz, size, degrees]. Above 8 signals name them. Omit it for the summary alone."},
                    "format": format_property(SPICE_FORMATS, "json for the numbers, png for a chart of the one analysis in the netlist, with at most 8 lines. Defaults to json."),
                    "output": {"type": "string", "description": "JSON defaults to the response. PNG defaults to spice.png. inline returns the picture as an image."}
                }),
                &[],
            ),
            needs: Simulator::Ngspice,
            run: |cwd, args: spice::SpiceRunArgs| spice::run(cwd, &args),
        },
        tool! {
            name: "ghdl_run",
            description: "Check with GHDL whether chips work together: address decoding, bus direction, swapped lines, enables, resets, the order of supplies. ERC does not see these. pcbcraft writes the connections of the schematic as VHDL, you write what each part does, from its datasheet, and a test. First call it with part alone, for example [\"U1=ls245\"]: it returns the entity of each part, with a port p1, p2 for each pin, and the entity board, with a port for each net such as \\/D0\\. Then pass vhdl with an architecture for each part and an entity test that drives board, asserts, and ends with std.env.finish. It also reports nets that float at an input or are unknown. Without part it runs any VHDL (skill pcbcraft-ghdl). ok is true only when no assertion failed and the test came to its end; read leftOut for parts without a model.",
            input_schema: schema(
                json!({
                    "file": {"type": "array", "items": {"type": "string"}, "description": "VHDL files, relative to cwd, in the order in which one needs the other."},
                    "vhdl": {"type": "string", "description": "The VHDL itself, after the files. Without file and vhdl, part returns the connections and nothing runs."},
                    "top": {"type": "string", "description": "The entity to run. Defaults to test."},
                    "time": {"type": "string", "description": "When to stop, for example 2us. Without it a test that has not ended after 1ms fails."},
                    "option": {"type": "array", "items": {"type": "string"}, "description": "More options for GHDL, for example [\"-gWIDTH=8\", \"--vcd=out.vcd\"]. --std=08 is the default."},
                    "part": {"type": "array", "items": {"type": "string"}, "description": "Parts of the schematic and the entities that describe them, for example [\"U1=ls245\", \"U2=ls688\"]. Two parts can share one."},
                    "high": {"type": "array", "items": {"type": "string"}, "description": "Supply nets that are on from the start, for example [\"VCC\"]. Ground is low by its name. A supply that is not named here is driven by the test or by the model of a regulator."},
                    "wire": {"type": "array", "items": {"type": "string"}, "description": "Parts with two pins that are a wire here, such as a series resistor, for example [\"R5\"]."},
                    "settle": {"type": "string", "description": "How long a net may float or be unknown before it is reported. Defaults to 50ns."},
                    "mutate": {"type": "boolean", "description": "Is the test any good? When it passes, make mistakes in the connections, one after the other: lines and enables swapped, pins open, pull-ups missing. mutate.unnoticed lists those that the test did not notice. Takes some seconds."},
                    "input": {"type": "string", "description": "A .kicad_pro or .kicad_sch file. Defaults to the project in cwd."}
                }),
                &[],
            ),
            needs: Simulator::Ghdl,
            run: |cwd, args: ghdl::GhdlRunArgs| ghdl::run(cwd, &args),
        },
        tool! {
            name: "elmer_run",
            description: "The last resort for a field: run a solver input file (.sif) that you wrote yourself with Elmer. First try script_run with b.impedance, b.current, or b.heat, which take the copper and the stackup from the board and say what they leave out (skill pcbcraft-fields, script_api with object Board). Use this only for what they do not answer: heat over time, a heatsink or a case, a magnetic field, a force. It knows nothing of the board. Pass sif, and grid for a mesh that ElmerGrid makes in the folder mesh. Returns the values that SaveScalars saved under scalars, the files, and what Elmer complained about under messages. It is an error when Elmer does not come to its end.",
            input_schema: schema(
                json!({
                    "file": {"type": "string", "description": "A .sif file, relative to cwd. It runs in its own folder and leaves its results there. Pass one of file and sif."},
                    "sif": {"type": "string", "description": "The solver input. Pass one of file and sif."},
                    "grid": {"type": "string", "description": "The text of a .grd file for ElmerGrid. The solver input then has Mesh DB \".\" \"mesh\"."},
                    "output": {"type": "string", "description": "Folder for the results of sif, relative to cwd. Without it only the answer stays."},
                    "seconds": {"type": "integer", "description": "When to stop. Defaults to 120."}
                }),
                &[],
            ),
            needs: Simulator::Elmer,
            run: |cwd, args: elmer::ElmerRunArgs| elmer::run(cwd, &args),
        },
        tool! {
            name: "openems_run",
            description: "The last resort for waves: run an input file that you wrote yourself with openEMS. First try script_run with b.fields, which takes the tracks, planes, and stackup from the board and says what it leaves out (skill pcbcraft-fields, script_api with object Board). b.fields with run: false returns its input as xml, which is a good start for your own. Use this only for what b.fields does not answer: an antenna, a shield, a connector, three ports. Returns the size of the grid, how the run ended, and the peak of each probe, with hertz also its size and phase at each frequency.",
            input_schema: schema(
                json!({
                    "file": {"type": "string", "description": "An .xml file of openEMS, relative to cwd. It runs in its own folder and leaves its results there. Pass one of file and xml."},
                    "xml": {"type": "string", "description": "The input. Pass one of file and xml."},
                    "hertz": {"type": "array", "items": {"type": "number"}, "description": "Frequencies at which to calculate each probe, for example [1e9, 2.4e9]. S-parameters come from the voltage and the current of a port: (U - 50 I) / (U + 50 I)."},
                    "option": {"type": "array", "items": {"type": "string"}, "description": "More options of openEMS, for example [\"--numThreads=6\"]."},
                    "output": {"type": "string", "description": "Folder for the results of xml, relative to cwd. Without it only the answer stays."},
                    "seconds": {"type": "integer", "description": "When to stop. Defaults to 120."}
                }),
                &[],
            ),
            needs: Simulator::OpenEms,
            run: |cwd, args: openems::OpenemsRunArgs| openems::run(cwd, &args),
        },
        tool! {
            name: "skills_install",
            description: "Write the skills bundled in this binary into .cursor/skills/pcbcraft/<skill>, .claude/skills/<skill>, or .agents/skills/<skill>. global writes them in the home directory.",
            input_schema: schema(
                json!({
                    "target": {"type": "string", "enum": ["cursor", "claude", "codex"], "description": "cursor writes .cursor/skills/pcbcraft/<skill>. claude writes .claude/skills/<skill>. codex writes .agents/skills/<skill>."},
                    "global": {"type": "boolean", "description": "Write into the home directory: ~/.cursor/skills/pcbcraft, ~/.claude/skills, or ~/.agents/skills. Omit it to write into the project."},
                    "force": {"type": "boolean", "description": "claude and codex: replace a skill of the same name that pcbcraft did not write. Without it the command refuses and names the folder. Defaults to false."}
                }),
                &["target"],
            ),
            run: |cwd, args: args::InstallSkillsArgs| skills::install(cwd, &args),
        },
    ]
}

/// `pcbcraft.yaml` in `cwd`, or the defaults when there is none.
pub fn load_config(cwd: &Path) -> anyhow::Result<pcbcraft_application::config::Config> {
    use anyhow::Context;
    let path = cwd.join("pcbcraft.yaml");
    if !path.is_file() {
        return Ok(pcbcraft_application::config::Config::default());
    }
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    pcbcraft_application::config::parse_config(&text).map_err(|err| anyhow::anyhow!(err))
}

fn invoke<T, F>(value: &Value, run: F) -> Outcome
where
    T: DeserializeOwned,
    F: FnOnce(&Path, T) -> Outcome,
{
    let (cwd, rest) = match split_cwd(value) {
        Ok(pair) => pair,
        Err(output) => return output,
    };
    match serde_json::from_value(rest) {
        Ok(args) => run(&cwd, args),
        Err(err) => Outcome::error(2, format!("{err}\n")),
    }
}

fn split_cwd(value: &Value) -> Result<(PathBuf, Value), Outcome> {
    let Some(object) = value.as_object() else {
        return Err(Outcome::error(2, "arguments must be an object\n"));
    };
    let Some(cwd) = object.get("cwd") else {
        return Err(Outcome::error(2, "cwd is required\n"));
    };
    let Some(text) = cwd.as_str() else {
        return Err(Outcome::error(2, "cwd must be a string\n"));
    };
    let path = PathBuf::from(text);
    if !path.is_absolute() {
        return Err(Outcome::error(2, "cwd must be an absolute path\n"));
    }
    if !path.is_dir() {
        return Err(Outcome::error(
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

/// `mark` on the commands that make board pictures.
fn marks_property() -> Value {
    json!({
        "type": "array",
        "items": {"type": "object", "additionalProperties": true},
        "description": "Marks drawn on the picture in board millimetres, each a map with a kind, for example {\"kind\": \"arrow\", \"from\": [10, 20], \"to\": [15, 20], \"color\": \"cyan\"}. Kinds: line, polyline, arrow, circle, rect, polygon, outline, label, marker. Style keys: color, width, fill, opacity, dash, text_size. script_api with object Mark documents them."
    })
}

fn length(description: &str) -> Value {
    json!({"type": "string", "description": format!("{description} Millimetres, for example 0.2 or 0.2mm.")})
}

/// An argument of a panel: one value for all boards, or a list in which a board has
/// its own with its name in front.
fn for_each_board(one: Value, description: &str, example: &str) -> Value {
    json!({
        "anyOf": [one, {"type": "array", "items": {"type": ["string", "integer"]}}],
        "description": format!("{description} With different boards, one of them has its own with its name in front: {example}.")
    })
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
    use crate::commands::output::Frontend;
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
        if let Some(first) = property["anyOf"].get(0) {
            return sample(first);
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
    fn every_tool_argument_is_described() {
        let mut missing = Vec::new();
        for tool in tools() {
            for (key, property) in tool.input_schema["properties"].as_object().unwrap() {
                if !property["description"]
                    .as_str()
                    .is_some_and(|text| !text.trim().is_empty())
                {
                    missing.push(format!("{}.{key}", tool.name));
                }
            }
            assert!(!tool.description.trim().is_empty(), "{}", tool.name);
        }
        assert!(
            missing.is_empty(),
            "arguments without a description: {missing:#?}"
        );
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
        let output = (run.run)(&json!({
            "cwd": dir.display().to_string(),
            "directory": dir.display().to_string()
        }))
        .deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert!(output.stderr.contains("no JSON"), "{}", output.stderr);

        let missing = (run.run)(&json!({})).deliver(Frontend::Cli);
        assert_eq!(missing.code, 2);
        assert!(missing.stderr.contains("cwd is required"));

        let relative = (run.run)(&json!({"cwd": "tests"})).deliver(Frontend::Cli);
        assert_eq!(relative.code, 2);
        assert!(relative.stderr.contains("absolute"));

        let unknown = (run.run)(&json!({
            "cwd": dir.display().to_string(),
            "nope": true
        }))
        .deliver(Frontend::Cli);
        assert_eq!(unknown.code, 2, "{}", unknown.stderr);

        let search = tools
            .iter()
            .find(|tool| tool.name == "parts_search")
            .unwrap();
        let bad_supplier = (search.run)(&json!({
            "cwd": dir.display().to_string(),
            "supplier": "pcbway",
            "query": "resistor"
        }))
        .deliver(Frontend::Cli);
        assert_eq!(bad_supplier.code, 1, "{}", bad_supplier.stderr);
        assert!(
            bad_supplier.stderr.contains("jlcpcb"),
            "{}",
            bad_supplier.stderr
        );
        let bare = (search.run)(&json!({
            "cwd": dir.display().to_string(),
            "supplier": "jlcpcb",
            "query": "resistor",
            "attributes": {"Resistance": 10000}
        }))
        .deliver(Frontend::Cli);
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
        let output = (single.run)(&json!({
            "cwd": dir.display().to_string(),
            "type_name": "ERCValidator",
            "spec": {}
        }))
        .deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}{}", output.stdout, output.stderr);
        let text = format!("{}{}", output.stdout, output.stderr);
        assert!(text.contains("ERCValidator"), "{text}");
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
