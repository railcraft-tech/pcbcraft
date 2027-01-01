//! What somebody set on the pads of a part, in the text of its footprint.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use pcbcraft_application::geometry::link_name;
use pcbcraft_domain::footprint::{Setting, SettingChange, Settings};

use crate::draft::mm;
use crate::form::{Edits, Form};
use crate::geometry::{library_footprint, link_of};
use crate::layout::laid_out;
use crate::net::{head, parse_sexp, SExpr};

const LINK: &str = "zone_connect";

/// What KiCad keeps on a pad besides its drawing and its net. A footprint can
/// have some of these for all of its pads.
pub(super) const SETTINGS: [&str; 11] = [
    LINK,
    "thermal_gap",
    "thermal_bridge_width",
    "thermal_bridge_angle",
    "clearance",
    "solder_mask_margin",
    "solder_paste_margin",
    "solder_paste_margin_ratio",
    "teardrops",
    "die_length",
    "die_delay",
];

/// What is set on a footprint, and then on each of its pads.
pub(super) fn settings_of(footprint: &str) -> Result<Vec<Settings>> {
    let root = Form::first(footprint).context("the footprint has no content")?;
    let mut all = vec![Settings {
        pad: None,
        values: values(footprint, root)?,
    }];
    let pads = library_footprint(footprint, "")?.pads.into_iter();
    for (pad, form) in pads.zip(pads_of(footprint, root)) {
        all.push(Settings {
            pad: Some(pad),
            values: values(footprint, form)?,
        });
    }
    Ok(all)
}

/// The footprint with the changes in it that are to be kept.
pub(super) fn with_settings(footprint: &str, changes: &[SettingChange]) -> Result<String> {
    let root = Form::first(footprint).context("the footprint has no content")?;
    let pads: Vec<Form> = pads_of(footprint, root).collect();
    let mut edits = Edits::default();
    for SettingChange { to, setting } in changes.iter().filter(|own| own.setting.is_kept) {
        let to = to.context("a setting without a pad cannot be kept")?;
        // The footprint comes first in the list of settings.
        let (owner, before, depth) = match to.checked_sub(1) {
            Some(pad) => (pads[pad], pads[pad].child(footprint, "uuid"), 3),
            None => {
                let mut children = root.children(footprint).into_iter();
                let drawn = children.find(|own| is_drawn(own.head(footprint)));
                (root, drawn, 2)
            }
        };
        let end = before.map_or(owner.end - 1, |before| before.start);
        let end = footprint[..end].trim_end().len();
        let own = laid_out(&format!("({} {})", setting.name, setting.value), depth);
        edits.insert(end, format!("\n{}{own}", "\t".repeat(depth)));
    }
    Ok(edits.made_in(footprint))
}

/// The same with words in place of the numbers that only KiCad's file knows.
pub(super) fn shown(setting: Setting) -> Setting {
    let word = |value: String| {
        let link = link_of(&value).filter(|_| setting.name == LINK);
        link.map_or(value, |link| link_name(link).to_string())
    };
    Setting {
        value: word(setting.value),
        library: setting.library.map(word),
        ..setting
    }
}

/// KiCad writes what is set on a footprint before its marks and drawings.
fn is_drawn(head: &str) -> bool {
    head == "attr" || head == "pad" || head.starts_with("fp_")
}

fn pads_of(footprint: &str, root: Form) -> impl Iterator<Item = Form> + '_ {
    let children = root.children(footprint).into_iter();
    children.filter(|child| child.head(footprint) == "pad")
}

fn values(text: &str, owner: Form) -> Result<BTreeMap<String, String>> {
    let children = owner.children(text).into_iter();
    let own = children.filter(|child| SETTINGS.contains(&child.head(text)));
    own.map(|child| {
        let value = words(&parse_sexp(child.text(text))?);
        Ok((child.head(text).to_string(), value))
    })
    .collect()
}

/// What stands behind the name of a form, the same for `0.20` and `0.2`.
fn words(form: &SExpr) -> String {
    let SExpr::List(items) = form else {
        return String::new();
    };
    let words = items.iter().skip(1).map(|item| match item {
        SExpr::Atom(word) => word.parse().map_or_else(|_| word.clone(), mm),
        SExpr::List(_) => format!("({} {})", head(item).unwrap_or_default(), words(item)),
    });
    words.collect::<Vec<_>>().join(" ")
}
