//! A schematic as KiCad has it: symbols, wires, and labels on sheets.
//!
//! Places are whole numbers of KiCad's unit, 0.1 µm, because things on a sheet
//! connect where their points are exactly the same. y grows downward.

use std::collections::{BTreeMap, BTreeSet};

use crate::variant::{Fitting, Variant, Variation};

mod boxes;
mod bus;
mod cut;
mod difference;
mod draw;
mod drawn;
mod fitted;
mod font;
mod footprint;
mod ids;
mod moved;
mod nets;
mod orphans;
mod pack;
mod paper;
mod place;
mod plan;
mod rules;
mod symbol;
#[cfg(test)]
mod test_sheet;

pub use boxes::{in_rows, Across, BoxShape, NewBox, NewPin};
pub use bus::Bus;
pub use cut::Cut;
pub use difference::{Difference, Identified};
pub use draw::{draw, Canvas, Linked, Outcome, Reason, Sign, Wish};
pub use drawn::{drawn, Drawn, Look, Owner};
pub use fitted::FittedPart;
pub use font::{shown, strokes, Align, Letters, Style};
pub use footprint::LibFootprint;
pub use moved::Placed;
pub use nets::{clusters, unit_letter, Cluster, Item, Naming, Net, Nets};
pub use orphans::Orphan;
pub use pack::{frame, Block, Standing};
pub use paper::{paper_name, paper_names, paper_size};
pub use place::{mm, units, Area, Mirror, Spot, Turn, Way, GRID, UNITS_PER_MM};
pub use plan::{
    Crowd, Decorated, Decoration, Drawing, DrawnGroup, DrawnNet, End, Exchanged, Found, GlobalSign,
    LineStyle, Marks, Missed, Mistake, Moving, NewSymbol, OtherFrame, PinMatch, Place, Plan,
    PlanError, PlannedGroup, PlannedNet, Swept,
};
pub use rules::{flaws, new_flaws, Flaw, FlawKind};
pub use symbol::{
    value_of, Field, LibPin, LibSymbol, PinKind, PlacedPin, Portion, Power, Stroke, Symbol, Use,
};

/// All sheets of a project.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Schematic {
    /// The main sheet is the first. A file that is used several times is here
    /// once.
    pub sheets: Vec<Sheet>,
    /// Every use of a sheet, parents before their children.
    pub pages: Vec<Page>,
    /// Buses that have a name of their own, with their members.
    pub aliases: Vec<(String, Vec<String>)>,
    /// The ways to fit the board besides the usual one.
    pub variants: Vec<Variant>,
    /// Those that the project does not list. They are there only as long as a part
    /// or a sheet names them.
    pub unlisted_variants: BTreeSet<String>,
}

/// One use of a sheet in the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// The ids of the sheets that lead here, `/main/child`.
    pub path: String,
    /// Their names, `/Power/`. The main sheet is `/`.
    pub name: String,
    /// The number on the drawing.
    pub number: String,
    /// Index into [`Schematic::sheets`].
    pub sheet: usize,
    /// The page that holds the box of this one, and the id of the box.
    pub parent: Option<(usize, String)>,
}

/// One schematic file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sheet {
    /// Its file, relative to that of the main sheet.
    pub file: String,
    pub id: String,
    pub title: String,
    pub stamp: Stamp,
    /// The size of the paper.
    pub paper: Spot,
    pub symbols: Vec<Symbol>,
    pub wires: Vec<Wire>,
    pub junctions: Vec<Mark>,
    /// Pins that are left open on purpose.
    pub no_connects: Vec<Mark>,
    pub labels: Vec<Label>,
    /// The boxes of the sheets below this one.
    pub boxes: Vec<SheetBox>,
    pub notes: Vec<Note>,
    pub groups: Vec<Group>,
}

/// What the title block of a sheet says beside its title.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stamp {
    pub date: String,
    pub revision: String,
    pub company: String,
    /// The comments from 1 on, without empty ones at the end.
    pub comments: Vec<String>,
}

impl Stamp {
    /// A title block has room for so many.
    pub const MOST_COMMENTS: usize = 9;
}

/// A whole title block, as sheets and boards have them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TitleBlock {
    pub title: String,
    pub stamp: Stamp,
}

impl TitleBlock {
    /// Each row with its name.
    pub fn rows(&self) -> Vec<(String, &str)> {
        let stamp = &self.stamp;
        let named = [
            ("title", &self.title),
            ("revision", &stamp.revision),
            ("date", &stamp.date),
            ("company", &stamp.company),
        ];
        let named = named.map(|(name, text)| (name.to_string(), text.as_str()));
        let comments = stamp.comments.iter().enumerate();
        let comments = comments.map(|(index, text)| (format!("comment {}", index + 1), &**text));
        named.into_iter().chain(comments).collect()
    }

    /// This one with every row that `other` fills in. A row that is empty there says
    /// nothing.
    pub fn filled_from(&self, other: &Self) -> Self {
        let filled = |own: &String, new: &String| match new.is_empty() {
            true => own.clone(),
            false => new.clone(),
        };
        let (own, new) = (&self.stamp, &other.stamp);
        let mut comments = own.comments.clone();
        comments.resize(comments.len().max(new.comments.len()), String::new());
        for (own, new) in comments.iter_mut().zip(&new.comments) {
            *own = filled(own, new);
        }
        Self {
            title: filled(&self.title, &other.title),
            stamp: Stamp {
                date: filled(&own.date, &new.date),
                revision: filled(&own.revision, &new.revision),
                company: filled(&own.company, &new.company),
                comments,
            },
        }
    }
}

/// A straight piece of a wire or a bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wire {
    pub id: String,
    pub ends: [Spot; 2],
    pub kind: WireKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WireKind {
    Wire,
    Bus,
    /// The slanted piece between a wire and a bus.
    Entry,
}

/// A junction or a no-connect mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub id: String,
    pub at: Spot,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub id: String,
    pub kind: LabelKind,
    pub text: String,
    /// Where it touches the wire.
    pub at: Spot,
    /// The way the text goes from there.
    pub way: Way,
    pub shape: LabelShape,
    pub size: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LabelKind {
    /// Names a net on its sheet.
    Local,
    /// Joins the pin of the same name on the box of the sheet.
    Sheet,
    /// Names a net in the whole project.
    Global,
    /// Gives a net class or a rule, no name.
    Rule,
}

/// The direction of a signal, drawn as the shape of a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LabelShape {
    Input,
    Output,
    Bidirectional,
    TriState,
    #[default]
    Passive,
}

impl LabelShape {
    pub const ALL: [Self; 5] = [
        Self::Input,
        Self::Output,
        Self::Bidirectional,
        Self::TriState,
        Self::Passive,
    ];

    /// The word KiCad's files use.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
            Self::Bidirectional => "bidirectional",
            Self::TriState => "tri_state",
            Self::Passive => "passive",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|shape| shape.as_str() == word)
    }
}

/// The box that stands for another sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetBox {
    pub id: String,
    pub name: String,
    pub file: String,
    pub area: Area,
    pub pins: Vec<SheetPin>,
    pub fields: Vec<Field>,
    /// All parts below are left out with it.
    pub fitting: Fitting,
    /// What variants change about that, by the page with the box and by their names.
    pub variants: BTreeMap<String, BTreeMap<String, Variation>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetPin {
    pub id: String,
    /// The label of the same name on the sheet below.
    pub name: String,
    pub shape: LabelShape,
    pub at: Spot,
    /// The way out of the box.
    pub out: Way,
    pub size: i64,
}

/// A text or a drawing that connects nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: String,
    pub area: Area,
    pub kind: NoteKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteKind {
    Text {
        text: String,
        /// Where its anchor is.
        at: Spot,
        style: Style,
    },
    /// A rectangle. Only its edges are drawn, so other things may be inside.
    Frame,
    /// Another outline, such as a circle or a curve. The area is what it takes
    /// in all.
    Shape,
    /// An outline that has a meaning: KiCad leaves out what is in it, or gives it a
    /// net class.
    RuleArea,
    /// A picture or a table.
    Picture,
}

impl Note {
    /// The first line of a text.
    pub(super) fn first_line(&self) -> &str {
        match &self.kind {
            NoteKind::Text { text, .. } => text.lines().next().unwrap_or_default().trim(),
            _ => "",
        }
    }

    /// A text from left to right.
    pub fn text(id: String, text: &str, at: Spot, style: Style) -> Self {
        Self {
            id,
            area: style.ink(text).moved(at),
            kind: NoteKind::Text {
                text: text.to_string(),
                at,
                style,
            },
        }
    }
}

/// Things that KiCad moves together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
}
