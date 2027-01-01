//! Argument structs shared by the CLI and the MCP tools.
//! An omitted field means the same thing as an omitted flag.

use std::path::PathBuf;

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Args, ValueEnum};
use pcbcraft_application::validate::known_types;
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// Output format of every command with a `format` option.
/// Each command accepts only the subset listed in its `*_FORMATS` constant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    /// A report for a person. `text` is the older name and is still accepted.
    #[default]
    #[value(alias = "text")]
    #[serde(alias = "text")]
    Human,
    Json,
    Yaml,
    Png,
}

pub const DUMP_FORMATS: &[OutputFormat] = &[OutputFormat::Json, OutputFormat::Png];
pub const DISTANCE_FORMATS: &[OutputFormat] = &[OutputFormat::Human, OutputFormat::Json];
pub const ALTERNATIVES_FORMATS: &[OutputFormat] = &[OutputFormat::Human, OutputFormat::Yaml];
pub const NET_CLASS_FORMATS: &[OutputFormat] = &[OutputFormat::Human, OutputFormat::Json];
pub const NET_DUMP_FORMATS: &[OutputFormat] = &[OutputFormat::Human, OutputFormat::Json];
pub const TESTS_FORMATS: &[OutputFormat] = &[OutputFormat::Human, OutputFormat::Json];
pub const SCRIPT_LIST_FORMATS: &[OutputFormat] = &[OutputFormat::Human, OutputFormat::Json];
pub const SPICE_FORMATS: &[OutputFormat] = &[OutputFormat::Json, OutputFormat::Png];
pub const SCRIPT_API_FORMATS: &[OutputFormat] = &[OutputFormat::Human, OutputFormat::Json];
pub const EVIDENCE_FORMATS: &[OutputFormat] = &[OutputFormat::Human, OutputFormat::Json];

impl OutputFormat {
    pub fn name(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Json => "json",
            Self::Yaml => "yaml",
            Self::Png => "png",
        }
    }

    /// Clap parser that accepts only `allowed`, aliases included.
    pub fn parser(allowed: &'static [Self]) -> impl TypedValueParser<Value = Self> {
        PossibleValuesParser::new(
            allowed
                .iter()
                .filter_map(|format| format.to_possible_value()),
        )
        .map(|text| <Self as ValueEnum>::from_str(&text, false).expect("a listed value"))
    }

    fn restricted<'de, D: Deserializer<'de>>(
        deserializer: D,
        allowed: &[Self],
    ) -> Result<Self, D::Error> {
        let format = Self::deserialize(deserializer)?;
        if allowed.contains(&format) {
            return Ok(format);
        }
        let names = allowed.iter().map(|f| f.name()).collect::<Vec<_>>();
        Err(D::Error::custom(format!(
            "format {} is not one of {}",
            format.name(),
            names.join(", ")
        )))
    }
}

pub fn dump_format<'de, D: Deserializer<'de>>(d: D) -> Result<OutputFormat, D::Error> {
    OutputFormat::restricted(d, DUMP_FORMATS)
}

pub fn distance_format<'de, D: Deserializer<'de>>(d: D) -> Result<OutputFormat, D::Error> {
    OutputFormat::restricted(d, DISTANCE_FORMATS)
}

pub fn alternatives_format<'de, D: Deserializer<'de>>(d: D) -> Result<OutputFormat, D::Error> {
    OutputFormat::restricted(d, ALTERNATIVES_FORMATS)
}

pub fn net_class_format<'de, D: Deserializer<'de>>(d: D) -> Result<OutputFormat, D::Error> {
    OutputFormat::restricted(d, NET_CLASS_FORMATS)
}

pub fn net_dump_format<'de, D: Deserializer<'de>>(d: D) -> Result<OutputFormat, D::Error> {
    OutputFormat::restricted(d, NET_DUMP_FORMATS)
}

pub fn tests_format<'de, D: Deserializer<'de>>(d: D) -> Result<OutputFormat, D::Error> {
    OutputFormat::restricted(d, TESTS_FORMATS)
}

pub fn script_list_format<'de, D: Deserializer<'de>>(d: D) -> Result<OutputFormat, D::Error> {
    OutputFormat::restricted(d, SCRIPT_LIST_FORMATS)
}

pub fn script_api_format<'de, D: Deserializer<'de>>(d: D) -> Result<OutputFormat, D::Error> {
    OutputFormat::restricted(d, SCRIPT_API_FORMATS)
}

pub fn spice_format<'de, D: Deserializer<'de>>(d: D) -> Result<OutputFormat, D::Error> {
    OutputFormat::restricted(d, SPICE_FORMATS)
}

pub fn evidence_format<'de, D: Deserializer<'de>>(d: D) -> Result<Option<OutputFormat>, D::Error> {
    OutputFormat::restricted(d, EVIDENCE_FORMATS).map(Some)
}

/// A list, or its only value without the brackets.
pub fn one_or_more<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    match Value::deserialize(deserializer)? {
        Value::Array(own) => own.into_iter().map(serde_json::from_value).collect(),
        own => serde_json::from_value(own).map(|own| vec![own]),
    }
    .map_err(D::Error::custom)
}

/// What a picture of the board has a colour for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PictureColor {
    #[default]
    Layer,
    Net,
}

/// Fabrication profile of `board setup`. `show` prints the current rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BoardProfile {
    Jlcpcb,
    Pcbway,
    Custom,
    Show,
}

fn default_width() -> u32 {
    1024
}

fn default_limit() -> usize {
    10
}

fn default_mask() -> String {
    "green".into()
}

pub fn human() -> OutputFormat {
    OutputFormat::Human
}

pub fn json() -> OutputFormat {
    OutputFormat::Json
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct FileArgs {
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// A variant of KiCad 10, by its name [default: the usual way to fit the board].
    #[arg(long, value_name = "NAME")]
    pub variant: Option<String>,
    #[arg(long)]
    pub schematic: Option<PathBuf>,
    #[arg(long)]
    pub board: Option<PathBuf>,
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct BomArgs {
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// A variant of KiCad 10, by its name [default: the usual way to fit the board].
    #[arg(long, value_name = "NAME")]
    pub variant: Option<String>,
    /// Order a spare part from the field LCSC-Fallback: `SW1,SW2` takes the
    /// best one of each, `SW1=C318884` a certain one.
    #[arg(long, value_delimiter = ',', value_name = "REF[=NUMBER]")]
    pub use_fallback: Vec<String>,
    #[arg(long)]
    pub schematic: Option<PathBuf>,
    #[arg(long)]
    pub board: Option<PathBuf>,
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct CplArgs {
    /// A project, a board, or an existing position CSV.
    pub input: Option<PathBuf>,
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub bom: Option<PathBuf>,
    /// A variant of KiCad 10, by its name [default: the usual way to fit the board].
    #[arg(long, value_name = "NAME")]
    pub variant: Option<String>,
    /// Order a spare part from the field LCSC-Fallback: `SW1,SW2` takes the
    /// best one of each, `SW1=C318884` a certain one.
    #[arg(long, value_delimiter = ',', value_name = "REF[=NUMBER]")]
    pub use_fallback: Vec<String>,
    /// The project's corrections.yaml [default: export.corrections in pcbcraft.yaml].
    #[arg(long)]
    pub local: Option<PathBuf>,
    #[arg(long)]
    pub db: Option<PathBuf>,
    #[arg(long = "corrections")]
    pub corrections: Vec<PathBuf>,
    #[arg(long)]
    pub update: bool,
    #[arg(long)]
    pub cache_dir: Option<PathBuf>,
    #[arg(long)]
    pub dry_run: bool,
    /// Name every changed part, also those that only the mirror of the bottom turns,
    /// and the footprints that no rule is for.
    #[arg(long, conflicts_with = "quiet")]
    pub verbose: bool,
    #[arg(short, long)]
    pub quiet: bool,
    #[arg(long)]
    pub schematic: Option<PathBuf>,
    #[arg(long)]
    pub board: Option<PathBuf>,
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct DrawingArgs {
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    pub input: Option<PathBuf>,
    /// Output PDF. Defaults to `<project>-drawing.pdf`.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// `front` or `back`. Without it, both faces share one page. `side` is an
    /// older name for `front`.
    #[arg(long)]
    pub side: Option<String>,
    /// Full color for the selected face.
    #[arg(long)]
    pub full: bool,
    #[arg(long)]
    pub board: Option<PathBuf>,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwoDArgs {
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    pub input: Option<PathBuf>,
    #[arg(long)]
    #[serde(default)]
    pub board: Option<PathBuf>,
    /// Footprint reference to frame, for example J1.
    #[arg(long)]
    #[serde(default)]
    pub symbol: Option<String>,
    /// `front` or `back`. Defaults to the side of the footprint with --symbol,
    /// and to `front` without it.
    #[arg(long)]
    #[serde(default)]
    pub side: Option<String>,
    /// Extra space around the symbol. Defaults to 5mm. Requires --symbol.
    #[arg(long)]
    #[serde(default)]
    pub around_space: Option<String>,
    /// Square image side in pixels.
    #[arg(long, default_value_t = 1024)]
    #[serde(default = "default_width")]
    pub width: u32,
    /// A variant of KiCad 10, by its name. Parts that it leaves out are not in the
    /// picture [default: the usual way to fit the board].
    #[arg(long, value_name = "NAME")]
    #[serde(default)]
    pub variant: Option<String>,
    /// A mark drawn on the picture in board millimetres, as JSON, for example
    /// `{"kind":"arrow","from":[10,20],"to":[15,20]}`. Repeatable.
    #[arg(long, value_parser = super::marks::mark_json)]
    #[serde(default)]
    pub mark: Vec<serde_json::Value>,
    /// Name every part on the picture.
    #[arg(long)]
    #[serde(default)]
    pub labels: bool,
    /// Draw a grid with this many millimetres between lines, numbered along
    /// the top and left edge.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    pub grid: Option<f64>,
    /// Comma-separated nets drawn in blue over the faded picture.
    #[arg(long, value_delimiter = ',')]
    #[serde(default)]
    pub highlight: Vec<String>,
    #[arg(short, long)]
    #[serde(default)]
    pub output: Option<PathBuf>,
}

impl Default for TwoDArgs {
    fn default() -> Self {
        Self {
            input: None,
            board: None,
            symbol: None,
            side: None,
            around_space: None,
            width: default_width(),
            variant: None,
            mark: Vec::new(),
            labels: false,
            grid: None,
            highlight: Vec::new(),
            output: None,
        }
    }
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct RunArgs {
    /// Directory of JSON files. Defaults to tests/pcbcraft.
    pub directory: Option<PathBuf>,
    /// Run one test file. The name has no extension and is not a subtest.
    #[arg(long, conflicts_with = "group")]
    pub name: Option<String>,
    /// Run the files named under tests.groups in pcbcraft.yaml.
    #[arg(long, conflicts_with = "name")]
    pub group: Option<String>,
    /// Write a JUnit XML report to this path. The console output stays.
    #[arg(long)]
    pub junit_xml: Option<PathBuf>,
    /// Report only what is not in this baseline file. Known failures do not
    /// fail the run.
    #[arg(long, value_name = "FILE")]
    pub baseline: Option<PathBuf>,
    /// Save the findings of this run as a baseline.
    #[arg(long, value_name = "FILE")]
    pub save_baseline: Option<PathBuf>,
    /// Print JSON counts and a short sample of findings.
    #[arg(long)]
    pub summary: bool,
    /// Save a full JSON report to a new file.
    #[arg(long, value_name = "FILE")]
    pub report_json: Option<PathBuf>,
    /// human prints a report, json every finding as data.
    #[arg(long, value_parser = OutputFormat::parser(TESTS_FORMATS), default_value = "human")]
    #[serde(deserialize_with = "tests_format")]
    pub format: OutputFormat,
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct EvidenceArgs {
    /// Directory of JSON files. Defaults to tests/pcbcraft.
    pub directory: Option<PathBuf>,
    /// Run one test file. The name has no extension.
    #[arg(long, conflicts_with = "group")]
    pub name: Option<String>,
    /// Run the files named under tests.groups in pcbcraft.yaml.
    #[arg(long, conflicts_with = "name")]
    pub group: Option<String>,
    /// Where the record goes, without an ending. With `.md` or `.json` at the end
    /// only that file is written [default: `<project>-evidence`].
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// `human` writes only the page, `json` only the data [default: both].
    #[arg(long, value_parser = OutputFormat::parser(EVIDENCE_FORMATS))]
    #[serde(deserialize_with = "evidence_format")]
    pub format: Option<OutputFormat>,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportArgs {
    /// Markdown files, in the order in which they stand in the report. Each begins
    /// a new page.
    #[arg(required = true, value_name = "FILE.md")]
    #[serde(deserialize_with = "one_or_more")]
    pub files: Vec<PathBuf>,
    /// Output PDF [default: the first file with the ending `.pdf`].
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// The title of the report [default: the first heading of the first file].
    #[arg(long)]
    pub title: Option<String>,
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct TestsDir {
    /// Directory of JSON files. Defaults to tests/pcbcraft.
    pub directory: Option<PathBuf>,
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct InitTypeArgs {
    /// Validator type.
    #[arg(value_parser = known_type_names(), hide_possible_values = true)]
    pub type_name: Option<String>,
    /// Test name. This is the file name without an extension.
    pub name: Option<String>,
    /// Directory of JSON files. Defaults to tests/pcbcraft.
    #[arg(long)]
    pub directory: Option<PathBuf>,
    /// The group in pcbcraft.yaml that gets the test, in place of those of its type.
    #[arg(long)]
    pub group: Option<String>,
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct SingleRunArgs {
    /// Validator type.
    #[arg(value_parser = known_type_names(), hide_possible_values = true)]
    pub type_name: String,
    /// Test spec, or a whole test file. The CLI reads this from stdin. MCP passes
    /// the object.
    #[arg(skip)]
    #[serde(default)]
    pub spec: Option<Value>,
    #[arg(skip)]
    #[serde(skip)]
    pub stdin_json: Option<String>,
    /// Report only what is not in this baseline file. Known failures do not
    /// fail the run.
    #[arg(long, value_name = "FILE")]
    #[serde(default)]
    pub baseline: Option<PathBuf>,
    /// Save the findings of this run as a baseline.
    #[arg(long, value_name = "FILE")]
    #[serde(default)]
    pub save_baseline: Option<PathBuf>,
    /// Print JSON counts and a short sample of findings.
    #[arg(long)]
    #[serde(default)]
    pub summary: bool,
    /// Save a full JSON report to a new file.
    #[arg(long, value_name = "FILE")]
    #[serde(default)]
    pub report_json: Option<PathBuf>,
    /// human prints a report, json every finding as data.
    #[arg(long, value_parser = OutputFormat::parser(TESTS_FORMATS), default_value = "human")]
    #[serde(default, deserialize_with = "tests_format")]
    pub format: OutputFormat,
}

pub fn known_type_names() -> PossibleValuesParser {
    PossibleValuesParser::new(known_types().iter().copied())
}

pub fn type_list_help() -> &'static str {
    use std::sync::OnceLock;
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| {
        let mut text = String::from("Known types:\n");
        for name in known_types() {
            text.push_str("  ");
            text.push_str(name);
            text.push('\n');
        }
        text
    })
    .as_str()
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AltArgs {
    pub spec: PathBuf,
    #[arg(long, default_value_t = 10)]
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[arg(long)]
    #[serde(default)]
    pub include_out_of_stock: bool,
    /// JLCPCB basic and preferred parts only.
    #[arg(long)]
    #[serde(default)]
    pub basic: bool,
    /// `human` prints a report. `yaml` prints the same data. `text` means `human`.
    #[arg(long, value_parser = OutputFormat::parser(ALTERNATIVES_FORMATS), default_value = "human")]
    #[serde(default = "human", deserialize_with = "alternatives_format")]
    pub format: OutputFormat,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchArgs {
    /// `jlcpcb` searches the JLCPCB assembly catalog.
    #[arg(long)]
    pub supplier: String,
    /// Keyword sent to the catalog, or the number of one part, such as C2040.
    #[arg(long)]
    pub query: String,
    /// JSON file of product attributes, or `-` for the standard input.
    #[arg(value_name = "ATTRIBUTES.json")]
    #[serde(default)]
    pub params: Option<PathBuf>,
    /// Product attribute as `key=value`. Repeat to add more. The same key is OR.
    #[arg(short = 'p', long = "param", value_name = "KEY=VALUE")]
    #[serde(default)]
    pub param: Vec<String>,
    /// Product attributes. Each value is a string or a list of strings.
    #[arg(skip)]
    #[serde(default)]
    pub attributes: Option<Value>,
    #[arg(skip)]
    #[serde(skip)]
    pub stdin_json: Option<String>,
    #[arg(long, default_value_t = 10)]
    #[serde(default = "default_limit")]
    pub limit: usize,
    /// Keep parts with no stock.
    #[arg(long)]
    #[serde(default)]
    pub include_out_of_stock: bool,
    /// Basic and preferred parts only.
    #[arg(long)]
    #[serde(default)]
    pub basic: bool,
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct SyncArgs {
    pub input: Option<PathBuf>,
    #[arg(long)]
    pub refresh: bool,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardSetupArgs {
    pub profile: BoardProfile,
    /// JSON profile. Required when the profile is `custom`.
    #[serde(default)]
    pub file: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    pub input: Option<PathBuf>,
    /// Solder-mask color used to pick the mask row. Defaults to green.
    #[arg(long, default_value = "green")]
    #[serde(default = "default_mask")]
    pub mask: String,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShowArgs {
    /// LCSC or PCBWay catalog number, for example C12345.
    pub part: String,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    pub input: Option<PathBuf>,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FootprintCompareArgs {
    /// The footprint that was changed, as Library:Name.
    pub copy: String,
    /// The one it was made from, as Library:Name.
    pub original: String,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file. Its libraries count, and those of KiCad.
    #[arg(long)]
    #[serde(default)]
    pub input: Option<PathBuf>,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FootprintExportArgs {
    /// Name of the library: one of the project, or a new one, NAME.pretty beside
    /// the project file.
    #[arg(long, value_name = "NAME")]
    pub library: String,
    /// The .kicad_pcb file, when it is not next to the project file.
    #[arg(long)]
    #[serde(default)]
    pub board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    pub input: Option<PathBuf>,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatasheetArgs {
    /// `lcsc` reads the LCSC product page.
    #[arg(long)]
    pub supplier: String,
    /// LCSC number, for example C55266.
    pub part: String,
    /// Directory for datasheet.md, datasheet.pdf, images, and extra.
    #[arg(long)]
    pub output_dir: PathBuf,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadArgs {
    /// LCSC part number, for example C2040.
    #[arg(required = true)]
    pub lcsc: Vec<String>,
    /// Directory that will contain EasyEDA.pretty and EasyEDA.3dshapes. Defaults to .pcbcraft.
    #[arg(long)]
    #[serde(default)]
    pub library: Option<PathBuf>,
    /// KiCad project whose fp-lib-table gains the EasyEDA library.
    #[arg(long)]
    #[serde(default)]
    pub project: Option<PathBuf>,
    /// Write only the STEP files, and leave the footprints as they are.
    #[arg(long)]
    #[serde(default)]
    pub models_only: bool,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallSkillsArgs {
    /// `cursor` writes .cursor/skills/pcbcraft/<skill>. `claude` writes .claude/skills/<skill>. `codex` writes .agents/skills/<skill>.
    #[arg(value_parser = ["cursor", "claude", "codex"])]
    pub target: String,
    /// Write into the home directory instead of the current project.
    #[arg(long)]
    #[serde(default)]
    pub global: bool,
    /// `claude` and `codex`: replace a skill of the same name that pcbcraft did not write.
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetDumpArgs {
    pub name: String,
    #[arg(long)]
    #[serde(default)]
    pub project: Option<PathBuf>,
    /// `human` prints the joins. `json` prints the pins and joins as data.
    #[arg(long, value_parser = OutputFormat::parser(NET_DUMP_FORMATS), default_value = "human")]
    #[serde(default = "human", deserialize_with = "net_dump_format")]
    pub format: OutputFormat,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetClassListArgs {
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    pub input: Option<PathBuf>,
    /// `human` prints one line per class. `json` prints classes, references, and overlaps.
    #[arg(long, value_parser = OutputFormat::parser(NET_CLASS_FORMATS), default_value = "human")]
    #[serde(default = "human", deserialize_with = "net_class_format")]
    pub format: OutputFormat,
}

/// Lengths are millimetres: `0.2` or `0.2mm`. An omitted length comes from Default.
#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct NetClassAddArgs {
    /// Class name, for example Power.
    pub name: String,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    pub input: Option<PathBuf>,
    #[arg(long)]
    pub clearance: Option<String>,
    #[arg(long)]
    pub track_width: Option<String>,
    #[arg(long)]
    pub via_diameter: Option<String>,
    #[arg(long)]
    pub via_drill: Option<String>,
    #[arg(long)]
    pub microvia_diameter: Option<String>,
    #[arg(long)]
    pub microvia_drill: Option<String>,
    #[arg(long)]
    pub diff_pair_width: Option<String>,
    #[arg(long)]
    pub diff_pair_gap: Option<String>,
    #[arg(long)]
    pub diff_pair_via_gap: Option<String>,
    /// Net name pattern that puts nets in the class, for example `VBUS*`. `*` is any run of
    /// characters and `?` is one. Repeat to add more. Patterns already on the class are kept.
    #[arg(long, value_name = "PATTERN")]
    pub pattern: Vec<String>,
    /// Lower numbers win when several classes match a net. Defaults to after the last class.
    #[arg(long)]
    pub priority: Option<i64>,
    /// Change an existing class. Fields not given are kept.
    #[arg(long)]
    pub replace: bool,
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct NetClassRemoveArgs {
    /// Class name.
    pub name: String,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    pub input: Option<PathBuf>,
    /// Also remove the net patterns and assignments that name the class.
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct ScriptRunArgs {
    /// Script file, relative to the project directory. On the CLI, `-` reads standard input.
    pub file: Option<PathBuf>,
    /// Script source given inline. Pass one of file, source, and name.
    #[arg(short = 'e', long)]
    pub source: Option<String>,
    /// A script named under `scripts` in pcbcraft.yaml.
    #[arg(long)]
    pub name: Option<String>,
    /// `key=value`, repeatable, available as ARGS.key. A value that parses as
    /// JSON is that JSON value; anything else is a string.
    #[arg(long)]
    pub arg: Vec<String>,
    /// Wall-clock limit in seconds. Defaults to 300.
    #[arg(long)]
    pub timeout: Option<u64>,
    /// Write emitted files here, and what write_text and save write. Without it
    /// the CLI writes emitted files into .pcbcraft/output, and MCP only returns
    /// them. write_text and save then write into the project directory.
    #[arg(long)]
    pub output_dir: Option<PathBuf>,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptApiArgs {
    /// An allowlist name, a tool name, or a page of the user guide, for example
    /// Artifact, export_2d, or geometry. Omit it for the index.
    #[serde(default)]
    pub object: Option<String>,
    /// `human` prints the documentation page. `json` prints the allowlist.
    #[arg(long, value_parser = OutputFormat::parser(SCRIPT_API_FORMATS), default_value = "human")]
    #[serde(default = "human", deserialize_with = "script_api_format")]
    pub format: OutputFormat,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptListArgs {
    /// `human` prints one line per script. `json` prints them as data.
    #[arg(long, value_parser = OutputFormat::parser(SCRIPT_LIST_FORMATS), default_value = "human")]
    #[serde(default = "human", deserialize_with = "script_list_format")]
    pub format: OutputFormat,
}
