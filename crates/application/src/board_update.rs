//! *Update PCB from Schematic* for a board that nobody has open: say what the
//! board needs, and do it when that is asked for.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::board_update::{
    compare, parts_without_symbol, Aspect, BoardUpdate, Copper, Difference, PartUpdate,
    PlacedBoard, Problem, Wanted, WantedPart, Wishes,
};
use pcbcraft_domain::names::natural;
use pcbcraft_domain::schematic::TitleBlock;
use pcbcraft_domain::validate::Violation;
use pcbcraft_domain::variant::Variant;
use serde_json::{json, Value};

use crate::geometry::{difference, foreign_on_pads, violation_json};
use crate::live::{self, OnErrors};
use crate::ports::{
    BoardUpdater, DraftFindings, FoundFootprint, SavedBoard, UpdatedBoard, WaitingChange,
    WaitingChanges,
};

/// The name of a change that waits.
const CALLED: &str = "Update PCB from Schematic";
/// How KiCad calls what does not follow the schematic.
const PARITY: [&str; 6] = [
    "missing_footprint",
    "extra_footprint",
    "duplicate_footprints",
    "net_conflict",
    "footprint_symbol_mismatch",
    "footprint_symbol_field_mismatch",
];
/// A pad has another net than its pin, or a pin has no pad.
const PIN_OR_NET: &str = "net_conflict";
/// Those that an update always settles.
const SETTLED: [&str; 2] = ["missing_footprint", PIN_OR_NET];

/// A project whose board follows its schematic. The paths have their links
/// resolved.
pub struct Desk<'a> {
    pub schematic: &'a Path,
    pub board: &'a Path,
    pub files: &'a dyn BoardUpdater,
    pub saved: &'a dyn SavedBoard,
    pub waiting: &'a dyn WaitingChanges,
}

#[derive(Debug, Clone, Default)]
pub struct Request {
    pub wishes: Wishes,
    /// Write the board. Otherwise only say what would change.
    pub apply: bool,
    /// What becomes of an update that breaks rules of the DRC.
    pub on_errors: OnErrors,
}

/// What both have, and what is to be done about it.
struct Plan {
    text: String,
    wanted: Vec<WantedPart>,
    placed: PlacedBoard,
    update: BoardUpdate,
    footprints: BTreeMap<String, FoundFootprint>,
    /// Variants that only the board has.
    old_variants: Vec<String>,
    /// The rows of the title block that the main sheet has in another way.
    title_rows: Vec<TitleRow>,
    resets_pads: bool,
}

struct TitleRow {
    name: String,
    from: String,
    to: String,
}

struct PinsWithoutPad {
    reference: String,
    note: String,
    /// The update puts this footprint on the board.
    is_new: bool,
}

/// Whether the words of KiCad about a thing, in any language, name a part.
fn is_named(what: &str, reference: &str) -> bool {
    let is_end = |c: Option<char>| !c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    what.match_indices(reference).any(|(at, _)| {
        let after = &what[at + reference.len()..];
        is_end(what[..at].chars().next_back()) && is_end(after.chars().next())
    })
}

pub fn update(desk: &Desk, request: &Request) -> Result<Value> {
    if request.apply {
        ready(desk)?;
    }
    let plan = Plan::of(desk, &request.wishes)?;
    let problems = plan.problems(&request.wishes);
    let made = if problems.is_empty() {
        Some(desk.files.updated(
            &plan.text,
            &plan.wanted,
            &plan.placed,
            &plan.update,
            &plan.footprints,
        )?)
    } else {
        None
    };
    let mut answer = plan.json(made.as_ref());
    answer["ok"] = json!(problems.is_empty());
    answer["board"] = json!(desk.board.display().to_string());
    answer["schematic"] = json!(desk.schematic.display().to_string());
    answer["problems"] = json!(problems);
    for outcome in ["saved", "takenBack", "kept"] {
        answer[outcome] = json!(false);
    }
    if let Some(made) = made {
        answer["leftOnPads"] = plan.left_on_pads(desk.saved, &made.text)?;
        if request.apply && !plan.update.is_empty() {
            save(desk, &plan, &made, request.on_errors, &mut answer)?;
        }
    }
    Ok(answer)
}

/// The file is all there is of the board.
fn ready(desk: &Desk) -> Result<()> {
    let shown = desk.board.display();
    ensure!(
        !desk.saved.locked(desk.board),
        "KiCad has {shown} open, or left its lock file ~*.lck in a crash. Use Tools > Update PCB \
         from Schematic there, or close the board, or delete the lock file when KiCad is not \
         running"
    );
    if let Some(change) = desk.waiting.load(desk.board)? {
        bail!(
            "The change '{}' waits and is not saved. End it with kicad_resolve, which saves it or \
             takes it back",
            change.name
        );
    }
    Ok(())
}

/// Let KiCad look at the new board, and write it when it is no worse. Otherwise
/// it ends like a draft, as `on_errors` says.
fn save(
    desk: &Desk,
    plan: &Plan,
    made: &UpdatedBoard,
    on_errors: OnErrors,
    answer: &mut Value,
) -> Result<()> {
    let check = |text: &str| desk.files.check(desk.schematic, desk.board, text);
    // Two runs of several seconds each.
    let (before, after) = std::thread::scope(|scope| {
        let before = scope.spawn(|| check(&plan.text));
        let after = check(&made.text);
        let before = before.join();
        let crashed = |_| Err(anyhow::anyhow!("the DRC of the board crashed"));
        (before.unwrap_or_else(crashed), after)
    });
    let ((before, _), (after, filled)) = (before?, after?);
    let of_parity = |own: &&Violation| PARITY.contains(&own.kind.as_str());
    let nobody = BTreeMap::new();
    let parity: Vec<Value> = after
        .iter()
        .filter(of_parity)
        .map(|own| violation_json(own, &nobody))
        .collect();
    answer["parity"] = json!(parity);
    let after = DraftFindings {
        violations: after,
        ..DraftFindings::default()
    };
    answer["drc"] = difference(&before, &after);
    // A track that ends on nothing else has the net of the pad now.
    answer["leftOnPads"] = plan.left_on_pads(desk.saved, &filled)?;
    // What the board had before and still has is in `parity` and in the notes.
    let new = answer["drc"]["appeared"].as_array().into_iter().flatten();
    let without_pad = plan.pins_without_pad();
    let is_explained = |own: &Value| {
        let items = own["items"].as_array().into_iter().flatten();
        let mut items = items.filter_map(|item| item["what"].as_str());
        let new = || without_pad.iter().filter(|part| part.is_new);
        own["rule"] == PIN_OR_NET
            && items.any(|what| new().any(|part| is_named(what, &part.reference)))
    };
    let mut wrong = new.filter(|own| SETTLED.iter().any(|rule| own["rule"] == *rule));
    if wrong.any(|own| !is_explained(own)) {
        answer["ok"] = json!(false);
        answer["problems"] = json!([
            "KiCad says that the board still does not follow the schematic, see parity. Nothing \
             was saved. Please report it"
        ]);
        return Ok(());
    }
    let problem = new_errors(&answer["drc"]).map(|problem| match on_errors {
        OnErrors::TakeBack => format!(
            "{problem} To mend them on the board afterwards, for example with new tracks, \
             update it with on_errors keep, and save that with kicad_resolve."
        ),
        OnErrors::Keep => problem,
    });
    let change = WaitingChange::of_file(CALLED, &filled);
    desk.waiting.store(desk.board, &change)?;
    let opened = desk.saved.open_with(desk.board, &plan.text, filled);
    if opened.is_err() {
        desk.waiting.clear(desk.board)?;
    }
    let mut opened = opened?;
    let mut live = live::Desk {
        board: desk.board,
        open: &mut *opened,
        files: desk.saved,
        waiting: desk.waiting,
    };
    let (outcome, problem) = live::end(&mut live, &change, problem, on_errors);
    answer[outcome] = json!(true);
    answer["ok"] = json!(outcome == "saved");
    answer["problems"] = json!(problem.as_slice());
    let backup = opened.backup().map(|backup| backup.display().to_string());
    answer["backup"] = json!(backup);
    Ok(())
}

/// Errors of the DRC that the board did not have. A missing connection is none,
/// because every new part brings some, and what KiCad says about the schematic
/// was looked at before.
fn new_errors(drc: &Value) -> Option<String> {
    let new = drc["appeared"].as_array().into_iter().flatten();
    let is_error = |own: &&Value| {
        let of_parity = PARITY.iter().any(|rule| own["rule"] == *rule);
        own["severity"] == "error" && !of_parity
    };
    match new.filter(is_error).count() {
        0 => None,
        count => Some(format!(
            "KiCad's DRC finds new errors on the updated board ({count}), see drc."
        )),
    }
}

impl Plan {
    fn of(desk: &Desk, wishes: &Wishes) -> Result<Self> {
        let text = desk.files.text(desk.board)?;
        let placed = desk.files.placed(&text)?;
        let Wanted {
            parts: mut wanted,
            variants,
            title,
        } = desk.files.wanted(desk.schematic)?;
        let (own, problems) = parts_without_symbol(&wanted, &placed, wishes);
        wanted.extend(own);
        let mut update = compare(&wanted, &placed, wishes);
        update.problems.extend(problems);
        update.variants = placed.new_variants(&variants);
        let title = placed.new_title(&title);
        let title_rows = title.as_ref().map(|new| title_rows(&placed.title, new));
        update.title = title.filter(|_| wishes.title);
        let is_old = |own: &&Variant| !variants.iter().any(|new| new.name == own.name);
        let old = placed.variants.iter().filter(is_old);
        let old_variants = old.map(|own| own.name.clone()).collect();
        let exchanged = update.parts.iter().filter(|part| part.is_exchanged);
        let new = update.add.iter().copied();
        let old = exchanged.clone();
        let old = old.map(|part| placed.parts[part.placed].footprint.as_str());
        let ids: BTreeSet<&str> = new
            .chain(exchanged.map(|part| part.wanted))
            .map(|index| wanted[index].footprint.as_str())
            .collect();
        let old = old.filter(|id| !id.is_empty() && !ids.contains(id));
        let old: BTreeSet<&str> = old.collect();
        let load = |ids: &BTreeSet<&str>| match ids.is_empty() {
            true => Ok(BTreeMap::new()),
            false => desk.files.footprints(desk.board, &text, ids),
        };
        let mut footprints = load(&ids)?;
        // The old ones only tell what somebody changed on the board, so one that cannot
        // be read is as one that no library has.
        footprints.extend(load(&old).unwrap_or_else(|_| {
            let one_by_one = old.iter().filter_map(|id| load(&[*id].into()).ok());
            one_by_one.flatten().collect()
        }));
        Ok(Self {
            text,
            placed,
            update,
            footprints,
            wanted,
            old_variants,
            title_rows: title_rows.unwrap_or_default(),
            resets_pads: wishes.reset_pads,
        })
    }

    /// Why the update cannot be made.
    fn problems(&self, wishes: &Wishes) -> Vec<String> {
        let mut found = Vec::new();
        for (id, own) in &self.footprints {
            let parts = self.with_footprint(id);
            // No part needs one that is replaced.
            if let (FoundFootprint::Missing(why), false) = (own, parts.is_empty()) {
                found.push(format!("{}: {why}", parts.join(", ")));
            }
        }
        for reference in &wishes.refresh {
            let mut parts = self.wanted.iter();
            let part = parts.find(|part| part.reference == *reference);
            let own = part.and_then(|part| self.footprints.get(&part.footprint));
            if let (Some(part), Some(FoundFootprint::Board(_))) = (part, own) {
                let id = &part.footprint;
                found.push(format!(
                    "{reference}: the library of {id} is not installed here, so there is no newer \
                     footprint to take"
                ));
            }
        }
        for (reference, problem) in &self.update.problems {
            match problem {
                Problem::NoFootprint | Problem::Twice => {}
                Problem::SameReference => found.push(format!(
                    "{reference}: the board has a {reference} that is from another symbol. When \
                     it is the same part, drawn again, use by_reference. When it is an old one, \
                     use delete_extra"
                )),
                Problem::NotThere => found.push(format!(
                    "{reference}: the board and the schematic have no such part to refresh. For \
                     one that is only on the board use footprint"
                )),
                Problem::NotOnBoard => {
                    found.push(format!("{reference}: the board has no such part"));
                }
                Problem::HasSymbol => found.push(format!(
                    "{reference} has a symbol, so its footprint is changed in the schematic. The \
                     board takes it from there"
                )),
                Problem::Several(ids) => found.push(format!(
                    "{reference}: the board has several parts with this reference. Name the one \
                     that is meant by its id: {}",
                    ids.join(", ")
                )),
            }
        }
        found
    }

    fn with_footprint(&self, id: &str) -> Vec<String> {
        let new = self.update.add.iter().copied();
        let parts = self.update.parts.iter().filter(|part| part.is_exchanged);
        new.chain(parts.map(|part| part.wanted))
            .map(|index| &self.wanted[index])
            .filter(|part| part.footprint == id)
            .map(|part| part.reference.clone())
            .collect()
    }

    /// Parts that get another footprint in a variant, which no board can have.
    fn footprints_of_variants(&self) -> impl Iterator<Item = String> + '_ {
        let named = |part: &WantedPart| {
            let all = part.other_footprints.iter();
            let notes = all.map(|(variant, other)| {
                format!(
                    "{} names the footprint {other} in the variant {variant}. The board has {} \
                     in all variants, but KiCad writes the other one into the BOM of {variant}. \
                     Take it out of the variant, or draw a second part for it",
                    part.reference, part.footprint
                )
            });
            notes.collect::<Vec<_>>()
        };
        self.wanted.iter().flat_map(named)
    }

    /// What somebody has to look at, and what is no reason to stop.
    fn notes(&self, made: Option<&UpdatedBoard>) -> Vec<String> {
        let mut notes = Vec::new();
        notes.extend(made.and_then(note_of_texts));
        notes.extend(made.and_then(note_of_drawings));
        notes.extend(self.note_of_title());
        let mut exchanged = self.update.parts.iter().filter(|part| part.is_exchanged);
        if self.resets_pads && exchanged.next().is_none() {
            notes.push(
                "reset_pads is for parts that get a footprint, and no part does. Name them in \
                 refresh"
                    .into(),
            );
        }
        for (reference, problem) in &self.update.problems {
            match problem {
                Problem::NoFootprint => notes.push(format!(
                    "{reference} names no footprint, so it does not come to the board"
                )),
                Problem::Twice => notes.push(format!(
                    "the board has the part of the symbol {reference} more than once. Delete the \
                     ones that are too many, because only one of them follows the schematic"
                )),
                _ => {}
            }
        }
        notes.extend(self.footprints_of_variants());
        let without_pad = self.pins_without_pad().into_iter();
        notes.extend(without_pad.map(|part| part.note));
        notes.extend(self.pads_without_net());
        for net in self.update.nets.iter().filter(|net| !net.others.is_empty()) {
            notes.push(format!(
                "the pads of {} are on {} and {} now. Its copper goes to {}, so it has to be cut",
                net.from,
                net.to,
                net.others.join(", "),
                net.to
            ));
        }
        if !self.old_variants.is_empty() {
            notes.push(format!(
                "the board has variants that the schematic does not have: {}. They stay as they \
                 are. When one has only another name now, delete the old one in KiCad",
                self.old_variants.join(", ")
            ));
        }
        for left in &self.update.left {
            let (net, copper) = (&left.net, &self.placed.copper[&left.net]);
            if !left.is_deleted && !copper.free.is_empty() {
                notes.push(format!(
                    "{net} has copper and no pad any more. delete_copper takes the copper away"
                ));
            } else if copper.held > 0 {
                notes.push(format!(
                    "{net} has no pad any more, and {} of its tracks, vias, and zones stay: they \
                     are locked, in a group, or in a tuning pattern",
                    copper.held
                ));
            }
        }
        notes
    }

    /// KiCad's own update leaves the title block alone, and nobody misses it.
    fn note_of_title(&self) -> Option<String> {
        if self.title_rows.is_empty() || self.update.title.is_some() {
            return None;
        }
        let rows = self.title_rows.iter().map(|row| {
            let TitleRow { name, from, to } = row;
            format!("{name} '{from}' and not '{to}'")
        });
        Some(format!(
            "the title block of the board is not that of the main sheet: {}. The revision in the \
             files for the factory is from the board. title takes over what the sheet says",
            rows.collect::<Vec<_>>().join(", ")
        ))
    }

    /// The parts with pins that no pad of their footprint belongs to.
    fn pins_without_pad(&self) -> Vec<PinsWithoutPad> {
        let mut found = Vec::new();
        let exchanged = self.update.parts.iter().filter(|part| part.is_exchanged);
        let exchanged: BTreeSet<usize> = exchanged.map(|part| part.wanted).collect();
        for (index, part) in self.wanted.iter().enumerate() {
            let placed = self.update.pairs.get(&index).copied();
            let placed = placed.filter(|_| !exchanged.contains(&index));
            let pads: BTreeSet<&str> = match placed {
                Some(placed) => {
                    let pads = self.placed.parts[placed].pads.iter();
                    pads.map(|(number, _)| number.as_str()).collect()
                }
                None => {
                    let own = self.footprints.get(&part.footprint);
                    let Some(own) = own.and_then(FoundFootprint::definition) else {
                        continue;
                    };
                    own.pads.iter().map(String::as_str).collect()
                }
            };
            let pins = part.pads.keys().filter(|pin| !pads.contains(pin.as_str()));
            let pins: Vec<&str> = pins.map(String::as_str).collect();
            if !pins.is_empty() {
                let note = format!(
                    "{}: {} has no pad for pin {}",
                    part.reference,
                    part.footprint,
                    pins.join(", ")
                );
                found.push(PinsWithoutPad {
                    reference: part.reference.clone(),
                    note,
                    is_new: placed.is_none(),
                });
            }
        }
        found
    }

    /// New pads of parts that no symbol gives a net.
    fn pads_without_net(&self) -> impl Iterator<Item = String> + '_ {
        let parts = self.wanted.iter().filter(|part| part.placed_id.is_some());
        parts.filter_map(|part| {
            let own = self.footprints.get(&part.footprint)?.definition()?;
            let has_net =
                |pad: &&String| part.pads.get(*pad).is_some_and(|own| !own.net.is_empty());
            let pads: Vec<&str> = own
                .pads
                .iter()
                .filter(|pad| !has_net(pad))
                .map(String::as_str)
                .collect();
            (!pads.is_empty()).then(|| {
                format!(
                    "{}: pad {} has no net. Only a symbol in the schematic can give it one",
                    part.reference,
                    pads.join(", ")
                )
            })
        })
    }

    fn json(&self, made: Option<&UpdatedBoard>) -> Value {
        let update = &self.update;
        let add = update.add.iter().enumerate().map(|(place, index)| {
            let part = &self.wanted[*index];
            let from = match self.footprints.get(&part.footprint) {
                Some(FoundFootprint::Library(_)) => Some("library"),
                Some(FoundFootprint::Board(_)) => Some("board"),
                _ => None,
            };
            json!({
                "ref": part.reference,
                "value": part.value,
                "footprint": part.footprint,
                "sheet": part.sheet,
                "from": from,
                "at": made.map(|made| made.added_at[place]),
            })
        });
        let change = update.parts.iter().filter_map(|part| {
            let differences = part.differences.iter().filter(|one| !is_field(one));
            let differences = differences
                .map(|one| json!({"what": name_of(&one.what), "from": one.from, "to": one.to}));
            let differences: Vec<Value> = differences.collect();
            (part.is_exchanged || !differences.is_empty()).then(|| {
                json!({
                    "ref": self.placed.parts[part.placed].reference,
                    "newFootprint": part.is_exchanged,
                    "changes": differences,
                })
            })
        });
        let extra = update.extra.iter().map(|extra| {
            let part = &self.placed.parts[extra.placed];
            json!({
                "ref": part.reference,
                "value": part.value,
                "footprint": part.footprint,
                "locked": part.is_locked,
                "deleted": extra.is_deleted,
            })
        });
        let nets = update.nets.iter().map(|net| {
            json!({
                "from": net.from,
                "to": net.to,
                "copper": self.copper_of(&net.from),
            })
        });
        let old_nets = update.left.iter().map(|left| {
            json!({
                "net": left.net,
                "copper": self.copper_of(&left.net),
                "deleted": left.is_deleted,
            })
        });
        let title = self.title_rows.iter();
        let title = title.map(|row| json!({"what": row.name, "from": row.from, "to": row.to}));
        json!({
            "upToDate": update.is_empty(),
            "summary": self.summary(),
            "add": add.collect::<Vec<_>>(),
            "change": change.collect::<Vec<_>>(),
            "fields": self.fields(),
            "variants": update.variants.iter().map(|own| &own.name).collect::<Vec<_>>(),
            "titleBlock": title.collect::<Vec<_>>(),
            "extra": extra.collect::<Vec<_>>(),
            "nets": nets.collect::<Vec<_>>(),
            "oldNets": old_nets.collect::<Vec<_>>(),
            "leftOnPads": [],
            "padSettings": made.map_or_else(Vec::new, pad_settings),
            "notes": self.notes(made),
        })
    }

    /// Tracks and vias on the pads that changed, still of the net from before.
    fn left_on_pads(&self, saved: &dyn SavedBoard, text: &str) -> Result<Value> {
        let has_other_pads = |part: &&PartUpdate| {
            let mut differences = part.differences.iter();
            part.is_exchanged || differences.any(|one| matches!(one.what, Aspect::Pad(_)))
        };
        let parts = self.update.parts.iter().filter(has_other_pads);
        let parts = parts.map(|part| self.wanted[part.wanted].reference.as_str());
        let parts: BTreeSet<&str> = parts.collect();
        if parts.is_empty() {
            return Ok(json!([]));
        }
        let board = saved.geometry(text)?;
        let left = parts.iter().flat_map(|part| foreign_on_pads(&board, part));
        Ok(left.collect())
    }

    fn copper_of(&self, net: &str) -> Option<usize> {
        self.placed.copper.get(net).map(Copper::count)
    }

    /// How much there is of each kind of change.
    fn summary(&self) -> Value {
        let update = &self.update;
        let differences = || update.parts.iter().flat_map(|part| &part.differences);
        let of =
            |is_meant: fn(&Difference) -> bool| differences().filter(|one| is_meant(one)).count();
        let deleted = update.extra.iter().filter(|extra| extra.is_deleted).count();
        json!({
            "added": update.add.len(),
            "deleted": deleted,
            "extra": update.extra.len() - deleted,
            "footprints": update.parts.iter().filter(|part| part.is_exchanged).count(),
            "values": of(|one| one.what == Aspect::Value),
            "pads": of(|one| matches!(one.what, Aspect::Pad(_))),
            "nets": update.nets.len(),
            "fields": of(is_field),
            "variants": of(|one| matches!(one.what, Aspect::Variant(_))),
        })
    }

    /// The changes of fields, which are nearly always the most and matter the
    /// least. Each has all parts that get it.
    fn fields(&self) -> Vec<Value> {
        let mut changes: BTreeMap<_, Vec<&str>> = BTreeMap::new();
        for part in &self.update.parts {
            for one in &part.differences {
                if let Aspect::Field(name) = &one.what {
                    let refs = changes.entry((name, &one.from, &one.to)).or_default();
                    refs.push(&self.placed.parts[part.placed].reference);
                }
            }
        }
        let changes = changes.into_iter().map(
            |((name, from, to), refs)| json!({"field": name, "from": from, "to": to, "refs": refs}),
        );
        changes.collect()
    }
}

/// Texts that another footprint has put back.
fn note_of_texts(made: &UpdatedBoard) -> Option<String> {
    let texts = made.made_anew.iter().flat_map(|part| {
        let texts = part.reset_texts.iter();
        texts.map(|text| format!("{}.{text}", part.reference))
    });
    let texts: Vec<String> = texts.collect();
    (!texts.is_empty()).then(|| {
        format!(
            "{}: the new footprint is not as large as the old one, so these texts are where it \
             has them and no longer where they were on the board. d.set_text moves them",
            texts.join(", ")
        )
    })
}

/// What somebody had drawn on a part, which is gone with its old footprint.
fn note_of_drawings(made: &UpdatedBoard) -> Option<String> {
    let parts = made.made_anew.iter().filter_map(|part| {
        let layers = part.lost_drawings.iter();
        let layers = layers.map(|(layer, count)| format!("{count} on {layer}"));
        let layers: Vec<String> = layers.collect();
        (!layers.is_empty()).then(|| format!("{} ({})", part.reference, layers.join(", ")))
    });
    let parts: Vec<String> = parts.collect();
    (!parts.is_empty()).then(|| {
        format!(
            "lines and texts that only the board had went with the old footprint: {}. Draw in the \
             library what has to stay",
            parts.join(", ")
        )
    })
}

fn title_rows(board: &TitleBlock, new: &TitleBlock) -> Vec<TitleRow> {
    let old: BTreeMap<String, &str> = board.rows().into_iter().collect();
    let rows = new.rows().into_iter().filter_map(|(name, to)| {
        let from = old.get(&name).copied().unwrap_or_default();
        (from != to).then(|| TitleRow {
            from: from.into(),
            to: to.into(),
            name,
        })
    });
    rows.collect()
}

/// What was set on the pads of the parts that got a footprint. Pads with the same
/// setting and the same end stand together.
fn pad_settings(made: &UpdatedBoard) -> Vec<Value> {
    let settings = made.made_anew.iter().flat_map(|part| {
        let mut groups: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
        for own in &part.settings {
            let is_of_pad = own.pad.is_some();
            let group = (is_of_pad, &own.name, &own.value, &own.library, own.is_kept);
            let pads = groups.entry(group).or_default();
            pads.extend(own.pad.as_ref().map(|pad| (natural(pad), pad)));
        }
        groups.into_iter().map(|(group, pads)| {
            let (is_of_pad, name, value, library, is_kept) = group;
            let pads: Vec<&String> = pads.into_iter().map(|(_, pad)| pad).collect();
            json!({
                "ref": part.reference,
                "pads": is_of_pad.then_some(pads),
                "setting": name,
                "value": value,
                "library": library,
                "kept": is_kept,
            })
        })
    });
    settings.collect()
}

fn is_field(difference: &Difference) -> bool {
    matches!(difference.what, Aspect::Field(_))
}

fn name_of(aspect: &Aspect) -> String {
    match aspect {
        Aspect::Symbol => "symbol".into(),
        Aspect::Reference => "reference".into(),
        Aspect::Value => "value".into(),
        Aspect::Footprint => "footprint".into(),
        Aspect::Field(name) => format!("field {name}"),
        Aspect::Unfitted => "dnp".into(),
        Aspect::NotInBom => "exclude from BOM".into(),
        Aspect::NotInPositions => "exclude from position files".into(),
        Aspect::Variant(name) => format!("variant {name}"),
        Aspect::Pad(number) => format!("net of pad {number}"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use pcbcraft_domain::board_update::{NewPart, PadNet, PlacedPart};
    use pcbcraft_domain::footprint::Setting;
    use pcbcraft_domain::geometry::BoardGeometry;
    use pcbcraft_domain::schematic::Stamp;
    use pcbcraft_domain::validate::{Severity, ViolationItem};

    use super::*;
    use crate::ports::{Copper as Track, Definition, Edit, OpenBoard, Original, Part, SavedState};

    /// A board file is a list of references, `R1 R2`. A part keeps its symbol
    /// when its reference is there.
    #[derive(Default)]
    struct Project {
        file: Arc<Mutex<String>>,
        wanted: Vec<WantedPart>,
        variants: Vec<Variant>,
        placed_variants: Vec<Variant>,
        /// Of the main sheet and of the board.
        titles: [TitleBlock; 2],
        missing: Option<&'static str>,
        /// A footprint that no library has.
        gone: &'static str,
        /// A footprint whose file is damaged.
        damaged: &'static str,
        is_only_on_board: bool,
        copper: BTreeMap<String, Copper>,
        geometry: BoardGeometry,
        /// What KiCad finds in every board.
        finds: Option<&'static str>,
        /// About this part, and only when the board has it.
        finds_from: &'static str,
        is_locked: bool,
        /// What the update says about the parts that got a footprint.
        made_anew: Vec<NewPart>,
        waiting: Mutex<Option<WaitingChange>>,
    }

    /// The file with a text that is not saved.
    struct Opened {
        file: Arc<Mutex<String>>,
        text: String,
        is_saved: bool,
    }

    fn part(reference: &str) -> WantedPart {
        WantedPart {
            paths: vec![format!("/{reference}")],
            reference: reference.into(),
            footprint: "own:R".into(),
            ..WantedPart::default()
        }
    }

    impl Project {
        fn new(board: &str, wanted: &[&str]) -> Self {
            Self {
                file: Arc::new(Mutex::new(board.into())),
                wanted: wanted.iter().map(|reference| part(reference)).collect(),
                ..Self::default()
            }
        }

        fn update(&self, change: impl FnOnce(&mut Request)) -> Result<Value> {
            let mut request = Request {
                apply: true,
                ..Request::default()
            };
            change(&mut request);
            let desk = Desk {
                schematic: Path::new("/a.kicad_sch"),
                board: Path::new("/a.kicad_pcb"),
                files: self,
                saved: self,
                waiting: self,
            };
            update(&desk, &request)
        }

        fn has(&self) -> String {
            self.file.lock().unwrap().clone()
        }
    }

    #[test]
    fn a_board_gets_the_variants_of_the_schematic_and_keeps_its_own() {
        let variant = |name: &str| Variant {
            name: name.into(),
            ..Variant::default()
        };
        let mut project = Project::new("R1", &["R1"]);
        project.wanted[0].pads = [("1".to_string(), PadNet::default())].into();
        project.variants = vec![variant("Lite")];
        project.placed_variants = vec![variant("Old")];
        let mut lite = pcbcraft_domain::variant::Variation::new("Lite");
        lite.dnp = Some(true);
        project.wanted[0].variants.insert("Lite".into(), lite);
        let told = project.update(|request| request.apply = false).unwrap();
        assert_eq!(told["upToDate"], false, "{told}");
        assert_eq!(told["variants"], json!(["Lite"]), "{told}");
        assert_eq!(told["summary"]["variants"], 1, "{told}");
        let change = json!([{"what": "variant Lite", "from": "as usual", "to": "dnp: yes"}]);
        assert_eq!(told["change"][0]["changes"], change, "{told}");
        assert!(told["notes"][0].as_str().unwrap().contains("Old"), "{told}");
        project.wanted[0].variants.clear();
        project.placed_variants = project.variants.clone();
        let named = [("Lite".to_string(), "own:R_1206".to_string())];
        project.wanted[0].other_footprints = named.into();
        let told = project.update(|request| request.apply = false).unwrap();
        assert_eq!(told["upToDate"], true, "{told}");
        let note = told["notes"][0].as_str().unwrap();
        assert!(note.contains("own:R_1206 in the variant Lite"), "{told}");
    }

    #[test]
    fn a_board_says_that_its_revision_is_old_and_takes_the_new_one_when_asked() {
        let title = |revision: &str, comments: &[&str]| TitleBlock {
            title: "Own".into(),
            stamp: Stamp {
                revision: revision.into(),
                comments: comments.iter().map(|own| own.to_string()).collect(),
                ..Stamp::default()
            },
        };
        let mut project = Project::new("R1", &["R1"]);
        project.wanted[0].pads = [("1".to_string(), PadNet::default())].into();
        project.titles = [title("4", &[]), title("3", &["only here"])];
        let told = project.update(|request| request.apply = false).unwrap();
        assert_eq!(told["upToDate"], true, "{told}");
        let row = json!([{"what": "revision", "from": "3", "to": "4"}]);
        assert_eq!(told["titleBlock"], row, "{told}");
        let note = told["notes"][0].as_str().unwrap();
        assert!(note.contains("revision '3' and not '4'"), "{note}");
        let told = project
            .update(|request| request.wishes.title = true)
            .unwrap();
        let fits = (&told["upToDate"], &told["saved"], &told["notes"]);
        assert_eq!(fits, (&json!(false), &json!(true), &json!([])), "{told}");

        // A sheet without a revision does not take that of the board away.
        project.titles = [title("", &[]), title("3", &[])];
        let told = project
            .update(|request| request.wishes.title = true)
            .unwrap();
        assert_eq!(
            (&told["upToDate"], &told["titleBlock"]),
            (&json!(true), &json!([]))
        );
    }

    #[test]
    fn a_footprint_that_is_replaced_does_not_have_to_be_in_a_library() {
        let mut project = Project::new("R1", &["R1"]);
        project.gone = "own:R";
        project.wanted[0].footprint = "own:New".into();
        let told = project.update(|request| request.apply = false).unwrap();
        assert_eq!(told["problems"], json!([]), "{told}");
        project.gone = "own:New";
        let told = project.update(|request| request.apply = false).unwrap();
        assert_eq!(told["problems"], json!(["R1: gone"]), "{told}");
        // Nor does its file have to be in order. That of the new one has to.
        (project.gone, project.damaged) = ("", "own:R");
        let told = project.update(|request| request.apply = false).unwrap();
        assert_eq!(told["problems"], json!([]), "{told}");
        project.damaged = "own:New";
        let refused = project.update(|request| request.apply = false).unwrap_err();
        assert_eq!(refused.to_string(), "own:New ends too early");
    }

    #[test]
    fn the_answer_names_what_a_new_footprint_kept_and_what_it_dropped() {
        let mut project = Project::new("R1 R2", &["R1", "R2"]);
        let set = |pad: Option<&str>, library: Option<&str>| Setting {
            pad: pad.map(String::from),
            name: "zone_connect".into(),
            value: "solid".into(),
            library: library.map(String::from),
            is_kept: library.is_none(),
        };
        project.made_anew = vec![NewPart {
            reference: "R1".into(),
            settings: vec![
                set(Some("10"), None),
                set(Some("2"), None),
                set(Some("2"), None),
                set(Some("1"), Some("none")),
                set(None, None),
            ],
            reset_texts: vec!["Reference".into(), "Value".into()],
            lost_drawings: [("B.SilkS".to_string(), 2), ("B.Cu".to_string(), 1)].into(),
        }];
        let refresh = |request: &mut Request| {
            request.apply = false;
            request.wishes.refresh = ["R1".to_string()].into();
        };
        let told = project.update(refresh).unwrap();
        let one = |pads: Value, library: Value, kept: bool| {
            json!({"ref": "R1", "pads": pads, "setting": "zone_connect", "value": "solid",
                   "library": library, "kept": kept})
        };
        let expected = json!([
            one(Value::Null, Value::Null, true),
            one(json!(["2", "10"]), Value::Null, true),
            one(json!(["1"]), json!("none"), false),
        ]);
        assert_eq!(told["padSettings"], expected, "{told}");
        let note = told["notes"][0].as_str().unwrap();
        assert!(note.starts_with("R1.Reference, R1.Value: "), "{note}");
        let note = told["notes"][1].as_str().unwrap();
        assert!(note.contains(": R1 (1 on B.Cu, 2 on B.SilkS). "), "{note}");

        // Without a part that gets a footprint there is nothing to reset.
        project.made_anew.clear();
        let reset = |request: &mut Request| request.wishes.reset_pads = true;
        let told = project.update(reset).unwrap();
        let note = told["notes"][0].as_str().unwrap();
        assert!(note.contains("Name them in refresh"), "{note}");
    }

    impl BoardUpdater for Project {
        fn wanted(&self, _: &Path) -> Result<Wanted> {
            Ok(Wanted {
                parts: self.wanted.clone(),
                variants: self.variants.clone(),
                title: self.titles[0].clone(),
            })
        }

        fn text(&self, _: &Path) -> Result<String> {
            Ok(self.has())
        }

        fn placed(&self, text: &str) -> Result<PlacedBoard> {
            let part = |reference: &str| PlacedPart {
                id: reference.into(),
                path: Some(format!("/{reference}")),
                reference: reference.into(),
                footprint: "own:R".into(),
                pads: vec![("1".into(), PadNet::default())],
                ..PlacedPart::default()
            };
            Ok(PlacedBoard {
                parts: text.split_whitespace().map(part).collect(),
                variants: self.placed_variants.clone(),
                copper: self.copper.clone(),
                title: self.titles[1].clone(),
            })
        }

        fn footprints(
            &self,
            _: &Path,
            _: &str,
            ids: &BTreeSet<&str>,
        ) -> Result<BTreeMap<String, FoundFootprint>> {
            ensure!(
                !ids.contains(self.damaged),
                "{} ends too early",
                self.damaged
            );
            let own = Definition {
                text: String::new(),
                original: String::new(),
                pads: ["1".to_string()].into(),
            };
            let own = match self.missing {
                Some(why) => FoundFootprint::Missing(why.into()),
                None if self.is_only_on_board => FoundFootprint::Board(own),
                None => FoundFootprint::Library(own),
            };
            let found = ids.iter().map(|id| match *id == self.gone {
                true => (id.to_string(), FoundFootprint::Missing("gone".into())),
                false => (id.to_string(), own.clone()),
            });
            Ok(found.collect())
        }

        fn updated(
            &self,
            text: &str,
            wanted: &[WantedPart],
            placed: &PlacedBoard,
            update: &BoardUpdate,
            _: &BTreeMap<String, FoundFootprint>,
        ) -> Result<UpdatedBoard> {
            let gone = update.extra.iter().filter(|extra| extra.is_deleted);
            let gone: Vec<&str> = gone
                .map(|extra| placed.parts[extra.placed].reference.as_str())
                .collect();
            let kept = text.split_whitespace().filter(|own| !gone.contains(own));
            let new = update
                .add
                .iter()
                .map(|index| wanted[*index].reference.as_str());
            Ok(UpdatedBoard {
                text: kept.chain(new).collect::<Vec<_>>().join(" "),
                added_at: vec![[1.0, 2.0]; update.add.len()],
                made_anew: self.made_anew.clone(),
            })
        }

        fn check(&self, _: &Path, _: &Path, text: &str) -> Result<(Vec<Violation>, String)> {
            let finds = self.finds.filter(|_| text.contains(self.finds_from));
            let found = finds.map(|kind| Violation {
                check: "drc".into(),
                severity: Severity::Error,
                kind: kind.into(),
                description: "wrong".into(),
                items: vec![ViolationItem {
                    description: format!("Pad 7 [GND] of {} on F.Cu", self.finds_from),
                    uuid: None,
                    x_mm: None,
                    y_mm: None,
                }],
            });
            Ok((found.into_iter().collect(), text.to_string()))
        }
    }

    impl OpenBoard for Opened {
        fn backup(&self) -> Option<PathBuf> {
            self.is_saved.then(|| "/before".into())
        }

        fn text(&mut self) -> Result<String> {
            Ok(self.text.clone())
        }

        fn undo(&mut self) -> Result<()> {
            self.text = self.file.lock().unwrap().clone();
            Ok(())
        }

        fn save(&mut self) -> Result<()> {
            self.file.lock().unwrap().clone_from(&self.text);
            self.is_saved = true;
            Ok(())
        }

        fn cli(&mut self) -> Option<PathBuf> {
            unreachable!()
        }

        fn nets(&mut self) -> Result<Vec<String>> {
            unreachable!()
        }

        fn copper(&mut self) -> Result<Vec<Track>> {
            unreachable!()
        }

        fn parts(&mut self) -> Result<Vec<Part>> {
            unreachable!()
        }

        fn originals(&mut self, _: &[String]) -> Result<Vec<Original>> {
            unreachable!()
        }

        fn altered(&mut self, _: &[Original]) -> Result<Vec<String>> {
            unreachable!()
        }

        fn change(&mut self, _: &str, _: &[Edit]) -> Result<()> {
            unreachable!()
        }

        fn refill_zones(&mut self) -> Result<()> {
            unreachable!()
        }
    }

    impl SavedBoard for Project {
        fn locked(&self, _: &Path) -> bool {
            self.is_locked
        }

        fn open(&self, _: &Path) -> Result<Box<dyn OpenBoard>> {
            unreachable!()
        }

        fn open_with(&self, _: &Path, old: &str, text: String) -> Result<Box<dyn OpenBoard>> {
            assert_eq!(self.has(), old);
            Ok(Box::new(Opened {
                file: Arc::clone(&self.file),
                text,
                is_saved: false,
            }))
        }

        fn compare(&self, _: &Path, open: &str) -> Result<SavedState> {
            let differences = self.differences(&self.has(), open)?;
            Ok(match differences.is_empty() {
                true => SavedState::Same,
                false => SavedState::Unsaved(differences),
            })
        }

        fn differences(&self, one: &str, other: &str) -> Result<Vec<String>> {
            Ok((one != other).then(|| other.into()).into_iter().collect())
        }

        fn side_effects(&self, _: &str, _: &str, _: &[Edit]) -> Result<Vec<String>> {
            unreachable!()
        }

        fn ids_within(&self, _: &str, _: &str) -> Result<Vec<String>> {
            unreachable!()
        }

        fn geometry(&self, _: &str) -> Result<BoardGeometry> {
            Ok(self.geometry.clone())
        }

        fn drc(&self, _: &Path, _: &str, _: bool) -> Result<Vec<Violation>> {
            unreachable!()
        }
    }

    impl WaitingChanges for Project {
        fn load(&self, _: &Path) -> Result<Option<WaitingChange>> {
            Ok(self.waiting.lock().unwrap().clone())
        }

        fn store(&self, _: &Path, change: &WaitingChange) -> Result<()> {
            *self.waiting.lock().unwrap() = Some(change.clone());
            Ok(())
        }

        fn clear(&self, _: &Path) -> Result<()> {
            *self.waiting.lock().unwrap() = None;
            Ok(())
        }
    }

    fn problem(answer: &Value) -> &str {
        assert_eq!(
            (&answer["ok"], &answer["saved"]),
            (&json!(false), &json!(false))
        );
        answer["problems"][0].as_str().unwrap()
    }

    #[test]
    fn a_new_part_is_told_first_and_added_when_asked() {
        let project = Project::new("R1", &["R1", "R2"]);
        let answer = project.update(|it| it.apply = false).unwrap();
        assert_eq!(answer["add"][0]["ref"], "R2", "{answer}");
        assert_eq!(answer["add"][0]["at"], json!([1.0, 2.0]));
        assert_eq!(
            (&answer["ok"], &answer["saved"]),
            (&json!(true), &json!(false))
        );
        assert_eq!(project.has(), "R1");
        let answer = project.update(|_| {}).unwrap();
        assert_eq!(
            (&answer["saved"], &answer["backup"]),
            (&json!(true), &json!("/before"))
        );
        assert_eq!(project.has(), "R1 R2");
        let answer = project.update(|_| {}).unwrap();
        assert_eq!(
            (&answer["upToDate"], &answer["saved"]),
            (&json!(true), &json!(false))
        );
    }

    #[test]
    fn what_matters_is_apart_from_the_fields() {
        let mut project = Project::new("R1 R2", &["R1", "R2", "R3"]);
        for part in &mut project.wanted {
            part.fields = vec![("LCSC".into(), "C1".into())];
        }
        project.wanted[1].value = "10k".into();
        let answer = project.update(|it| it.apply = false).unwrap();
        let value = json!({"what": "value", "from": "", "to": "10k"});
        assert_eq!(
            answer["change"],
            json!([{"ref": "R2", "newFootprint": false, "changes": [value]}])
        );
        assert_eq!(
            answer["fields"],
            json!([{"field": "LCSC", "from": null, "to": "C1", "refs": ["R1", "R2"]}])
        );
        assert_eq!(
            answer["summary"],
            json!({
                "added": 1, "deleted": 0, "extra": 0, "footprints": 0, "values": 1, "pads": 0,
                "nets": 0, "fields": 2, "variants": 0,
            })
        );
    }

    #[test]
    fn copper_without_a_pad_is_offered_until_only_held_copper_is_left() {
        let mut project = Project::new("R1", &["R1"]);
        let copper = |free: &[&str], held| Copper {
            free: free.iter().map(|id| id.to_string()).collect(),
            held,
        };
        project.copper = [("OLD".into(), copper(&["t1"], 2))].into();
        let answer = project.update(|it| it.apply = false).unwrap();
        let old = |is_deleted| json!([{"net": "OLD", "copper": 3, "deleted": is_deleted}]);
        assert_eq!(
            (&answer["oldNets"], &answer["upToDate"]),
            (&old(false), &json!(true))
        );
        let note = |answer: &Value| answer["notes"][0].as_str().unwrap().to_string();
        assert!(note(&answer).contains("delete_copper"), "{answer}");
        let answer = project.update(|it| it.wishes.delete_copper = true).unwrap();
        assert_eq!(
            (&answer["oldNets"], &answer["saved"]),
            (&old(true), &json!(true))
        );
        assert!(note(&answer).contains("2 of its tracks"), "{answer}");
        project.copper = [("OLD".into(), copper(&[], 2))].into();
        let answer = project.update(|it| it.wishes.delete_copper = true).unwrap();
        assert_eq!(answer["upToDate"], true, "{answer}");
        assert!(note(&answer).contains("2 of its tracks"), "{answer}");
    }

    #[test]
    fn tracks_of_the_old_net_on_a_pad_are_named() {
        let mut project = Project::new("R1 R2", &["R1", "R2"]);
        project.geometry = (**crate::geometry::samples::draft().board()).clone();
        for shape in &mut project.geometry.shapes {
            if shape.pad.is_some() {
                shape.net = Some("NEW".into());
            }
        }
        let new = PadNet {
            net: "NEW".into(),
            ..PadNet::default()
        };
        project.wanted[0].pads.insert("1".into(), new);
        for apply in [false, true] {
            let answer = project.update(|it| it.apply = apply).unwrap();
            let left = json!([{
                "pad": "R1.2", "net": "NEW", "nets": ["SDA"], "tracks": 1, "vias": 0,
                "lengthMm": 2.0, "ids": ["stub"],
            }]);
            assert_eq!(answer["leftOnPads"], left, "{answer}");
        }
        // Nothing changed at the pads.
        let mut project = Project::new("R1", &["R1"]);
        project.wanted[0].value = "10k".into();
        let answer = project.update(|it| it.apply = false).unwrap();
        assert_eq!(answer["leftOnPads"], json!([]));
    }

    #[test]
    fn what_is_in_the_way_is_said_before_anything_changes() {
        let refused = |change: fn(&mut Project)| {
            let mut project = Project::new("R1", &["R1", "R2"]);
            change(&mut project);
            let answer = project.update(|it| it.wishes.refresh = ["R1".to_string()].into());
            assert_eq!(project.has(), "R1");
            answer
        };
        let locked = refused(|it| it.is_locked = true).unwrap_err().to_string();
        assert!(locked.contains("Tools > Update PCB"), "{locked}");
        let waits = |it: &mut Project| {
            it.waiting = Mutex::new(Some(WaitingChange::of_file("GND", "R1")));
        };
        let waits = refused(waits).unwrap_err().to_string();
        assert!(waits.contains("'GND' waits"), "{waits}");
        let missing = refused(|it| it.missing = Some("it is gone")).unwrap();
        assert_eq!(problem(&missing), "R2, R1: it is gone");
        let stale = refused(|it| it.is_only_on_board = true).unwrap();
        assert!(
            problem(&stale).contains("R1: the library of own:R"),
            "{stale}"
        );
        let wrong = refused(|it| (it.finds, it.finds_from) = (Some("net_conflict"), "R2")).unwrap();
        assert!(problem(&wrong).contains("see parity"), "{wrong}");
        let again = refused(|it| it.wanted[0].paths[0] = "/new".into()).unwrap();
        assert!(problem(&again).contains("by_reference"), "{again}");
    }

    #[test]
    fn an_update_with_new_errors_ends_like_a_draft() {
        let mut project = Project::new("R1", &["R1", "R2"]);
        (project.finds, project.finds_from) = (Some("clearance"), "R2");
        let answer = project.update(|_| {}).unwrap();
        assert!(problem(&answer).contains("new errors on the updated board (1)"));
        assert!(problem(&answer).contains("on_errors keep"), "{answer}");
        assert_eq!(answer["takenBack"], true, "{answer}");
        assert_eq!(project.has(), "R1");
        assert_eq!(project.load(Path::new("")).unwrap(), None);

        let answer = project.update(|it| it.on_errors = OnErrors::Keep).unwrap();
        assert!(problem(&answer).contains("kicad_resolve"), "{answer}");
        assert_eq!(answer["kept"], true, "{answer}");
        assert_eq!(project.has(), "R1");
        let change = project.load(Path::new("")).unwrap().unwrap();
        assert_eq!(change.checked.as_deref(), Some("R1 R2"));
    }

    #[test]
    fn a_kept_update_is_saved_or_forgotten_by_resolve() {
        let resolved = |decision| {
            let mut project = Project::new("R1", &["R1", "R2"]);
            (project.finds, project.finds_from) = (Some("clearance"), "R2");
            project.update(|it| it.on_errors = OnErrors::Keep).unwrap();
            let board = Path::new("/a.kicad_pcb");
            let mut open = project.open_with(board, "R1", "R1 R2".into()).unwrap();
            let mut desk = live::Desk {
                board,
                open: &mut *open,
                files: &project,
                waiting: &project,
            };
            let answer = live::resolve(&mut desk, decision, false).unwrap();
            assert_eq!(answer["ok"], true, "{answer}");
            assert_eq!(project.load(board).unwrap(), None);
            project.has()
        };
        assert_eq!(resolved(live::Decision::Save), "R1 R2");
        assert_eq!(resolved(live::Decision::TakeBack), "R1");
    }

    #[test]
    fn a_missing_connection_of_a_new_part_does_not_stop_an_update() {
        let mut project = Project::new("R1", &["R1", "R2"]);
        (project.finds, project.finds_from) = (Some("unconnected_items"), "R2");
        let answer = project.update(|_| {}).unwrap();
        assert_eq!(answer["saved"], true, "{answer}");
        assert_eq!(answer["drc"]["unrouted"]["after"], 1, "{answer}");
    }

    #[test]
    fn what_the_board_had_before_does_not_stop_an_update() {
        let mut project = Project::new("R1", &["R1", "R2"]);
        project.wanted[0]
            .pads
            .insert("M1".into(), PadNet::default());
        project.finds = Some("net_conflict");
        project.finds_from = "R1";
        let answer = project.update(|_| {}).unwrap();
        assert_eq!(answer["saved"], true, "{answer}");
        assert_eq!(answer["notes"], json!(["R1: own:R has no pad for pin M1"]));
        assert_eq!(answer["parity"][0]["rule"], "net_conflict");
        // The same from the update itself is a mistake.
        let mut project = Project::new("R1", &["R1", "R2"]);
        project.finds = Some("net_conflict");
        project.finds_from = "R2";
        assert!(problem(&project.update(|_| {}).unwrap()).contains("see parity"));
    }

    #[test]
    fn a_note_about_one_part_does_not_excuse_another() {
        let mut project = Project::new("R1", &["R1", "R2", "R20"]);
        project.wanted[1].pads.insert("7".into(), PadNet::default());
        (project.finds, project.finds_from) = (Some("net_conflict"), "R20");
        assert!(problem(&project.update(|_| {}).unwrap()).contains("see parity"));
        assert_eq!(project.has(), "R1");
        (project.finds, project.finds_from) = (Some("missing_footprint"), "R2");
        assert!(problem(&project.update(|_| {}).unwrap()).contains("see parity"));
    }

    #[test]
    fn a_part_that_is_only_on_the_board_gets_the_footprint_that_is_asked_for() {
        let project = Project::new("R1 H1", &["R1"]);
        let named = |name: &str| {
            let footprints = [(name.to_string(), "own:Hole".to_string())].into();
            project
                .update(|it| it.wishes.footprints = footprints)
                .unwrap()
        };
        let answer = named("H1");
        assert_eq!(answer["saved"], true, "{answer}");
        assert_eq!(answer["summary"]["footprints"], 1);
        let change = json!({"what": "footprint", "from": "own:R", "to": "own:Hole"});
        assert_eq!(
            answer["change"],
            json!([{"ref": "H1", "newFootprint": true, "changes": [change]}])
        );
        let note = "H1: pad 1 has no net. Only a symbol in the schematic can give it one";
        assert_eq!(answer["notes"], json!([note]));
        assert!(problem(&named("R1")).contains("changed in the schematic"));
        assert!(problem(&named("H2")).contains("no such part"));
    }

    #[test]
    fn what_needs_a_person_is_a_note() {
        let mut project = Project::new("R1 R9", &["R1", "R2", "TP1"]);
        project.wanted[1].pads.insert("7".into(), PadNet::default());
        project.wanted[2].footprint.clear();
        // KiCad complains about the pin, and the note says why.
        project.finds = Some("net_conflict");
        project.finds_from = "R2";
        let answer = project.update(|_| {}).unwrap();
        assert_eq!(answer["saved"], true, "{answer}");
        assert_eq!(
            answer["notes"],
            json!([
                "TP1 names no footprint, so it does not come to the board",
                "R2: own:R has no pad for pin 7"
            ])
        );
        assert_eq!(answer["extra"][0]["ref"], "R9");
        assert_eq!(answer["parity"][0]["rule"], "net_conflict", "{answer}");
        assert_eq!(project.has(), "R1 R9 R2");
        let answer = project.update(|it| it.wishes.delete_extra = true).unwrap();
        assert_eq!(answer["extra"][0]["deleted"], true, "{answer}");
        assert_eq!(project.has(), "R1 R2");
    }
}
