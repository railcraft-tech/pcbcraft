//! Put a finished draft into KiCad, or into the file of a board that nobody has
//! open: one undo step, KiCad's own DRC as the last check, and then the file
//! saved or the change taken back.

use std::collections::{BTreeMap, HashSet};

use anyhow::{anyhow, bail, ensure, Context, Result};
use pcbcraft_domain::geometry::{Change, Locks, Point, Pour};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::validate::Violation;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{described, listed, Desk, OnErrors};
use crate::geometry::{difference, is_too_narrow, Draft, UNLOCK};
use crate::ports::{
    Copper, DraftFindings, Edit, Form, Motion, Moved, NewZone, Part, WaitingChange,
};

/// A draft on its way into KiCad.
#[derive(Debug)]
pub struct Proposal<'a> {
    pub draft: &'a Draft,
    /// The undo step in KiCad. Made from the changes when it is left out.
    pub name: Option<&'a str>,
    pub on_errors: OnErrors,
    /// Send a draft that breaks rules, and let KiCad's DRC decide.
    pub force: bool,
    /// Stop before anything changes.
    pub dry_run: bool,
    /// What KiCad's DRC says about the board without the draft, when that is
    /// known already.
    pub known: Option<&'a [Violation]>,
}

/// Bring the draft into KiCad and end it: saved when KiCad's DRC is no worse
/// than before, otherwise as `on_errors` says. An error means that nothing was
/// changed. What happened after the change was made is in the answer.
///
/// A draft with rules of its own has to keep those of the project too. Its own
/// ones are not written anywhere.
pub fn apply(desk: &mut Desk, proposal: &Proposal) -> Result<Value> {
    let draft = proposal.draft;
    let own_rules = draft.own_rules_text();
    if draft.is_empty() {
        let own = own_rules.map(|text| format!(". {text}"));
        bail!(
            "the draft has no changes to apply{}",
            own.unwrap_or_default()
        );
    }
    let before = desk.ready()?;
    let steps = steps(desk, draft)?;
    check_names(desk, &steps)?;
    let summary = draft.summary(None)?;
    let mut broken = broken_rules(&summary);
    if let Some(draft) = draft.by_project_rules().filter(|_| broken.is_empty()) {
        broken = broken_rules(&draft.summary(None)?);
    }
    let name = proposal
        .name
        .map_or_else(|| name_of(&steps), str::to_string);
    let mut answer = json!({
        "ok": false,
        "board": desk.board.display().to_string(),
        "name": name,
        "savesTo": if desk.open.is_in_kicad() { "KiCad" } else { "file" },
        "applied": false,
        "confirmed": false,
        "saved": false,
        "takenBack": false,
        "kept": false,
        "problem": null,
        "items": items_json(&steps),
        "violations": broken,
        "opens": summary["opens"],
    });
    if let Some(text) = own_rules {
        answer["rules"] = json!(text);
    }
    if !broken.is_empty() && !proposal.force {
        answer["problem"] = json!(
            "The draft breaks rules, so KiCad was not asked. Change the draft, or send it with \
             force when the project's custom rules allow it."
        );
        return Ok(answer);
    }
    if proposal.dry_run {
        answer["ok"] = json!(true);
        answer["dryRun"] = json!(true);
        for item in answer["items"].as_array_mut().into_iter().flatten() {
            // The next call makes new ones.
            item.as_object_mut().and_then(|item| item.remove("ids"));
        }
        return Ok(answer);
    }

    let owners = owners(desk, &before, &steps)?;
    let mut change = waiting(desk, name, &steps)?;
    let edits: Vec<Edit> = steps
        .into_iter()
        .flat_map(|(_, step)| step.edits())
        .collect();
    draw(desk, &mut change, &edits, &before)?;
    answer["applied"] = json!(true);

    let problem = match confirm(desk, &mut change, &before, owners, proposal.known) {
        Err(err) => Some(format!("KiCad did not confirm the change: {err:#}.")),
        Ok(drc) => {
            let worse = drc["ok"] != true;
            let changed = drc["netChanged"] != json!([]);
            answer["drc"] = drc;
            if changed {
                Some(
                    "KiCad gave new copper another net when it filled the zones, see \
                     drc.netChanged. A track of its own net at a via keeps the via on that net."
                        .to_string(),
                )
            } else if worse {
                Some("KiCad's DRC is worse with the change than without it, see drc.".to_string())
            } else if broken.iter().any(joins_nets) {
                Some(
                    "The draft joins copper of different nets, which KiCad's DRC does not always \
                     report, see violations."
                        .to_string(),
                )
            } else {
                None
            }
        }
    };
    answer["confirmed"] = json!(problem.is_none());
    let (outcome, problem) = end(desk, &change, problem, proposal.on_errors);
    answer[outcome] = json!(true);
    answer["ok"] = json!(outcome == "saved");
    answer["problem"] = json!(problem);
    if answer["saved"] == true {
        if let Some(backup) = desk.open.backup() {
            answer["backup"] = json!(backup.display().to_string());
        }
    }
    Ok(answer)
}

/// Save a confirmed change, and take back or keep one that has a problem.
/// Returns `saved`, `takenBack`, or `kept`, and what there is to say about it.
pub(crate) fn end(
    desk: &mut Desk,
    change: &WaitingChange,
    problem: Option<String>,
    on_errors: OnErrors,
) -> (&'static str, Option<String>) {
    let resolve = "kicad_resolve saves the change or takes it back";
    match (problem, on_errors) {
        (None, _) => {
            let checked = change.checked.as_deref().unwrap_or_default();
            match desk.save(checked) {
                Ok(()) => ("saved", None),
                Err(err) => (
                    "kept",
                    Some(format!("The change is not saved: {err:#}. {resolve}.")),
                ),
            }
        }
        (Some(problem), OnErrors::TakeBack) => match desk.take_back(change) {
            Ok(()) => {
                let left = desk.ready().err();
                let left = left.map_or_else(String::new, |err| {
                    format!(" It was taken back, but something is left: {err:#}")
                });
                ("takenBack", Some(problem + &left))
            }
            Err(err) => (
                "kept",
                Some(format!(
                    "{problem} It could not be taken back: {err:#}. When that is solved, {resolve}."
                )),
            ),
        },
        (Some(problem), OnErrors::Keep) => ("kept", Some(format!("{problem} {resolve}."))),
    }
}

/// Make the change in KiCad, and see that KiCad made this and nothing else.
fn draw(desk: &mut Desk, change: &mut WaitingChange, edits: &[Edit], before: &str) -> Result<()> {
    // Written first: when KiCad's answer gets lost, a later call can still
    // take back what is on the board.
    desk.waiting.store(desk.board, change)?;
    if let Err(err) = desk.open.change(&change.name, edits) {
        return Err(if desk.differs(before).is_ok_and(|left| left.is_empty()) {
            desk.waiting.clear(desk.board)?;
            err.context("nothing was changed")
        } else {
            err.context(
                "it is not known whether KiCad has the change. When KiCad answers again, \
                 kicad_resolve takes it back",
            )
        });
    }
    let now = desk.open.text()?;
    let mut wrong = desk.files.side_effects(before, &now, edits)?;
    wrong.extend(desk.changed(&change.copper)?.into_iter().map(described));
    if wrong.is_empty() {
        desk.see_zones(change)?;
        let ids = change.moved.iter().map(|part| part.before.id.clone());
        let ids: Vec<String> = ids.collect();
        let mut now = desk.open.originals(&ids)?;
        for part in &mut change.moved {
            let own = now.iter().position(|one| one.id == part.before.id);
            part.after = own.map(|own| now.swap_remove(own));
        }
        return Ok(());
    }
    // Only KiCad's own undo brings back what its API does not know.
    let undone = desk.open.undo().and_then(|()| desk.differs(before));
    let wrong = format!(
        "KiCad did not do only what was asked, see {}",
        listed(&wrong)
    );
    match undone {
        Ok(left) if left.is_empty() => {
            desk.waiting.clear(desk.board)?;
            bail!("{wrong}. It was undone")
        }
        Ok(left) => bail!(
            "{wrong}. After undoing it the board still differs in {}. Look at it in KiCad",
            listed(&left)
        ),
        Err(err) => bail!("{wrong}, and that could not be undone: {err:#}. Undo it in KiCad"),
    }
}

/// Fill the zones and ask KiCad's DRC what the change made worse or better.
fn confirm(
    desk: &mut Desk,
    change: &mut WaitingChange,
    before: &str,
    changes: BTreeMap<String, u32>,
    known: Option<&[Violation]>,
) -> Result<Value> {
    let (files, board) = (desk.files, desk.board);
    // Two runs of several seconds each.
    let (before, after) = std::thread::scope(|scope| {
        let plain = known
            .is_none()
            .then(|| scope.spawn(|| files.drc(board, before, true)));
        let after = desk
            .open
            .refill_zones()
            .and_then(|()| desk.open.text())
            .and_then(|text| {
                let found = files.drc(board, &text, false)?;
                change.checked = Some(text);
                Ok(found)
            });
        let before = plain.map_or_else(
            || Ok(known.unwrap_or_default().to_vec()),
            |plain| {
                plain
                    .join()
                    .unwrap_or_else(|_| Err(anyhow!("the DRC of the board crashed")))
            },
        );
        (before, after)
    });
    let after = after?;
    // Only what is too narrow has to be looked for on the board.
    let filled = change.checked.as_ref();
    let filled = filled.filter(|_| after.iter().any(is_too_narrow));
    let after = DraftFindings {
        violations: after,
        changes,
        loaded: filled.map(|text| files.geometry(text)).transpose()?,
    };
    // Filling them can write them in another way.
    desk.see_zones(change)?;
    desk.waiting.store(board, change)?;
    let changed = desk.changed(&change.copper)?.into_iter().map(described);
    let mut answer = difference(&before?, &after);
    answer["netChanged"] = changed.collect();
    Ok(answer)
}

/// One thing KiCad has to do.
#[derive(Clone)]
enum Step {
    Draw {
        copper: Copper,
        free: bool,
    },
    Move {
        reference: String,
        motion: Motion,
        /// It is locked, and moves because the user agreed.
        locked: bool,
    },
    AddZone {
        id: String,
        zone: Box<Pour>,
    },
    /// Tracks and vias of these nets.
    Remove {
        nets: Vec<String>,
        ids: Vec<String>,
        /// Some are locked, and go because the user agreed.
        locked: bool,
    },
}

impl Step {
    fn edits(self) -> Vec<Edit> {
        match self {
            Self::Draw { copper, free } => vec![Edit::Add { copper, free }],
            Self::Move { motion, .. } => vec![Edit::Move(motion)],
            Self::AddZone { id, zone } => vec![Edit::AddZone { id, zone }],
            Self::Remove { ids, .. } => ids.into_iter().map(Edit::Delete).collect(),
        }
    }
}

/// Everything KiCad has to do, each with the number of its change.
fn steps(desk: &mut Desk, draft: &Draft) -> Result<Vec<(u32, Step)>> {
    let nm = |mm: f64| (mm * 1e6).round() as i64;
    let point = |at: &Point| [nm(at.x), nm(at.y)];
    let items = draft.items();
    let mut changes = items.iter().map(|item| &item.change);
    let parts = if changes.any(|change| matches!(change, Change::Move { .. })) {
        desk.open.parts()?
    } else {
        Vec::new()
    };
    let mut steps = Vec::new();
    for item in items {
        let free = draft.stands_alone(item);
        let mut add = |net: &str, form: Form| {
            let id = Uuid::new_v4().to_string();
            let net = net.to_string();
            let copper = Copper { id, net, form };
            steps.push((item.id, Step::Draw { copper, free }));
        };
        match &item.change {
            Change::Track {
                net,
                layer,
                width,
                points,
            } => {
                for pair in points.windows(2) {
                    let ends = [point(&pair[0]), point(&pair[1])];
                    if ends[0] != ends[1] {
                        let form = Form::Track {
                            layer: layer.clone(),
                            width: nm(*width),
                            ends,
                        };
                        add(net, form);
                    }
                }
            }
            Change::Via {
                net,
                at,
                diameter,
                drill,
            } => {
                let form = Form::Via {
                    at: point(at),
                    diameter: nm(*diameter),
                    drill: nm(*drill),
                };
                add(net, form);
            }
            Change::Move { reference, to } => {
                let locks = Locks::new(draft.moves_locked(reference));
                let part = movable(&parts, reference, locks)
                    .with_context(|| format!("change {}", item.id))?;
                let in_kicad = desk.open.is_in_kicad();
                if let Some(snag) = draft.snag(reference, *to, in_kicad) {
                    let (id, why) = (item.id, snag.as_str());
                    if in_kicad {
                        bail!(
                            "change {id}: {reference} cannot be moved through KiCad's API: {why}. \
                             Move it by hand in KiCad, save the board, and make the draft on that \
                             board"
                        );
                    }
                    bail!("change {id}: only KiCad itself can move {reference} so: {why}");
                }
                let motion = Motion {
                    id: part.id.clone(),
                    at: point(&to.at),
                    rotation: to.rotation,
                    flip: to.back != part.back,
                };
                let reference = reference.clone();
                let locked = part.locked;
                let step = Step::Move {
                    reference,
                    motion,
                    locked,
                };
                steps.push((item.id, step));
            }
            Change::Unroute { ids } => {
                let nets = draft.nets_of(ids).into_iter().map(String::from).collect();
                let step = Step::Remove {
                    nets,
                    ids: ids.clone(),
                    locked: draft.removes_locked(ids),
                };
                steps.push((item.id, step));
            }
            Change::Zone(zone) => {
                ensure!(
                    !desk.open.is_in_kicad(),
                    "change {}: pcbcraft adds zones only to the file of a board that is not open. \
                     Close the board in KiCad and apply again, or draw the zone there",
                    item.id
                );
                let id = Uuid::new_v4().to_string();
                let zone = zone.clone();
                steps.push((item.id, Step::AddZone { id, zone }));
            }
            // It is only for the draft.
            Change::Keepout { .. } => {}
        }
    }
    let mut items = draft.items().into_iter();
    ensure!(
        !steps.is_empty() || !items.all(|item| matches!(item.change, Change::Keepout { .. })),
        "the draft has only temporary keepouts, which are not for the board"
    );
    ensure!(!steps.is_empty(), "the tracks of the draft have no length");
    Ok(steps)
}

/// `locks` is about the lock that the board file has. One that came later, in
/// KiCad, was never agreed to.
fn movable<'a>(parts: &'a [Part], reference: &str, locks: Locks) -> Result<&'a Part> {
    let mut named = parts.iter().filter(|part| part.reference == reference);
    let (Some(part), None) = (named.next(), named.next()) else {
        bail!("KiCad does not have exactly one part {reference}");
    };
    ensure!(
        !part.locked || locks == Locks::Override,
        "{reference} is locked. {UNLOCK}"
    );
    Ok(part)
}

/// The change behind each id that KiCad's DRC can name.
fn owners(desk: &Desk, before: &str, steps: &[(u32, Step)]) -> Result<BTreeMap<String, u32>> {
    let mut owners = BTreeMap::new();
    for (change, step) in steps {
        let ids = match step {
            Step::Draw { copper, .. } => vec![copper.id.clone()],
            Step::AddZone { id, .. } => vec![id.clone()],
            Step::Move { motion, .. } => desk.files.ids_within(before, &motion.id)?,
            Step::Remove { .. } => Vec::new(),
        };
        owners.extend(ids.into_iter().map(|id| (id, *change)));
    }
    Ok(owners)
}

/// What it takes to undo the steps later.
fn waiting(desk: &mut Desk, name: String, steps: &[(u32, Step)]) -> Result<WaitingChange> {
    let mut change = WaitingChange {
        name,
        copper: Vec::new(),
        removed: Vec::new(),
        moved: Vec::new(),
        zones: Vec::new(),
        checked: None,
    };
    for (_, step) in steps {
        match step {
            Step::Draw { copper, .. } => change.copper.push(copper.clone()),
            Step::AddZone { id, zone } => change.zones.push(NewZone {
                id: id.clone(),
                net: zone.net.clone().unwrap_or_default(),
                after: None,
            }),
            Step::Move {
                reference, motion, ..
            } => {
                let now = desk.open.originals(std::slice::from_ref(&motion.id))?;
                change.moved.push(Moved {
                    reference: reference.clone(),
                    before: now
                        .into_iter()
                        .next()
                        .with_context(|| format!("KiCad does not have {reference} any more"))?,
                    after: None,
                });
            }
            Step::Remove { ids, .. } => {
                let now = desk.open.originals(ids)?;
                ensure!(
                    now.len() == ids.len(),
                    "KiCad has only {} of the {} tracks and vias to remove",
                    now.len(),
                    ids.len()
                );
                change.removed.extend(now);
            }
        }
    }
    Ok(change)
}

/// KiCad makes a new net for a name it does not know, and takes the same track
/// twice, both without a word.
fn check_names(desk: &mut Desk, steps: &[(u32, Step)]) -> Result<()> {
    let copper: Vec<(u32, &Copper)> = steps
        .iter()
        .filter_map(|(change, step)| match step {
            Step::Draw { copper, .. } => Some((*change, copper)),
            _ => None,
        })
        .collect();
    if copper.is_empty() {
        return Ok(());
    }
    let nets = desk.open.nets()?;
    let nets: Vec<&str> = nets.iter().map(String::as_str).collect();
    // What the draft takes away can be drawn again.
    let removed = steps.iter().filter_map(|(_, step)| match step {
        Step::Remove { ids, .. } => Some(ids),
        _ => None,
    });
    let removed: HashSet<&String> = removed.flatten().collect();
    let there = desk.open.copper()?.into_iter();
    let there: HashSet<(String, Form)> = there
        .filter(|one| !removed.contains(&one.id))
        .map(place)
        .collect();
    for (change, piece) in copper {
        if !nets.contains(&piece.net.as_str()) {
            let message = unknown("net", &piece.net, &nets);
            bail!("change {change}: KiCad has other nets than the file: {message}");
        }
        if there.contains(&place(piece.clone())) {
            let piece = described(piece);
            bail!("change {change}: the {piece} is on the board already");
        }
    }
    Ok(())
}

/// What makes two tracks or vias the same, whatever end comes first.
fn place(copper: Copper) -> (String, Form) {
    let mut form = copper.form;
    if let Form::Track { ends, .. } = &mut form {
        ends.sort_unstable();
    }
    (copper.net, form)
}

/// The broken rules of a summary, each with the number of its change.
fn broken_rules(summary: &Value) -> Vec<Value> {
    let entries = |key: &str| summary[key].as_array().into_iter().flatten();
    let rules = |entry: &Value| entry["violations"].as_array().cloned().unwrap_or_default();
    let mut broken: Vec<Value> = entries("nets").flat_map(rules).collect();
    for part in entries("parts") {
        broken.extend(rules(part).into_iter().map(|mut rule| {
            rule["change"] = part["id"].clone();
            rule
        }));
    }
    broken
}

/// Copper of two nets that touches, not only comes too close.
fn joins_nets(broken: &Value) -> bool {
    broken["rule"] == "clearance" && broken["gapMm"].as_f64().is_some_and(|gap| gap <= 0.0)
}

/// `GND, SDA: 3 tracks, 1 via, 5 removed, R12 moved`.
fn name_of(steps: &[(u32, Step)]) -> String {
    let (mut nets, mut parts) = (Vec::new(), Vec::new());
    let (mut tracks, mut vias, mut zones, mut removed) = (0, 0, 0, 0);
    for (_, step) in steps {
        match step {
            Step::Draw { copper, .. } => {
                nets.push(copper.net.clone());
                match copper.form {
                    Form::Track { .. } => tracks += 1,
                    Form::Via { .. } => vias += 1,
                }
            }
            Step::Move { reference, .. } => parts.push(reference.clone()),
            Step::AddZone { zone, .. } => {
                nets.extend(zone.net.clone());
                zones += 1;
            }
            Step::Remove { nets: own, ids, .. } => {
                nets.extend(own.iter().cloned());
                removed += ids.len();
            }
        }
    }
    nets.sort_unstable();
    nets.dedup();
    let mut done: Vec<String> = [(tracks, "track"), (vias, "via"), (zones, "zone")]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}{}", if count == 1 { "" } else { "s" }))
        .collect();
    if removed > 0 {
        done.push(format!("{removed} removed"));
    }
    if !parts.is_empty() {
        done.push(format!("{} moved", listed(&parts)));
    }
    let done = done.join(", ");
    if nets.is_empty() {
        done
    } else {
        format!("{}: {done}", listed(&nets))
    }
}

/// Each change once, with the ids of everything KiCad gets for it.
fn items_json(steps: &[(u32, Step)]) -> Vec<Value> {
    let mut items: Vec<Value> = Vec::new();
    for (change, step) in steps {
        let piece = match step {
            Step::Move {
                reference,
                motion,
                locked,
            } => {
                items.push(json!({
                    "change": change,
                    "kind": "move",
                    "ref": reference,
                    "ids": [motion.id],
                    "locked": locked,
                }));
                continue;
            }
            Step::Remove { nets, ids, locked } => {
                items.push(json!({
                    "change": change,
                    "kind": "unroute",
                    "nets": nets,
                    "removed": ids.len(),
                    "locked": locked,
                }));
                continue;
            }
            Step::AddZone { id, zone } => {
                items.push(json!({
                    "change": change,
                    "kind": "zone",
                    "net": zone.net,
                    "ids": [id],
                }));
                continue;
            }
            Step::Draw { copper, .. } => copper,
        };
        let known = items.iter_mut().find(|item| item["change"] == *change);
        if let Some(ids) = known.and_then(|item| item["ids"].as_array_mut()) {
            ids.push(json!(piece.id));
            continue;
        }
        let kind = match piece.form {
            Form::Track { .. } => "track",
            Form::Via { .. } => "via",
        };
        items.push(json!({
            "change": change,
            "kind": kind,
            "net": piece.net,
            "ids": [piece.id],
        }));
    }
    items
}
