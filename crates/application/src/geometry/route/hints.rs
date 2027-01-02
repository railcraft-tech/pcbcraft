//! What the board has and a run was not allowed to do. When nets stay open, this
//! is often the reason, and no search finds it.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::geometry::{contains, PadForm, Source};
use serde_json::{json, Value};

use super::super::check::near;
use super::super::draft::Draft;
use super::super::dump::round_mm;
use super::field::Kit;
use super::sizes::{used_on, Used};
use super::RouteOptions;

/// The share of the copper of a board from which on it is its way, and not an
/// exception.
const USUAL: f64 = 0.2;
/// A pad with more vias than this has them for the heat.
const IN_ONE_PAD: usize = 2;
/// Nets that a hint names.
const NAMED: usize = 5;

/// Nets of the same classes, which are routed with the same sizes.
#[derive(Default)]
struct Class<'a> {
    open: Vec<&'a str>,
    /// What the board has of all nets with these classes.
    used: Used,
}

impl Draft {
    /// Say what may help to connect the nets that are open after a run.
    pub(super) fn add_hints(
        &self,
        answer: &mut Value,
        open: &[impl AsRef<str>],
        options: &RouteOptions,
    ) {
        if open.is_empty() {
            return;
        }
        let mut hints: Vec<String> = self.hint_of_pads(options).into_iter().collect();
        for class in self.classes_of(open) {
            hints.extend(self.hints_of_sizes(&class, options));
        }
        if !hints.is_empty() {
            answer["hints"] = json!(hints);
        }
    }

    fn hint_of_pads(&self, options: &RouteOptions) -> Option<String> {
        if options.via_in_pad || options.no_vias {
            return None;
        }
        let (inside, all) = self.vias_in_pads();
        is_usual(inside as f64, all as f64).then(|| {
            format!(
                "{inside} of the {all} vias of the board are in solder pads, and this run put none \
                 there; via_in_pad: true allows it, and such vias have to be filled and capped"
            )
        })
    }

    /// How many vias of the board are in a pad that is soldered, and how many
    /// it has. Those below a chip that gets warm do not count.
    fn vias_in_pads(&self) -> (usize, usize) {
        let base = self.base();
        let mut in_pads: BTreeMap<usize, usize> = BTreeMap::new();
        let vias = (0..base.copper.len()).filter(|&item| base.is_via(item));
        let vias: Vec<usize> = vias.collect();
        for &via in &vias {
            let item = &base.copper[via];
            let window = base.shape_window(item.shapes.start).occupied;
            let pad = near(base, window, 0.0).into_iter().find(|&index| {
                let shape = &base.shapes[index];
                shape.source == Source::Pad
                    && shape.pad_form.is_none_or(PadForm::is_flat)
                    && contains(&shape.occupied, item.ends[0])
            });
            if let Some(pad) = pad {
                *in_pads.entry(pad).or_default() += 1;
            }
        }
        let few = in_pads.into_values().filter(|own| *own <= IN_ONE_PAD);
        (few.sum(), vias.len())
    }

    fn classes_of<'a>(&self, open: &'a [impl AsRef<str>]) -> Vec<Class<'a>> {
        let names = |net: &str| self.rules.net_rule(Some(net)).classes;
        let mut classes: BTreeMap<Vec<String>, Class> = BTreeMap::new();
        for net in open.iter().map(AsRef::as_ref) {
            classes.entry(names(net)).or_default().open.push(net);
        }
        for (net, used) in used_on(self.base(), &BTreeSet::new()) {
            if let Some(class) = classes.get_mut(&names(net)) {
                class.used.add(&used);
            }
        }
        classes.into_values().collect()
    }

    /// The sizes that most of its copper is smaller than.
    fn hints_of_sizes(&self, class: &Class, options: &RouteOptions) -> Vec<String> {
        let mut kit = Kit::default();
        let Ok(tools) = self.tools(class.open[0], options, &mut kit) else {
            return Vec::new();
        };
        let nets = listed(&class.open);
        let help = "b.draft(#{ rules }) tries other sizes";
        let mut hints = Vec::new();
        let drill = tools.drills.first().map(|own| kit.drills[*own]);
        let smaller = drill.and_then(|own| {
            let (size, share) = class.used.smaller_via(own.diameter)?;
            let allowed =
                size.0 >= self.rules.min_via_diameter && size.1 >= self.rules.min_via_drill;
            (allowed && share >= USUAL).then_some((own, size, share))
        });
        if let Some((own, size, share)) = smaller {
            hints.push(format!(
                "vias of {}/{} mm were tried for {nets}, and {} % of the vias that the board has \
                 in this net class are smaller, such as {}/{} mm; {help}",
                own.diameter,
                own.drill,
                percent(share),
                size.0,
                size.1,
            ));
        }
        let pen = tools.pens.first().map(|own| kit.pens[*own].width);
        let narrower = pen.and_then(|own| {
            let (width, share) = class.used.narrower(own)?;
            let allowed = width >= self.rules.min_track_width;
            (allowed && share >= USUAL).then_some((own, width, share))
        });
        if let Some((own, width, share)) = narrower {
            hints.push(format!(
                "tracks of {own} mm were tried for {nets}, and {} % of the track length that the \
                 board has in this net class is narrower, such as {} mm; {help}",
                percent(share),
                round_mm(width),
            ));
        }
        hints
    }
}

fn is_usual(part: f64, all: f64) -> bool {
    all > 0.0 && part / all >= USUAL
}

fn percent(share: f64) -> f64 {
    (100.0 * share).round()
}

fn listed(nets: &[&str]) -> String {
    let named = nets[..nets.len().min(NAMED)].join(", ");
    match nets.len().saturating_sub(NAMED) {
        0 => named,
        more => format!("{named}, and {more} more"),
    }
}
