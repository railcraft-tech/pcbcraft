//! What KiCad says about a draft. Its netlist has to have the connections of the
//! draft, and its ERC no error that was not there before.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use anyhow::{anyhow, bail, Result};
use pcbcraft_domain::names::{is_made_up, is_unconnected};
use pcbcraft_domain::schematic::{shown, Item, Nets, Plan, Schematic, Spot};
use pcbcraft_domain::validate::{Severity, Violation, ViolationItem};
use serde_json::{json, Value};

use super::draft::Draft;
use super::read::set_spot;
use super::Basis;
use crate::geometry::{by_place, by_uuid, total, unmatched};
use crate::ports::{ErcFinding, SchematicFiles, SchematicTrial, TrialNet};

/// What KiCad says about a draft.
#[derive(Clone)]
pub(super) struct Verdict {
    /// The netlist is as it should be, and the ERC has no new errors.
    pub confirmed: bool,
    /// For the caller.
    pub answer: Value,
}

/// What KiCad makes of a schematic.
pub(super) struct Findings {
    nets: Vec<TrialNet>,
    erc: Vec<ErcFinding>,
}

impl Findings {
    fn of(trial: &dyn SchematicTrial) -> Result<Self> {
        std::thread::scope(|scope| {
            let erc = scope.spawn(|| trial.erc());
            let nets = trial.nets()?;
            let erc = erc.join();
            let erc = erc.unwrap_or_else(|_| Err(anyhow!("the ERC crashed")))?;
            Ok(Self { nets, erc })
        })
    }
}

/// A pin of a part: the reference and the number.
type Pin = (String, String);

impl Draft {
    /// The copy of the project with the draft in it. `main` is the file of the
    /// main sheet.
    pub fn trial(
        &self,
        files: &dyn SchematicFiles,
        main: &Path,
    ) -> Result<&Arc<dyn SchematicTrial>> {
        if let Some(trial) = self.trial.get() {
            return Ok(trial);
        }
        let before = &self.basis().schematic;
        let trial = files.trial(main, before, &self.drawn().schematic)?;
        Ok(self.trial.get_or_init(|| Arc::from(trial)))
    }

    /// Lets KiCad check the draft, and says what is different from before.
    pub fn verify(&mut self, files: &dyn SchematicFiles, main: &Path) -> Result<Value> {
        if self.is_empty() {
            bail!("the draft has no steps to check");
        }
        let verdict = match self.verdict.take() {
            Some(known) => known,
            None => self.ask_kicad(files, main)?,
        };
        let answer = verdict.answer.clone();
        self.verdict = Some(verdict);
        Ok(answer)
    }

    fn ask_kicad(&self, files: &dyn SchematicFiles, main: &Path) -> Result<Verdict> {
        let trial = self.trial(files, main)?;
        let basis = self.basis();
        let (before, after) = std::thread::scope(|scope| {
            let after = scope.spawn(|| Findings::of(&**trial));
            let before = basis.findings(files, main);
            let after = after.join();
            (
                before,
                after.unwrap_or_else(|_| Err(anyhow!("the check crashed"))),
            )
        });
        let (before, after) = (before?, after?);
        let old: BTreeSet<Wrong> = wrong(&basis.plan, &before.nets).into_iter().collect();
        let wrong = wrong(&self.state.plan, &after.nets).into_iter();
        let wrong: Vec<Wrong> = wrong.filter(|own| !old.contains(own)).collect();
        let (gone, new) = changes(
            Keys::of(&basis.schematic).keyed(&before.erc),
            Keys::of(&self.drawn().schematic).keyed(&after.erc),
        );
        let errors = new
            .iter()
            .filter(|own| own.finding.violation.severity == Severity::Error);
        let errors = errors.count();
        let confirmed = errors == 0 && wrong.is_empty();
        let summary = self.summary();
        let is_readable = is_readable(&summary);
        // Places of the draft are counted as its steps have them.
        let appeared = new.iter().map(|own| {
            let page = self.state.plan.page(&own.finding.sheet).ok();
            finding_json(own.finding, |value, at| match page {
                Some(page) => self.set_place(value, page, at),
                None => set_spot(value, at, Spot::default()),
            })
        });
        // What a draft makes better is of no use in every detail.
        let is_error = |own: &&Keyed| own.finding.violation.severity == Severity::Error;
        let (gone, gone_warnings): (Vec<&Keyed>, Vec<_>) = gone.iter().partition(is_error);
        let mut by_rule: BTreeMap<&str, usize> = BTreeMap::new();
        for own in gone_warnings {
            *by_rule.entry(&own.finding.violation.kind).or_default() += 1;
        }
        let gone = gone.iter().map(|own| {
            finding_json(own.finding, |value, at| {
                set_spot(value, at, Spot::default())
            })
        });
        let answer = json!({
            "ok": confirmed && is_readable,
            "isReadable": is_readable,
            "errors": errors,
            "appeared": appeared.collect::<Vec<_>>(),
            "gone": gone.collect::<Vec<_>>(),
            "goneWarnings": by_rule,
            "wrong": wrong.iter().map(Wrong::json).collect::<Vec<_>>(),
            "renamedNets": renamed(&before.nets, &after.nets),
            "total": total(violations(before), violations(&after)),
        });
        Ok(Verdict { confirmed, answer })
    }
}

fn violations(findings: &Findings) -> impl Iterator<Item = &Violation> {
    findings.erc.iter().map(|finding| &finding.violation)
}

/// Whether the drawing of a draft has all that it should, and nothing in it is
/// too near to something else.
fn is_readable(summary: &Value) -> bool {
    ["violations", "noRoom"].map(|key| &summary[key]) == [&json!([]); 2]
}

impl Basis {
    /// The copy of the project as it is.
    pub fn trial(
        &self,
        files: &dyn SchematicFiles,
        main: &Path,
    ) -> Result<&Arc<dyn SchematicTrial>> {
        if let Some(trial) = self.trial.get() {
            return Ok(trial);
        }
        let trial = files.trial(main, &self.schematic, &self.schematic)?;
        Ok(self.trial.get_or_init(|| Arc::from(trial)))
    }

    /// What KiCad says about the schematic without a draft.
    fn findings(&self, files: &dyn SchematicFiles, main: &Path) -> Result<&Findings> {
        if let Some(known) = self.findings.get() {
            return Ok(known);
        }
        let found = Findings::of(&**self.trial(files, main)?)?;
        Ok(self.findings.get_or_init(|| found))
    }
}

/// Nets that have another name in KiCad now. The names that KiCad makes up from a
/// pin change with every part, and nobody relies on them.
fn renamed(before: &[TrialNet], after: &[TrialNet]) -> Vec<Value> {
    let is_made_up = |name: &str| is_made_up(name) || is_unconnected(name);
    let names: BTreeSet<&str> = after.iter().map(|net| net.name.as_str()).collect();
    let nets = after.iter();
    let nets = nets.flat_map(|net| net.pins.iter().map(|pin| (pin, net.name.as_str())));
    let net_of: HashMap<&Pin, &str> = nets.collect();
    let lost = before.iter();
    let lost = lost.filter(|net| !is_made_up(&net.name) && !names.contains(net.name.as_str()));
    let renamed = lost.filter_map(|net| {
        let to = net.pins.iter().filter_map(|pin| net_of.get(pin).copied());
        let to: BTreeSet<&str> = to.collect();
        (!to.is_empty()).then(|| json!({"was": net.name, "is": to}))
    });
    renamed.collect()
}

/// A connection of KiCad that is not that of the plan.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Wrong {
    what: Fault,
    /// One pin of each piece, or of each net that was joined.
    pins: Vec<Pin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fault {
    Split,
    Joined,
    /// KiCad's netlist does not have the pin. That of KiCad 11 has no pin that
    /// the footprint has no pad for.
    Missing,
}

impl Wrong {
    fn json(&self) -> Value {
        let pins = self.pins.iter();
        let pins: Vec<String> = pins
            .map(|(part, number)| format!("{part}.{number}"))
            .collect();
        let what = match self.what {
            Fault::Split => "not connected",
            Fault::Joined => "connected by mistake",
            Fault::Missing => "not in KiCad's netlist",
        };
        json!({"what": what, "pins": pins})
    }
}

/// Where KiCad's netlist is not what the plan says.
fn wrong(plan: &Plan, nets: &[TrialNet]) -> Vec<Wrong> {
    let kicad = nets.iter().enumerate();
    let kicad = kicad.flat_map(|(net, own)| own.pins.iter().map(move |pin| (pin, net)));
    let kicad: HashMap<&Pin, usize> = kicad.collect();
    let mut net_of: BTreeMap<usize, BTreeSet<Pin>> = BTreeMap::new();
    for found in plan.symbols().filter(|found| found.symbol.is_part()) {
        let path = &plan.schematic().pages[found.page].path;
        for (index, pin) in found.symbol.lib.pins.iter().enumerate() {
            if let Some(net) = plan.net_of(&found.end(index)) {
                let reference = found.symbol.reference(path);
                let pins = pin.numbers().into_iter();
                let pins = pins.map(|number| (reference.to_string(), number));
                net_of.entry(net).or_default().extend(pins);
            }
        }
    }
    let mut found = Vec::new();
    // One pin of each net of the plan that a net of KiCad has.
    let mut owners: BTreeMap<usize, Vec<Pin>> = BTreeMap::new();
    for pins in net_of.into_values() {
        let mut pieces: BTreeMap<usize, Pin> = BTreeMap::new();
        for pin in pins {
            match kicad.get(&pin) {
                Some(net) => drop(pieces.entry(*net).or_insert(pin)),
                None => found.push((Fault::Missing, vec![pin])),
            }
        }
        for (net, pin) in &pieces {
            owners.entry(*net).or_default().push(pin.clone());
        }
        if pieces.len() > 1 {
            found.push((Fault::Split, pieces.into_values().collect()));
        }
    }
    let joined = owners.into_values().filter(|pins| pins.len() > 1);
    found.extend(joined.map(|pins| (Fault::Joined, pins)));
    let found = found.into_iter().map(|(what, mut pins)| {
        pins.sort();
        Wrong { what, pins }
    });
    found.collect()
}

/// A finding with what makes it the same as one of another run.
struct Keyed<'a> {
    finding: &'a ErcFinding,
    net: Option<String>,
    parts: Option<String>,
}

struct Keys {
    /// The nets at the pins of a schematic, by the page and the place.
    nets: HashMap<(String, Spot), String>,
    /// The references of its symbols, by the page and the id.
    parts: HashMap<(String, String), String>,
}

impl Keys {
    fn of(schematic: &Schematic) -> Self {
        let found = Nets::of(schematic);
        let mut nets = HashMap::new();
        let symbols = schematic.pages.iter().flat_map(|page| {
            let symbols = schematic.sheets[page.sheet].symbols.iter();
            symbols.map(|own| {
                let reference = own.reference(&page.path).to_string();
                ((page.name.clone(), own.id.clone()), reference)
            })
        });
        let parts = symbols.collect();
        for cluster in &found.clusters {
            let Some(net) = cluster.net else { continue };
            let page = &schematic.pages[cluster.page];
            let sheet = &schematic.sheets[page.sheet];
            for item in &cluster.items {
                if let Item::Pin(symbol, pin) = item {
                    let symbol = &sheet.symbols[*symbol];
                    let at = symbol.place(symbol.lib.pins[*pin].at);
                    nets.insert((page.name.clone(), at), shown(&found.nets[net].name));
                }
            }
        }
        Self { nets, parts }
    }

    /// KiCad names one pin of a net that something is wrong with, or one unit of a
    /// part, and not always the same one.
    fn keyed<'a>(&self, findings: &'a [ErcFinding]) -> Vec<Keyed<'a>> {
        let keyed = findings.iter().map(|finding| {
            let items = finding.violation.items.iter();
            let nets = items.map(|item| {
                let at = spot_of(item)?;
                self.nets.get(&(finding.sheet.clone(), at)).cloned()
            });
            let nets: Option<BTreeSet<String>> = nets.collect();
            let nets = nets.filter(|nets| !nets.is_empty());
            let net = nets.map(|nets| {
                let nets: Vec<String> = nets.into_iter().collect();
                format!("{} {}", finding.violation.kind, nets.join(" "))
            });
            let parts = finding.violation.items.iter().map(|item| {
                let id = item.uuid.clone()?;
                self.parts.get(&(finding.sheet.clone(), id)).cloned()
            });
            let parts: Option<BTreeSet<String>> = parts.collect();
            let parts = parts.filter(|parts| !parts.is_empty());
            let parts = parts.map(|parts| {
                let parts: Vec<String> = parts.into_iter().collect();
                format!("{} {}", finding.violation.kind, parts.join(" "))
            });
            Keyed {
                finding,
                net,
                parts,
            }
        });
        keyed.collect()
    }
}

/// The findings that only one of two runs has.
fn changes<'a>(old: Vec<Keyed<'a>>, new: Vec<Keyed<'a>>) -> (Vec<Keyed<'a>>, Vec<Keyed<'a>>) {
    let counts = |own: &Keyed| own.finding.violation.severity != Severity::Exclusion;
    let old = old.into_iter().filter(counts).collect();
    let new = new.into_iter().filter(counts).collect();
    let (old, new) = unmatched(old, new, |own| by_uuid(&own.finding.violation));
    let (old, new) = unmatched(old, new, |own| {
        Some(format!(
            "{} {}",
            own.finding.sheet,
            by_place(&own.finding.violation)?
        ))
    });
    let (old, new) = unmatched(old, new, |own| own.net.clone());
    unmatched(old, new, |own| own.parts.clone())
}

fn spot_of(item: &ViolationItem) -> Option<Spot> {
    Some(Spot::from_mm(item.x_mm?, item.y_mm?))
}

/// `set_place` puts a place into an entry.
fn finding_json(finding: &ErcFinding, set_place: impl Fn(&mut Value, Spot)) -> Value {
    let items = finding.violation.items.iter().map(|item| {
        let mut value = json!({"what": item.description});
        if let Some(at) = spot_of(item) {
            set_place(&mut value, at);
        }
        value
    });
    json!({
        "rule": finding.violation.kind,
        "severity": finding.violation.severity,
        "message": finding.violation.description,
        "sheet": finding.sheet,
        "items": items.collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::finding;
    use super::*;

    #[test]
    fn a_net_with_another_name_is_named() {
        let net = |name: &str, pins: &[&str]| TrialNet {
            name: name.into(),
            pins: pins
                .iter()
                .map(|part| (part.to_string(), "1".to_string()))
                .collect(),
        };
        let before = [
            net("/CH1/OUT", &["R1", "R2"]),
            net("Net-(R3-Pad1)", &["R3"]),
            net("GND", &["C1", "C2"]),
            net("/GONE", &["C9"]),
        ];
        // C2 went to another net, which is no other name for GND.
        let after = [
            net("/OUT", &["R1", "R2", "R4"]),
            net("/IN", &["R3", "C2"]),
            net("GND", &["C1"]),
        ];
        let expected = json!({"was": "/CH1/OUT", "is": ["/OUT"]});
        assert_eq!(renamed(&before, &after), [expected]);
    }

    #[test]
    fn a_finding_about_a_part_is_the_same_at_another_unit() {
        let old = [finding(
            "missing_power_pin",
            "u2-a",
            Spot::from_mm(87.0, 84.0),
        )];
        let new = |id: &str| [finding("missing_power_pin", id, Spot::from_mm(87.0, 63.0))];
        let part = |id: &str, part: &str| (("/".to_string(), id.to_string()), part.to_string());
        let parts = [part("u2-a", "U2"), part("u2-b", "U2"), part("u3", "U3")];
        let keys = Keys {
            nets: HashMap::new(),
            parts: parts.into(),
        };
        let appeared = |new: &[ErcFinding]| changes(keys.keyed(&old), keys.keyed(new)).1.len();
        assert_eq!(appeared(&new("u2-b")), 0);
        assert_eq!(appeared(&new("u3")), 1);
        assert_eq!(appeared(&new("wire")), 1);
    }
}
