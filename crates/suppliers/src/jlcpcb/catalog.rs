use anyhow::{ensure, Context, Result};
use pcbcraft_application::ports::{Offers, StackupCatalog};
use pcbcraft_domain::stackup::{Build, Offer, Sheet, SheetKind, Stackup, OUNCE_MM};
use serde_json::{json, Value};

use super::Jlcpcb;

const THICKNESSES: &str = "jlcTools/impedance/getLayerThickness";
const TEMPLATES: &str = "jlcTools/impedance/selectPageImpedanceDefaultTemplate";
const ORDER: &str = "overseas-shop-cart/v1/shoppingCart/getImpedanceTemplateSettings";
/// "No requirement": what an order gets that names no stackup.
const ANY: &str = "无要求";
/// A stackup that is on its way out has this in its name: "cancel".
const LEAVING: &str = "取消";

impl StackupCatalog for Jlcpcb {
    fn thicknesses(&self) -> Result<Vec<(usize, Vec<f64>)>> {
        thicknesses(&self.table(THICKNESSES, &json!({}))?.answer)
    }

    fn list(&self, build: &Build) -> Result<Offers> {
        let mut body = json!({
            "pageNum": 1,
            "pageSize": 99_999,
            "plateLayerNumber": build.layers,
            "plateThickness": build.thickness_mm,
            "cuprumThickness": build.outer_oz,
            "boardType": 1,
            "usePurpose": 1,
        });
        let mut order = json!({
            "stencilLayer": build.layers,
            "stencilPly": build.thickness_mm,
            "cuprumThickness": build.outer_oz,
        });
        if build.layers > 2 {
            body["innerCopperThickness"] = json!(build.inner_oz);
            order["insideCuprumThickness"] = json!(build.inner_oz);
        }
        let sheets = self.table(TEMPLATES, &body)?;
        let order = self.table(ORDER, &order)?;
        let all = offers(build, &sheets.answer, &order.answer)?;
        Ok(Offers {
            all,
            asked: sheets.asked.min(order.asked),
        })
    }

    fn find(&self, name: &str) -> Result<Option<Offer>> {
        let Some(build) = build_of(name) else {
            return Ok(None);
        };
        let mut all = self.list(&build)?.all.into_iter();
        Ok(all.find(|own| own.stackup.name.eq_ignore_ascii_case(name)))
    }
}

/// `{"4": [0.4, 0.6]}`, in the order of the layers.
fn thicknesses(answer: &Value) -> Result<Vec<(usize, Vec<f64>)>> {
    let own = answer.as_object().into_iter().flatten();
    let own = own.filter_map(|(layers, all)| {
        let all = all.as_array()?.iter().filter_map(Value::as_f64);
        Some((layers.parse().ok()?, all.collect()))
    });
    let mut own: Vec<(usize, Vec<f64>)> = own.collect();
    own.sort_by_key(|own| own.0);
    ensure!(
        !own.is_empty(),
        "JLCPCB sent its thicknesses in another form than before"
    );
    Ok(own)
}

/// `JLC04161H-7628`: 4 layers, 1.6 mm, 1 oz outside, half an ounce inside.
fn build_of(name: &str) -> Option<Build> {
    let upper = name.to_ascii_uppercase();
    let rest = upper.strip_prefix("JLC")?;
    let (rest, two_ounces) = match rest.strip_suffix(TWO_OUNCES) {
        Some(rest) => (rest, true),
        None => (rest, false),
    };
    let code = rest.split('-').next()?;
    if !code.is_ascii() || code.len() < 4 {
        return None;
    }
    let layers = code[..2].parse().ok()?;
    let thickness_mm = code[2..4].parse::<f64>().ok()? / 10.0;
    let mut copper = code[4..].chars().map(|own| match own {
        'H' => Some(0.5),
        own => own.to_digit(10).map(f64::from),
    });
    let outer = copper.next().unwrap_or(Some(1.0))?;
    let inner = copper.next().unwrap_or(Some(0.0))?;
    Some(Build {
        layers,
        thickness_mm,
        outer_oz: if two_ounces { 2.0 } else { outer },
        inner_oz: inner,
    })
}

/// The name for two layers does not tell the copper, so it gets this.
const TWO_OUNCES: &str = "-2OZ";

fn offers(build: &Build, sheets: &Value, order: &Value) -> Result<Vec<Offer>> {
    let list = sheets["list"].as_array();
    let list = list.context("JLCPCB sent stackups in another form than before")?;
    let shown = |own: &Value| {
        own["receptionDisplayName"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };
    let named = |own: &Value| own["appointName"].as_str().map(str::to_string);
    let default = list.iter().find(|own| shown(own) == ANY).and_then(named);
    let order = order.as_array().map_or(&[][..], Vec::as_slice);
    let mut all: Vec<Offer> = Vec::new();
    for own in list.iter().filter(|own| shown(own) != ANY) {
        let Some(name) = named(own) else { continue };
        // What a customer makes up has a sheet without a permittivity.
        let Some(stackup) = stackup(build, &name, own) else {
            continue;
        };
        let in_order = order.iter().find(|own| own["templateName"] == *name);
        let costs = |own: &Value| {
            let of = |key: &str| own[key].as_f64().unwrap_or(0.0);
            of("fixedFee") > 0.0 || of("coefficient") > 0.0
        };
        let note = if shown(own).contains(LEAVING) {
            Some("JLCPCB asks not to choose it, because it will be cancelled")
        } else if build.layers > 2 && in_order.is_none() {
            Some("not in the list of the order form")
        } else if in_order.is_some_and(|own| own["enableFlag"] == false) {
            Some("turned off in the order form")
        } else {
            None
        };
        all.push(Offer {
            stackup,
            build: *build,
            is_default: match &default {
                Some(default) => *default == name,
                None => list.len() == 1,
            },
            has_extra_fee: in_order.map(costs),
            note: note.map(str::to_string),
        });
    }
    // The default first, then what costs nothing extra.
    all.sort_by_key(|own| (!own.is_default, !own.is_plain()));
    Ok(all)
}

fn stackup(build: &Build, name: &str, own: &Value) -> Option<Stackup> {
    let mut copper = Vec::new();
    let mut gaps = Vec::new();
    let mut sheets: Vec<Sheet> = Vec::new();
    let mut lay = |thick: f64, sheets: &mut Vec<Sheet>| {
        if !copper.is_empty() {
            gaps.push(std::mem::take(sheets));
        }
        copper.push(thick);
    };
    for row in own["basicDataList"].as_array()? {
        let of = |key: &str| row[key].as_f64().unwrap_or(0.0);
        let (top, bottom) = (of("topConductorThick"), of("botConductorThick"));
        let sheet = |kind| Sheet {
            kind,
            material: material(row),
            mm: of("dielectricThick"),
            epsilon: of("dielectricConstant"),
        };
        match row["materialType"].as_u64()? {
            0 => sheets.push(sheet(SheetKind::Prepreg)),
            1 => lay(top, &mut sheets),
            2 => {
                lay(top, &mut sheets);
                sheets.push(sheet(SheetKind::Core));
                lay(bottom, &mut sheets);
            }
            // A core whose copper was etched away.
            3 => sheets.push(sheet(SheetKind::Core)),
            _ => return None,
        }
    }
    let mut name = name.to_string();
    if build.layers == 2 {
        // The foil of a core for two layers gets thicker when the holes are
        // plated. In the end it is what was ordered.
        copper.fill(build.outer_oz * OUNCE_MM);
        if build.outer_oz == 2.0 {
            name += TWO_OUNCES;
        }
    }
    let own = Stackup::new(name, copper, gaps).ok()?;
    (own.layers() == build.layers).then_some(own)
}

/// Whose it is, and the glass in it: `NP-155F 7628`.
fn material(row: &Value) -> String {
    let words = ["brandType", "specificationsModel"];
    let words = words.iter().filter_map(|key| row[key].as_str());
    let words: Vec<&str> = words.filter(|own| !own.is_empty()).collect();
    match words.is_empty() {
        true => "FR4".into(),
        false => words.join(" "),
    }
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::stackup::Track;

    use super::*;

    /// Shortened answers of the server from 2026-12-29, and the heights that the
    /// page then sends for each layer.
    const SIX: &str = include_str!("fixtures/six-layers.json");

    const BUILD: Build = Build {
        layers: 6,
        thickness_mm: 1.6,
        outer_oz: 1.0,
        inner_oz: 0.5,
    };

    fn six() -> (Vec<Offer>, Value) {
        let own: Value = serde_json::from_str(SIX).unwrap();
        (
            offers(&BUILD, &own["templates"], &own["order"]).unwrap(),
            own,
        )
    }

    #[test]
    fn stackups_come_with_what_the_order_form_says() {
        let (own, _) = six();
        let names: Vec<&str> = own.iter().map(|own| own.stackup.name.as_str()).collect();
        assert_eq!(names[0], "JLC06161H-3313");
        assert_eq!(own.iter().filter(|own| own.is_default).count(), 1);
        assert!(own[0].is_default && own[0].is_plain());
        // What the customer makes up is none.
        assert_eq!(own.len(), 6, "{names:?}");
        let of = |name: &str| {
            own.iter()
                .find(|own| own.stackup.name.ends_with(name))
                .unwrap()
        };
        assert_eq!(of("-7628").has_extra_fee, Some(true));
        assert_eq!(of("-3313B").has_extra_fee, Some(false));
        assert!(of("-3313A").note.as_ref().unwrap().contains("cancelled"));
        let missing = of("-3313F");
        assert_eq!(missing.has_extra_fee, None);
        assert!(missing.note.as_ref().unwrap().contains("order form"));
    }

    #[test]
    fn sheets_and_copper_are_in_their_order() {
        let (own, _) = six();
        let own = &own[0].stackup;
        assert_eq!(own.layers(), 6);
        assert_eq!((own.copper_mm(0), own.copper_mm(1)), (0.035, 0.0152));
        let kinds = (0..5).map(|gap| own.sheets(gap)[0].kind);
        use SheetKind::{Core, Prepreg};
        assert_eq!(
            kinds.collect::<Vec<_>>(),
            [Prepreg, Core, Prepreg, Core, Prepreg]
        );
        let first = &own.sheets(0)[0];
        assert_eq!((first.mm, first.epsilon), (0.0994, 4.1));
        assert_eq!(first.material, "NP-155F 3313");
        assert!((own.thickness_mm() - 1.55).abs() < 0.08);
    }

    /// The page's own numbers in mil: the way through the core, and the way
    /// through the prepreg with the copper of the track.
    #[test]
    fn heights_are_those_of_the_page() {
        let (own, saved) = six();
        let track = Track {
            width: 0.1,
            gap: None,
            ground_gap: None,
        };
        let mut count = 0;
        for row in saved["heights"].as_array().unwrap() {
            let found = own.iter().find(|own| row[0] == *own.stackup.name);
            let stackup = &found.unwrap().stackup;
            let layer = row[1].as_u64().unwrap() as usize - 1;
            let line = stackup.line(layer, None, None, track).unwrap();
            let page = |own: &Value| own.as_str().map(|own| own.parse::<f64>().unwrap());
            let is_same = |mm: Option<f64>, own: &Value| match (mm, page(own)) {
                (Some(mm), Some(mil)) => (mm / 0.0254 - mil).abs() < 1e-3,
                (mm, mil) => mm.is_none() && mil.is_none(),
            };
            assert!(is_same(Some(line.base.mm), &row[2]), "{row} {line:?}");
            let cover = line.cover.map(|own| own.mm + line.copper_mm);
            assert!(is_same(cover, &row[3]), "{row} {line:?}");
            count += 1;
        }
        assert_eq!(count, 36);
    }

    #[test]
    fn a_name_tells_what_to_ask_for() {
        let own = |name| {
            build_of(name).map(|own| (own.layers, own.thickness_mm, own.outer_oz, own.inner_oz))
        };
        assert_eq!(own("JLC04161H-7628"), Some((4, 1.6, 1.0, 0.5)));
        assert_eq!(own("jlc08122h-1080"), Some((8, 1.2, 2.0, 0.5)));
        assert_eq!(own("JLC101611-2116A"), Some((10, 1.6, 1.0, 1.0)));
        assert_eq!(own("JLC0216"), Some((2, 1.6, 1.0, 0.0)));
        assert_eq!(own("JLC0216-2oz"), Some((2, 1.6, 2.0, 0.0)));
        assert_eq!(own("7628"), None);
        assert_eq!(own("JLC-7628"), None);
        assert_eq!(own("JLC04ąę-7628"), None);
    }

    #[test]
    fn thicknesses_come_by_the_number_of_layers() {
        let own = thicknesses(&json!({"10": [1.6], "4": [0.4, 1.6]})).unwrap();
        assert_eq!(own, [(4, vec![0.4, 1.6]), (10, vec![1.6])]);
        assert!(thicknesses(&json!([])).is_err());
    }

    #[test]
    fn two_layers_have_the_copper_that_was_ordered() {
        let list = json!({"list": [{
            "appointName": "JLC0208",
            "receptionDisplayName": "JLC0208",
            "basicDataList": [{
                "materialType": 2, "topConductorThick": 0.0152, "botConductorThick": 0.0152,
                "dielectricThick": 0.665, "dielectricConstant": 4.4, "brandType": "NP-155F",
            }],
        }]});
        let build = |outer_oz| Build {
            layers: 2,
            thickness_mm: 0.8,
            outer_oz,
            inner_oz: 0.0,
        };
        let own = &offers(&build(1.0), &list, &Value::Null).unwrap()[0];
        assert_eq!(own.stackup.copper_mm(0), 0.035);
        assert!(own.is_default && own.is_plain());
        let own = &offers(&build(2.0), &list, &Value::Null).unwrap()[0];
        assert_eq!(own.stackup.copper_mm(1), 0.07);
        assert_eq!(own.stackup.name, "JLC0208-2OZ");
    }
}
