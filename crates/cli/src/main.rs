//! pcbcraft — exports, checks, and part lookup for KiCad boards.

use std::io::{self, IsTerminal, Read, Write};

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};

use crate::commands::args::{
    type_list_help, AltArgs, BoardProfile, BoardSetupArgs, BomArgs, CplArgs, DatasheetArgs,
    DownloadArgs, DrawingArgs, EvidenceArgs, FileArgs, FootprintCompareArgs, FootprintExportArgs,
    InitTypeArgs, InstallSkillsArgs, NetClassAddArgs, NetClassListArgs, NetClassRemoveArgs,
    NetDumpArgs, ReportArgs, RunArgs, ScriptApiArgs, ScriptListArgs, ScriptRunArgs, SearchArgs,
    ShowArgs, SingleRunArgs, SyncArgs, TestsDir, TwoDArgs,
};
use crate::commands::output::{Frontend, Outcome};

mod commands;
mod junit;
mod pdf2md;
mod printer;
mod script;
mod show_part;

/// The version with the commit that it was built from, such as `0.1.0 (a03e14b)`.
/// There are many builds of one version.
pub const VERSION: &str = env!("PCBCRAFT_VERSION");

const CPL_HELP: &str = "\
Corrects rotation and offset from the rotation database and corrections.yaml, then writes the five JLCPCB columns.
Running it again on an already corrected file mirrors the bottom a second time.
";

#[derive(Parser)]
#[command(
    name = "pcbcraft",
    version = VERSION,
    about = "KiCad board export, checks, and ordering"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// A KiCad project that is not there yet.
    Project {
        #[command(subcommand)]
        kind: ProjectKind,
    },
    /// KiCad board settings.
    Board {
        #[command(subcommand)]
        kind: BoardKind,
    },
    /// Manufacturing export.
    Export {
        #[command(subcommand)]
        kind: ExportKind,
    },
    /// JSON tests for a board.
    Tests {
        #[command(subcommand)]
        kind: TestsKind,
    },
    /// Search supplier catalogs.
    Parts {
        #[command(subcommand)]
        kind: PartsKind,
    },
    /// Database of parts used on the board.
    Components {
        #[command(subcommand)]
        kind: ComponentsKind,
    },
    /// Footprints of the libraries.
    Footprint {
        #[command(subcommand)]
        kind: FootprintKind,
    },
    /// Net graph.
    Net(NetArgs),
    /// Board geometry.
    Geometry {
        #[command(subcommand)]
        kind: commands::geometry::GeometryKind,
    },
    /// The stackups that factories make.
    Stackup {
        #[command(subcommand)]
        kind: StackupKind,
    },
    /// How wide a track has to be for an impedance, or which one a width has.
    /// For the tracks that are on the board use `impedance` in a script.
    Impedance(Box<commands::stackup::ImpedanceArgs>),
    /// Several copies of the board in one piece.
    Panel {
        #[command(subcommand)]
        kind: PanelKind,
    },
    /// Changes of the board and the schematic, in a running KiCad or in the files.
    Kicad {
        #[command(subcommand)]
        kind: KicadKind,
    },
    /// Rhai scripts over the same commands.
    Script {
        #[command(subcommand)]
        kind: ScriptKind,
    },
    /// Netlists for ngspice, written by hand.
    Spice {
        #[command(subcommand)]
        kind: SpiceKind,
    },
    /// Tests in VHDL of whether chips work together.
    Ghdl {
        #[command(subcommand)]
        kind: GhdlKind,
    },
    /// Solver inputs for Elmer, written by hand.
    Elmer {
        #[command(subcommand)]
        kind: ElmerKind,
    },
    /// Inputs for openEMS, written by hand.
    Openems {
        #[command(subcommand)]
        kind: OpenemsKind,
    },
    /// Editor skills bundled in this binary.
    Skills {
        #[command(subcommand)]
        kind: SkillsKind,
    },
    /// Serve the same commands over MCP on standard input and output.
    Mcp(commands::programs::Switches),
}

#[derive(Subcommand)]
enum ProjectKind {
    /// Make a project with an empty schematic and an empty board.
    New(commands::project::ProjectNewArgs),
}

#[derive(Subcommand)]
enum StackupKind {
    /// Those for a number of layers and a thickness, with every sheet.
    List(commands::stackup::StackupListArgs),
    /// Write one into the board file, with its number of copper layers.
    Apply(commands::stackup::StackupApplyArgs),
}

#[derive(Subcommand)]
enum PanelKind {
    /// Write a panel as a KiCad board of its own, checked against the board.
    Make(commands::panel::PanelMakeArgs),
}

#[derive(Subcommand)]
enum KicadKind {
    /// Which KiCad runs, and whether the board and the schematic are ready for
    /// changes.
    Status(commands::kicad::StatusArgs),
    /// Move a finished draft into the open board, check it there, and save.
    Apply(commands::kicad::ApplyArgs),
    /// Let KiCad check a finished draft of the schematic, and save its sheets.
    SchematicApply(commands::kicad::SchematicApplyArgs),
    /// Bring the board in line with the schematic: new parts, other footprints,
    /// values, and nets. Says what would change, and does it with --apply.
    UpdatePcb(commands::kicad::UpdatePcbArgs),
    /// Save or take back a change that waits for a decision.
    Resolve(commands::kicad::ResolveArgs),
}

#[derive(Subcommand)]
enum ScriptKind {
    /// Run a script. Every MCP tool is a function in it.
    Run(ScriptRunArgs),
    /// List the scripts named in pcbcraft.yaml.
    List(ScriptListArgs),
    /// Document the names a script can use.
    Api(ScriptApiArgs),
}

#[derive(Subcommand)]
enum SpiceKind {
    /// Calculate a netlist as it is. ngspice also runs the commands in it. For
    /// parts of a schematic use a script.
    Run(commands::spice::SpiceRunArgs),
}

#[derive(Subcommand)]
enum GhdlKind {
    /// Run a test on the connections of the schematic, or any other VHDL.
    /// Without a source, show the connections.
    Run(commands::ghdl::GhdlRunArgs),
}

#[derive(Subcommand)]
enum ElmerKind {
    /// Calculate a solver input as it is. For the copper of a board use a
    /// script.
    Run(commands::elmer::ElmerRunArgs),
}

#[derive(Subcommand)]
enum OpenemsKind {
    /// Calculate an input of openEMS as it is. For the tracks of a board use a
    /// script.
    Run(commands::openems::OpenemsRunArgs),
}

#[derive(Subcommand)]
enum SkillsKind {
    /// Write the bundled skills into the editor skill directory.
    Install(InstallSkillsArgs),
}

#[derive(Subcommand)]
enum BoardKind {
    /// The outline, copper layers, footprints with their positions, and nets.
    Summary(commands::geometry::SummaryArgs),
    /// Clearance, widths, and via sizes for one net, and the class each comes from.
    Rules(commands::geometry::NetRulesArgs),
    /// The connections KiCad still reports as missing, with both ends.
    Unrouted(commands::geometry::UnroutedArgs),
    /// Apply a fabrication profile so KiCad DRC uses the fab floors.
    Setup {
        #[command(subcommand)]
        profile: SetupProfile,
    },
    /// Net classes in the project file.
    NetClasses {
        #[command(subcommand)]
        kind: NetClassesKind,
    },
}

#[derive(Subcommand)]
enum NetClassesKind {
    /// Add a net class, or change one with --replace.
    Add(Box<NetClassAddArgs>),
    /// Print the net classes and the nets assigned to them.
    List(NetClassListArgs),
    /// Remove a net class.
    Remove(NetClassRemoveArgs),
}

#[derive(Subcommand)]
enum SetupProfile {
    /// JLCPCB capability floors.
    Jlcpcb(SetupTarget),
    /// PCBWay standard-review floors.
    Pcbway(SetupTarget),
    /// A JSON file with the same fields as the built-in profiles.
    Custom(CustomSetup),
    /// Print the current board rules, net classes, mask, and custom rules.
    Show(ShowTarget),
}

#[derive(Args)]
struct ShowTarget {
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    input: Option<std::path::PathBuf>,
}

#[derive(Args)]
struct SetupTarget {
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    input: Option<std::path::PathBuf>,
    /// Solder-mask color. Defaults to green.
    #[arg(long, default_value = "green")]
    mask: String,
}

#[derive(Args)]
struct CustomSetup {
    /// Path to the JSON profile.
    file: std::path::PathBuf,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    input: Option<std::path::PathBuf>,
    /// Solder-mask color. Defaults to green.
    #[arg(long, default_value = "green")]
    mask: String,
}

#[derive(Subcommand)]
enum ExportKind {
    /// JLCPCB-shaped bill of materials.
    Bom(BomArgs),
    /// Raw KiCad position file.
    Pos(FileArgs),
    /// JLCPCB CPL.
    #[command(long_about = CPL_HELP)]
    Cpl(CplArgs),
    /// Gerbers and drill files in a zip.
    Gerbers(FileArgs),
    /// 2D drawing on A4.
    Drawing(DrawingArgs),
    /// Run the tests and write down what came out, with the files and programs.
    Evidence(EvidenceArgs),
    /// Set Markdown files as one PDF, with pictures and a table of contents.
    Report(ReportArgs),
    /// Orthographic render of the 3D view.
    #[command(name = "2d")]
    TwoD(TwoDArgs),
}

#[derive(Subcommand)]
enum PartsKind {
    /// Alternatives from a YAML spec.
    Alternatives(AltArgs),
    /// Search the JLCPCB assembly catalog. It does not say whether a value is a
    /// typical one or a limit: compare parts by their datasheets.
    Search(SearchArgs),
    /// Download an EasyEDA footprint and 3D model.
    DownloadModel(DownloadArgs),
    /// Download an LCSC datasheet as markdown.
    DownloadDatasheet(DatasheetArgs),
}

#[derive(Subcommand)]
enum ComponentsKind {
    /// Fetch LCSC and PCBWay cards for parts on the schematic.
    Sync(SyncArgs),
    /// Print one catalog card from the local database as JSON. Its stock and price are
    /// of the day `fetchedAt`; `parts search` has those of now.
    Show(ShowArgs),
}

#[derive(Subcommand)]
enum FootprintKind {
    /// What was changed in a copy of a footprint: its pads and its drawings.
    Compare(FootprintCompareArgs),
    /// Write the footprints of the board into a library of the project.
    Export(FootprintExportArgs),
}

#[derive(Subcommand)]
enum TestsKind {
    /// Run the JSON tests.
    Run(RunArgs),
    /// List the tests in the directory, then the types this program can run.
    List(TestsDir),
    /// Run one test type from a spec on stdin. Does not write a file.
    #[command(after_help = type_list_help())]
    SingleRun(SingleRunArgs),
    /// Create test files.
    Init(InitArgs),
}

#[derive(Args)]
struct InitArgs {
    #[command(subcommand)]
    kind: InitKind,
}

#[derive(Subcommand)]
enum InitKind {
    /// Write erc-test, drc-test, and availability-test.
    Defaults(TestsDir),
    /// Write one test file. Requires a type and a file name.
    #[command(after_help = type_list_help())]
    Type(InitTypeArgs),
}

#[derive(Args)]
struct NetArgs {
    #[command(flatten)]
    dump: NetDumpArgs,
    #[command(subcommand)]
    kind: NetKind,
}

#[derive(Subcommand)]
enum NetKind {
    /// Graph and pin list.
    Dump,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("pcbcraft: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cwd = std::env::current_dir().context("current directory")?;
    let color = io::stdout().is_terminal();
    match Cli::parse().command {
        Command::Board { kind } => match kind {
            BoardKind::Summary(args) => emit(commands::geometry::summary(&cwd, &args)),
            BoardKind::Rules(args) => emit(commands::geometry::net_rules(&cwd, &args)),
            BoardKind::Unrouted(args) => emit(commands::geometry::unrouted(&cwd, &args)),
            BoardKind::Setup { profile } => {
                let args = match profile {
                    SetupProfile::Jlcpcb(target) => BoardSetupArgs {
                        profile: BoardProfile::Jlcpcb,
                        file: None,
                        input: target.input,
                        mask: target.mask,
                    },
                    SetupProfile::Pcbway(target) => BoardSetupArgs {
                        profile: BoardProfile::Pcbway,
                        file: None,
                        input: target.input,
                        mask: target.mask,
                    },
                    SetupProfile::Custom(target) => BoardSetupArgs {
                        profile: BoardProfile::Custom,
                        file: Some(target.file),
                        input: target.input,
                        mask: target.mask,
                    },
                    SetupProfile::Show(target) => {
                        return emit(commands::board::show(&cwd, target.input.as_deref()));
                    }
                };
                emit(commands::board::setup(&cwd, &args))
            }
            BoardKind::NetClasses { kind } => match kind {
                NetClassesKind::Add(args) => emit(commands::board::net_classes_add(&cwd, &args)),
                NetClassesKind::List(args) => emit(commands::board::net_classes_list(&cwd, &args)),
                NetClassesKind::Remove(args) => {
                    emit(commands::board::net_classes_remove(&cwd, &args))
                }
            },
        },
        Command::Export { kind } => match kind {
            ExportKind::Bom(args) => emit(commands::export::bom(&cwd, &args)),
            ExportKind::Pos(args) => emit(commands::export::pos(&cwd, &args)),
            ExportKind::Cpl(args) => emit(commands::export::cpl(&cwd, &args)),
            ExportKind::Gerbers(args) => emit(commands::export::gerbers(&cwd, &args)),
            ExportKind::Drawing(args) => emit(commands::export::drawing(&cwd, &args)),
            ExportKind::Evidence(args) => emit(commands::evidence::export(&cwd, &args)),
            ExportKind::Report(args) => emit(commands::report::export(&cwd, &args)),
            ExportKind::TwoD(args) => emit(commands::export::two_d(&cwd, &args)),
        },
        Command::Tests { kind } => match kind {
            TestsKind::Run(args) => emit(commands::tests_cmd::run(&cwd, &args, color)),
            TestsKind::List(args) => emit(commands::tests_cmd::list(&cwd, &args)),
            TestsKind::SingleRun(mut args) => {
                commands::tests_cmd::read_piped_spec(&mut args, piped_stdin()?)?;
                emit(commands::tests_cmd::single_run(&cwd, &args, color))
            }
            TestsKind::Init(args) => match args.kind {
                InitKind::Defaults(args) => emit(commands::tests_cmd::init_defaults(&cwd, &args)),
                InitKind::Type(args) => emit(commands::tests_cmd::init_type(&cwd, &args)),
            },
        },
        Command::Parts { kind } => match kind {
            PartsKind::Alternatives(args) => emit(commands::parts::alternatives(&cwd, &args)),
            PartsKind::Search(mut args) => {
                commands::parts::read_piped_attributes(&mut args, piped_stdin)?;
                if args.stdin_json.is_none() && has_unread_input() {
                    eprintln!("the standard input was not read: pass - to take the product attributes from it");
                }
                emit(commands::parts::search(&cwd, &args))
            }
            PartsKind::DownloadModel(args) => emit(commands::parts::download(&cwd, &args, color)),
            PartsKind::DownloadDatasheet(args) => {
                emit(commands::parts::download_datasheet(&cwd, &args))
            }
        },
        Command::Components { kind } => match kind {
            ComponentsKind::Sync(args) => emit(commands::components::sync(&cwd, &args)),
            ComponentsKind::Show(args) => emit(commands::components::show(&cwd, &args)),
        },
        Command::Footprint { kind } => match kind {
            FootprintKind::Compare(args) => emit(commands::footprint::compare(&cwd, &args)),
            FootprintKind::Export(args) => emit(commands::footprint::export(&cwd, &args)),
        },
        Command::Net(args) => match args.kind {
            NetKind::Dump => emit(commands::net::dump(&cwd, &args.dump)),
        },
        Command::Geometry { kind } => emit(commands::geometry::run(&cwd, kind)),
        Command::Kicad { kind } => match kind {
            KicadKind::Status(args) => emit(commands::kicad::status(&cwd, &args)),
            KicadKind::Apply(args) => emit(commands::kicad::apply(&cwd, &args)),
            KicadKind::SchematicApply(args) => emit(commands::kicad::schematic_apply(&cwd, &args)),
            KicadKind::UpdatePcb(args) => emit(commands::kicad::update_pcb(&cwd, &args)),
            KicadKind::Resolve(args) => emit(commands::kicad::resolve(&cwd, &args)),
        },
        Command::Script { kind } => match kind {
            ScriptKind::Run(mut args) => {
                if args.file.as_deref() == Some(std::path::Path::new("-")) {
                    args.file = None;
                    args.source = piped_stdin()?;
                }
                emit(commands::script::run(&cwd, &args, Frontend::Cli))
            }
            ScriptKind::List(args) => emit(commands::script::list(&cwd, &args)),
            ScriptKind::Api(args) => emit(commands::script::api(&cwd, &args)),
        },
        Command::Panel { kind } => match kind {
            PanelKind::Make(args) => emit(commands::panel::make(&cwd, args)),
        },
        Command::Project { kind } => match kind {
            ProjectKind::New(args) => emit(commands::project::new(&cwd, &args)),
        },
        Command::Stackup { kind } => match kind {
            StackupKind::List(args) => emit(commands::stackup::list(&cwd, &args)),
            StackupKind::Apply(args) => emit(commands::stackup::apply(&cwd, &args)),
        },
        Command::Impedance(args) => emit(commands::stackup::impedance(&cwd, &args)),
        Command::Spice { kind } => match kind {
            SpiceKind::Run(mut args) => {
                if args.file.as_deref() == Some(std::path::Path::new("-")) {
                    args.file = None;
                    args.netlist = piped_stdin()?;
                }
                emit(commands::spice::run(&cwd, &args))
            }
        },
        Command::Ghdl { kind } => match kind {
            GhdlKind::Run(mut args) => {
                if args.file.iter().any(|file| file.as_os_str() == "-") {
                    args.file.retain(|file| file.as_os_str() != "-");
                    args.vhdl = piped_stdin()?;
                }
                emit(commands::ghdl::run(&cwd, &args))
            }
        },
        Command::Elmer { kind } => match kind {
            ElmerKind::Run(mut args) => {
                if args.file.as_deref() == Some(std::path::Path::new("-")) {
                    args.file = None;
                    args.sif = piped_stdin()?;
                }
                emit(commands::elmer::run(&cwd, &args))
            }
        },
        Command::Openems { kind } => match kind {
            OpenemsKind::Run(mut args) => {
                if args.file.as_deref() == Some(std::path::Path::new("-")) {
                    args.file = None;
                    args.xml = piped_stdin()?;
                }
                emit(commands::openems::run(&cwd, &args))
            }
        },
        Command::Skills { kind } => match kind {
            SkillsKind::Install(args) => emit(commands::skills::install(&cwd, &args)),
        },
        Command::Mcp(switches) => commands::mcp::serve(switches),
    }
}

/// Standard input when it is a pipe or a file, `None` on a terminal.
fn piped_stdin() -> Result<Option<String>> {
    if io::stdin().is_terminal() {
        return Ok(None);
    }
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    Ok(Some(text))
}

/// Whether something waits on the standard input. It never waits for it.
#[cfg(unix)]
fn has_unread_input() -> bool {
    let mut bytes: libc::c_int = 0;
    // SAFETY: the call writes one integer to `bytes`, which outlives it.
    let answer = unsafe { libc::ioctl(libc::STDIN_FILENO, libc::FIONREAD, &mut bytes) };
    answer == 0 && bytes > 0 && !io::stdin().is_terminal()
}

#[cfg(not(unix))]
fn has_unread_input() -> bool {
    false
}

fn emit(outcome: Outcome) -> Result<()> {
    let output = outcome.deliver(Frontend::Cli);
    if !output.stdout.is_empty() {
        let mut stdout = io::stdout();
        write!(stdout, "{}", output.stdout)?;
        stdout.flush()?;
    }
    if !output.stderr.is_empty() {
        write!(io::stderr(), "{}", output.stderr)?;
    }
    if output.code != 0 {
        std::process::exit(output.code);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::{CommandFactory, Parser};
    use pcbcraft_application::validate::known_types;

    #[test]
    fn init_type_help_lists_every_known_type() {
        let mut command = super::Cli::command();
        let tests = command.find_subcommand_mut("tests").unwrap();
        let init = tests.find_subcommand_mut("init").unwrap();
        let typed = init.find_subcommand_mut("type").unwrap();
        let mut buffer = Vec::new();
        typed.write_long_help(&mut buffer).unwrap();
        let text = String::from_utf8(buffer).unwrap();
        assert!(text.contains("Known types:"), "{text}");
        for name in known_types() {
            assert!(text.contains(name), "{name} missing from:\n{text}");
        }
    }

    #[test]
    fn single_run_help_lists_every_known_type() {
        let mut command = super::Cli::command();
        let tests = command.find_subcommand_mut("tests").unwrap();
        let single = tests.find_subcommand_mut("single-run").unwrap();
        let mut buffer = Vec::new();
        single.write_long_help(&mut buffer).unwrap();
        let text = String::from_utf8(buffer).unwrap();
        assert!(text.contains("Known types:"), "{text}");
        for name in known_types() {
            assert!(text.contains(name), "{name} missing from:\n{text}");
        }
    }

    #[test]
    fn single_run_parses_a_known_type_and_rejects_an_unknown_one() {
        let cli = super::Cli::try_parse_from(["pcbcraft", "tests", "single-run", "ERCValidator"])
            .unwrap();
        match cli.command {
            super::Command::Tests {
                kind: super::TestsKind::SingleRun(args),
            } => {
                assert_eq!(args.type_name, "ERCValidator");
                assert!(args.spec.is_none());
            }
            _ => panic!("expected single-run"),
        }
        let err = match super::Cli::try_parse_from(["pcbcraft", "tests", "single-run", "NotAType"])
        {
            Err(err) => err,
            Ok(_) => panic!("unknown type was accepted"),
        };
        let text = err.to_string();
        assert!(text.contains("NotAType"), "{text}");
    }

    #[test]
    fn group_and_name_cannot_be_combined() {
        let err = super::Cli::try_parse_from([
            "pcbcraft", "tests", "run", "--name", "erc-test", "--group", "quick",
        ]);
        let err = match err {
            Ok(_) => panic!("name and group were both accepted"),
            Err(err) => err,
        };
        let text = err.to_string();
        assert!(text.contains("group") || text.contains("name"), "{text}");

        let cli =
            super::Cli::try_parse_from(["pcbcraft", "tests", "run", "--group", "quick"]).unwrap();
        match cli.command {
            super::Command::Tests {
                kind: super::TestsKind::Run(args),
            } => {
                assert_eq!(args.group.as_deref(), Some("quick"));
                assert!(args.name.is_none());
                assert!(args.junit_xml.is_none());
            }
            _ => panic!("expected tests run"),
        }

        let cli =
            super::Cli::try_parse_from(["pcbcraft", "tests", "run", "--junit-xml", "report.xml"])
                .unwrap();
        match cli.command {
            super::Command::Tests {
                kind: super::TestsKind::Run(args),
            } => {
                assert_eq!(
                    args.junit_xml.as_deref(),
                    Some(std::path::Path::new("report.xml"))
                );
            }
            _ => panic!("expected tests run"),
        }
    }

    #[test]
    fn skills_install_accepts_the_known_targets() {
        let cli = super::Cli::try_parse_from(["pcbcraft", "skills", "install", "cursor"]).unwrap();
        match cli.command {
            super::Command::Skills {
                kind: super::SkillsKind::Install(args),
            } => {
                assert_eq!(args.target, "cursor");
                assert!(!args.global);
            }
            _ => panic!("expected skills install"),
        }
        let global =
            super::Cli::try_parse_from(["pcbcraft", "skills", "install", "claude", "--global"])
                .unwrap();
        match global.command {
            super::Command::Skills {
                kind: super::SkillsKind::Install(args),
            } => {
                assert_eq!(args.target, "claude");
                assert!(args.global);
            }
            _ => panic!("expected skills install"),
        }
        assert!(super::Cli::try_parse_from(["pcbcraft", "skills", "install", "codex"]).is_ok());
        let err = match super::Cli::try_parse_from(["pcbcraft", "skills", "install", "vim"]) {
            Ok(_) => panic!("unknown target was accepted"),
            Err(err) => err,
        };
        let text = err.to_string();
        assert!(text.contains("vim"), "{text}");
    }

    #[test]
    fn omitted_render_fields_match_the_flag_defaults() {
        let args: crate::commands::args::TwoDArgs = serde_json::from_str("{}").unwrap();
        assert_eq!(args.side, None);
        assert_eq!(args.width, 1024);
        assert!(args.symbol.is_none());
    }

    #[test]
    fn parts_search_reads_a_query_params_and_attribute_flags() {
        use std::path::PathBuf;

        let cli = super::Cli::try_parse_from([
            "pcbcraft",
            "parts",
            "search",
            "--supplier",
            "jlcpcb",
            "--query",
            "resistor",
            "-p",
            "package=0805",
            "-p",
            "Resistance=10kΩ",
            "--limit",
            "2",
            "params.json",
        ])
        .unwrap();
        match cli.command {
            super::Command::Parts {
                kind: super::PartsKind::Search(args),
            } => {
                assert_eq!(args.supplier, "jlcpcb");
                assert_eq!(args.query, "resistor");
                assert_eq!(args.param, vec!["package=0805", "Resistance=10kΩ"]);
                assert_eq!(args.limit, 2);
                assert_eq!(args.params, Some(PathBuf::from("params.json")));
            }
            _ => panic!("expected parts search"),
        }
    }

    #[test]
    fn parts_download_datasheet_reads_the_supplier_part_and_directory() {
        use std::path::PathBuf;

        let cli = super::Cli::try_parse_from([
            "pcbcraft",
            "parts",
            "download-datasheet",
            "--supplier",
            "lcsc",
            "C55266",
            "--output-dir",
            "context/datasheets/C55266-TPS2553DBVR",
        ])
        .unwrap();
        match cli.command {
            super::Command::Parts {
                kind: super::PartsKind::DownloadDatasheet(args),
            } => {
                assert_eq!(args.supplier, "lcsc");
                assert_eq!(args.part, "C55266");
                assert_eq!(
                    args.output_dir,
                    PathBuf::from("context/datasheets/C55266-TPS2553DBVR")
                );
            }
            _ => panic!("expected parts download-datasheet"),
        }
    }
}
