//! The netlist that KiCad makes of a schematic. It has each part as it is in the
//! end, with what its sheets say about it, and what every variant changes.

use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::net::Pin;
use pcbcraft_domain::variant::Variation;

use crate::command::KiCadCli;
use crate::net::{atom_at, children, head, parse_sexp, PinGroup, SExpr};
use crate::scratch::ScratchDir;
use crate::sexp_util::{child, child_atom};

pub struct Netlist(SExpr);

impl Netlist {
    /// Lets KiCad list every part of the schematic.
    pub fn of(cli: &KiCadCli, schematic: &Path) -> Result<Self> {
        Self::checked(from_xml(&exported(cli, schematic, "kicadxml")?)?)
    }

    /// The same without the parts that are kept off the board, and without
    /// their pins in the nets.
    pub fn for_board(cli: &KiCadCli, schematic: &Path) -> Result<Self> {
        Self::read(&exported(cli, schematic, "kicadsexpr")?)
    }

    pub fn read(text: &str) -> Result<Self> {
        Self::checked(parse_sexp(text).context("read the netlist")?)
    }

    fn checked(export: SExpr) -> Result<Self> {
        child(&export, "components").context("the netlist has no components")?;
        Ok(Self(export))
    }

    /// The `(comp …)` forms.
    pub(crate) fn parts(&self) -> impl Iterator<Item = &SExpr> {
        self.all("components", "comp")
    }

    /// The `(net …)` forms.
    pub(crate) fn nets(&self) -> impl Iterator<Item = &SExpr> {
        self.all("nets", "net")
    }

    fn all<'a>(&'a self, list: &str, kind: &'a str) -> impl Iterator<Item = &'a SExpr> {
        let list = child(&self.0, list).into_iter();
        list.flat_map(move |list| of_kind(list, kind))
    }

    /// The pins of each net.
    pub fn groups(&self) -> Vec<PinGroup> {
        let groups = self.nets().map(|net| {
            let pins = of_kind(net, "node").map(|node| {
                let word = |name| child_atom(node, name).unwrap_or_default().to_string();
                Pin {
                    reference: word("ref"),
                    number: word("pin"),
                    name: word("pinfunction"),
                }
            });
            PinGroup {
                name: child_atom(net, "name").unwrap_or_default().to_string(),
                pins: pins.collect(),
            }
        });
        groups.collect()
    }
}

fn exported(cli: &KiCadCli, schematic: &Path, format: &str) -> Result<String> {
    let folder = ScratchDir::new("netlist");
    let output = folder.join("board.net");
    let words = ["sch", "export", "netlist", "--format", format, "--output"];
    let files = [&output, schematic].map(|path| path.display().to_string());
    cli.run(&[&words.map(String::from)[..], &files[..]].concat())?;
    let text = std::fs::read_to_string(&output);
    text.with_context(|| format!("cannot read {}", output.display()))
}

/// KiCad writes both formats from one tree, so `<net name="GND">` is the same as
/// `(net (name "GND"))`.
fn from_xml(text: &str) -> Result<SExpr> {
    let document = roxmltree::Document::parse(text).context("read the netlist")?;
    Ok(form_of(document.root_element()))
}

fn form_of(element: roxmltree::Node) -> SExpr {
    let atom = |text: &str| SExpr::Atom(text.to_string());
    let mut form = vec![atom(element.tag_name().name())];
    for own in element.attributes() {
        form.push(SExpr::List(vec![atom(own.name()), atom(own.value())]));
    }
    for own in element.children() {
        match own.text().filter(|_| own.is_text()) {
            Some(text) if !text.trim().is_empty() => form.push(atom(text)),
            _ if own.is_element() => form.push(form_of(own)),
            _ => {}
        }
    }
    SExpr::List(form)
}

pub(crate) fn of_kind<'a>(item: &'a SExpr, kind: &'a str) -> impl Iterator<Item = &'a SExpr> {
    let items = children(item).iter();
    items.filter(move |own| head(own) == Some(kind))
}

/// A mark such as `(property (name "dnp"))`. In a variant it can also say
/// `(value "0")`, that it is not so there.
pub(crate) fn mark(item: &SExpr, name: &str) -> Option<bool> {
    let mut marks = of_kind(item, "property");
    let own = marks.find(|own| child_atom(own, "name") == Some(name))?;
    Some(child_atom(own, "value") != Some("0"))
}

/// Name and value of the fields of a part or a variant.
pub(crate) fn fields(item: &SExpr) -> impl Iterator<Item = (&str, &str)> {
    let fields = child(item, "fields").into_iter();
    let fields = fields.flat_map(|fields| of_kind(fields, "field"));
    fields.filter_map(|own| {
        let value = atom_at(own, 2).unwrap_or_default();
        Some((child_atom(own, "name")?, value))
    })
}

/// What each variant changes about a part.
pub(crate) fn variations(part: &SExpr) -> Vec<Variation> {
    let variants = child(part, "variants").into_iter();
    let variants = variants.flat_map(|variants| of_kind(variants, "variant"));
    let variants = variants.filter_map(|own| {
        let without = |name| mark(own, name).map(|is_out| !is_out);
        let fields = fields(own).map(|(name, value)| (name.to_string(), value.to_string()));
        Some(Variation {
            variant: child_atom(own, "name")?.to_string(),
            dnp: mark(own, "dnp"),
            in_bom: without("exclude_from_bom"),
            on_board: without("exclude_from_board"),
            in_pos: without("exclude_from_pos_files"),
            in_simulation: without("exclude_from_sim"),
            fields: fields.collect(),
        })
    });
    variants.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_is_connected_and_what_a_variant_changes() {
        let text = r#"(export (version "E")
            (components
              (comp (ref "R1") (value "10k") (property (name "dnp"))
                (variants
                  (variant (name "Full") (property (name "dnp") (value "0")))
                  (variant (name "Lite") (property (name "exclude_from_bom") (value "1"))
                    (fields (field (name "Value") "22k"))))))
            (nets
              (net (code "1") (name "GND")
                (node (ref "R1") (pin "2") (pinfunction "~"))
                (node (ref "C1") (pin "2")))))"#;
        let list = Netlist::read(text).unwrap();
        let groups = list.groups();
        assert_eq!(groups[0].name, "GND");
        assert_eq!(groups[0].pins[1].reference, "C1");
        let part = list.parts().next().unwrap();
        assert_eq!(mark(part, "dnp"), Some(true));
        assert_eq!(mark(part, "exclude_from_bom"), None);
        let own = variations(part);
        let full = Variation {
            dnp: Some(false),
            ..Variation::new("Full")
        };
        let lite = Variation {
            in_bom: Some(false),
            fields: [("Value".to_string(), "22k".to_string())].into(),
            ..Variation::new("Lite")
        };
        assert_eq!(own, [full, lite]);
    }

    #[test]
    fn both_formats_of_kicad_say_the_same() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
            <export version="E">
              <components>
                <comp ref="R1">
                  <value>10k &amp; more</value>
                  <fields><field name="LCSC">C1</field><field name="Note"/></fields>
                  <property name="dnp"/>
                </comp>
              </components>
              <nets><net code="1" name="GND"><node ref="R1" pin="2"/></net></nets>
            </export>"#;
        let words = r#"(export (version "E")
            (components
              (comp (ref "R1") (value "10k & more")
                (fields (field (name "LCSC") "C1") (field (name "Note")))
                (property (name "dnp"))))
            (nets (net (code "1") (name "GND") (node (ref "R1") (pin "2")))))"#;
        assert_eq!(from_xml(xml).unwrap(), parse_sexp(words).unwrap());
    }

    #[test]
    fn a_text_that_is_no_netlist_is_refused() {
        assert!(Netlist::checked(from_xml("<export/>").unwrap()).is_err());
        assert!(Netlist::read("(kicad_sch)").is_err());
    }
}
