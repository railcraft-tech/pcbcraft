//! `pcbcraft panel make`: several copies of one or more boards in one piece.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use clap::{Args, ValueEnum};
use pcbcraft_application::config::NamedPanel;
use pcbcraft_application::panel::{self, BoardRequest, Request, TabSides};
use pcbcraft_domain::fab;
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::panel::{Cut, Places, Rails, Side, Wishes};
use pcbcraft_kicad::project::{require_file, resolve_in};
use pcbcraft_kicad::saved::SavedFile;
use pcbcraft_kicad::KiCad;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::args::one_or_more;
use super::load_config;
use super::output::{place, Outcome};

const GAP_MM: f64 = 2.0;
const RAIL_MM: f64 = 5.0;
const TAB_MM: f64 = 5.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CutKind {
    /// Milled around, held by tabs with rows of holes.
    #[default]
    Tabs,
    /// Scored in straight lines. Only for rectangular boards.
    VCut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RailKind {
    Frame,
    TopBottom,
    LeftRight,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum SideKind {
    Auto,
    All,
    TopBottom,
    LeftRight,
    Top,
    Bottom,
    Left,
    Right,
}

impl SideKind {
    /// None for `auto`.
    fn sides(self) -> &'static [Side] {
        match self {
            Self::Auto => &[],
            Self::All => &Side::ALL,
            Self::TopBottom => &[Side::Top, Side::Bottom],
            Self::LeftRight => &[Side::Left, Side::Right],
            Self::Top => &[Side::Top],
            Self::Bottom => &[Side::Bottom],
            Self::Left => &[Side::Left],
            Self::Right => &[Side::Right],
        }
    }
}

/// A value for all boards of a panel, or for the one whose name is in front of it:
/// `2`, `relay:left`.
#[derive(Debug, Clone, PartialEq)]
pub struct For {
    board: Option<String>,
    text: String,
}

impl From<&str> for For {
    fn from(text: &str) -> Self {
        match text.rsplit_once(':') {
            Some((board, own)) => Self {
                board: Some(board.trim().into()),
                text: own.trim().into(),
            },
            None => Self {
                board: None,
                text: text.trim().into(),
            },
        }
    }
}

/// `2`, `"relay:left"`, or several in one text with commas between them, as a flag has
/// them.
struct Several(Vec<For>);

impl<'de> Deserialize<'de> for Several {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::String(text) => Ok(Self(text.split(',').map(For::from).collect())),
            Value::Number(own) => Ok(Self(vec![For::from(own.to_string().as_str())])),
            other => Err(serde::de::Error::custom(format!(
                "expected a number or a text, not {other}"
            ))),
        }
    }
}

/// The values of a flag for some or all boards.
fn for_boards<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<For>, D::Error> {
    let all: Vec<Several> = one_or_more(deserializer)?;
    Ok(all.into_iter().flat_map(|own| own.0).collect())
}

/// What holds for a board: the values with its name, and without any those for all.
fn of_board<'a>(all: &'a [For], board: &str) -> Vec<&'a str> {
    let named = |name: Option<&str>| {
        let own = all.iter().filter(move |own| own.board.as_deref() == name);
        own.map(|own| own.text.as_str()).collect::<Vec<_>>()
    };
    let own = named(Some(board));
    match own.is_empty() {
        true => named(None),
        false => own,
    }
}

/// One of the words that a flag knows.
fn word<T: ValueEnum>(kind: &str, text: &str) -> Result<T> {
    T::from_str(text, false).map_err(|_| {
        let words = T::value_variants().iter();
        let words: Vec<_> = words.filter_map(ValueEnum::to_possible_value).collect();
        let words: Vec<&str> = words.iter().map(|word| word.get_name()).collect();
        anyhow::anyhow!(unknown(kind, text, &words))
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnErrors {
    #[default]
    Refuse,
    Keep,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PanelFab {
    #[default]
    Jlcpcb,
    Pcbway,
}

/// The arguments of the command, of the MCP tool, and of a panel in `pcbcraft.yaml`.
/// What has a default is an `Option`, so that a flag can replace what the file says.
#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelMakeArgs {
    /// Copies of a board from top to bottom. With different boards one number for
    /// all, and `relay:2` for the board relay. Those of each board stay together.
    #[arg(long, value_delimiter = ',', value_name = "COUNT")]
    #[serde(default, deserialize_with = "for_boards")]
    rows: Vec<For>,
    /// Copies of a board from left to right, in the same way.
    #[arg(long, value_delimiter = ',', value_name = "COUNT")]
    #[serde(default, deserialize_with = "for_boards")]
    columns: Vec<For>,
    /// The side of the boards that is at both ends of the panel, for example the
    /// one with the connector: top, bottom, left, or right. For that, the boards in
    /// the other half are turned by 180°. With the side across from it, the
    /// connectors face each other. `relay:right` is for the board relay.
    #[arg(long, value_delimiter = ',', value_name = "SIDE")]
    #[serde(default, deserialize_with = "for_boards")]
    outside: Vec<For>,
    /// How the boards come apart. Defaults to tabs.
    #[arg(long, value_enum)]
    #[serde(default)]
    cut: Option<CutKind>,
    /// Between two boards and to the rails, in millimetres. Defaults to 2. With
    /// V-cuts there is none.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    gap: Option<f64>,
    /// Where the rails are. Defaults to frame with tabs, and to top-bottom with
    /// V-cuts.
    #[arg(long, value_enum)]
    #[serde(default)]
    rails: Option<RailKind>,
    /// Width of the rails in millimetres. Defaults to 5.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    rail_width: Option<f64>,
    /// Width of a tab in millimetres. Defaults to 5.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    tab_width: Option<f64>,
    /// The sides of a board that have tabs, one or several: `left`, or
    /// `left,top-bottom`. Also right, top, bottom, left-right, all, and auto, the
    /// default. Between two boards there are only tabs when both of the sides that
    /// meet there have them. `relay:left` is for the board relay.
    #[arg(long, value_delimiter = ',', value_name = "SIDE")]
    #[serde(default, deserialize_with = "for_boards")]
    tab_sides: Vec<For>,
    /// Where the tabs are, instead of a search: `left=104.5`, with X on the board
    /// for the top and the bottom, and Y for the left and the right. Several of
    /// them, and `left-right=104.5` for both sides. `relay:left=104.5` is for the
    /// board relay.
    #[arg(long, value_delimiter = ',', value_name = "SIDE=MM")]
    #[serde(default, deserialize_with = "for_boards")]
    tab_at: Vec<For>,
    /// Put fiducials and tooling holes into the rails. Defaults to true.
    #[arg(long, value_name = "BOOL")]
    #[serde(default)]
    marks: Option<bool>,
    /// Whose limits the answer compares the panel with. Defaults to jlcpcb.
    #[arg(long, value_enum)]
    #[serde(default)]
    fab: Option<PanelFab>,
    /// The .kicad_pcb file of the panel. Defaults to panel/<board>-panel.kicad_pcb
    /// beside the board, with the names of all boards, or with the name of the panel
    /// in pcbcraft.yaml.
    #[arg(long, short)]
    #[serde(default)]
    output: Option<PathBuf>,
    /// What to do when the DRC finds errors that the board does not have. Defaults
    /// to refuse.
    #[arg(long, value_enum)]
    #[serde(default)]
    on_errors: Option<OnErrors>,
    /// Check everything and write nothing.
    #[arg(long)]
    #[serde(default)]
    dry_run: bool,
    /// The .kicad_pcb file, when it is not next to the project file.
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file. Several of them make a panel of
    /// different boards. Or the name of a panel under `panels` in pcbcraft.yaml, and
    /// flags then replace what it says.
    #[serde(default, deserialize_with = "one_or_more")]
    input: Vec<PathBuf>,
}

pub fn make(cwd: &Path, args: PanelMakeArgs) -> Outcome {
    Outcome::from_result(made(cwd, args))
}

fn made(cwd: &Path, args: PanelMakeArgs) -> Result<Outcome> {
    let name = args.name(cwd)?;
    let args = &match &name {
        Some(name) => args.or(PanelMakeArgs::named(cwd, name)?),
        None => args,
    };
    let boards = args.boards(cwd)?;
    let names = names_of(&boards)?;
    let saved = boards.iter().map(|board| SavedFile::of(board));
    let saved: Vec<SavedFile> = saved.collect();
    let output = match &args.output {
        Some(output) => place(cwd, output),
        // Two panels of one board do not write over each other.
        None => beside(
            &boards[0],
            name.as_ref().map_or(&names[..], std::slice::from_ref),
        ),
    };
    let fab = match args.fab.unwrap_or_default() {
        PanelFab::Jlcpcb => fab::jlcpcb(),
        PanelFab::Pcbway => fab::pcbway(),
    };
    args.ensure_known(&names)?;
    let asked = names.iter().zip(&boards).map(|(name, board)| {
        Ok(BoardRequest {
            name,
            board,
            wishes: args.wishes(name, boards.len() == 1)?,
            sides: args.sides(name)?,
        })
    });
    let request = Request {
        boards: asked.collect::<Result<_>>()?,
        output: &output,
        fab: &fab,
        keeps_errors: args.on_errors == Some(OnErrors::Keep),
        is_trial: args.dry_run,
    };
    let (answer, is_good) = panel::make(&KiCad::from_env(), &request)?;
    let mut outcome = Outcome::json(answer)?.about(saved);
    outcome.code = i32::from(!is_good);
    Ok(outcome)
}

/// What the boards are called: by their files, and with as many of their folders as
/// it takes when two files have the same name.
pub(super) fn names_of(boards: &[PathBuf]) -> Result<Vec<String>> {
    let named = |board: &Path, folders: usize| {
        let board = board.with_extension("");
        let parts: Vec<_> = board.iter().map(|part| part.to_string_lossy()).collect();
        parts[parts.len().saturating_sub(folders + 1)..].join("/")
    };
    let names = boards.iter().enumerate().map(|(index, board)| {
        let others = || boards.iter().enumerate().filter(|(other, _)| *other != index);
        let name = named(board, 0);
        ensure!(
            others().all(|(_, other)| other != board),
            "{name} is there twice. How many copies a board has is said with --rows and --columns, such as --rows {name}:2"
        );
        let differs = |own: &String, folders: usize| {
            others().all(|(_, other)| named(other, folders) != *own)
        };
        let folders = 0..board.iter().count();
        let mut names = folders.map(|folders| (named(board, folders), folders));
        let own = names.find(|(own, folders)| differs(own, *folders));
        Ok(own.map_or(name, |(own, _)| own))
    });
    names.collect()
}

/// `left=104.5`
fn place_of(text: &str) -> Result<(&'static [Side], f64)> {
    let parts = text.split_once('=').and_then(|(side, along)| {
        let side = <SideKind as ValueEnum>::from_str(side.trim(), false).ok()?;
        let along: f64 = along.trim().parse().ok()?;
        (side != SideKind::Auto && along.is_finite()).then_some((side.sides(), along))
    });
    parts.with_context(|| {
        format!("'{text}' is no place for a tab. Write the side and millimetres on the board, such as left=104.5 or top-bottom=120")
    })
}

/// A folder with two projects has none to find by itself, so the panel gets a
/// folder of its own, beside the first board.
fn beside(board: &Path, names: &[String]) -> PathBuf {
    let name = names.join("-").replace('/', "-");
    let folder = board.with_file_name("panel");
    folder.join(format!("{name}-panel.kicad_pcb"))
}

/// An input without the ending of a file of KiCad is a name in `pcbcraft.yaml`.
fn is_name(input: &Path) -> bool {
    let ending = input.extension().and_then(|own| own.to_str());
    !ending.is_some_and(|own| own.starts_with("kicad_"))
}

/// serde says what is wrong with a value, but not under which key it stands.
fn read_named(name: &str, panel: NamedPanel) -> Result<PanelMakeArgs> {
    for (key, value) in &panel.0 {
        let alone = serde_json::json!({ key: value });
        serde_json::from_value::<PanelMakeArgs>(alone)
            .with_context(|| format!("pcbcraft.yaml: panel '{name}': {key}"))?;
    }
    Ok(serde_json::from_value(Value::Object(panel.0))?)
}

impl PanelMakeArgs {
    /// Which panel of `pcbcraft.yaml` is meant.
    fn name(&self, cwd: &Path) -> Result<Option<String>> {
        match &self.input[..] {
            [name] if is_name(name) => Ok(Some(name.to_string_lossy().into_owned())),
            [] if self.rows.is_empty() && self.columns.is_empty() => {
                let panels = load_config(cwd)?.panels;
                let names: Vec<String> = panels.into_keys().collect();
                ensure!(
                    names.is_empty(),
                    "say which panel of pcbcraft.yaml to make: {}. Or how many copies of the board another one has, with --rows and --columns",
                    names.join(", ")
                );
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    fn named(cwd: &Path, name: &str) -> Result<Self> {
        let mut panels = load_config(cwd)?.panels;
        match panels.remove(name) {
            Some(panel) => read_named(name, panel),
            None => {
                let names: Vec<&str> = panels.keys().map(String::as_str).collect();
                let what = unknown("panel", name, &names);
                bail!("pcbcraft.yaml: {what} (a board is a .kicad_pro, .kicad_sch, or .kicad_pcb file)")
            }
        }
    }

    /// What the flags say, and for the rest what the panel in the file says.
    fn or(self, named: Self) -> Self {
        fn list<T>(own: Vec<T>, named: Vec<T>) -> Vec<T> {
            if own.is_empty() {
                named
            } else {
                own
            }
        }
        // Tabs have sides or places, so a flag for the one replaces both.
        let has_tabs = !self.tab_sides.is_empty() || !self.tab_at.is_empty();
        let (tab_sides, tab_at) = match has_tabs {
            true => (self.tab_sides, self.tab_at),
            false => (named.tab_sides, named.tab_at),
        };
        Self {
            rows: list(self.rows, named.rows),
            columns: list(self.columns, named.columns),
            outside: list(self.outside, named.outside),
            cut: self.cut.or(named.cut),
            gap: self.gap.or(named.gap),
            rails: self.rails.or(named.rails),
            rail_width: self.rail_width.or(named.rail_width),
            tab_width: self.tab_width.or(named.tab_width),
            tab_sides,
            tab_at,
            marks: self.marks.or(named.marks),
            fab: self.fab.or(named.fab),
            output: self.output.or(named.output),
            on_errors: self.on_errors.or(named.on_errors),
            dry_run: self.dry_run,
            board: self.board.or(named.board),
            // The name was the only input.
            input: named.input,
        }
    }

    fn boards(&self, cwd: &Path) -> Result<Vec<PathBuf>> {
        let board = self.board.as_deref();
        ensure!(
            board.is_none() || self.input.len() < 2,
            "--board is for a panel of one board. Name the .kicad_pcb files themselves instead"
        );
        let mut inputs: Vec<Option<&Path>> =
            self.input.iter().map(|own| Some(own.as_path())).collect();
        if inputs.is_empty() {
            inputs.push(None);
        }
        let boards = inputs.into_iter().map(|input| {
            let project = resolve_in(cwd, input, None, board)?;
            let board = project.board.context("the project has no board")?;
            require_file(&board, "board")?;
            Ok(board)
        });
        boards.collect()
    }

    /// A value for a board that the panel does not have would be lost in silence.
    fn ensure_known(&self, names: &[String]) -> Result<()> {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let all = [
            &self.rows,
            &self.columns,
            &self.outside,
            &self.tab_sides,
            &self.tab_at,
        ];
        let named = all
            .into_iter()
            .flatten()
            .filter_map(|own| own.board.as_deref());
        for name in named {
            ensure!(
                names.contains(&name),
                unknown("board of this panel", name, &names)
            );
        }
        Ok(())
    }

    /// How many copies of a board there are in one direction. Several boards can be
    /// there once each, but one board alone needs no panel.
    fn count(&self, all: &[For], flag: &str, board: &str, is_one: bool) -> Result<usize> {
        match of_board(all, board)[..] {
            [] if is_one => bail!("say how many copies of the board the panel has: --rows and --columns"),
            [] => Ok(1),
            [own] => own
                .parse()
                .with_context(|| format!("--{flag} is a number of boards, not '{own}'")),
            [..] => bail!("--{flag} has more than one number for {board}. One for a board only has its name in front: {board}:2"),
        }
    }

    fn outside(&self, board: &str) -> Result<Option<Side>> {
        match of_board(&self.outside, board)[..] {
            [] => Ok(None),
            [own] => match word::<SideKind>("side", own)?.sides() {
                [side] => Ok(Some(*side)),
                _ => bail!("--outside is one side: top, bottom, left, or right"),
            },
            [..] => bail!("--outside has more than one side for {board}"),
        }
    }

    fn sides(&self, board: &str) -> Result<TabSides> {
        let own = of_board(&self.tab_sides, board).into_iter();
        let own = own.map(|own| word::<SideKind>("side", own));
        let own = own.collect::<Result<Vec<SideKind>>>()?;
        let has_auto = own.contains(&SideKind::Auto);
        if has_auto && own.iter().any(|own| *own != SideKind::Auto) {
            bail!("--tab-sides auto chooses the sides itself, so it goes alone");
        }
        let on: BTreeSet<Side> = own.iter().flat_map(|own| own.sides()).copied().collect();
        let at = of_board(&self.tab_at, board);
        if at.is_empty() {
            return Ok(match on.is_empty() {
                true => TabSides::Auto,
                false => TabSides::On(on),
            });
        }
        if !on.is_empty() {
            bail!("--tab-at says where all tabs are, and --tab-sides where to look for places. Pass one of them");
        }
        let mut places = Places::default();
        for own in at {
            let (sides, along) = place_of(own)?;
            sides.iter().for_each(|side| places.add(*side, along));
        }
        Ok(TabSides::At(places))
    }

    fn wishes(&self, board: &str, is_one: bool) -> Result<Wishes> {
        let cut = match self.cut.unwrap_or_default() {
            CutKind::Tabs => Cut::Tabs,
            CutKind::VCut => Cut::VCut,
        };
        if cut == Cut::VCut {
            if self.gap.is_some_and(|gap| gap != 0.0) {
                bail!("with V-cuts the boards touch each other, so there is no gap");
            }
            if self.tab_width.is_some() || self.sides(board)? != TabSides::Auto {
                bail!("a panel with V-cuts has no tabs");
            }
        }
        let rails = match (self.rails, cut) {
            (Some(RailKind::Frame), _) | (None, Cut::Tabs) => Rails::Frame,
            (Some(RailKind::TopBottom), _) | (None, Cut::VCut) => Rails::TopBottom,
            (Some(RailKind::LeftRight), _) => Rails::LeftRight,
            (Some(RailKind::None), _) => Rails::None,
        };
        Ok(Wishes {
            rows: self.count(&self.rows, "rows", board, is_one)?,
            columns: self.count(&self.columns, "columns", board, is_one)?,
            cut,
            gap_mm: self.gap.unwrap_or(GAP_MM),
            rails,
            rail_mm: self.rail_width.unwrap_or(RAIL_MM),
            tab_mm: self.tab_width.unwrap_or(TAB_MM),
            marks: self.marks.unwrap_or(true),
            outside: self.outside(board)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use pcbcraft_application::config::PANEL_KEYS;
    use serde_json::json;

    use super::*;

    fn sides(more: serde_json::Value) -> Result<TabSides> {
        let mut own = json!({"rows": 2, "columns": 1});
        let more = more.as_object().unwrap().clone();
        own.as_object_mut().unwrap().extend(more);
        serde_json::from_value::<PanelMakeArgs>(own)?.sides("relay")
    }

    #[test]
    fn a_value_is_for_all_boards_or_for_the_one_it_names() {
        let own = json!({"rows": [2, "relay:1"], "columns": 3, "outside": "relay:right",
            "tab_sides": ["left", "relay:top", "relay:bottom"], "tab_at": "main:left=3"});
        let args = serde_json::from_value::<PanelMakeArgs>(own).unwrap();
        let names = ["main", "relay"].map(str::to_string);
        args.ensure_known(&names).unwrap();
        let [main, relay] = ["main", "relay"].map(|name| args.wishes(name, false).unwrap());
        assert_eq!((main.rows, main.columns, main.outside), (2, 3, None));
        assert_eq!((relay.rows, relay.columns), (1, 3));
        assert_eq!(relay.outside, Some(Side::Right));
        let on = [Side::Top, Side::Bottom].into();
        assert_eq!(args.sides("relay").unwrap(), TabSides::On(on));
        // Tabs are where somebody puts them, or on a side, and that for each board.
        assert!(args.sides("main").is_err());
        let error = args.ensure_known(&["main".into(), "relays".into()]);
        let error = error.unwrap_err().to_string();
        assert!(error.contains("did you mean 'relays'"), "{error}");

        // One text with commas, as behind a flag.
        let own = json!({"rows": "2,relay:3", "tab_sides": ["left,relay:top"]});
        let own = serde_json::from_value::<PanelMakeArgs>(own).unwrap();
        let rows = ["main", "relay"].map(|name| own.wishes(name, false).unwrap().rows);
        assert_eq!(rows, [2, 3]);
        assert_eq!(
            own.sides("relay").unwrap(),
            TabSides::On([Side::Top].into())
        );

        // One board alone has to say how many, and different ones are there once.
        let none = serde_json::from_value::<PanelMakeArgs>(json!({})).unwrap();
        assert!(none
            .wishes("main", true)
            .unwrap_err()
            .to_string()
            .contains("--rows"));
        assert_eq!(none.wishes("main", false).unwrap().rows, 1);
        for wrong in [
            json!({"rows": "two"}),
            json!({"rows": [1, 2]}),
            json!({"outside": "all"}),
        ] {
            let args = serde_json::from_value::<PanelMakeArgs>(wrong.clone()).unwrap();
            assert!(args.wishes("main", false).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_panel_in_the_file_has_the_arguments_of_the_command() {
        let fields = super::super::tests::field_names::<PanelMakeArgs>();
        let mut fields: Vec<&str> = fields.to_vec();
        fields.retain(|own| *own != "dry_run");
        fields.sort_unstable();
        let mut keys = PANEL_KEYS;
        keys.sort_unstable();
        assert_eq!(fields, keys);

        let named = |own: serde_json::Value| {
            let own = NamedPanel(own.as_object().unwrap().clone());
            read_named("order", own)
        };
        let own = json!({"rows": 2, "columns": 2, "tab_sides": "left", "marks": false,
            "cut": "tabs", "fab": "pcbway"});
        let flags = json!({"input": "order", "columns": 3, "tab_at": "left=3", "fab": "jlcpcb"});
        let flags = serde_json::from_value::<PanelMakeArgs>(flags).unwrap();
        let args = flags.or(named(own).unwrap());
        let wishes = args.wishes("main", true).unwrap();
        assert_eq!((wishes.rows, wishes.columns, wishes.marks), (2, 3, false));
        assert_eq!(args.fab, Some(PanelFab::Jlcpcb));
        // The place replaces the side, and the name is no file.
        assert!(matches!(args.sides("main").unwrap(), TabSides::At(_)));
        assert!(args.input.is_empty());

        let error = format!("{:#}", named(json!({"rows": 2, "cut": "tab"})).unwrap_err());
        assert!(
            error.contains("panel 'order': cut: unknown variant"),
            "{error}"
        );
    }

    #[test]
    fn a_name_has_no_ending_of_a_file() {
        assert!(is_name(Path::new("order")) && is_name(Path::new("v1.2")));
        assert!(!is_name(Path::new("order.kicad_pro")));
        assert!(!is_name(Path::new("main/order.kicad_pcb")));
    }

    #[test]
    fn boards_are_called_by_their_files() {
        let names = |all: &[&str]| names_of(&all.iter().map(PathBuf::from).collect::<Vec<_>>());
        let own = names(&["a/main.kicad_pcb", "b/relay.kicad_pcb"]).unwrap();
        assert_eq!(own, ["main", "relay"]);
        let file = beside(Path::new("a/main.kicad_pcb"), &own);
        assert_eq!(file, Path::new("a/panel/main-relay-panel.kicad_pcb"));
        let own = names(&["a/board.kicad_pcb", "b/board.kicad_pcb"]).unwrap();
        assert_eq!(own, ["a/board", "b/board"]);
        let file = beside(Path::new("a/board.kicad_pcb"), &own);
        assert_eq!(file, Path::new("a/panel/a-board-b-board-panel.kicad_pcb"));
        let own = names(&[
            "/a/hw/board.kicad_pcb",
            "/b/hw/board.kicad_pcb",
            "/b/x.kicad_pcb",
        ]);
        assert_eq!(own.unwrap(), ["a/hw/board", "b/hw/board", "x"]);
        let error = names(&["a/main.kicad_pcb", "a/main.kicad_pcb"]).unwrap_err();
        assert!(error.to_string().contains("twice"), "{error}");
    }

    #[test]
    fn sides_are_one_or_several() {
        let on = |own: &[Side]| TabSides::On(own.iter().copied().collect());
        assert_eq!(sides(json!({})).unwrap(), TabSides::Auto);
        assert_eq!(sides(json!({"tab_sides": "auto"})).unwrap(), TabSides::Auto);
        // As scripts had it before there were several.
        let all = sides(json!({"tab_sides": "all"})).unwrap();
        assert_eq!(all, on(&Side::ALL));
        let three = sides(json!({"tab_sides": ["left", "top-bottom"]})).unwrap();
        assert_eq!(three, on(&[Side::Left, Side::Top, Side::Bottom]));
        assert!(sides(json!({"tab_sides": ["left", "auto"]})).is_err());
        assert!(sides(json!({"tab_sides": "middle"})).is_err());
    }

    #[test]
    fn places_name_a_side_and_millimetres() {
        let own = sides(json!({"tab_at": ["left=104.5", "top-bottom=20"]})).unwrap();
        let mut places = Places::default();
        places.add(Side::Left, 104.5);
        places.add(Side::Top, 20.0);
        places.add(Side::Bottom, 20.0);
        assert_eq!(own, TabSides::At(places));
        for wrong in ["left", "left=", "auto=3", "4=left", "left=inf"] {
            let error = sides(json!({"tab_at": wrong})).unwrap_err().to_string();
            assert!(error.contains(wrong), "{error}");
        }
        assert!(sides(json!({"tab_at": "left=3", "tab_sides": "left"})).is_err());
    }
}
