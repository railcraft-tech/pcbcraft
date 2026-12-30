//! Which parts are fitted, in the usual way and in each variant. A sheet can be
//! left out as a whole, or be there again in a variant, and its parts with it.
//! KiCad's netlist says only the first of a variant, so this is asked here.

use std::collections::BTreeMap;

use super::{Schematic, Symbol};
use crate::variant::{Fitting, Variation};

/// A part with all sheets that it is on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FittedPart {
    pub usual: Fitting,
    /// The variants in which it is not as usual, by their names.
    pub variants: BTreeMap<String, Variation>,
    /// The variants that name another footprint. It is a mistake, because the
    /// board has one footprint for all of them.
    pub footprints: BTreeMap<String, String>,
}

impl Schematic {
    /// How a symbol is fitted on a page. `None` is the usual way.
    pub fn fitting(&self, page: usize, symbol: &Symbol, variant: Option<&str>) -> Fitting {
        let own = |usual: Fitting, variants: Option<&BTreeMap<String, Variation>>| {
            let own = variants.zip(variant).and_then(|(all, name)| all.get(name));
            own.map_or(usual, |own| usual.varied(own))
        };
        let used = symbol.used_on(&self.pages[page].path);
        let mut fitting = own(symbol.fitting(), used.map(|used| &used.variants));
        let mut page = page;
        while let Some((above, id)) = &self.pages[page].parent {
            let place = &self.pages[*above];
            let mut boxes = self.sheets[place.sheet].boxes.iter();
            if let Some(sheet) = boxes.find(|own| own.id == *id) {
                fitting = fitting.on_sheet(own(sheet.fitting, sheet.variants.get(&place.path)));
            }
            page = *above;
        }
        fitting
    }

    /// Every part by its reference. All units of a part are fitted as the first one.
    pub fn fitted_parts(&self) -> BTreeMap<&str, FittedPart> {
        let mut parts = BTreeMap::new();
        for (index, page) in self.pages.iter().enumerate() {
            for symbol in &self.sheets[page.sheet].symbols {
                let part = parts.entry(symbol.reference(&page.path));
                part.or_insert_with(|| self.fitted(index, symbol));
            }
        }
        parts
    }

    fn fitted(&self, page: usize, symbol: &Symbol) -> FittedPart {
        let usual = self.fitting(page, symbol, None);
        let used = symbol.used_on(&self.pages[page].path);
        let variants = self.variants.iter().filter_map(|variant| {
            let name = &variant.name;
            let own = used.and_then(|used| used.variants.get(name)).cloned();
            let mut own = own.unwrap_or_else(|| Variation::new(name));
            own.set(self.fitting(page, symbol, Some(name)));
            let own = symbol.differences(own, usual);
            (!own.is_empty()).then(|| (name.clone(), own))
        });
        let usual_footprint = symbol.field("Footprint").unwrap_or_default();
        let named = used.into_iter().flat_map(|used| &used.variants);
        let footprints = named.filter_map(|(name, own)| {
            let footprint = own.fields.get("Footprint")?;
            (footprint != usual_footprint).then(|| (name.clone(), footprint.clone()))
        });
        FittedPart {
            usual,
            variants: variants.collect(),
            footprints: footprints.collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_sheet::{at, part, project, sheet_box, symbol};
    use super::super::{Sheet, Use};
    use super::*;
    use crate::variant::Variant;

    fn varied(name: &str, change: impl Fn(&mut Variation)) -> BTreeMap<String, Variation> {
        let mut own = Variation::new(name);
        change(&mut own);
        BTreeMap::from([(name.to_string(), own)])
    }

    /// R1 on a sheet that is usually left out, and is there in the variant Full.
    fn on_a_sheet_that_is_left_out() -> Schematic {
        let part = symbol("R1", "10k", &part("Device:R", &["1"], &["2"]), at(10, 10));
        let mut own = sheet_box("Radio", &[]);
        own.fitting.dnp = true;
        let main = Sheet {
            boxes: vec![own],
            ..Sheet::default()
        };
        let below = Sheet {
            symbols: vec![part],
            ..Sheet::default()
        };
        let mut all = project(main, vec![below]);
        let variant = |name: &str| Variant {
            name: name.into(),
            ..Variant::default()
        };
        all.variants = vec![variant("Full"), variant("Lite")];
        let above = all.pages[0].path.clone();
        let full = varied("Full", |own| own.dnp = Some(false));
        all.sheets[0].boxes[0].variants.insert(above, full);
        all
    }

    fn vary_part(all: &mut Schematic, variants: BTreeMap<String, Variation>) {
        all.sheets[1].symbols[0].uses = vec![Use {
            variants,
            ..Use::new(&all.pages[1].path, "R1", 1)
        }];
    }

    fn only_part(all: &Schematic) -> FittedPart {
        let mut parts = all.fitted_parts().into_values();
        let part = parts.next().unwrap();
        assert!(parts.next().is_none());
        part
    }

    #[test]
    fn a_variant_puts_the_parts_of_a_left_out_sheet_back() {
        let part = only_part(&on_a_sheet_that_is_left_out());
        assert!(part.usual.dnp);
        assert_eq!(part.variants.keys().collect::<Vec<_>>(), ["Full"]);
        assert_eq!(part.variants["Full"].in_words(), "dnp: no");
    }

    #[test]
    fn a_part_is_there_only_when_its_sheet_is_too() {
        let mut all = on_a_sheet_that_is_left_out();
        // As usual in Lite, because the sheet is still left out there.
        vary_part(&mut all, varied("Lite", |own| own.dnp = Some(false)));
        assert_eq!(only_part(&all).variants.len(), 1);
        all.sheets[1].symbols[0].dnp = true;
        assert!(only_part(&all).variants.is_empty());
    }

    #[test]
    fn a_variant_changes_only_what_the_board_can_have() {
        let mut all = on_a_sheet_that_is_left_out();
        let part = &mut all.sheets[1].symbols[0];
        let value = part.value().to_string();
        part.set("Footprint", "R_0603");
        part.set("Note", "");
        let changes = varied("Lite", |own| {
            let fields = [
                ("Value", &*value),
                ("Footprint", "R_1206"),
                ("Unknown", "x"),
                ("Note", "y"),
            ];
            let fields = fields.map(|(name, value)| (name.to_string(), value.to_string()));
            own.fields = BTreeMap::from(fields);
        });
        vary_part(&mut all, changes);
        let part = only_part(&all);
        assert_eq!(part.variants["Lite"].in_words(), "Note: y");
        assert_eq!(part.footprints["Lite"], "R_1206");
    }
}
