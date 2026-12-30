//! What an open board has that its file does not have, and what KiCad's DRC
//! says about a board that is only a text.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_application::ports::{Edit, Motion, OpenBoard, SavedBoard, SavedState};
use pcbcraft_domain::geometry::{rotate_point, BoardGeometry, OwnRules, Point};
use pcbcraft_domain::validate::Violation;

use crate::board_text::{board_sexp, moved};
use crate::closed_board::ClosedBoard;
use crate::draft::uuids_within;
use crate::fabrication::{KiCad, Zones};
use crate::geometry::parse_board;
use crate::net::{atom_at, children, head, parse_sexp, SExpr};
use crate::own_rules::project_with;
use crate::saved::SavedFile;
use crate::scratch::{copy_library_tables, ScratchDir};
use crate::sexp_util::{child, child_atom, gets_id, item_id as uuid};

impl SavedBoard for KiCad {
    fn locked(&self, board: &Path) -> bool {
        SavedFile::of(board).open
    }

    fn open(&self, board: &Path) -> Result<Box<dyn OpenBoard>> {
        Ok(Box::new(ClosedBoard::open(self, board)?))
    }

    fn open_with(&self, board: &Path, old: &str, text: String) -> Result<Box<dyn OpenBoard>> {
        Ok(Box::new(ClosedBoard::open_with(self, board, old, text)?))
    }

    fn compare(&self, board: &Path, open: &str) -> Result<SavedState> {
        let saved = std::fs::read_to_string(board).map_err(anyhow::Error::from);
        let saved = saved.and_then(|text| tree_of(&text));
        let saved = saved.with_context(|| format!("read {}", board.display()))?;
        let open = read(open)?;
        let differences = differences(&saved, &open, |_| false);
        let format = |board| child(board, "version").and_then(|version| atom_at(version, 1));
        Ok(if differences.is_empty() {
            SavedState::Same
        } else {
            match (format(&saved), format(&open)) {
                (Some(file), Some(kicad)) if file < kicad => SavedState::OlderFormat(file.into()),
                _ => SavedState::Unsaved(differences),
            }
        })
    }

    fn differences(&self, one: &str, other: &str) -> Result<Vec<String>> {
        Ok(differences(&read(one)?, &read(other)?, |_| false))
    }

    fn side_effects(&self, before: &str, after: &str, edits: &[Edit]) -> Result<Vec<String>> {
        let (mut before, mut after) = (read(before)?, read(after)?);
        let restyled = edits
            .iter()
            .filter(|edit| matches!(edit, Edit::Restyle { .. }));
        let restyled: HashSet<&str> = restyled.map(Edit::id).collect();
        for board in [&mut before, &mut after] {
            leave_out_texts(board, &restyled);
        }
        let ids: HashSet<&str> = edits.iter().map(Edit::id).collect();
        let mut found = differences(&before, &after, |item| {
            uuid(item).is_some_and(|id| ids.contains(id))
        });
        for edit in edits {
            let item = |board| {
                let mut items = children(board).iter();
                items.find(|item| uuid(item) == Some(edit.id()))
            };
            match (edit, item(&before), item(&after)) {
                (Edit::Move(motion), Some(before), Some(after)) => {
                    found.extend(distorted(before, after, motion));
                }
                (Edit::Move(_), gone, _) => {
                    found.push(gone.map_or_else(|| "a footprint".into(), name_of));
                }
                (Edit::Delete(_), _, Some(left)) => found.push(name_of(left)),
                _ => {}
            }
        }
        Ok(found)
    }

    fn ids_within(&self, text: &str, id: &str) -> Result<Vec<String>> {
        Ok(uuids_within(text, id))
    }

    fn geometry(&self, text: &str) -> Result<BoardGeometry> {
        parse_board(text).context("read a board that KiCad had open")
    }

    fn drc(&self, board: &Path, text: &str, refill: bool) -> Result<Vec<Violation>> {
        let zones = if refill {
            Zones::Refill
        } else {
            Zones::AsFilled
        };
        Ok(self
            .drc_of_copy(board, text, zones, &OwnRules::default())?
            .0)
    }
}

impl KiCad {
    /// The DRC of a text under the rules beside `board`, but for those in
    /// `own`, and the text of the copy afterwards.
    pub(crate) fn drc_of_copy(
        &self,
        board: &Path,
        text: &str,
        zones: Zones,
        own: &OwnRules,
    ) -> Result<(Vec<Violation>, String)> {
        let dir = ScratchDir::new("drc-copy");
        let copy = dir.join("board.kicad_pcb");
        std::fs::write(&copy, text)?;
        // The rules KiCad applies are in the files beside the board.
        for extension in ["kicad_pro", "kicad_dru"] {
            let rules = board.with_extension(extension);
            if rules.is_file() {
                std::fs::copy(&rules, copy.with_extension(extension))
                    .with_context(|| format!("copy {}", rules.display()))?;
            }
        }
        if !own.is_empty() {
            let project = copy.with_extension("kicad_pro");
            let text =
                std::fs::read_to_string(&project).context("the board has no project file")?;
            std::fs::write(&project, project_with(&text, own)?)?;
        }
        // It compares the footprints with those of the libraries.
        copy_library_tables(board.parent().unwrap_or(Path::new("")), &dir)?;
        let found = self.run_drc(&copy, zones, true)?;
        Ok((found, std::fs::read_to_string(&copy)?))
    }
}

/// Takes texts with these ids out of the footprints that have them.
fn leave_out_texts(board: &mut SExpr, ids: &HashSet<&str>) {
    let SExpr::List(items) = board else {
        return;
    };
    let parts = items
        .iter_mut()
        .filter(|item| head(item) == Some("footprint"));
    for part in parts.filter(|_| !ids.is_empty()) {
        if let SExpr::List(children) = part {
            children.retain(|child| !uuid(child).is_some_and(|id| ids.contains(id)));
        }
    }
}

fn read(text: &str) -> Result<SExpr> {
    tree_of(text).context("read a board that was open in KiCad")
}

fn tree_of(text: &str) -> Result<SExpr> {
    let mut board = board_sexp(text)?;
    settle(&mut board);
    Ok(board)
}

/// Whether the texts of two items of boards say the same.
pub(crate) fn is_same_item(one: &str, other: &str) -> Result<bool> {
    let settled = |text: &str| -> Result<String> {
        let mut item = parse_sexp(text)?;
        settle(&mut item);
        let mut out = String::new();
        write(&item, &mut out);
        Ok(out)
    };
    Ok(one == other || settled(one)? == settled(other)?)
}

/// Brings what can be said in several ways to one of them.
fn settle(item: &mut SExpr) {
    order_corners(item);
    settle_angles(item);
    settle_lists(item);
}

/// The members of a group in order, and the pads of a net tie as `"1, 2"`.
/// KiCad writes them so, whatever the file had.
fn settle_lists(item: &mut SExpr) {
    let kind = head(item).unwrap_or_default().to_string();
    let SExpr::List(parts) = item else {
        return;
    };
    match kind.as_str() {
        "members" => parts[1..].sort_by_cached_key(|member| match member {
            SExpr::Atom(id) => id.clone(),
            SExpr::List(_) => String::new(),
        }),
        "net_tie_pad_groups" => {
            for group in &mut parts[1..] {
                if let SExpr::Atom(pads) = group {
                    *pads = pads
                        .split(',')
                        .map(str::trim)
                        .collect::<Vec<_>>()
                        .join(", ");
                }
            }
        }
        _ => parts.iter_mut().for_each(settle_lists),
    }
}

/// Every angle from 0 up to 360, and none that is 0. KiCad's API answers 270
/// for a text that the file has at -90.
fn settle_angles(item: &mut SExpr) {
    let angle = match head(item) {
        Some("at") => Some(3),
        Some("rotate" | "angle") => Some(1),
        _ => None,
    };
    let SExpr::List(parts) = item else {
        return;
    };
    let Some(at) = angle else {
        return parts.iter_mut().for_each(settle_angles);
    };
    let known = parts.get(at).and_then(|own| match own {
        SExpr::Atom(text) => text.parse::<f64>().ok(),
        SExpr::List(_) => None,
    });
    match known.map(|angle| (angle, angle.rem_euclid(360.0))) {
        Some((_, 0.0)) if parts.len() == at + 1 && at > 1 => {
            parts.pop();
        }
        Some((angle, settled)) if settled != angle => {
            parts[at] = SExpr::Atom(settled.to_string());
        }
        _ => {}
    }
}

/// Every rectangle from its least corner to its greatest. KiCad 11 can name
/// the corners the other way round when it takes a footprint from its API. And
/// in a footprint that is slanted, KiCad makes a polygon of it.
fn order_corners(item: &mut SExpr) {
    if let Some(rectangle) = rectangle_of(item) {
        *item = rectangle;
    }
    let rectangle = matches!(head(item), Some("fp_rect" | "gr_rect"));
    let SExpr::List(parts) = item else {
        return;
    };
    parts.iter_mut().for_each(order_corners);
    if !rectangle {
        return;
    }
    let mut corners = parts.iter_mut().filter_map(|part| match head(part) {
        Some("start" | "end") => match part {
            SExpr::List(corner) if corner.len() == 3 => Some(corner),
            _ => None,
        },
        _ => None,
    });
    if let (Some(one), Some(other)) = (corners.next(), corners.next()) {
        for (a, b) in one.iter_mut().zip(other).skip(1) {
            let number = |atom: &SExpr| match atom {
                SExpr::Atom(text) => text.parse::<f64>().unwrap_or_default(),
                SExpr::List(_) => 0.0,
            };
            if number(a) > number(b) {
                std::mem::swap(a, b);
            }
        }
    }
}

/// `(fp_poly (pts ...) ...)` as `(fp_rect (start ...) (end ...) ...)`, when it
/// goes around a rectangle that is straight in its footprint.
fn rectangle_of(polygon: &SExpr) -> Option<SExpr> {
    if head(polygon) != Some("fp_poly") {
        return None;
    }
    let outline = child(polygon, "pts")?;
    let corners = without_repeats(outline, children(outline));
    let corners: Vec<Vec<f64>> = corners.into_iter().skip(1).map(numbers).collect();
    let [a, b, c, d] = &corners[..] else {
        return None;
    };
    let is_corner = |own: &&Vec<f64>| own.len() == 2;
    let around = |[a, b, c, d]: [&Vec<f64>; 4]| {
        near(a[1], b[1]) && near(b[0], c[0]) && near(c[1], d[1]) && near(d[0], a[0])
    };
    let is_straight =
        [a, b, c, d].iter().all(is_corner) && (around([a, b, c, d]) || around([b, c, d, a]));
    if !is_straight {
        return None;
    }
    let word = |text: &str| SExpr::Atom(text.into());
    let place = |name: &str, corner: &[f64]| {
        let numbers = corner.iter().map(|own| word(&own.to_string()));
        SExpr::List([word(name)].into_iter().chain(numbers).collect())
    };
    let mut parts = vec![word("fp_rect"), place("start", a), place("end", c)];
    let rest = children(polygon).iter().skip(1);
    parts.extend(rest.filter(|part| head(part) != Some("pts")).cloned());
    Some(SExpr::List(parts))
}

/// The items only one of two boards has, or has more often, each kind of name
/// once. One that both have in another way says what changed first.
fn differences(one: &SExpr, other: &SExpr, skip: impl Fn(&SExpr) -> bool) -> Vec<String> {
    let uneven = uneven(one, other, skip);
    let mut names: Vec<String> = Vec::new();
    for (count, item) in &uneven {
        let twin = uuid(item).and_then(|id| {
            let mut others = uneven
                .iter()
                .filter(|(other, _)| (*other > 0) != (*count > 0));
            others.find(|(_, other)| uuid(other) == Some(id))
        });
        match twin {
            None => names.push(name_of(item)),
            // The one from the first board speaks for both.
            Some((_, twin)) if *count > 0 => {
                let change = change_between(item, twin);
                names.push(match change {
                    Some(change) => format!("{} ({change})", name_of(item)),
                    None => name_of(item),
                });
            }
            Some(_) => {}
        }
    }
    names.sort_unstable();
    names.dedup();
    names
}

/// How often more the first of two boards has an item. What both have as often
/// is left out.
fn uneven<'a>(
    one: &'a SExpr,
    other: &'a SExpr,
    skip: impl Fn(&SExpr) -> bool,
) -> Vec<(i64, &'a SExpr)> {
    let mut counted: BTreeMap<String, (i64, &SExpr)> = BTreeMap::new();
    for (board, step) in [(one, 1), (other, -1)] {
        let items = children(board).iter();
        for item in items.filter(|item| !derived(item) && !skip(item)) {
            let mut text = String::new();
            write(item, &mut text);
            counted.entry(text).or_insert((0, item)).0 += step;
        }
    }
    let uneven = counted.into_values().filter(|(count, _)| *count != 0);
    uneven.collect()
}

/// The first thing that differs in an item: `Reference: at 0 1 90 → 0 1 0`,
/// `pad 2: size 1 1 → 1 2`, or `without model`.
fn change_between(one: &SExpr, other: &SExpr) -> Option<String> {
    let text = |item: &SExpr| {
        let mut text = String::new();
        write(item, &mut text);
        text
    };
    let is_plain = |item: &SExpr| {
        let words = children(item).iter();
        words.skip(1).all(|word| matches!(word, SExpr::Atom(_)))
    };
    if is_plain(one) && is_plain(other) {
        let (one, other) = (words(one), words(other));
        return Some(format!("{} → {}", one.join(" "), other.get(1..)?.join(" ")));
    }
    let (has, had) = (parts_by_name(other), parts_by_name(one));
    for (name, part) in &had {
        let Some(now) = has.get(name) else {
            return Some(format!("without {}", name.0));
        };
        if text(part) != text(now) {
            let change = change_between(part, now)?;
            return Some(if is_plain(part) {
                change
            } else {
                format!("{}: {change}", name.0)
            });
        }
    }
    let new = has.keys().find(|name| !had.contains_key(name));
    if let Some(new) = new {
        return Some(format!("with a {}", new.0));
    }
    let (one, other) = (words(one), words(other));
    let same = one.iter().zip(&other).take_while(|(a, b)| a == b).count();
    let (one, other) = (one[same..].join(" "), other[same..].join(" "));
    (one != other).then(|| format!("{one} → {other}"))
}

/// Its atoms, the name of its kind first.
fn words(item: &SExpr) -> Vec<&str> {
    let words = children(item).iter().filter_map(|word| match word {
        SExpr::Atom(word) => Some(word.as_str()),
        SExpr::List(_) => None,
    });
    words.collect()
}

/// The parts of an item, each by its name and its place among those of the
/// same name. Derived ones do not count.
fn parts_by_name(item: &SExpr) -> BTreeMap<(String, usize), &SExpr> {
    let mut named: BTreeMap<(String, usize), &SExpr> = BTreeMap::new();
    for part in children(item).iter().filter(|part| !derived(part)) {
        let Some(kind) = head(part) else {
            continue;
        };
        let name = match kind {
            "property" => atom_at(part, 1).unwrap_or(kind).to_string(),
            "pad" => format!("pad {}", atom_at(part, 1).unwrap_or_default()),
            kind => kind.to_string(),
        };
        let place = (0..).find(|place| !named.contains_key(&(name.clone(), *place)));
        named.insert((name, place.unwrap_or_default()), part);
    }
    named
}

/// What KiCad writes about itself, and what it makes anew from the rest: the
/// filled areas of a zone, and teardrops, which are zones with a mark.
fn derived(item: &SExpr) -> bool {
    match head(item) {
        Some("version" | "generator" | "generator_version" | "filled_polygon") => true,
        Some("zone") => child(item, "attr").is_some_and(|marks| child(marks, "teardrop").is_some()),
        _ => false,
    }
}

/// The item in one line, however KiCad laid it out.
fn write(item: &SExpr, out: &mut String) {
    match item {
        SExpr::Atom(text) => {
            out.push('"');
            out.push_str(text);
            out.push('"');
        }
        SExpr::List(parts) => {
            out.push('(');
            let parts = without_repeats(item, parts);
            let parts = parts.into_iter().filter(|part| !derived(part));
            if head(item) == Some("footprint") {
                // KiCad sorts the lines of a footprint by their first points.
                let mut texts: Vec<String> = parts
                    .map(|part| {
                        let mut text = String::new();
                        write_part(item, part, &mut text);
                        text
                    })
                    .collect();
                texts.sort_unstable();
                out.extend(texts);
            } else {
                parts.for_each(|part| write_part(item, part, out));
            }
            out.push(')');
        }
    }
}

fn write_part(item: &SExpr, part: &SExpr, out: &mut String) {
    match (head(item), head(part)) {
        // `(fill yes ...)` only says that the zone is filled now.
        (Some("zone"), Some("fill")) => {
            let settings = children(part).iter();
            settings
                .filter(|setting| matches!(setting, SExpr::List(_)))
                .for_each(|setting| write(setting, out));
        }
        // KiCad gives the fields of a footprint new ids when it undoes a
        // change of it.
        (Some("property"), Some("uuid" | "tstamp")) => {}
        _ => write(part, out),
    }
}

/// The parts of an item without the corners that a polygon lists twice. KiCad
/// drops them when it takes a footprint from its API.
fn without_repeats<'a>(item: &SExpr, parts: &'a [SExpr]) -> Vec<&'a SExpr> {
    let mut parts: Vec<&SExpr> = parts.iter().collect();
    if head(item) == Some("pts") {
        parts.dedup();
        if parts.len() > 2 && parts.last() == parts.get(1) {
            parts.pop();
        }
    }
    parts
}

/// `footprint R12`, `track of GND on F.Cu`.
fn name_of(item: &SExpr) -> String {
    let word = |name: &str| child(item, name).and_then(|child| atom_at(child, 1));
    let kind = head(item).unwrap_or("item");
    let what = match kind {
        "footprint" => {
            let reference = children(item).iter().find_map(|part| {
                let named =
                    atom_at(part, 1).is_some_and(|name| matches!(name, "Reference" | "reference"));
                named.then(|| atom_at(part, 2)).flatten()
            });
            return format!("footprint {}", reference.unwrap_or_default());
        }
        "segment" | "arc" => "track",
        "gr_text" | "gr_text_box" | "fp_text" | "fp_text_box" | "property" => "text",
        "setup" => "board setup",
        kind if kind.starts_with("gr_") || kind.starts_with("fp_") => "drawing",
        kind => kind,
    };
    let mut name = what.to_string();
    if let Some(net) = word("net").filter(|net| !net.is_empty()) {
        name.push_str(&format!(" of {net}"));
    }
    // A via is on all layers.
    if kind != "via" {
        if let Some(layer) = word("layer").or_else(|| word("layers")) {
            name.push_str(&format!(" on {layer}"));
        }
    }
    name
}

/// What is wrong with a footprint that was only to be moved.
///
/// KiCad writes the places in a footprint relative to it. Only the angles, the
/// corners of areas, and reference points are written as they are on the
/// board. So apart from those a moved footprint reads as before.
///
/// One that goes to the other face is turned over by KiCad itself. What can
/// get lost then is what KiCad's messages do not have.
fn distorted(before: &SExpr, after: &SExpr, motion: &Motion) -> Vec<String> {
    let from = child(before, "at").map(numbers).unwrap_or_default();
    let [x, y, angle] = [0, 1, 2].map(|index| from.get(index).copied().unwrap_or_default());
    let to = motion.at.map(|nm| nm as f64 / 1e6);
    let shift = Shift {
        from: Point::new(x, y),
        to: Point::new(to[0], to[1]),
        turn: motion.rotation - angle,
    };
    let fits = |one: &SExpr, other: &SExpr| match (one, other) {
        (SExpr::List(_), SExpr::List(_)) => {
            let is_turned_over = motion.flip && head(one).is_some_and(gets_id);
            if is_turned_over {
                head(one) == head(other)
            } else {
                shift.fits(one, other)
            }
        }
        _ => one == other,
    };
    let parts = |footprint| -> Vec<&SExpr> {
        let parts = children(footprint).iter();
        let own = |part: &&SExpr| {
            derived(part)
                || head(part) == Some("at")
                || (motion.flip && head(part) == Some("layer"))
        };
        parts.filter(|part| !own(part)).collect()
    };
    let mut now = parts(after);
    let mut wrong: Vec<String> = Vec::new();
    for part in parts(before) {
        // Many libraries have no ids, and so have parts that came from them.
        let id = uuid(part);
        let twin = now
            .iter()
            .position(|other| uuid(other) == id && (id.is_some() || fits(part, other)));
        let twin = twin.map(|twin| now.remove(twin));
        if !twin.is_some_and(|twin| fits(part, twin)) {
            wrong.push(name_of(part));
        }
    }
    wrong.extend(now.into_iter().map(name_of));
    wrong.sort_unstable();
    wrong.dedup();
    let name = name_of(before);
    for what in &mut wrong {
        what.push_str(&format!(" in {name}"));
    }
    let there = child(after, "at")
        .is_some_and(|at| same_place(&[to[0], to[1], motion.rotation], &numbers(at), 0.0));
    let turned = child_atom(before, "layer") != child_atom(after, "layer");
    if !there || turned != motion.flip {
        wrong.push(name);
    }
    wrong
}

/// The way of a footprint across the board, in millimetres and degrees.
struct Shift {
    from: Point,
    to: Point,
    turn: f64,
}

impl Shift {
    /// Whether an item in the footprint went along and is otherwise the same.
    fn fits(&self, before: &SExpr, after: &SExpr) -> bool {
        let (before, turn) = match head(before) {
            // It has no angle.
            Some("point") => (self.moved(before), 0.0),
            _ => (before.clone(), self.turn),
        };
        let place = |item| child(item, "at").map(numbers).unwrap_or_default();
        let (from, to) = (place(&before), place(after));
        // A text that would be upside down is turned over.
        let text = matches!(head(&before), Some("property" | "fp_text"));
        let over = text && same_place(&from, &to, turn + 180.0);
        if !over && !same_place(&from, &to, turn) {
            return false;
        }
        let parts = |item| -> Vec<&SExpr> {
            let parts = children(item).iter();
            parts
                .filter(|part| !derived(part) && head(part) != Some("at"))
                .collect()
        };
        let (one, other) = (parts(&before), parts(after));
        one.len() == other.len()
            && one.iter().zip(other).all(|(one, other)| match head(one) {
                Some("effects") if over => alike(&turned_over(one), other),
                Some("polygon") => alike(&self.moved(one), other),
                // The outlines of a text in a font of the system. KiCad draws
                // them anew, with as many corners when it is the same font.
                Some("render_cache") => corners(one) == corners(other),
                _ => alike(one, other),
            })
    }

    /// The corners of an area, or a point, at their new place on the board.
    fn moved(&self, item: &SExpr) -> SExpr {
        moved(item, &|corner| {
            let own = Point::new(corner.x - self.from.x, corner.y - self.from.y);
            rotate_point(own, self.to, -self.turn)
        })
    }
}

fn corners(item: &SExpr) -> usize {
    let own = usize::from(head(item) == Some("xy"));
    own + children(item).iter().map(corners).sum::<usize>()
}

/// The effects of a text aligned to the other side.
fn turned_over(item: &SExpr) -> SExpr {
    match item {
        SExpr::List(parts) => SExpr::List(parts.iter().map(turned_over).collect()),
        SExpr::Atom(word) => SExpr::Atom(match word.as_str() {
            "left" => "right".into(),
            "right" => "left".into(),
            "top" => "bottom".into(),
            "bottom" => "top".into(),
            _ => word.clone(),
        }),
    }
}

/// Whether `(at x y angle)` says the same place, and an angle that is `turn`
/// more. Without an angle it is zero.
fn same_place(from: &[f64], to: &[f64], turn: f64) -> bool {
    let angle = |at: &[f64]| at.get(2).copied().unwrap_or_default();
    let rest = (angle(to) - angle(from) - turn).rem_euclid(360.0);
    from.is_empty() == to.is_empty()
        && from.iter().zip(to).take(2).all(|(a, b)| near(*a, *b))
        && (from.is_empty() || rest.min(360.0 - rest) < 1e-4)
}

/// The same but for the last digits of numbers.
fn alike(one: &SExpr, other: &SExpr) -> bool {
    match (one, other) {
        (SExpr::Atom(a), SExpr::Atom(b)) => {
            let number = |word: &str| word.parse::<f64>().ok();
            a == b || matches!((number(a), number(b)), (Some(a), Some(b)) if near(a, b))
        }
        (SExpr::List(_), SExpr::List(_)) => {
            let parts = |item| without_repeats(item, children(item));
            let (one, other) = (parts(one), parts(other));
            one.len() == other.len() && one.iter().zip(other).all(|(a, b)| alike(a, b))
        }
        _ => false,
    }
}

/// Turning by an odd angle rounds each place to a nanometre.
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5
}

fn numbers(item: &SExpr) -> Vec<f64> {
    (1..)
        .map_while(|index| atom_at(item, index)?.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: &str = r#"(kicad_pcb (version 20260206) (generator "pcbnew")
        (footprint "R" (version 20260206) (layer "F.Cu") (at 1 2) (property "Reference" "R1" (uuid "t")))
        (segment (start 0 0) (end 1 0) (width 0.2) (layer "F.Cu") (net "GND") (uuid "a"))
        (gr_poly (pts (xy 0 0)) (fill yes) (layer "F.SilkS"))
        (zone (net "GND") (layer "B.Cu") (fill yes (thermal_gap 0.5)) (filled_polygon (pts (xy 1 1)))))"#;

    #[test]
    fn layout_and_writer_do_not_count_and_an_older_format_is_not_compared() {
        let dir = ScratchDir::new("saved-board");
        let board = dir.join("radio.kicad_pcb");
        let kicad = KiCad::from_env();
        let compare = |saved: &str, open: &str| {
            std::fs::write(&board, saved).unwrap();
            kicad.compare(&board, open).unwrap()
        };
        let plain = BOARD
            .replace("\n        ", "\n\t")
            .replace(" (version 20260206) (layer", " (layer");
        assert_eq!(compare(&plain, BOARD), SavedState::Same);
        let moved = BOARD.replace("(at 1", "(at 3");
        // Without an id nothing says that the two are one.
        let unsaved = SavedState::Unsaved(vec!["footprint R1".into()]);
        assert_eq!(compare(BOARD, &moved), unsaved);
        let older = BOARD.replace("20260206", "20240108");
        assert_eq!(compare(&older, BOARD), SavedState::Same);
        let older = older.replace("(at 1", "(at 1.0");
        assert_eq!(
            compare(&older, BOARD),
            SavedState::OlderFormat("20240108".into())
        );
        assert!(kicad.compare(&board, "(kicad_pcb").is_err());
    }

    #[test]
    fn what_kicad_derives_does_not_count_and_the_rest_has_a_name() {
        let differences = |change: &[(&str, &str)]| {
            let other = change
                .iter()
                .fold(BOARD.to_string(), |text, (old, new)| text.replace(old, new));
            assert_ne!(other, BOARD, "the text has what is replaced");
            KiCad::from_env().differences(BOARD, &other).unwrap()
        };
        let unfilled = [
            ("(fill yes (thermal", "(fill (thermal"),
            (" (filled_polygon (pts (xy 1 1)))", ""),
        ];
        assert!(differences(&unfilled).is_empty());
        let corners = "(xy 0 0) (xy 0 0) (xy 1 0) (xy 1 1)";
        assert_eq!(differences(&[("(xy 0 0)", corners)]).len(), 1);
        let repeated = "(xy 0 0) (xy 0 0) (xy 0 0)";
        assert!(differences(&[("(xy 0 0)", repeated)]).is_empty());
        assert!(differences(&[("(uuid \"t\")", "(uuid \"u\")")]).is_empty());
        let teardrop = r#"(zone (net "GND") (layer "F.Cu") (attr (teardrop (type padvia))))"#;
        assert!(differences(&[("(segment", &format!("{teardrop} (segment"))]).is_empty());

        assert_eq!(
            differences(&[("gap 0.5", "gap 0.4")]),
            ["zone of GND on B.Cu"]
        );
        assert_eq!(
            differences(&[("(fill yes)", "(fill no)")]),
            ["drawing on F.SilkS"]
        );
        let more = r#"(via (at 1 0) (layers "F.Cu" "B.Cu") (net "SDA")) (segment"#;
        assert_eq!(
            differences(&[("(segment", more), ("0.2", "0.3")]),
            ["track of GND on F.Cu (width 0.2 → 0.3)", "via of SDA"]
        );
    }

    #[test]
    fn a_full_turn_is_no_difference_and_other_changes_are_told() {
        let differences = |change: &[(&str, &str)]| {
            let other = with(PART, change);
            KiCad::from_env().differences(PART, &other).unwrap()
        };
        for same in ["(at 0 -1 450)", "(at 0 -1 -270)"] {
            assert_eq!(differences(&[("(at 0 -1 90)", same)]), [""; 0]);
        }
        for (old, new, told) in [
            (
                "(at 0 -1 90)",
                "(at 0 -1 -90)",
                "Reference: at 0 -1 90 → 0 -1 270",
            ),
            ("(at 10 20 90)", "(at 10 21 90)", "at 10 20 90 → 10 21 90"),
            (
                "(size 1 1) (layers",
                "(size 1 2) (layers",
                "pad 1: size 1 1 → 1 2",
            ),
            ("\"R1\"", "\"R2\"", "Reference: R1 → R2"),
            (
                "(xy 10 19)",
                "(xy 10 18)",
                "zone: polygon: pts: xy 10 19 → 10 18",
            ),
            ("(descr \"a resistor\")", "", "without descr"),
            ("(descr", "(locked yes) (descr", "with a locked"),
        ] {
            let told = format!("footprint R1 ({told})");
            assert_eq!(differences(&[(old, new)]), [told]);
        }
        assert_eq!(
            differences(&[("(width 0.2)", "(width 0.3)")]),
            ["track of GND on F.Cu (width 0.2 → 0.3)"]
        );
    }

    const PART: &str = r#"(kicad_pcb (version 20260206)
        (footprint "R" (layer "F.Cu") (uuid "r") (at 10 20 90) (descr "a resistor")
            (property "Reference" "R1" (at 0 -1 90) (layer "F.SilkS") (uuid "t")
                (effects (font (size 1 1)) (justify left bottom)))
            (fp_rect (start -1 -0.5) (end 1 0.5) (fill no) (layer "F.CrtYd") (uuid "c"))
            (pad "1" smd rect (at -0.5 0 90) (size 1 1) (layers "F.Cu") (net "GND") (uuid "p"))
            (zone (net "") (layer "F.Cu") (uuid "z") (polygon (pts (xy 10 19) (xy 11 19) (xy 11 20))))
            (point (at 11 20) (size 1) (layer "F.Fab") (uuid "o"))
            (model "r.step" (offset (xyz 0 0 0))))
        (segment (start 0 0) (end 1 0) (width 0.2) (layer "F.Cu") (net "GND") (uuid "s")))"#;

    /// KiCad 11 gives back a part it took from its API like that.
    #[test]
    fn the_order_in_a_footprint_and_the_first_corner_of_a_rectangle_do_not_count() {
        let rectangle =
            r#"(fp_rect (start -1 -0.5) (end 1 0.5) (fill no) (layer "F.CrtYd") (uuid "c"))"#;
        let turned =
            r#"(fp_rect (start 1 0.5) (end -1 -0.5) (fill no) (layer "F.CrtYd") (uuid "c"))"#;
        let model = r#"(model "r.step" (offset (xyz 0 0 0)))"#;
        let differences = |turned: &str| {
            let other = with(
                PART,
                &[(rectangle, ""), (model, &format!("{model} {turned}"))],
            );
            KiCad::from_env().differences(PART, &other).unwrap()
        };
        assert_eq!(differences(turned), [""; 0]);
        // As a part that is slanted has it.
        let polygon = |corners: &str| {
            let rest = r#"(fill no) (layer "F.CrtYd") (uuid "c"))"#;
            differences(&format!("(fp_poly (pts {corners}) {rest}"))
        };
        let around = "(xy 1 -0.5) (xy 1 0.5) (xy -1 0.5) (xy -1 -0.5)";
        assert_eq!(polygon(around), [""; 0]);
        let crossed = "(xy 1 -0.5) (xy -1 0.5) (xy 1 0.5) (xy -1 -0.5)";
        assert_eq!(polygon(crossed), ["footprint R1 (without fp_rect)"]);
        assert_eq!(
            differences(&turned.replace("0.5", "0.6")),
            ["footprint R1 (fp_rect: end 1 0.5 → 1 0.6)"]
        );
    }

    /// KiCad sorts them whenever it saves a board.
    #[test]
    fn the_order_of_the_members_of_a_group_does_not_count() {
        let group = |members: &str| {
            let group = format!(r#"(group "" (uuid "g") (members {members})) (segment"#);
            BOARD.replace("(segment", &group)
        };
        let kicad = KiCad::from_env();
        let differences = |one: &str, other: &str| {
            let found = kicad.differences(&group(one), &group(other));
            found.unwrap()
        };
        assert_eq!(differences(r#""b" "a" "c""#, r#""a" "b" "c""#), [""; 0]);
        assert_eq!(
            differences(r#""b" "a""#, r#""a" "c""#),
            ["group (members a b → a c)"]
        );
    }

    /// What moving `PART` did wrong, when KiCad has it with these changes.
    fn wrong(rotation: f64, changes: &[(&str, &str)]) -> Vec<String> {
        moved(rotation, false, changes)
    }

    fn moved(rotation: f64, flip: bool, changes: &[(&str, &str)]) -> Vec<String> {
        moved_from(PART, rotation, flip, changes)
    }

    fn with(text: &str, changes: &[(&str, &str)]) -> String {
        changes.iter().fold(text.to_string(), |text, (old, new)| {
            assert_eq!(text.matches(old).count(), 1, "{old}");
            text.replace(old, new)
        })
    }

    fn moved_from(
        before: &str,
        rotation: f64,
        flip: bool,
        changes: &[(&str, &str)],
    ) -> Vec<String> {
        let motion = Motion {
            id: "r".into(),
            at: [30_000_000, 5_000_000],
            rotation,
            flip,
        };
        let kicad = KiCad::from_env();
        kicad
            .side_effects(before, &with(before, changes), &[Edit::Move(motion)])
            .unwrap()
    }

    /// Turned by 90 degrees more, so that the text would be upside down.
    const TURNED: [(&str, &str); 6] = [
        ("(at 10 20 90)", "(at 30 5 180)"),
        ("(at 0 -1 90)", "(at 0 -1 0)"),
        ("left bottom", "right top"),
        ("(at -0.5 0 90)", "(at -0.500001 0 180)"),
        (
            "(xy 10 19) (xy 11 19) (xy 11 20)",
            "(xy 29 5) (xy 29 4) (xy 30 4)",
        ),
        ("(at 11 20)", "(at 30 4)"),
    ];

    #[test]
    fn a_moved_footprint_may_differ_only_in_its_place() {
        assert_eq!(wrong(180.0, &TURNED), [""; 0]);
        let slanted = [
            ("(at 10 20 90)", "(at 30 5 135)"),
            ("(at 0 -1 90)", "(at 0 -1 135)"),
            ("(at -0.5 0 90)", "(at -0.5 0 135)"),
            (
                "(fp_rect (start -1 -0.5) (end 1 0.5)",
                "(fp_poly (pts (xy -1 -0.5) (xy 1 -0.5) (xy 1 0.5) (xy -1 0.5))",
            ),
            (
                "(xy 10 19) (xy 11 19) (xy 11 20)",
                "(xy 29.292893 4.292893) (xy 30 3.585786) (xy 30.707107 4.292893)",
            ),
            ("(at 11 20)", "(at 30.707107 4.292893)"),
        ];
        assert_eq!(wrong(135.0, &slanted), [""; 0]);
        // The other way round when the part was turned by 90 degrees before.
        let mut back = slanted;
        back[3].1 = "(fp_poly (pts (xy -1 -0.5) (xy -1 0.5) (xy 1 0.5) (xy 1 -0.5))";
        assert_eq!(wrong(135.0, &back), [""; 0]);
        back[3].1 = "(fp_poly (pts (xy -1 -0.5) (xy 1 0.5) (xy -1 0.5) (xy 1 -0.5))";
        assert_eq!(wrong(135.0, &back), ["drawing on F.CrtYd in footprint R1"]);
    }

    /// There the areas and points stay as they are in the footprint.
    #[test]
    fn a_footprint_of_kicad_11_differs_only_in_its_transform_and_angles() {
        let before = with(
            PART,
            &[
                ("20260206", "20261031"),
                (
                    "(at 10 20 90)",
                    "(transform (translate 10 20) (rotate 90) (scale 1 1))",
                ),
                (
                    "(xy 10 19) (xy 11 19) (xy 11 20)",
                    "(xy 1 0) (xy 1 1) (xy 0 1)",
                ),
                ("(at 11 20)", "(at 0 1)"),
            ],
        );
        let mut changes = vec![
            (
                "(translate 10 20) (rotate 90)",
                "(translate 30 5) (rotate 180)",
            ),
            TURNED[1],
            TURNED[2],
            TURNED[3],
            // The same rectangle from another corner.
            ("(start -1 -0.5) (end 1 0.5)", "(start 1 -0.5) (end -1 0.5)"),
        ];
        assert_eq!(moved_from(&before, 180.0, false, &changes), [""; 0]);
        changes.push(("(xy 1 1)", "(xy 1 2)"));
        let found = moved_from(&before, 180.0, false, &changes);
        assert_eq!(found, ["zone on F.Cu in footprint R1"]);
        // What stays behind takes its areas and points with it.
        assert_eq!(
            moved_from(&before, 180.0, false, &changes[1..4]),
            [
                "point on F.Fab in footprint R1",
                "zone on F.Cu in footprint R1",
                "footprint R1"
            ]
        );
    }

    /// Most libraries of KiCad give their things no id, and KiCad writes one only
    /// when it saves the board.
    #[test]
    fn a_footprint_without_ids_goes_along_too() {
        let ids = ["t", "c", "p", "z", "o"].map(|id| format!(" (uuid \"{id}\")"));
        let without: Vec<(&str, &str)> = ids.iter().map(|id| (id.as_str(), "")).collect();
        let plain = with(PART, &without);
        let after = |more: &[(&str, &str)]| {
            let changes = TURNED.iter().chain(more).copied().collect::<Vec<_>>();
            moved_from(&plain, 180.0, false, &changes)
        };
        assert_eq!(after(&[]), [""; 0]);
        let wider = ("(size 1 1) (layers", "(size 1 2) (layers");
        assert_eq!(after(&[wider]), ["pad of GND on F.Cu in footprint R1"]);
        let over = [
            (
                "(layer \"F.Cu\") (uuid \"r\") (at 10 20 90)",
                "(layer \"B.Cu\") (uuid \"r\") (at 30 5 90)",
            ),
            (
                "(at 0 -1 90) (layer \"F.SilkS\")",
                "(at 0 1 90) (layer \"B.SilkS\")",
            ),
        ];
        assert_eq!(moved_from(&plain, 90.0, true, &over), [""; 0]);
        let lost = [over[0], over[1], ("(descr \"a resistor\")", "")];
        let found = moved_from(&plain, 90.0, true, &lost);
        assert_eq!(found, ["descr in footprint R1"]);
    }

    #[test]
    fn what_a_move_loses_or_leaves_behind_has_a_name() {
        let part = " in footprint R1";
        for (broken, name) in [
            (("(descr \"a resistor\")", ""), format!("descr{part}")),
            (("(model \"r.step\"", "(units"), format!("model{part}")),
            (
                ("(size 1 1) (layers", "(size 1 2) (layers"),
                format!("pad of GND on F.Cu{part}"),
            ),
            (
                ("(uuid \"c\")", "(uuid \"d\")"),
                format!("drawing on F.CrtYd{part}"),
            ),
            (
                ("(width 0.2)", "(width 0.3)"),
                "track of GND on F.Cu (width 0.2 → 0.3)".into(),
            ),
        ] {
            let mut changes = TURNED.to_vec();
            changes.push(broken);
            let found = wrong(180.0, &changes);
            assert_eq!(found.first(), Some(&name), "{found:?}");
        }
        // Left as it was before the footprint moved.
        for (index, name) in [
            (0, "footprint R1"),
            (1, "text on F.SilkS in footprint R1"),
            (2, "text on F.SilkS in footprint R1"),
            (3, "pad of GND on F.Cu in footprint R1"),
            (4, "zone on F.Cu in footprint R1"),
            (5, "point on F.Fab in footprint R1"),
        ] {
            let mut changes = TURNED.to_vec();
            changes.remove(index);
            assert_eq!(wrong(180.0, &changes), [name]);
        }
    }

    /// KiCad writes `"1, 2"` for the `"1,2"` of a file, and draws the outlines
    /// of a text in a font of the system anew.
    #[test]
    fn a_net_tie_and_a_text_in_another_font_go_along() {
        let text = r#"(fp_text user "t" (at 0 1 90) (layer "F.SilkS") (uuid "f")
            (render_cache "t" 90 (polygon (pts (xy 11 20) (xy 11 21) (xy 12 21)))))"#;
        let before = with(
            PART,
            &[(
                "(descr \"a resistor\")",
                &format!("(net_tie_pad_groups \"1,2\" \"3\") {text}"),
            )],
        );
        let after = |groups: &str, corners: &str| {
            let mut changes = TURNED.to_vec();
            let cache = format!("(at 0 1 180) (layer \"F.SilkS\") (uuid \"f\") (render_cache \"t\" 180 (polygon (pts {corners})))");
            changes.push((
                r#"(at 0 1 90) (layer "F.SilkS") (uuid "f")
            (render_cache "t" 90 (polygon (pts (xy 11 20) (xy 11 21) (xy 12 21))))"#,
                &cache,
            ));
            changes.push((r#""1,2" "3""#, groups));
            moved_from(&before, 180.0, false, &changes)
        };
        let corners = "(xy 30 4) (xy 31 4) (xy 31 3)";
        assert_eq!(after(r#""1, 2" "3""#, corners), [""; 0]);
        let tie = "net_tie_pad_groups in footprint R1";
        assert_eq!(after(r#""1, 3" "3""#, corners), [tie]);
        // Another font, because the right one is not installed.
        let other = "(xy 30 4) (xy 31 4) (xy 31 3) (xy 30 3)";
        let text = "text on F.SilkS in footprint R1";
        assert_eq!(after(r#""1, 2" "3""#, other), [text]);
    }

    #[test]
    fn a_footprint_on_the_other_face_lacks_nothing() {
        let over = [
            (
                "(layer \"F.Cu\") (uuid \"r\") (at 10 20 90)",
                "(layer \"B.Cu\") (uuid \"r\") (at 30 5 90)",
            ),
            (
                "(at 0 -1 90) (layer \"F.SilkS\")",
                "(at 0 1 90) (layer \"B.SilkS\")",
            ),
            (
                "(layers \"F.Cu\") (net \"GND\") (uuid \"p\")",
                "(layers \"B.Cu\") (net \"GND\") (uuid \"p\")",
            ),
        ];
        assert_eq!(moved(90.0, true, &over), [""; 0]);
        let mut poor = over.to_vec();
        poor.push(("(descr \"a resistor\")", ""));
        assert_eq!(moved(90.0, true, &poor), ["descr in footprint R1"]);
        poor[3] = ("(uuid \"o\")", "");
        let found = moved(90.0, true, &poor);
        assert!(
            found.contains(&"point on F.Fab in footprint R1".into()),
            "{found:?}"
        );
        // Still on the front, or on the back without being asked to.
        assert_eq!(
            moved(90.0, true, &[("(at 10 20 90)", "(at 30 5 90)")]),
            ["footprint R1"]
        );
        let found = moved(90.0, false, &over);
        assert!(found.contains(&"footprint R1".into()), "{found:?}");
    }

    #[test]
    fn what_was_asked_for_is_no_side_effect() {
        let kicad = KiCad::from_env();
        let ids = kicad.ids_within(PART, "r").unwrap();
        assert_eq!(ids, ["r", "t", "c", "p", "z", "o"]);
        assert_eq!(kicad.ids_within(PART, "nothing").unwrap(), [""; 0]);
        let edits = [Edit::Delete("s".into())];
        let without = format!("{})", PART.split("(segment").next().unwrap());
        assert_eq!(kicad.side_effects(PART, &without, &edits).unwrap(), [""; 0]);
        let left = kicad.side_effects(PART, PART, &edits).unwrap();
        assert_eq!(left, ["track of GND on F.Cu"], "it is still there");
        let gone = PART.replace("(footprint \"R\"", "(group \"R\"");
        let edits = [Edit::Move(Motion {
            id: "r".into(),
            at: [0, 0],
            rotation: 0.0,
            flip: false,
        })];
        let found = kicad.side_effects(PART, &gone, &edits).unwrap();
        assert!(!found.is_empty(), "the footprint is gone");
    }
}
