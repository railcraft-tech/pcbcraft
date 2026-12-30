//! What a board says once about itself, as the panel has it. Of several boards the
//! first one speaks, and the others add the rows that it does not have.

use anyhow::{bail, Result};
use pcbcraft_domain::panel::Panel;

use super::own::{named_v_cut, UserLayer};
use crate::form::{Edits, Form};

/// Of the board as a whole, and once in the panel.
const ONCE: [&str; 13] = [
    "version",
    "generator",
    "generator_version",
    "general",
    "paper",
    "title_block",
    "layers",
    "setup",
    "property",
    "variants",
    "component_classes",
    "embedded_fonts",
    "embedded_files",
];
/// Lists of things with names, on which the items of a board depend.
const LISTS: [&str; 4] = ["layers", "variants", "component_classes", "embedded_files"];

/// The text of a board, and where its content is.
#[derive(Clone, Copy)]
pub(super) struct Whole<'a> {
    pub text: &'a str,
    pub root: Form,
}

impl<'a> Whole<'a> {
    /// Whether an item says something about the board as a whole.
    pub fn is_setting(&self, item: Form) -> bool {
        ONCE.contains(&item.head(self.text))
    }

    fn child(&self, name: &str) -> Option<Form> {
        self.root.child(self.text, name)
    }

    fn setup(&self, name: &str) -> Option<&'a str> {
        let own = self.child("setup")?.child(self.text, name)?;
        Some(own.text(self.text))
    }

    /// Which layers its files for the fabricator are, as KiCad counts them.
    fn plotted(&self) -> Option<u128> {
        let setup = self.child("setup")?;
        let plot = setup.child(self.text, "pcbplotparams")?;
        let own = plot.child(self.text, "layerselection")?;
        bits(own.text(self.text))
    }
}

pub(super) struct Once<'a> {
    pub first: Whole<'a>,
    pub others: Vec<Whole<'a>>,
    pub panel: &'a Panel,
    pub v_cut: Option<&'a UserLayer>,
    /// The one that the boards have for V-cuts already.
    pub cuts_on: Option<&'a str>,
    /// The number of the layer of the outline.
    pub outline: Option<u32>,
}

impl Once<'_> {
    /// An item of the first board.
    pub fn item(&self, item: Form) -> Result<String> {
        let text = self.first.text;
        let mut edits = Edits::default();
        let head = item.head(text);
        if LISTS.contains(&head) {
            for row in self.more(head, Some(item))? {
                edits.insert(item.end - 1, format!("\t{row}\n\t"));
            }
        }
        match head {
            "layers" => {
                if let Some((old, row)) = self.named_as_v_cut(item) {
                    edits.replace(old, row);
                }
                let new = self.v_cut.and_then(|layer| layer.entry.as_ref());
                if let Some(entry) = new {
                    edits.insert(item.end - 1, format!("\t{entry}\n\t"));
                }
            }
            "setup" => self.setup(item, &mut edits),
            _ => {}
        }
        let whole = edits.made_in(text);
        let grown = whole.len() as isize - text.len() as isize;
        Ok(whole[item.start..(item.end as isize + grown) as usize].to_string())
    }

    /// The row of the layer for V-cuts, when only another board calls it so.
    fn named_as_v_cut(&self, layers: Form) -> Option<(Form, &str)> {
        let text = self.first.text;
        let is_it = |text: &str, row: &Form| row.string(text, 0).as_deref() == self.cuts_on;
        if named_v_cut(text, self.first.root).is_some() {
            return None;
        }
        let old = layers.children(text).into_iter();
        let old = { old }.find(|row| is_it(text, row))?;
        let row = self.others.iter().find_map(|own| {
            named_v_cut(own.text, own.root)?;
            let rows = own.child("layers")?.children(own.text);
            let row = rows.into_iter().find(|row| is_it(own.text, row))?;
            Some(row.text(own.text))
        });
        Some((old, row?))
    }

    /// The lists that only other boards have.
    pub fn lists(&self) -> Result<Vec<String>> {
        let missing = LISTS.iter().filter(|name| self.first.child(name).is_none());
        let lists = missing.map(|name| {
            let rows = self.more(name, None)?;
            let list = format!("({name}\n\t\t{}\n\t)", rows.join("\n\t\t"));
            Ok((!rows.is_empty()).then_some(list))
        });
        let lists: Vec<Option<String>> = lists.collect::<Result<_>>()?;
        Ok(lists.into_iter().flatten().collect())
    }

    /// The rows of a list that the first board, whose list is `own`, does not have.
    fn more(&self, list: &str, own: Option<Form>) -> Result<Vec<String>> {
        let rows = |whole: Whole, list: Option<Form>| {
            let rows = list.map_or_else(Vec::new, |list| list.children(whole.text));
            let rows = rows.into_iter().filter_map(move |row| {
                let text = row.text(whole.text);
                Some((name_of(whole.text, row)?, text.to_string()))
            });
            rows.collect::<Vec<_>>()
        };
        let mut known = rows(self.first, own);
        let before = known.len();
        for other in &self.others {
            for (name, row) in rows(*other, other.child(list)) {
                match known.iter().find(|(own, _)| *own == name) {
                    None => known.push((name, row)),
                    // A layer that people call otherwise is the same one.
                    Some((_, own)) if list == "embedded_files" && *own != row => {
                        bail!("two boards have a file '{name}' inside of them, and it is not the same one")
                    }
                    Some(_) => {}
                }
            }
        }
        let new = known.split_off(before);
        Ok(new.into_iter().map(|(_, row)| row).collect())
    }

    fn setup(&self, item: Form, edits: &mut Edits) {
        let text = self.first.text;
        // Positions and Gerbers are counted from here when the board asks for it.
        let window = self.panel.window;
        let [x, y] = [window.x_min, window.y_max].map(crate::draft::mm);
        let origin = format!("(aux_axis_origin {x} {y})");
        match item.child(text, "aux_axis_origin") {
            Some(old) => edits.replace(old, origin),
            None => edits.insert(item.end - 1, format!("\t{origin}\n\t")),
        }
        if self.first.setup("stackup").is_none() {
            let other = self.others.iter().find_map(|own| own.setup("stackup"));
            if let Some(stackup) = other {
                edits.insert(item.end - 1, format!("\t{stackup}\n\t"));
            }
        }
        // Nobody can make a panel without a file of its outline.
        let plot = item.child(text, "pcbplotparams");
        let layers = plot.and_then(|plot| plot.child(text, "layerselection"));
        if let (Some(layers), Some(outline)) = (layers, self.outline) {
            let others = self.others.iter().filter_map(Whole::plotted);
            let more = others.fold(1_u128.checked_shl(outline).unwrap_or(0), |one, own| {
                one | own
            });
            if let Some(own) = bits(layers.text(text)) {
                edits.replace(layers, selection(own | more));
            }
        }
    }
}

/// What a row of a list is called.
fn name_of(text: &str, row: Form) -> Option<String> {
    let name = row.child(text, "name");
    let name = name.and_then(|name| name.string(text, 0));
    name.or_else(|| row.string(text, 0))
}

/// `(layerselection 0x00000000_000000af)`
fn bits(selection: &str) -> Option<u128> {
    let (_, digits) = selection.strip_suffix(')')?.split_once("0x")?;
    u128::from_str_radix(&digits.trim().replace('_', ""), 16).ok()
}

fn selection(bits: u128) -> String {
    let digits = format!("{bits:032x}");
    let groups: Vec<&str> = (0..4).map(|nth| &digits[nth * 8..][..8]).collect();
    format!("(layerselection 0x{})", groups.join("_"))
}
