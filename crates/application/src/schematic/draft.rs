//! A draft: the steps, and the drawing that follows from them.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::{anyhow, ensure, Context, Error, Result};
use pcbcraft_domain::schematic::{mm, Crowd, Drawing, Plan, Schematic};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::take::{State, Taken};
use super::verify::{Findings, Verdict};
use super::{Libraries, Step};
use crate::ports::SchematicTrial;

/// The sheets of a schematic, to ask them about parts and nets. This takes no
/// library.
pub struct Sheets {
    pub schematic: Arc<Schematic>,
    pub(super) plan: Arc<Plan>,
}

impl Sheets {
    pub fn new(schematic: Schematic) -> Self {
        let schematic = Arc::new(schematic);
        Self {
            plan: Arc::new(Plan::new(Arc::clone(&schematic))),
            schematic,
        }
    }
}

/// The schematic that drafts start from.
pub struct Basis {
    sheets: Sheets,
    pub(super) libraries: Rc<Libraries>,
    /// The copy of the project that KiCad looks at.
    pub(super) trial: OnceCell<Arc<dyn SchematicTrial>>,
    /// What KiCad says about it.
    pub(super) findings: OnceCell<Findings>,
}

impl Basis {
    pub fn new(schematic: Schematic, libraries: Rc<Libraries>) -> Self {
        Self {
            sheets: Sheets::new(schematic),
            libraries,
            trial: OnceCell::new(),
            findings: OnceCell::new(),
        }
    }
}

impl std::ops::Deref for Basis {
    type Target = Sheets;

    fn deref(&self) -> &Sheets {
        &self.sheets
    }
}

/// Changes to a schematic. A copy goes its own way.
#[derive(Clone)]
pub struct Draft {
    basis: Rc<Basis>,
    items: Vec<Item>,
    pub(super) state: State,
    last_id: u32,
    drawn: OnceCell<Arc<Drawn>>,
    /// The copy of the project that KiCad looks at.
    pub(super) trial: OnceCell<Arc<dyn SchematicTrial>>,
    /// What KiCad says about it as it is now, when it was asked.
    pub(super) verdict: Option<Verdict>,
    /// The parts that were refused where they should go, and have not found
    /// another place since.
    pub(super) refused: Vec<Refusal>,
}

/// A part that was not placed or moved, because it would stand too near to
/// something.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Refusal {
    pub part: String,
    pub act: Act,
    /// What it would stand too near to.
    pub near: String,
}

/// What was refused for a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Act {
    Place,
    Move,
    /// Another symbol.
    Exchange,
}

/// A step of a draft with its number.
#[derive(Debug, Clone, PartialEq)]
struct Item {
    id: u32,
    step: Step,
}

/// A draft as it looks on the sheets.
pub struct Drawn {
    pub drawing: Drawing,
    /// It with KiCad's ids for the new things, as it goes into the files.
    pub schematic: Schematic,
    /// The ids of the drawing by those ids.
    pub ids: HashMap<String, String>,
}

impl Draft {
    pub fn new(basis: Rc<Basis>) -> Self {
        Self {
            state: State::new(Arc::clone(&basis.plan)),
            basis,
            items: Vec::new(),
            last_id: 0,
            drawn: OnceCell::new(),
            trial: OnceCell::new(),
            verdict: None,
            refused: Vec::new(),
        }
    }

    /// The draft that a list of steps makes. A step without an `id` gets its
    /// place in the list.
    pub fn of(basis: Rc<Basis>, steps: &[Value]) -> Result<Self> {
        let mut draft = Self::new(basis);
        for (index, given) in steps.iter().enumerate() {
            let place = index as u32 + 1;
            let mut step = given.clone();
            let id = step.as_object_mut().and_then(|step| step.remove("id"));
            let id = id.map_or(Some(place), |id| id.as_u64()?.try_into().ok());
            let id = id.with_context(|| format!("step {place}: the id is not a number"))?;
            let is_new = draft.items.iter().all(|item| item.id != id);
            ensure!(is_new, "two steps have the id {id}");
            let step = Step::deserialize(step).with_context(|| format!("step {id}"))?;
            let title = step.title();
            let last = draft.last_id;
            draft.last_id = id - 1;
            let answer = draft.add(step);
            draft.last_id = last.max(id);
            let answer = answer.with_context(|| format!("step {id}, {title}"))?;
            // One that has nothing to do is left out.
            ensure!(
                answer["added"] == true || answer["violations"].is_null(),
                "step {id}, {title}: too near to something: {}. Give it another place, or force: true",
                answer["violations"]
            );
        }
        Ok(draft)
    }

    pub fn basis(&self) -> &Rc<Basis> {
        &self.basis
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// How many steps it has.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Adds a step and says what became of it. A part that would stand too near
    /// to something is not placed without `force`.
    pub fn add(&mut self, step: Step) -> Result<Value> {
        let mut state = self.state.clone();
        let part = match &step {
            Step::Place(own) => Some((own.r#ref.clone(), Act::Place)),
            Step::Move(own) => Some((own.r#ref.clone(), Act::Move)),
            Step::Set(own) if own.symbol.is_some() || own.refresh.is_some() => {
                Some((own.r#ref.clone(), Act::Exchange))
            }
            _ => None,
        };
        let taken = state.take(step, &self.basis);
        let Taken {
            step,
            mut answer,
            crowd,
        } = taken.map_err(|err| self.explained(err))?;
        answer["ok"] = json!(crowd.is_empty());
        answer["added"] = json!(step.is_some());
        if !crowd.is_empty() {
            answer["violations"] = near(&crowd);
        }
        if let Some((part, act)) = part {
            // Each `R?` is another part.
            let is_other = |own: &Refusal| own.part != part || part.contains('?');
            self.refused.retain(is_other);
            if step.is_none() {
                let near: Vec<&str> = crowd.iter().map(|own| own.what.as_str()).collect();
                let near = near.join(", ");
                self.refused.push(Refusal { part, act, near });
            }
        }
        let Some(step) = step else {
            return Ok(answer);
        };
        self.last_id += 1;
        answer["id"] = json!(self.last_id);
        self.items.push(Item {
            id: self.last_id,
            step,
        });
        self.change_to(state);
        Ok(answer)
    }

    /// A script that does not look at an answer learns here why a part is
    /// missing.
    fn explained(&self, err: Error) -> Error {
        let text = format!("{err:#}");
        let mut refused = self.refused.iter().rev();
        match refused.find(|own| text.contains(&format!("no part '{}'", own.part))) {
            Some(Refusal { part, near, .. }) => {
                anyhow!("{part} was not placed, because it would be too near to {near}. {text}")
            }
            None => err,
        }
    }

    fn change_to(&mut self, state: State) {
        self.state = state;
        self.drawn = OnceCell::new();
        self.trial = OnceCell::new();
        self.verdict = None;
    }

    /// Takes the last step back and returns its number.
    pub fn undo(&mut self) -> Result<Option<u32>> {
        let Some(last) = self.items.last().map(|item| item.id) else {
            return Ok(None);
        };
        self.remove(last)?;
        Ok(Some(last))
    }

    /// Takes a step back. One that a later step needs stays.
    pub fn remove(&mut self, id: u32) -> Result<()> {
        let index = self.items.iter().position(|item| item.id == id);
        let index = index.with_context(|| format!("the draft has no step {id}"))?;
        let gone = self.items[index].step.title();
        let mut state = State::new(Arc::clone(&self.basis.plan));
        for item in self.items[..index].iter().chain(&self.items[index + 1..]) {
            let needs = || {
                format!(
                    "step {id}, {gone}, stays: step {}, {}, needs it",
                    item.id,
                    item.step.title()
                )
            };
            let taken = state
                .take(item.step.clone(), &self.basis)
                .with_context(needs)?;
            ensure!(taken.step.is_some() || taken.crowd.is_empty(), needs());
        }
        self.items.remove(index);
        self.change_to(state);
        Ok(())
    }

    /// What the steps do, in a few words each.
    pub(super) fn titles(&self) -> Vec<String> {
        self.items.iter().map(|item| item.step.title()).collect()
    }

    /// The steps as data, with everything written out. [`Draft::of`] makes the
    /// same draft from them.
    pub fn items(&self) -> Vec<Value> {
        let items = self.items.iter().map(|item| {
            let mut value = item.step.json();
            value["id"] = json!(item.id);
            value
        });
        items.collect()
    }

    /// The drawing. It stays the same until the next change.
    pub fn drawn(&self) -> &Arc<Drawn> {
        self.drawn.get_or_init(|| {
            let drawing = self.state.plan.draw();
            let new_id = || Uuid::new_v4().to_string();
            let (schematic, ids) = drawing.schematic.with_ids(&self.basis.schematic, new_id);
            Arc::new(Drawn {
                drawing,
                schematic,
                ids,
            })
        })
    }

    /// The schematic with the draft on it, to ask it and to start from it.
    pub fn as_basis(&self) -> Basis {
        let drawn = self.drawn();
        Basis::new(drawn.schematic.clone(), Rc::clone(&self.basis.libraries))
    }
}

/// What a part stands too near to.
fn near(crowd: &[Crowd]) -> Value {
    let near = crowd.iter().map(|own| {
        json!({"what": own.what, "gapMm": round(mm(own.gap)), "requiredMm": round(mm(own.needed))})
    });
    near.collect()
}

pub(super) fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}
