//! The file of a board that nobody has open, to work on like a board that is
//! open in KiCad. What a change does not touch stays letter by letter.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_application::ports::{Copper, Edit, Form as Shape, Motion, OpenBoard, Original, Part};
use pcbcraft_domain::geometry::{OwnRules, Placement, Point};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::board_text::board_sexp;
use crate::draft::{mm, move_footprint, reference_of};
use crate::fabrication::{KiCad, Zones};
use crate::form::{Edits, Form};
use crate::layout::{laid_out, quoted};
use crate::net::{atom_at, children, head, parse_sexp, SExpr};
use crate::new_zone::zone_form;
use crate::print::{print_form, restyled};
use crate::record;
use crate::saved::SavedFile;
use crate::saved_board::is_same_item;
use crate::sexp_util::{child, child_atom, child_number, is_locked, item_id, size_of, xy_child};

/// Boards of KiCad 10 have a later date as their format.
const KICAD_10: f64 = 20_250_101.0;

pub(crate) const COPPER: [&str; 3] = ["segment", "arc", "via"];

pub(crate) struct ClosedBoard {
    kicad: KiCad,
    board: PathBuf,
    /// The file when it was read, or written last.
    file: String,
    /// The board with what is not saved.
    text: String,
    /// The text before the last step, or the file when that was an earlier call.
    before: Option<String>,
    backup: Option<PathBuf>,
}

/// What a later call needs to go on with a change that is not in the file.
#[derive(Serialize, Deserialize)]
struct Unsaved {
    /// The SHA-256 of the file that the change was made on.
    file: String,
    text: String,
}

impl ClosedBoard {
    pub fn open(kicad: &KiCad, board: &Path) -> Result<Self> {
        let file = read(board)?;
        // Its answer about the zones would have another format than the board.
        // Without kicad-cli the first check says that it is missing.
        let format = format_of(&file, Form::first(&file));
        let is_old = format.is_some_and(|format| format < KICAD_10);
        if is_old && kicad.cli.version().is_ok_and(|(major, _)| major >= 10) {
            bail!(
                "{} is from KiCad 9 or older. Save the board once in KiCad, or run \
                 `kicad-cli pcb upgrade` on it",
                board.display()
            );
        }
        let unsaved: Option<Unsaved> = record::load(&unsaved_of(board))?;
        // On another file the change is not there any more.
        let unsaved = unsaved.filter(|own| own.file == digest(&file));
        Ok(Self {
            kicad: kicad.clone(),
            board: board.to_path_buf(),
            before: unsaved.is_some().then(|| file.clone()),
            text: unsaved.map_or_else(|| file.clone(), |own| own.text),
            file,
            backup: None,
        })
    }

    pub fn open_with(kicad: &KiCad, board: &Path, old: &str, text: String) -> Result<Self> {
        let mut opened = Self::open(kicad, board)?;
        ensure!(opened.file == old, "{}", changed_since(board));
        opened.set(text)?;
        Ok(opened)
    }

    fn set(&mut self, text: String) -> Result<()> {
        let unsaved = Unsaved {
            file: digest(&self.file),
            text,
        };
        record::store(&unsaved_of(&self.board), &unsaved)?;
        self.before = Some(std::mem::replace(&mut self.text, unsaved.text));
        Ok(())
    }

    fn tree(&self) -> Result<SExpr> {
        board_sexp(&self.text).with_context(|| format!("read {}", self.board.display()))
    }
}

/// Whether a change of this file waits for somebody to keep it or take it back.
pub(crate) fn waits(board: &Path, file: &str) -> Result<bool> {
    let own: Option<Unsaved> = record::load(&unsaved_of(board))?;
    Ok(own.is_some_and(|own| own.file == digest(file)))
}

/// Leaves a change of this file that waits.
#[cfg(test)]
pub(crate) fn leave_waiting(board: &Path, file: &str) {
    let own = Unsaved {
        file: digest(file),
        text: file.into(),
    };
    record::store(&unsaved_of(board), &own).unwrap();
}

/// Forgets a change that is not in the file.
pub(crate) fn forget(board: &Path) -> Result<()> {
    record::clear(&unsaved_of(board))
}

fn unsaved_of(board: &Path) -> PathBuf {
    beside(board, "unsaved.json")
}

fn beside(board: &Path, ending: &str) -> PathBuf {
    let name = board.file_stem().unwrap_or_default().to_string_lossy();
    record::beside(board, &format!("{name}.{ending}"))
}

pub(crate) fn read(board: &Path) -> Result<String> {
    std::fs::read_to_string(board).with_context(|| format!("read {}", board.display()))
}

/// The SHA-256 of a file.
pub(crate) fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text))
}

impl OpenBoard for ClosedBoard {
    fn is_in_kicad(&self) -> bool {
        false
    }

    fn backup(&self) -> Option<PathBuf> {
        self.backup.clone()
    }

    fn cli(&mut self) -> Option<PathBuf> {
        None
    }

    fn text(&mut self) -> Result<String> {
        Ok(self.text.clone())
    }

    fn nets(&mut self) -> Result<Vec<String>> {
        let board = self.tree()?;
        let mut names = BTreeSet::new();
        net_names(&board, &mut names);
        Ok(names.into_iter().filter(|name| !name.is_empty()).collect())
    }

    fn copper(&mut self) -> Result<Vec<Copper>> {
        let board = self.tree()?;
        let names = numbered_nets(&board);
        let items = children(&board).iter();
        Ok(items.filter_map(|item| copper_of(item, &names)).collect())
    }

    fn parts(&mut self) -> Result<Vec<Part>> {
        let root = Form::first(&self.text).context("the board file has no content")?;
        let mut parts = Vec::new();
        for form in root.children(&self.text) {
            if form.head(&self.text) != "footprint" {
                continue;
            }
            let Some(reference) = reference_of(&self.text, form)? else {
                continue;
            };
            let item = parse_sexp(form.text(&self.text))?;
            parts.push(Part {
                id: item_id(&item).unwrap_or_default().to_string(),
                reference,
                locked: is_locked(&item),
                back: child_atom(&item, "layer") == Some("B.Cu"),
            });
        }
        Ok(parts)
    }

    fn originals(&mut self, ids: &[String]) -> Result<Vec<Original>> {
        let items = items_by_id(&self.text)?;
        let original = |id: &String| {
            let form = items.get(id)?;
            Some(Original {
                id: id.clone(),
                data: form.text(&self.text).to_string(),
            })
        };
        Ok(ids.iter().filter_map(original).collect())
    }

    fn altered(&mut self, originals: &[Original]) -> Result<Vec<String>> {
        let items = items_by_id(&self.text)?;
        let mut altered = Vec::new();
        for own in originals {
            let now = items.get(&own.id).map(|form| form.text(&self.text));
            if !matches!(now, Some(now) if is_same_item(now, &own.data)?) {
                altered.push(own.id.clone());
            }
        }
        Ok(altered)
    }

    fn change(&mut self, _: &str, edits: &[Edit]) -> Result<()> {
        self.set(changed(&self.text, edits)?)
    }

    fn undo(&mut self) -> Result<()> {
        let before = self.before.take().context("there is nothing to undo")?;
        self.set(before)
    }

    /// `kicad-cli` fills them in a copy.
    fn refill_zones(&mut self) -> Result<()> {
        let zones = Zones::RefillAndSave;
        let own = OwnRules::default();
        let (_, filled) = self
            .kicad
            .drc_of_copy(&self.board, &self.text, zones, &own)?;
        self.set(filled_as_in(&self.text, &filled)?)
    }

    fn save(&mut self) -> Result<()> {
        if self.text == self.file {
            return Ok(());
        }
        self.backup = Some(replace(&self.board, &self.file, &self.text)?);
        self.file.clone_from(&self.text);
        Ok(())
    }
}

fn changed_since(board: &Path) -> String {
    let shown = board.display();
    format!("{shown} was changed in the meantime. Make the change again on the new file")
}

/// Writes a board that is as it was read and that no KiCad has open. The one
/// from before stays beside it, because a file has no undo.
pub(crate) fn replace(board: &Path, old: &str, new: &str) -> Result<PathBuf> {
    let shown = board.display();
    ensure!(
        !SavedFile::of(board).open,
        "KiCad has opened {shown} in the meantime. Close the board there"
    );
    ensure!(read(board)? == old, "{}", changed_since(board));
    let backup = beside(board, "before.kicad_pcb");
    record::replace(&backup, old).with_context(|| format!("write {}", backup.display()))?;
    record::replace(board, new).with_context(|| format!("write {shown}"))?;
    Ok(backup)
}

/// The text of a board with every edit in it.
pub(crate) fn changed(text: &str, edits: &[Edit]) -> Result<String> {
    // Before anything moves, so that a text goes along with its part.
    let looks = edits.iter().filter_map(|edit| match edit {
        Edit::Restyle { id, look } => Some((id.as_str(), look)),
        _ => None,
    });
    let text = &restyled(text, &looks.collect::<Vec<_>>())?;
    let root = Form::first(text).context("the board file has no content")?;
    let items = items_by_id(text)?;
    let find = |id: &str| {
        let item = items.get(id).copied();
        item.with_context(|| format!("the board has nothing with the id {id}"))
    };
    let numbers: HashMap<String, String> = numbered_nets(&board_sexp(text)?)
        .into_iter()
        .map(|(number, name)| (name, number))
        .collect();
    let forms = root.children(text);
    let last = forms.iter().rev();
    let last = last.clone().find(|form| COPPER.contains(&form.head(text)));
    // New copper stands behind the copper that is there.
    let end = last.or(forms.last()).map_or(root.end - 1, |form| form.end);
    let mut made = Edits::default();
    for edit in edits {
        match edit {
            Edit::Add { copper, free } => {
                let net = numbers.get(&copper.net).cloned();
                let net = net.unwrap_or_else(|| quoted(&copper.net));
                let new = laid_out(&form_of(copper, &net, *free), 1);
                made.insert(end, format!("\n\t{new}"));
            }
            Edit::AddZone { id, zone } => {
                let name = zone.net.as_deref().unwrap_or_default();
                let net = numbers.get(name).cloned();
                let net = net.unwrap_or_else(|| quoted(name));
                let new = laid_out(&zone_form(id, zone, &net), 1);
                made.insert(end, format!("\n\t{new}"));
            }
            Edit::AddPrint { id, print } => {
                let new = laid_out(&print_form(id, print), 1);
                made.insert(end, format!("\n\t{new}"));
            }
            Edit::Restyle { .. } => {}
            Edit::Delete(id) => made.remove(text, find(id)?),
            Edit::Move(motion) => {
                let form = find(&motion.id)?;
                move_to(text, root, form, motion, &mut made)?;
            }
            Edit::Restore(own) => match items.get(&own.id) {
                Some(form) => made.replace(*form, own.data.clone()),
                None => made.insert(end, format!("\n\t{}", own.data)),
            },
        }
    }
    Ok(made.made_in(text))
}

fn move_to(text: &str, root: Form, form: Form, motion: &Motion, made: &mut Edits) -> Result<()> {
    let item = parse_sexp(form.text(text))?;
    let is_back = child_atom(&item, "layer") == Some("B.Cu");
    let [x, y] = motion.at.map(|nm| nm as f64 / 1e6);
    let to = Placement {
        at: Point::new(x, y),
        rotation: motion.rotation,
        back: is_back != motion.flip,
    };
    if child(&item, "barcode").is_some() {
        let angle = child(&item, "at").and_then(|at| atom_at(at, 3)?.parse().ok());
        let turn = to.rotation - angle.unwrap_or(0.0);
        if motion.flip || turn.rem_euclid(360.0) != 0.0 {
            bail!("only KiCad itself turns a part with a barcode");
        }
    }
    move_footprint(text, root, form, to, made)
}

fn form_of(copper: &Copper, net: &str, free: bool) -> String {
    let mm = |nm: i64| mm(nm as f64 / 1e6);
    let id = &copper.id;
    match &copper.form {
        Shape::Track {
            layer,
            width,
            ends: [from, to],
        } => format!(
            "(segment (start {} {}) (end {} {}) (width {}) (layer {}) (net {net}) (uuid \"{id}\"))",
            mm(from[0]),
            mm(from[1]),
            mm(to[0]),
            mm(to[1]),
            mm(*width),
            quoted(layer),
        ),
        Shape::Via {
            at,
            diameter,
            drill,
        } => format!(
            "(via (at {} {}) (size {}) (drill {}) (layers \"F.Cu\" \"B.Cu\"){} (net {net}) (uuid \"{id}\"))",
            mm(at[0]),
            mm(at[1]),
            mm(*diameter),
            mm(*drill),
            if free { " (free yes)" } else { "" },
        ),
    }
}

/// A board with the zones that `kicad-cli` filled in a copy of it, and the nets
/// that it gave the copper there.
pub(crate) fn filled_as_in(text: &str, filled: &str) -> Result<String> {
    let (root, other) = (Form::first(text), Form::first(filled));
    if let (Some(own), Some(now)) = (format_of(text, root), format_of(filled, other)) {
        ensure!(
            own == now,
            "the file has the format {own}, and kicad-cli writes {now}. Save the board once in \
             KiCad, or run `kicad-cli pcb upgrade` on it"
        );
    }
    let mut now = items_by_id(filled)?;
    let mut edits = Edits::default();
    let mut paired = BTreeSet::new();
    for (id, form) in items_by_id(text)? {
        let Some(new) = now.remove(&id) else {
            continue;
        };
        let net = |text: &str, form: Form| {
            let net = form.child(text, "net");
            net.map(|net| parse_sexp(net.text(text))).transpose()
        };
        let is_new = match form.head(text) {
            "zone" => {
                paired.insert(form.start);
                form.text(text) != new.text(filled)
            }
            kind if COPPER.contains(&kind) => net(text, form)? != net(filled, new)?,
            _ => false,
        };
        if is_new {
            edits.replace(form, new.text(filled));
        }
    }
    // Teardrops are zones without an id, and KiCad makes them anew. The pours
    // keep away from the new ones, so none of the old ones may stay.
    let zones = |text: &str, root: Option<Form>| {
        let forms = root.map_or_else(Vec::new, |root| root.children(text));
        let zones = forms.into_iter().filter(|form| form.head(text) == "zone");
        zones.collect::<Vec<_>>()
    };
    let own = zones(text, root);
    let mut made: Vec<&str> = zones(filled, other)
        .into_iter()
        .filter(|zone| match id_of(filled, *zone) {
            Some(id) => now.contains_key(&id),
            None => true,
        })
        .map(|zone| zone.text(filled))
        .collect();
    for zone in own.iter().filter(|zone| !paired.contains(&zone.start)) {
        match made.iter().position(|new| *new == zone.text(text)) {
            Some(same) => drop(made.remove(same)),
            None => edits.remove(text, *zone),
        }
    }
    let last = own.last().copied();
    let last = last.or_else(|| root?.children(text).last().copied());
    if let Some(last) = last {
        for zone in made {
            edits.insert(last.end, format!("\n\t{zone}"));
        }
    }
    Ok(edits.made_in(text))
}

fn format_of(text: &str, root: Option<Form>) -> Option<f64> {
    let version = root?.child(text, "version")?;
    version.numbers(text).first().copied()
}

/// The things of a board that have an id.
pub(crate) fn items_by_id(text: &str) -> Result<HashMap<String, Form>> {
    let root = Form::first(text).context("the board file has no content")?;
    let mut items = HashMap::new();
    for form in root.children(text) {
        items.extend(id_of(text, form).map(|id| (id, form)));
    }
    Ok(items)
}

pub(crate) fn id_of(text: &str, form: Form) -> Option<String> {
    let id = form.child(text, "uuid");
    let id = id.or_else(|| form.child(text, "tstamp"))?;
    let id = parse_sexp(id.text(text)).ok()?;
    atom_at(&id, 1).map(str::to_string)
}

/// The names of the nets by their numbers, which files before KiCad 10 have.
fn numbered_nets(board: &SExpr) -> HashMap<String, String> {
    let nets = children(board).iter();
    let nets = nets.filter(|item| head(item) == Some("net"));
    nets.filter_map(|net| Some((atom_at(net, 1)?.into(), atom_at(net, 2)?.into())))
        .collect()
}

/// `(net 1 "GND")` names a net, and so does `(net "GND")`, but not `(net 1)`
/// beside a list of nets.
fn net_names(item: &SExpr, names: &mut BTreeSet<String>) {
    let numbered = numbered_nets(item);
    if !numbered.is_empty() {
        names.extend(numbered.into_values());
        return;
    }
    for part in children(item) {
        match (head(part), atom_at(part, 1)) {
            (Some("net"), Some(name)) => drop(names.insert(name.to_string())),
            (Some("footprint" | "pad" | "zone" | "segment" | "arc" | "via"), _) => {
                net_names(part, names);
            }
            _ => {}
        }
    }
}

/// A straight track, or a via through the whole board.
fn copper_of(item: &SExpr, names: &HashMap<String, String>) -> Option<Copper> {
    let nm = |mm: f64| (mm * 1e6).round() as i64;
    let point = |name| xy_child(item, name).map(|at| [nm(at.x), nm(at.y)]);
    let form = match head(item)? {
        "segment" => Shape::Track {
            layer: child_atom(item, "layer")?.to_string(),
            width: nm(child_number(item, "width")?),
            ends: [point("start")?, point("end")?],
        },
        "via" => {
            let kind = atom_at(item, 1);
            if matches!(kind, Some("blind" | "buried" | "micro")) {
                return None;
            }
            let size = size_of(item).map(|(size, _)| size);
            Shape::Via {
                at: point("at")?,
                diameter: nm(size.or_else(|| child_number(item, "size"))?),
                drill: nm(child_number(item, "drill")?),
            }
        }
        _ => return None,
    };
    let net = child_atom(item, "net").unwrap_or_default();
    Some(Copper {
        id: item_id(item)?.to_string(),
        net: names.get(net).cloned().unwrap_or_else(|| net.to_string()),
        form,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use pcbcraft_domain::geometry::{polygon, IslandRule, PadLink, Pour};

    use super::*;
    use crate::scratch::ScratchDir;

    const BOARD: &str = "(kicad_pcb
\t(version 20260206)
\t(layers
\t\t(0 \"F.Cu\" signal)
\t\t(2 \"B.Cu\" signal)
\t)
\t(footprint \"R\"
\t\t(locked yes)
\t\t(layer \"F.Cu\")
\t\t(uuid \"part\")
\t\t(at 10 20 90)
\t\t(property \"Reference\" \"R1\"
\t\t\t(at 0 -2 90)
\t\t\t(layer \"F.SilkS\")
\t\t)
\t\t(pad \"1\" smd rect
\t\t\t(at -1 0 90)
\t\t\t(size 1 2)
\t\t\t(layers \"F.Cu\")
\t\t\t(net \"SDA\")
\t\t)
\t\t(point
\t\t\t(at 11 20)
\t\t)
\t)
\t(segment
\t\t(start 1 2)
\t\t(end 3.5 2)
\t\t(width 0.2)
\t\t(layer \"F.Cu\")
\t\t(net \"GND\")
\t\t(uuid \"track\")
\t)
\t(via blind
\t\t(at 9 9)
\t\t(size 0.6)
\t\t(drill 0.3)
\t\t(layers \"F.Cu\" \"In1.Cu\")
\t\t(net \"GND\")
\t\t(uuid \"blind\")
\t)
\t(zone
\t\t(net \"GND\")
\t\t(layer \"B.Cu\")
\t\t(uuid \"pour\")
\t\t(polygon
\t\t\t(pts
\t\t\t\t(xy 0 0) (xy 9 0) (xy 9 9)
\t\t\t)
\t\t)
\t)
)
";

    fn closed(dir: &ScratchDir) -> ClosedBoard {
        let board = dir.join("radio.kicad_pcb");
        if !board.exists() {
            fs::write(&board, BOARD).unwrap();
        }
        ClosedBoard::open(&KiCad::from_env(), &board).unwrap()
    }

    fn via() -> Copper {
        Copper {
            id: "new".into(),
            net: "GND".into(),
            form: Shape::Via {
                at: [3_500_000, 2_000_000],
                diameter: 600_000,
                drill: 300_000,
            },
        }
    }

    #[test]
    fn a_file_answers_what_kicad_would() {
        let dir = ScratchDir::new("closed-board");
        let mut board = closed(&dir);
        assert!(!board.is_in_kicad());
        assert_eq!(board.nets().unwrap(), ["GND", "SDA"]);
        let copper = board.copper().unwrap();
        assert_eq!(copper.len(), 1, "the blind via is none of them");
        let Shape::Track { ends, width, .. } = &copper[0].form else {
            panic!("it is a track");
        };
        assert_eq!((ends[1], *width), ([3_500_000, 2_000_000], 200_000));
        let parts = board.parts().unwrap();
        assert_eq!(
            (parts[0].id.as_str(), parts[0].reference.as_str()),
            ("part", "R1")
        );
        assert!(parts[0].locked && !parts[0].back);
        // Files before KiCad 10 number their nets.
        let old = BOARD
            .replace(
                "\t(layers\n\t\t(0",
                "\t(net 0 \"\")\n\t(net 1 \"GND\")\n\t(net 2 \"NC\")\n\t(layers\n\t\t(0",
            )
            .replace("(net \"GND\")", "(net 1)");
        board.text = changed(
            &old,
            &[Edit::Add {
                copper: via(),
                free: false,
            }],
        )
        .unwrap();
        assert_eq!(board.nets().unwrap(), ["GND", "NC"]);
        assert!(
            board.text.contains("(net 1)\n\t\t(uuid \"new\")"),
            "{}",
            board.text
        );
        assert!(board.copper().unwrap().contains(&via()));
    }

    #[test]
    fn a_change_leaves_the_rest_letter_by_letter() {
        let new = "\n\t(via
\t\t(at 3.5 2)
\t\t(size 0.6)
\t\t(drill 0.3)
\t\t(layers \"F.Cu\" \"B.Cu\")
\t\t(free yes)
\t\t(net \"GND\")
\t\t(uuid \"new\")
\t)";
        let edits = [
            Edit::Add {
                copper: via(),
                free: true,
            },
            Edit::Delete("track".into()),
        ];
        let text = changed(BOARD, &edits).unwrap();
        let from = BOARD.find("\n\t(segment").unwrap();
        let to = BOARD.find("\n\t(via").unwrap();
        let zone = BOARD.find("\n\t(zone").unwrap();
        let expected = [&BOARD[..from], &BOARD[to..zone], new, &BOARD[zone..]].concat();
        assert_eq!(text, expected);
        assert!(changed(BOARD, &[Edit::Delete("none".into())]).is_err());
    }

    #[test]
    fn a_zone_is_added_and_leaves_no_trace_when_it_goes() {
        let corners = [(0.0, 0.0), (9.0, 0.0), (9.0, 9.5)].map(|(x, y)| Point::new(x, y));
        let zone = Box::new(Pour {
            id: String::new(),
            name: String::new(),
            net: Some("GND".into()),
            layers: vec!["F.Cu".into()],
            outline: polygon(&corners),
            holes: Vec::new(),
            priority: 1,
            gap_mm: 0.2,
            min_width_mm: 0.25,
            pads: PadLink::Thermal,
            thermal_gap_mm: 0.5,
            bridge_mm: 0.5,
            islands: IslandRule::Remove,
        });
        let id = "new".to_string();
        let dir = ScratchDir::new("closed-zone");
        let mut board = closed(&dir);
        board
            .change(
                "zone",
                &[Edit::AddZone {
                    id: id.clone(),
                    zone,
                }],
            )
            .unwrap();
        for part in [
            "\n\t(zone\n\t\t(net \"GND\")\n\t\t(layer \"F.Cu\")\n\t\t(uuid \"new\")",
            "(xy 0 0) (xy 9 0) (xy 9 9.5)\n",
        ] {
            assert!(board.text.contains(part), "{part}\n{}", board.text);
        }
        let own = board.originals(std::slice::from_ref(&id)).unwrap();
        // Filled, it is still the same zone.
        let filled = "(fill yes\n\t\t\t(thermal_gap";
        board.text = board.text.replacen("(fill\n\t\t\t(thermal_gap", filled, 1);
        assert!(board.text.contains(filled) && board.altered(&own).unwrap().is_empty());
        board.text = board.text.replacen("(priority 1)", "(priority 2)", 1);
        assert_eq!(board.altered(&own).unwrap(), std::slice::from_ref(&id));
        board.change("back", &[Edit::Delete(id)]).unwrap();
        assert_eq!(board.text, BOARD);
    }

    #[test]
    fn a_part_moves_and_is_put_back() {
        let dir = ScratchDir::new("closed-move");
        let mut board = closed(&dir);
        let ids = ["part".to_string()];
        let before = board.originals(&ids).unwrap();
        let motion = Motion {
            id: "part".into(),
            at: [12_000_000, 20_000_000],
            rotation: 180.0,
            flip: false,
        };
        board.change("move", &[Edit::Move(motion)]).unwrap();
        for part in ["(at 12 20 180)", "(at -1 0 180)", "(at 12 19)"] {
            assert!(board.text.contains(part), "{part}\n{}", board.text);
        }
        assert_eq!(board.altered(&before).unwrap(), ids);
        let back = Edit::Restore(before[0].clone());
        board.change("back", &[back]).unwrap();
        assert!(board.altered(&before).unwrap().is_empty());
        assert_eq!(board.text, BOARD);
        board.undo().unwrap();
        assert_ne!(board.text, BOARD);
    }

    #[test]
    fn what_is_not_saved_waits_for_the_next_call() {
        let dir = ScratchDir::new("closed-wait");
        let add = [Edit::Add {
            copper: via(),
            free: false,
        }];
        let path = dir.join("radio.kicad_pcb");
        closed(&dir).change("via", &add).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), BOARD);
        let mut board = closed(&dir);
        assert!(board.copper().unwrap().contains(&via()));
        // KiCad has it now.
        let lock = dir.join("~radio.kicad_pcb.lck");
        fs::write(&lock, "{}").unwrap();
        assert!(board.save().unwrap_err().to_string().contains("Close"));
        fs::remove_file(lock).unwrap();
        board.save().unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("\"new\""));
        let backup = board.backup().unwrap();
        assert_eq!(fs::read_to_string(backup).unwrap(), BOARD);
        forget(&path).unwrap();

        // Somebody writes the file while a change waits.
        fs::write(&path, BOARD).unwrap();
        let mut board = closed(&dir);
        board.change("via", &add).unwrap();
        let other = BOARD.replace("0.2", "0.3");
        fs::write(&path, &other).unwrap();
        let refused = board.save().unwrap_err().to_string();
        assert!(refused.contains("changed in the meantime"), "{refused}");
        assert_eq!(closed(&dir).text, other, "the change is gone");
        assert_eq!(fs::read_to_string(&path).unwrap(), other);
    }

    #[cfg(unix)]
    #[test]
    fn a_board_of_kicad_9_is_refused_before_anything_is_done() {
        let dir = ScratchDir::new("closed-old");
        let board = dir.join("radio.kicad_pcb");
        fs::write(&board, BOARD.replace("20260206", "20241229")).unwrap();
        let bin = dir.join("kicad-cli");
        let open = |version: &str| {
            crate::scratch::write_program(&bin, &format!("#!/bin/sh\necho {version}\n"));
            let cli = crate::KiCadCli::at(bin.clone());
            ClosedBoard::open(&KiCad { cli }, &board).map(|_| ())
        };
        open("9.0.4").unwrap();
        let refused = open("10.0.8").unwrap_err().to_string();
        assert!(refused.contains("pcb upgrade"), "{refused}");
    }

    #[test]
    fn only_the_zones_come_from_the_filled_copy() {
        let filled = BOARD
            .replace("\t\t(polygon", "\t\t(fill yes)\n\t\t(polygon")
            .replace("(width 0.2)", "(width 0.20)")
            .replace("(at 10 20 90)", "(at 10.0 20 90)");
        let text = filled_as_in(BOARD, &filled).unwrap();
        let expected = BOARD.replace("\t\t(polygon", "\t\t(fill yes)\n\t\t(polygon");
        assert_eq!(text, expected);
        // Teardrops have no id. The ones of the copy replace those of the board.
        let teardrop =
            |at: u8| format!("\n\t(zone\n\t\t(attr (teardrop (type padvia)))\n\t\t(at {at})\n\t)");
        let with = |drops: &[u8]| {
            let drops: String = drops.iter().map(|at| teardrop(*at)).collect();
            format!(
                "{}{drops}\n)\n",
                BOARD.trim_end().strip_suffix(')').unwrap().trim_end()
            )
        };
        for (own, new) in [(&[1, 2][..], &[2, 3][..]), (&[], &[1]), (&[1], &[])] {
            assert_eq!(filled_as_in(&with(own), &with(new)).unwrap(), with(new));
        }
        // Copper that KiCad gave another net is taken over, to be seen.
        let other = BOARD.replacen("(net \"GND\")", "(net \"SDA\")", 1);
        assert_eq!(filled_as_in(BOARD, &other).unwrap(), other);
        let newer = BOARD.replace("20260206", "20270101");
        let refused = filled_as_in(BOARD, &newer).unwrap_err().to_string();
        assert!(refused.contains("pcb upgrade"), "{refused}");
    }
}
