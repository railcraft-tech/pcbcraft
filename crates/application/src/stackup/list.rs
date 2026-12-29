use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::stackup::{Build, Offer, Stackup};
use serde_json::{json, Value};

use super::millimetres;
use crate::ports::StackupCatalog;

/// Somebody who makes boards, and what users call them.
#[derive(Clone, Copy)]
pub struct Factory<'a> {
    pub name: &'a str,
    pub catalog: &'a dyn StackupCatalog,
}

/// What somebody said about the order. The rest comes from the board.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Wanted {
    pub layers: Option<usize>,
    pub thickness_mm: Option<f64>,
    pub outer_oz: Option<f64>,
    pub inner_oz: Option<f64>,
}

const USUAL_THICKNESS_MM: f64 = 1.6;

/// The order for a factory. The thickness of a board is that of its sheets, so
/// the nearest one that the factory makes is meant. One that somebody asks for
/// has to be there.
pub fn build(factory: Factory, wanted: Wanted, board: Option<Build>) -> Result<Build> {
    let Some(layers) = wanted.layers.or(board.map(|own| own.layers)) else {
        bail!("say how many copper layers the board has, for example layers 4: there is no board here to read it from");
    };
    let board = board.filter(|own| own.layers == layers);
    let all = factory.catalog.thicknesses()?;
    let Some((_, all)) = all.iter().find(|own| own.0 == layers) else {
        let all: Vec<String> = all.iter().map(|own| own.0.to_string()).collect();
        bail!(
            "{} makes no boards with {layers} copper layers, only with {}",
            factory.name,
            all.join(", ")
        );
    };
    let from = wanted
        .thickness_mm
        .or(board.map(|own| own.thickness_mm))
        .unwrap_or(USUAL_THICKNESS_MM);
    let away = |own: &&f64| (**own - from).abs();
    let nearest = all.iter().min_by(|a, b| away(a).total_cmp(&away(b)));
    let Some(nearest) = nearest.copied() else {
        bail!("{} names no thickness for {layers} layers", factory.name);
    };
    if wanted.thickness_mm.is_some() && (nearest - from).abs() > 1e-3 {
        let all: Vec<String> = all.iter().map(f64::to_string).collect();
        bail!(
            "{} makes {layers} layers in {} mm, not in {from} mm",
            factory.name,
            all.join(", ")
        );
    }
    let ounces = |own: Option<f64>, on_board: Option<f64>, usual| own.or(on_board).unwrap_or(usual);
    let own = Build {
        layers,
        thickness_mm: nearest,
        outer_oz: ounces(wanted.outer_oz, board.map(|own| own.outer_oz), 1.0),
        inner_oz: match layers {
            0..=2 => 0.0,
            _ => ounces(wanted.inner_oz, board.map(|own| own.inner_oz), 0.5),
        },
    };
    for ounces in [own.outer_oz, own.inner_oz] {
        ensure!((0.0..=10.0).contains(&ounces), "copper of {ounces} oz");
    }
    Ok(own)
}

/// All stackups for an order.
pub fn list(factory: Factory, build: &Build) -> Result<Value> {
    let offers = factory.catalog.list(build)?;
    ensure!(
        !offers.all.is_empty(),
        "{} has no stackup for {}",
        factory.name,
        described(build)
    );
    let rows = offers.all.iter().map(|own| {
        let mut row = json!({
            "name": own.stackup.name,
            "default": own.is_default,
            "extraFee": own.has_extra_fee,
            "thicknessMm": millimetres(own.stackup.thickness_mm()),
            "sheets": sheets(&own.stackup),
        });
        if let Some(note) = &own.note {
            row["note"] = json!(note);
        }
        row
    });
    let mut own = json!({
        "provider": factory.name,
        "layers": build.layers,
        "thicknessMm": build.thickness_mm,
        "outerOz": build.outer_oz,
        "asked": day(offers.asked),
        "stackups": rows.collect::<Vec<_>>(),
    });
    if build.layers > 2 {
        own["innerOz"] = json!(build.inner_oz);
    }
    Ok(own)
}

fn described(build: &Build) -> String {
    let mut own = format!(
        "{} layers, {} mm, and {} oz of copper outside",
        build.layers, build.thickness_mm, build.outer_oz
    );
    if build.layers > 2 {
        own += &format!(" and {} oz inside", build.inner_oz);
    }
    own
}

/// Copper and insulation from the front to the back.
fn sheets(own: &Stackup) -> Vec<Value> {
    let mut rows = Vec::new();
    for layer in 0..own.layers() {
        rows.push(json!({"layer": own.layer_name(layer), "mm": own.copper_mm(layer)}));
        if layer + 1 < own.layers() {
            rows.extend(own.sheets(layer).iter().map(|sheet| {
                json!({
                    "type": sheet.kind.name(),
                    "material": sheet.material,
                    "mm": sheet.mm,
                    "epsilon": sheet.epsilon,
                })
            }));
        }
    }
    rows
}

/// One stackup by its name, with the names it could have been when it is not
/// there. `board` says which ones come into question.
pub fn named(factory: Factory, name: &str, board: Option<Build>) -> Result<Offer> {
    if let Some(own) = factory.catalog.find(name)? {
        return Ok(own);
    }
    let what = format!("stackup of {}", factory.name);
    let build = board.and_then(|own| build(factory, Wanted::default(), Some(own)).ok());
    let Some(build) = build else {
        bail!("no {what} '{name}'; stackup_list shows them");
    };
    let all = factory.catalog.list(&build)?.all;
    let all: Vec<&str> = all.iter().map(|own| own.stackup.name.as_str()).collect();
    bail!("{}", unknown(&what, name, &all))
}

/// `2026-12-29`, in universal time.
fn day(time: SystemTime) -> String {
    let seconds = time.duration_since(UNIX_EPOCH);
    let days = seconds.map_or(0, |own| own.as_secs() / 86_400);
    // Years begin in March here, so that the odd day comes last. An era has 400
    // years, and the first one began before 1970.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let (year, month) = match month {
        0..=9 => (year, month + 3),
        _ => (year + 1, month - 9),
    };
    format!("{:04}-{month:02}-{date:02}", era * 400 + year)
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::Duration;

    use pcbcraft_domain::stackup::{Sheet, SheetKind};

    use super::*;
    use crate::ports::Offers;

    /// A factory that nobody has heard of. `thin` costs nothing extra, `thick`
    /// does.
    pub struct Mill;

    pub fn stackup(name: &str, mm: f64) -> Stackup {
        let sheet = |kind, mm, epsilon| {
            vec![Sheet {
                kind,
                material: "glue".into(),
                mm,
                epsilon,
            }]
        };
        Stackup::new(
            name,
            vec![0.035, 0.0152, 0.0152, 0.035],
            vec![
                sheet(SheetKind::Prepreg, mm, 4.0),
                sheet(SheetKind::Core, 1.0, 4.6),
                sheet(SheetKind::Prepreg, mm, 4.0),
            ],
        )
        .unwrap()
    }

    pub const BUILD: Build = Build {
        layers: 4,
        thickness_mm: 1.6,
        outer_oz: 1.0,
        inner_oz: 0.5,
    };

    impl StackupCatalog for Mill {
        fn thicknesses(&self) -> Result<Vec<(usize, Vec<f64>)>> {
            Ok(vec![(2, vec![1.6]), (4, vec![0.8, 1.2, 1.6])])
        }

        fn list(&self, build: &Build) -> Result<Offers> {
            let offer = |name, mm, is_default, fee, note: Option<&str>| Offer {
                stackup: stackup(name, mm),
                build: *build,
                is_default,
                has_extra_fee: fee,
                note: note.map(str::to_string),
            };
            let all = match *build == BUILD {
                true => vec![
                    offer("thin", 0.1, true, Some(false), None),
                    offer("thick", 0.2, false, Some(true), None),
                    offer("old", 0.3, false, Some(false), Some("on its way out")),
                ],
                false => Vec::new(),
            };
            Ok(Offers {
                all,
                asked: UNIX_EPOCH + Duration::from_secs(1_798_549_200),
            })
        }

        fn find(&self, name: &str) -> Result<Option<Offer>> {
            let mut all = self.list(&BUILD)?.all.into_iter();
            Ok(all.find(|own| own.stackup.name == name))
        }
    }

    pub const MILL: Factory = Factory {
        name: "mill",
        catalog: &Mill,
    };

    #[test]
    fn the_board_answers_what_nobody_said() {
        let of = |wanted, board| build(MILL, wanted, board).map_err(|err| err.to_string());
        let own = Wanted::default();
        let told = of(own, None).unwrap_err();
        assert!(told.contains("how many copper layers"), "{told}");
        // The sheets of a board of 1.6 mm add up to a little less.
        let board = Build {
            thickness_mm: 1.52,
            outer_oz: 2.0,
            ..BUILD
        };
        let found = of(own, Some(board)).unwrap();
        assert_eq!((found.thickness_mm, found.outer_oz), (1.6, 2.0));
        // Another number of layers is another board.
        let two = Wanted {
            layers: Some(2),
            ..own
        };
        let found = of(two, Some(board)).unwrap();
        assert_eq!(
            (found.layers, found.outer_oz, found.inner_oz),
            (2, 1.0, 0.0)
        );
        let exact = Wanted {
            layers: Some(4),
            thickness_mm: Some(1.5),
            ..own
        };
        let told = of(exact, None).unwrap_err();
        assert_eq!(
            told,
            "mill makes 4 layers in 0.8, 1.2, 1.6 mm, not in 1.5 mm"
        );
        let six = Wanted {
            layers: Some(6),
            ..own
        };
        assert!(of(six, None).unwrap_err().contains("only with 2, 4"));
    }

    #[test]
    fn a_stackup_is_listed_from_the_front_to_the_back() {
        let own = list(MILL, &BUILD).unwrap();
        assert_eq!(own["asked"], "2026-12-29");
        let first = &own["stackups"][0];
        assert_eq!(
            (&first["name"], &first["default"]),
            (&json!("thin"), &json!(true))
        );
        assert_eq!(first["thicknessMm"], 1.3004);
        assert_eq!(first["sheets"].as_array().unwrap().len(), 7);
        assert_eq!(first["sheets"][0], json!({"layer": "F.Cu", "mm": 0.035}));
        assert_eq!(first["sheets"][3]["type"], "core");
        assert_eq!(first["sheets"][6]["layer"], "B.Cu");
        assert_eq!(own["stackups"][1]["extraFee"], true);
        assert_eq!(own["stackups"][2]["note"], "on its way out");
        let heavy = Build {
            outer_oz: 2.0,
            ..BUILD
        };
        let told = list(MILL, &heavy).unwrap_err().to_string();
        assert!(
            told.contains("no stackup for 4 layers, 1.6 mm, and 2 oz"),
            "{told}"
        );
    }

    #[test]
    fn a_wrong_name_is_answered_with_the_right_ones() {
        assert_eq!(named(MILL, "thick", None).unwrap().stackup.name, "thick");
        let told = named(MILL, "thikc", Some(BUILD)).unwrap_err().to_string();
        assert!(told.contains("thick"), "{told}");
        let told = named(MILL, "other", None).unwrap_err().to_string();
        assert!(told.contains("stackup_list"), "{told}");
    }

    #[test]
    fn days_are_those_of_the_calendar() {
        let at = |days: u64| day(UNIX_EPOCH + Duration::from_secs(days * 86_400 + 5));
        assert_eq!(at(0), "1970-01-01");
        assert_eq!(at(11_016), "2000-02-29");
        assert_eq!(at(11_017), "2000-03-01");
        assert_eq!(at(20_819), "2027-01-01");
    }
}
