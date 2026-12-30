//! One `.kicad_sch` file.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use anyhow::{bail, Result};
use pcbcraft_domain::schematic::{
    paper_size, units, Area, Group, Label, LabelKind, LabelShape, LibSymbol, Mark, Mirror, Note,
    NoteKind, Sheet, SheetBox, SheetPin, Spot, Stamp, Symbol, Turn, Use, Way, Wire, WireKind,
};

use super::symbol::{drawn_area, field, flag, lib_symbol, spot, style, words};
use pcbcraft_domain::variant::{Fitting, Variation};

use crate::net::{atom_at, children, head, parse_sexp, SExpr};
use crate::schematic_edit::KICAD_10;
use crate::sexp_util::{child, child_atom, item_id, number_at};
use crate::variants;

/// A sheet and what its file says about the whole project.
#[derive(Default)]
pub(super) struct SheetFile {
    pub sheet: Sheet,
    pub aliases: Vec<(String, Vec<String>)>,
    /// The page numbers of its boxes and of the main sheet, by path.
    pub numbers: HashMap<String, String>,
    /// Before KiCad 7 the main sheet has the references of all sheets.
    pub references: HashMap<String, (String, u32)>,
    /// The variants that its symbols and boxes name.
    pub variants: BTreeSet<String>,
}

/// The definitions of a sheet by the names that it has for them.
type Definitions = HashMap<String, Arc<LibSymbol>>;

/// Reads a sheet. References and page numbers are those of `project`, or all
/// when the file has none for it, as after a project was renamed.
pub(super) fn sheet(text: &str, project: &str) -> Result<SheetFile> {
    let root = parse_sexp(text)?;
    if head(&root) != Some("kicad_sch") {
        bail!("this is not a schematic of KiCad 6 or later");
    }
    let version = child(&root, "version").and_then(|own| number_at(own, 1));
    let is_early = version.is_some_and(|version| version < f64::from(KICAD_10));
    let mut file = SheetFile::default();
    let sheet = &mut file.sheet;
    sheet.paper = Spot::from_mm(297.0, 210.0);
    sheet.id = item_id(&root).unwrap_or_default().to_string();
    let mut definitions = Definitions::new();
    for item in children(child(&root, "lib_symbols").unwrap_or(&root)) {
        if let (Some("symbol"), Some(name)) = (head(item), atom_at(item, 1)) {
            let lib = Arc::new(lib_symbol(item, name));
            definitions.insert(name.to_string(), lib);
        }
    }
    for item in children(&root) {
        let id = || item_id(item).unwrap_or_default().to_string();
        match head(item).unwrap_or_default() {
            "paper" => sheet.paper = paper(item).unwrap_or(sheet.paper),
            "title_block" => {
                sheet.title = child_atom(item, "title").unwrap_or_default().to_string();
                sheet.stamp = stamp(item);
            }
            "symbol" => {
                let own = symbol(item, &definitions, project, is_early);
                let uses = own.iter().flat_map(|own| &own.uses);
                let names = uses.flat_map(|used| used.variants.keys());
                file.variants.extend(names.cloned());
                sheet.symbols.extend(own);
            }
            kind @ ("wire" | "bus") => {
                let ends = child(item, "pts").map(children).unwrap_or_default();
                let mut ends = ends.iter().filter_map(|end| spot(end, false));
                if let (Some(from), Some(to)) = (ends.next(), ends.next()) {
                    sheet.wires.push(Wire {
                        id: id(),
                        ends: [from, to],
                        kind: [WireKind::Wire, WireKind::Bus][usize::from(kind == "bus")],
                    });
                }
            }
            "bus_entry" => {
                let named = |name| child(item, name).and_then(|form| spot(form, false));
                if let (Some(at), Some(size)) = (named("at"), named("size")) {
                    sheet.wires.push(Wire {
                        id: id(),
                        ends: [at, at + size],
                        kind: WireKind::Entry,
                    });
                }
            }
            kind @ ("junction" | "no_connect") => {
                if let Some(at) = child(item, "at").and_then(|form| spot(form, false)) {
                    let marks = if kind == "junction" {
                        &mut sheet.junctions
                    } else {
                        &mut sheet.no_connects
                    };
                    marks.push(Mark { id: id(), at });
                }
            }
            "label" => sheet.labels.extend(label(item, LabelKind::Local)),
            "global_label" => sheet.labels.extend(label(item, LabelKind::Global)),
            "hierarchical_label" => sheet.labels.extend(label(item, LabelKind::Sheet)),
            "directive_label" | "netclass_flag" => {
                sheet.labels.extend(label(item, LabelKind::Rule));
            }
            "sheet" => {
                file.numbers.extend(numbers(item, project));
                let own = sheet_box(item, project, is_early);
                let variants = own.iter().flat_map(|own| own.variants.values());
                file.variants
                    .extend(variants.flat_map(|own| own.keys()).cloned());
                sheet.boxes.extend(own);
            }
            "sheet_instances" => {
                let paths = children(item).iter();
                file.numbers.extend(paths.filter_map(path_number));
            }
            "symbol_instances" => {
                let paths = children(item).iter();
                file.references.extend(paths.filter_map(|path| {
                    let used = used_as(path, is_early)?;
                    Some((used.path, (used.reference, used.unit)))
                }));
            }
            "group" => sheet.groups.push(Group {
                id: id(),
                name: atom_at(item, 1).unwrap_or_default().to_string(),
                members: child(item, "members").map(words).unwrap_or_default(),
            }),
            "bus_alias" => {
                let name = atom_at(item, 1).unwrap_or_default().to_string();
                let members = child(item, "members").map(words).unwrap_or_default();
                file.aliases.push((name, members));
            }
            kind @ ("text" | "text_box" | "table" | "polyline" | "arc" | "circle" | "rectangle"
            | "bezier" | "rule_area" | "image") => {
                let area = if kind == "image" {
                    picture_area(item)
                } else {
                    drawn_area(item, false)
                };
                let text = match kind {
                    "text" | "text_box" => atom_at(item, 1).unwrap_or_default(),
                    _ => "",
                };
                let note = match kind {
                    _ if !text.is_empty() => NoteKind::Text {
                        text: text.to_string(),
                        at: child(item, "at")
                            .and_then(|at| spot(at, false))
                            .unwrap_or_default(),
                        style: style(child(item, "effects")),
                    },
                    "table" | "image" => NoteKind::Picture,
                    "rectangle" => NoteKind::Frame,
                    "rule_area" => NoteKind::RuleArea,
                    _ => NoteKind::Shape,
                };
                sheet.notes.extend(area.map(|area| Note {
                    id: id(),
                    area,
                    kind: note,
                }));
            }
            _ => {}
        }
    }
    Ok(file)
}

/// What a title block says beside the title.
fn stamp(block: &SExpr) -> Stamp {
    let text = |name: &str| child_atom(block, name).unwrap_or_default().to_string();
    let mut comments = Vec::new();
    for item in children(block) {
        let number = number_at(item, 1).filter(|_| head(item) == Some("comment"));
        let number = number.map(|number| number as usize);
        if let Some(number) = number.filter(|own| (1..=Stamp::MOST_COMMENTS).contains(own)) {
            let text = atom_at(item, 2).unwrap_or_default().to_string();
            comments.resize(comments.len().max(number), String::new());
            comments[number - 1] = text;
        }
    }
    while comments.last().is_some_and(String::is_empty) {
        comments.pop();
    }
    Stamp {
        date: text("date"),
        revision: text("rev"),
        company: text("company"),
        comments,
    }
}

fn paper(expr: &SExpr) -> Option<Spot> {
    let name = atom_at(expr, 1)?;
    if name == "User" {
        return Some(Spot::from_mm(number_at(expr, 2)?, number_at(expr, 3)?));
    }
    paper_size(name, atom_at(expr, 2) == Some("portrait"))
}

/// Where a symbol is and how it is turned.
pub(crate) fn place_of(expr: &SExpr) -> Option<(Spot, Turn)> {
    let at = child(expr, "at")?;
    let mirror = match child_atom(expr, "mirror") {
        Some("x") => Some(Mirror::X),
        Some("y") => Some(Mirror::Y),
        _ => None,
    };
    let turn = Turn::new(number_at(at, 3).unwrap_or(0.0), mirror);
    Some((spot(at, false)?, turn))
}

fn symbol(
    expr: &SExpr,
    definitions: &Definitions,
    project: &str,
    is_early: bool,
) -> Option<Symbol> {
    let lib_id = child_atom(expr, "lib_id")?;
    let name = child_atom(expr, "lib_name").unwrap_or(lib_id);
    let lib = definitions.get(name).cloned().unwrap_or_default();
    let (at, turn) = place_of(expr)?;
    let number = |name| child(expr, name).and_then(|form| number_at(form, 1));
    let fields = children(expr).iter();
    let fields = fields.filter(|item| head(item) == Some("property"));
    let fitting = fitting(expr);
    Some(Symbol {
        id: item_id(expr).unwrap_or_default().to_string(),
        lib_id: lib_id.to_string(),
        lib: as_used(expr, lib),
        at,
        turn,
        unit: number("unit").unwrap_or(1.0) as u32,
        style: number("body_style").or(number("convert")).unwrap_or(1.0) as u32,
        fields: fields.filter_map(|item| field(item, false)).collect(),
        uses: of_project(expr, project)
            .into_iter()
            .filter_map(|path| used_as(path, is_early))
            .collect(),
        dnp: fitting.dnp,
        in_bom: fitting.in_bom,
        on_board: fitting.on_board,
        in_pos: fitting.in_pos,
    })
}

/// The definition with the pins set to what this symbol uses them for.
fn as_used(expr: &SExpr, mut lib: Arc<LibSymbol>) -> Arc<LibSymbol> {
    let items = children(expr).iter();
    for item in items.filter(|item| head(item) == Some("pin")) {
        let (Some(number), Some(used)) = (atom_at(item, 1), child_atom(item, "alternate")) else {
            continue;
        };
        if lib.pins.iter().any(|pin| pin.number == number) {
            let pins = Arc::make_mut(&mut lib).pins.iter_mut();
            pins.filter(|pin| pin.number == number)
                .for_each(|pin| pin.use_as(used));
        }
    }
    lib
}

/// The `(path …)` forms of `(instances (project "NAME" (path …)))` for a
/// project, or of all projects when there are none for it.
fn of_project<'a>(expr: &'a SExpr, project: &str) -> Vec<&'a SExpr> {
    let projects = child(expr, "instances").map(children).unwrap_or_default();
    let projects = projects.iter().filter(|item| head(item) == Some("project"));
    let (own, others): (Vec<&SExpr>, Vec<&SExpr>) =
        projects.partition(|item| atom_at(item, 1) == Some(project));
    let paths = if own.is_empty() { others } else { own };
    let paths = paths.into_iter().flat_map(children);
    paths.filter(|item| head(item) == Some("path")).collect()
}

fn used_as(path: &SExpr, is_early: bool) -> Option<Use> {
    let unit = child(path, "unit").and_then(|unit| number_at(unit, 1));
    let (own, reference) = (atom_at(path, 1)?, child_atom(path, "reference")?);
    Some(Use {
        variants: variants_on(path, is_early),
        ..Use::new(own, reference, unit.unwrap_or(1.0) as u32)
    })
}

/// The variants of a symbol or a box on one page, by their names.
fn variants_on(path: &SExpr, is_early: bool) -> BTreeMap<String, Variation> {
    let own = variants::on_page(path, is_early);
    own.map(|own| (own.variant.clone(), own)).collect()
}

/// What a symbol or a box says about whether it is fitted.
fn fitting(expr: &SExpr) -> Fitting {
    let on = |name| flag(expr, name) != Some(false);
    Fitting {
        dnp: flag(expr, "dnp") == Some(true),
        in_bom: on("in_bom"),
        on_board: on("on_board"),
        in_pos: on("in_pos_files"),
    }
}

fn path_number(path: &SExpr) -> Option<(String, String)> {
    let number = child_atom(path, "page")?.to_string();
    Some((atom_at(path, 1)?.to_string(), number))
}

/// The page number of the box on each page that shows it, by the path of the
/// box itself.
fn numbers(expr: &SExpr, project: &str) -> Vec<(String, String)> {
    let id = item_id(expr).unwrap_or_default();
    let paths = of_project(expr, project)
        .into_iter()
        .filter_map(path_number);
    paths
        .map(|(path, number)| (format!("{}/{id}", path.trim_end_matches('/')), number))
        .collect()
}

fn label(expr: &SExpr, kind: LabelKind) -> Option<Label> {
    let at = child(expr, "at")?;
    let shape = child_atom(expr, "shape").and_then(LabelShape::parse);
    Some(Label {
        id: item_id(expr).unwrap_or_default().to_string(),
        kind,
        text: atom_at(expr, 1)?.to_string(),
        at: spot(at, false)?,
        way: Way::at_angle(number_at(at, 3).unwrap_or(0.0)),
        shape: shape.unwrap_or_default(),
        size: style(child(expr, "effects")).size,
    })
}

fn sheet_box(expr: &SExpr, project: &str, is_early: bool) -> Option<SheetBox> {
    let at = spot(child(expr, "at")?, false)?;
    let size = spot(child(expr, "size")?, false)?;
    let items = || children(expr).iter();
    let fields = items().filter(|item| head(item) == Some("property"));
    let mut fields: Vec<_> = fields.filter_map(|item| field(item, false)).collect();
    let mut take = |names: [&str; 2]| {
        let place = fields
            .iter()
            .position(|field| names.contains(&&*field.name));
        place.map(|place| {
            fields[place].name = names[0].to_string();
            fields[place].value.clone()
        })
    };
    // KiCad 6 writes the names with a space.
    let name = take(["Sheetname", "Sheet name"]).unwrap_or_default();
    let file = take(["Sheetfile", "Sheet file"])?;
    let pins = items().filter(|item| head(item) == Some("pin"));
    let pins = pins.filter_map(|pin| {
        let at = child(pin, "at")?;
        Some(SheetPin {
            id: item_id(pin).unwrap_or_default().to_string(),
            name: atom_at(pin, 1)?.to_string(),
            shape: LabelShape::parse(atom_at(pin, 2)?).unwrap_or_default(),
            at: spot(at, false)?,
            out: Way::at_angle(number_at(at, 3).unwrap_or(0.0)),
            size: style(child(pin, "effects")).size,
        })
    });
    Some(SheetBox {
        id: item_id(expr).unwrap_or_default().to_string(),
        name,
        file,
        area: Area::between(at, at + size),
        pins: pins.collect(),
        fields,
        fitting: fitting(expr),
        variants: of_project(expr, project)
            .into_iter()
            .filter_map(|path| {
                let own = variants_on(path, is_early);
                (!own.is_empty()).then_some((atom_at(path, 1)?.to_string(), own))
            })
            .collect(),
    })
}

/// The extent of a PNG, from its first bytes. KiCad draws 300 dots to an inch
/// when the picture says nothing else.
fn picture_area(expr: &SExpr) -> Option<Area> {
    let at = spot(child(expr, "at")?, false)?;
    let scale = child(expr, "scale").and_then(|scale| number_at(scale, 1));
    let data = children(child(expr, "data")?).iter().skip(1);
    let letters = data.filter_map(|part| match part {
        SExpr::Atom(part) => Some(part.as_str()),
        SExpr::List(_) => None,
    });
    let bytes = first_bytes(letters.collect::<String>().as_bytes(), 24);
    let side = |from: usize| {
        let number: [u8; 4] = bytes.get(from..from + 4)?.try_into().ok()?;
        Some(f64::from(u32::from_be_bytes(number)) * scale.unwrap_or(1.0) * 25.4 / 300.0)
    };
    let half = Spot::new(units(side(16)? / 2.0), units(side(20)? / 2.0));
    Some(Area::between(at - half, at + half))
}

/// The start of what base64 letters stand for.
fn first_bytes(letters: &[u8], count: usize) -> Vec<u8> {
    let value = |letter: u8| match letter {
        b'A'..=b'Z' => letter - b'A',
        b'a'..=b'z' => letter - b'a' + 26,
        b'0'..=b'9' => letter - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let groups = letters.as_chunks::<4>().0.iter().take(count.div_ceil(3));
    let bytes = groups.flat_map(|group| {
        let bits = group
            .iter()
            .fold(0_u32, |bits, letter| bits << 6 | u32::from(value(*letter)));
        [(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]
    });
    bytes.take(count).collect()
}
