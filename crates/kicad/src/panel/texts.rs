//! Texts with variables print on a panel what they print on the board. The panel
//! has another name, and with several boards in it only one title block.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use pcbcraft_domain::panel::Names;

use super::template::new_id;
use crate::form::{Edits, Form};
use crate::layout::quoted;

/// A variable whose value has a variable, and so on.
const DEEPEST: usize = 8;

/// KiCad knows these by what they are in, whatever variables the board has. The first
/// one is known everywhere, the others within a part.
const LAYER: &str = "LAYER";
const OF_A_PART: [&str; 4] = ["REFERENCE", "VALUE", "FOOTPRINT_LIBRARY", "FOOTPRINT_NAME"];

/// What the variables stand for on this board. One that is not here means the
/// same on the panel, such as `${LAYER}`, or is a part of a path.
pub(super) fn variables(
    text: &str,
    board: &Path,
    project: Option<&str>,
) -> HashMap<String, String> {
    let mut found = HashMap::new();
    let root = Form::first(text);
    // KiCad looks at the title block first, then at what the board remembers of the
    // variables, and then at the project.
    let project = project.and_then(|own| serde_json::from_str::<serde_json::Value>(own).ok());
    let own = project.as_ref().and_then(|own| own.get("text_variables"));
    for (name, value) in own.and_then(|own| own.as_object()).into_iter().flatten() {
        if let Some(value) = value.as_str() {
            found.insert(name.clone(), value.to_string());
        }
    }
    let rows = root.map_or_else(Vec::new, |root| root.children(text));
    for row in rows.iter().filter(|row| row.head(text) == "property") {
        if let (Some(name), Some(value)) = (row.string(text, 0), row.string(text, 1)) {
            found.insert(name, value);
        }
    }
    let name = |own: Option<&std::ffi::OsStr>| {
        own.map_or(String::new(), |own| own.to_string_lossy().into_owned())
    };
    found.insert("FILENAME".into(), name(board.file_name()));
    found.insert("PROJECTNAME".into(), name(board.file_stem()));
    let title = root.and_then(|root| root.child(text, "title_block"));
    let row = |key: &str| {
        let own = title.and_then(|title| title.child(text, key));
        own.and_then(|own| own.string(text, 0)).unwrap_or_default()
    };
    for (name, key) in [
        ("TITLE", "title"),
        ("ISSUE_DATE", "date"),
        ("REVISION", "rev"),
        ("COMPANY", "company"),
    ] {
        found.insert(name.into(), row(key));
    }
    let rows = title.map_or_else(Vec::new, |title| title.children(text));
    let comments: HashMap<i64, String> = rows
        .iter()
        .filter(|row| row.head(text) == "comment")
        .filter_map(|row| {
            let number = *row.numbers(text).first()? as i64;
            Some((number, row.string(text, 0)?))
        })
        .collect();
    for number in 1..=9 {
        let own = comments.get(&number).cloned().unwrap_or_default();
        found.insert(format!("COMMENT{number}"), own);
    }
    found.remove(LAYER);
    found
}

/// The text of a board with the values in the place of these variables. A text in a
/// part can show a field of it, and that goes before a variable with this name.
pub(super) fn resolved(text: &str, variables: &HashMap<String, String>) -> String {
    let root = Form::first(text);
    let items = root.map_or_else(Vec::new, |root| root.children(text));
    let mut edits = Edits::default();
    for item in items {
        let is_part = item.head(text) == "footprint";
        let hidden = if is_part {
            shown_by(text, item)
        } else {
            HashSet::new()
        };
        let own = with_values(item.text(text), (variables, &hidden), DEEPEST);
        if own != item.text(text) {
            edits.replace(item, own);
        }
    }
    edits.made_in(text)
}

/// The names that a text in this part takes from the part.
fn shown_by(text: &str, part: Form) -> HashSet<String> {
    let fields = part.children(text).into_iter();
    let fields = fields.filter(|own| own.head(text) == "property");
    let fields = fields.filter_map(|own| own.string(text, 0));
    fields.chain(OF_A_PART.map(str::to_string)).collect()
}

/// `hidden` are the names of variables that mean something else here.
fn with_values(
    text: &str,
    (variables, hidden): (&HashMap<String, String>, &HashSet<String>),
    deep: usize,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, name, after)) = next(rest) {
        out.push_str(before);
        let value = variables.get(name);
        match value.filter(|_| deep > 0 && !hidden.contains(name)) {
            Some(value) => {
                let value = quoted(value);
                let value = &value[1..value.len() - 1];
                out.push_str(&with_values(value, (variables, hidden), deep - 1));
            }
            None => {
                out.push_str("${");
                out.push_str(name);
                out.push('}');
            }
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The text before the next variable, its name, and the text behind it. With a
/// backslash before it, it is no variable, but the text itself.
fn next(text: &str) -> Option<(&str, &str, &str)> {
    let mut starts = text.match_indices("${").map(|(start, _)| start);
    let start = starts.find(|start| !text[..*start].ends_with('\\'))?;
    let inside = &text[start + 2..];
    let end = inside.find('}')?;
    Some((&text[..start], &inside[..end], &inside[end + 1..]))
}

/// The parts of a board, by which a text can show something of a part, as in
/// `${R1:VALUE}`. KiCad writes the id of the part there.
#[derive(Debug, Default)]
pub(super) struct Shown {
    references: HashSet<String>,
    ids: HashSet<String>,
}

/// A text that shows something of a part, in pieces.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Piece {
    Text(String),
    Reference(String),
    Id(String),
}

impl Piece {
    /// As the copy with this number has it.
    pub fn of_copy(&self, names: Names, number: usize) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Reference(part) => names.part(number, part),
            Self::Id(id) => new_id(&format!("{id} {number}")),
        }
    }
}

impl Shown {
    pub fn on(text: &str) -> Self {
        let root = Form::first(text);
        let items = root.map_or_else(Vec::new, |root| root.children(text));
        let mut found = Self::default();
        for part in items.iter().filter(|item| item.head(text) == "footprint") {
            let id = part.child(text, "uuid").and_then(|id| id.string(text, 0));
            found.ids.extend(id);
            let mut fields = part.children(text).into_iter();
            let reference = fields.find(|own| {
                own.head(text) == "property" && own.string(text, 0).as_deref() == Some("Reference")
            });
            found
                .references
                .extend(reference.and_then(|own| own.string(text, 1)));
        }
        found.references.remove("");
        found
    }

    /// `None` when the text shows nothing of a part of this board.
    pub fn pieces(&self, text: &str) -> Option<Vec<Piece>> {
        let mut pieces = Vec::new();
        let (mut done, mut rest) = (0, text);
        while let Some((before, name, after)) = next(rest) {
            let start = text.len() - rest.len() + before.len() + 2;
            rest = after;
            let Some((part, _)) = name.split_once(':') else {
                continue;
            };
            let own = match part {
                own if self.references.contains(own) => Piece::Reference(own.to_string()),
                own if self.ids.contains(own) => Piece::Id(own.to_string()),
                _ => continue,
            };
            pieces.push(Piece::Text(text[done..start].to_string()));
            pieces.push(own);
            done = start + part.len();
        }
        if pieces.is_empty() {
            return None;
        }
        pieces.push(Piece::Text(text[done..].to_string()));
        Some(pieces)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: &str = r#"(kicad_pcb
	(title_block (title "Own \"board\"") (rev "7") (comment 2 "of ${MAKER}"))
	(property "MAKER" "me")
	(footprint "R" (uuid "11111111-0000-4000-8000-000000000001") (property "Reference" "R1"))
	(gr_text "${PROJECTNAME} ${TITLE} ${REVISION}${ISSUE_DATE} ${COMMENT2} ${KIND}")
	(gr_text "${LAYER} ${NOBODY} ${ ${FILENAME}")
)"#;

    #[test]
    fn variables_have_the_values_of_the_board() {
        let project =
            r#"{"text_variables": {"KIND": "by ${MAKER}", "MAKER": "old", "LOOP": "${LOOP}"}}"#;
        let own = variables(BOARD, Path::new("a/relay.kicad_pcb"), Some(project));
        let text = resolved(BOARD, &own);
        for own in [
            r#"(gr_text "relay Own \"board\" 7 of me by me")"#,
            r#"(gr_text "${LAYER} ${NOBODY} ${ ${FILENAME}")"#,
        ] {
            assert!(text.contains(own), "{own} is not in {text}");
        }
        let loops = "(kicad_pcb (gr_text \"${LOOP}\"))";
        assert_eq!(resolved(loops, &own), loops);
    }

    #[test]
    fn what_a_text_is_in_goes_before_a_variable() {
        let board = r#"(kicad_pcb
	(title_block (rev "7"))
	(property "REVISION" "old") (property "MPN" "of the project") (property "LAYER" "x")
	(footprint "R" (property "Value" "10k") (property "MPN" "RC0603") (fp_text user "${MPN} ${VALUE} ${REVISION}"))
	(gr_text "${MPN} ${LAYER} \${MPN} ${REVISION}"))"#;
        let project = r#"{"text_variables": {"VALUE": "old"}}"#;
        let own = variables(board, Path::new("a.kicad_pcb"), Some(project));
        let text = resolved(board, &own);
        assert!(text.contains(r#"user "${MPN} ${VALUE} 7""#), "{text}");
        assert!(
            text.contains(r#"(gr_text "of the project ${LAYER} \${MPN} 7")"#),
            "{text}"
        );
    }

    #[test]
    fn a_text_about_a_part_is_about_the_part_of_its_copy() {
        let shown = Shown::on(BOARD);
        let of_copy = |text: &str| {
            let pieces = shown.pieces(text)?;
            let names = Names::of(2);
            Some(pieces.iter().map(|own| own.of_copy(names, 2)).collect())
        };
        let text = "${VALUE} ${R1:VALUE} and ${R1:NET(1)}, ${R2:VALUE}";
        let new = "${VALUE} ${R1_B2:VALUE} and ${R1_B2:NET(1)}, ${R2:VALUE}";
        assert_eq!(of_copy(text), Some(new.to_string()));
        let id = "11111111-0000-4000-8000-000000000001";
        let new = format!("${{{}:VALUE}}", new_id(&format!("{id} 2")));
        assert_eq!(of_copy(&format!("${{{id}:VALUE}}")), Some(new));
        assert_eq!(of_copy("${R2:VALUE} ${REFERENCE}"), None);
    }
}
