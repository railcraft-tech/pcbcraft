//! The text of single things on a sheet, as KiCad 10 writes them. The layout
//! comes later, see [`crate::layout::laid_out`].

use pcbcraft_domain::schematic::{
    Align, Field, Label, LabelKind, LibPin, Mark, Mirror, Note, NoteKind, Sheet, SheetBox,
    SheetPin, Spot, Style, Turn, Use, Way, Wire, WireKind,
};

use crate::layout::quoted;
use crate::variants::symbol_form;

/// Millimetres with as many digits as needed.
pub(super) fn length(units: i64) -> String {
    let sign = if units < 0 { "-" } else { "" };
    let units = units.unsigned_abs();
    let text = format!("{sign}{}.{:04}", units / 10_000, units % 10_000);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub(super) fn xy(spot: Spot) -> String {
    format!("{} {}", length(spot.x), length(spot.y))
}

fn yes(is_so: bool) -> &'static str {
    if is_so {
        "yes"
    } else {
        "no"
    }
}

/// `(name yes)`.
pub(super) fn switch(name: &str, is_on: bool) -> String {
    format!("({name} {})", yes(is_on))
}

pub(super) fn uuid(id: &str) -> String {
    format!("(uuid {})", quoted(id))
}

/// Nothing for a text around its middle.
pub(super) fn justify(style: Style) -> Option<String> {
    let across = match style.across {
        Align::Start => " left",
        Align::Centre => "",
        Align::End => " right",
    };
    let down = match style.down {
        Align::Start => " top",
        Align::Centre => "",
        Align::End => " bottom",
    };
    (!across.is_empty() || !down.is_empty()).then(|| format!("(justify{across}{down})"))
}

pub(super) fn font_size(size: i64) -> String {
    let size = length(size);
    format!("(size {size} {size})")
}

pub(super) fn effects(style: Style) -> String {
    let size = font_size(style.size);
    let bold = if style.bold { " (bold yes)" } else { "" };
    let justify = justify(style).unwrap_or_default();
    format!("(effects (font {size}{bold}) {justify})")
}

/// Where a field is and which way it reads.
pub(super) fn field_at(field: &Field) -> String {
    let angle = if field.is_vertical { 90 } else { 0 };
    format!("(at {} {angle})", xy(field.at))
}

pub(super) fn property(field: &Field) -> String {
    let hide = if field.hidden { "(hide yes)" } else { "" };
    format!(
        "(property {} {} {} {hide} {} (do_not_autoplace no) {})",
        quoted(&field.name),
        quoted(&field.value),
        field_at(field),
        switch("show_name", field.shows_name),
        effects(field.style),
    )
}

const STROKE: &str = "(stroke (width 0) (type default))";

/// None for a kind that nothing here draws.
pub(super) fn wire(wire: &Wire) -> Option<String> {
    let [from, to] = wire.ends.map(xy);
    (wire.kind == WireKind::Wire).then(|| {
        let id = uuid(&wire.id);
        format!("(wire (pts (xy {from}) (xy {to})) {STROKE} {id})")
    })
}

pub(super) fn junction(mark: &Mark) -> String {
    let id = uuid(&mark.id);
    format!(
        "(junction (at {}) (diameter 0) (color 0 0 0 0) {id})",
        xy(mark.at)
    )
}

pub(super) fn no_connect(mark: &Mark) -> String {
    let id = uuid(&mark.id);
    format!("(no_connect (at {}) {id})", xy(mark.at))
}

/// How the text of a label or a sheet pin starts at its place. `way` is that of
/// the text.
fn along(way: Way, size: i64, down: Align) -> Style {
    let across = match way {
        Way::Right | Way::Up => Align::Start,
        Way::Left | Way::Down => Align::End,
    };
    Style {
        size,
        ..Style::aligned(across, down)
    }
}

/// None for a label that gives a rule.
pub(super) fn label(label: &Label) -> Option<String> {
    let (head, down) = match label.kind {
        LabelKind::Local => ("label", Align::End),
        LabelKind::Global => ("global_label", Align::Centre),
        LabelKind::Sheet => ("hierarchical_label", Align::Centre),
        LabelKind::Rule => return None,
    };
    let shape = if label.kind == LabelKind::Local {
        String::new()
    } else {
        format!("(shape {})", label.shape.as_str())
    };
    let style = along(label.way, label.size, down);
    // KiCad gives it a place of its own when it is to be shown.
    let pages = if label.kind == LabelKind::Global {
        property(&Field {
            name: "Intersheetrefs".to_string(),
            value: "${INTERSHEET_REFS}".to_string(),
            at: label.at,
            is_vertical: !label.way.is_horizontal(),
            style: Style {
                down: Align::Centre,
                ..style
            },
            hidden: true,
            shows_name: false,
        })
    } else {
        String::new()
    };
    Some(format!(
        "({head} {} {shape} (at {} {}) {} {} {pages})",
        quoted(&label.text),
        xy(label.at),
        label.way.degrees(),
        effects(style),
        uuid(&label.id),
    ))
}

/// None for what only a person draws.
pub(super) fn note(note: &Note) -> Option<String> {
    let id = uuid(&note.id);
    match &note.kind {
        NoteKind::Text { text, at, style } => Some(format!(
            "(text {} (exclude_from_sim no) (at {} 0) {} {id})",
            quoted(text),
            xy(*at),
            effects(*style),
        )),
        NoteKind::Frame => Some(format!(
            "(rectangle (start {}) (end {}) (stroke (width 0) (type dash)) (fill (type none)) {id})",
            xy(note.area.min),
            xy(note.area.max),
        )),
        NoteKind::Shape | NoteKind::RuleArea | NoteKind::Picture => None,
    }
}

pub(super) fn sheet_pin(pin: &SheetPin) -> String {
    // The text reads into the box.
    let style = along(pin.out.back(), pin.size, Align::Centre);
    format!(
        "(pin {} {} (at {} {}) {} {})",
        quoted(&pin.name),
        pin.shape.as_str(),
        xy(pin.at),
        pin.out.degrees(),
        uuid(&pin.id),
        effects(style),
    )
}

/// `numbers` has the page numbers of the sheet, each with the path of the page
/// that the box is on.
pub(super) fn sheet_box(own: &SheetBox, numbers: &[(String, String)], project: &str) -> String {
    let size = Spot::new(own.area.width(), own.area.height());
    let fields: String = own.fields.iter().map(property).collect();
    let pins: String = own.pins.iter().map(sheet_pin).collect();
    let paths: String = numbers
        .iter()
        .map(|(path, number)| {
            let path = quoted(path);
            format!("(path {path} (page {}))", quoted(number))
        })
        .collect();
    format!(
        "(sheet (at {}) (size {}) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no) \
         (stroke (width 0) (type solid)) (fill (color 0 0 0 0)) {} {fields} {pins} \
         (instances (project {} {paths})))",
        xy(own.area.min),
        xy(size),
        uuid(&own.id),
        quoted(project),
    )
}

/// `(at x y angle)` of a symbol, and the form for its mirror.
pub(super) fn turned(at: Spot, turn: Turn) -> (String, Option<&'static str>) {
    let mirror = turn.mirror().map(|mirror| match mirror {
        Mirror::X => "(mirror x)",
        Mirror::Y => "(mirror y)",
    });
    (format!("(at {} {})", xy(at), turn.degrees()), mirror)
}

/// The title block. None when nothing is in it.
pub(super) fn title_block(sheet: &Sheet) -> Option<String> {
    let stamp = &sheet.stamp;
    let texts = [
        ("title", &sheet.title),
        ("date", &stamp.date),
        ("rev", &stamp.revision),
        ("company", &stamp.company),
    ];
    let texts = texts.iter().filter(|(_, text)| !text.is_empty());
    let texts = texts.map(|(name, text)| format!("({name} {})", quoted(text)));
    let comments = stamp.comments.iter().enumerate();
    let comments = comments.filter(|(_, text)| !text.is_empty());
    let comments =
        comments.map(|(index, text)| format!("(comment {} {})", index + 1, quoted(text)));
    let all: String = texts.chain(comments).collect();
    (!all.is_empty()).then(|| format!("(title_block {all})"))
}

/// `(pin "1" (uuid …))` of a symbol.
pub(super) fn symbol_pin(pin: &LibPin, id: &str) -> String {
    let used = pin.other_use();
    let used = used.map_or(String::new(), |name| {
        format!("(alternate {})", quoted(name))
    });
    format!("(pin {} {} {used})", quoted(&pin.number), uuid(id))
}

/// The references of a symbol on the pages of its sheet.
pub(super) fn instances(uses: &[Use], project: &str) -> String {
    format!("(instances {})", in_project(uses, project))
}

/// The part of [`instances`] that one project has.
pub(super) fn in_project(uses: &[Use], project: &str) -> String {
    let mut paths: Vec<&Use> = uses.iter().collect();
    paths.sort_by_key(|used| &used.path);
    let paths: String = paths
        .iter()
        .map(|used| {
            let (path, reference) = (quoted(&used.path), quoted(&used.reference));
            let variants: String = used.variants.values().map(symbol_form).collect();
            format!(
                "(path {path} (reference {reference}) (unit {}){variants})",
                used.unit
            )
        })
        .collect();
    format!("(project {} {paths})", quoted(project))
}
