//! A line in the words of the calculator: one of eight kinds, and lengths in mil.

use anyhow::{ensure, Context, Result};
use pcbcraft_application::ports::LineQuestion;
use pcbcraft_domain::stackup::{Line, OUNCE_MM};
use serde_json::{json, Value};

const MIL: f64 = 0.0254;
/// Of the solder mask.
const MASK_EPSILON: f64 = 3.8;
/// How far the impedance of a width may be from what was asked. The page takes
/// 0.5, which lets the width be wrong by 1 to 2 %.
const TOLERANCE_OHMS: f64 = 0.02;
/// Widths the page looks between.
const NARROWEST_MIL: f64 = 2.0;
const WIDEST_MIL: f64 = 150.0;

/// What becomes of copper in the factory, for one thickness.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Copper {
    ounces: f64,
    is_outer: bool,
    /// The foil before it is plated.
    foil: f64,
    /// Finished.
    thick: f64,
    /// How much narrower a track is on top than at its foot.
    slope: f64,
}

/// Solder mask on an outer layer.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mask {
    ounces: f64,
    foil: f64,
    beside: f64,
    over: f64,
    between: f64,
}

/// What the server says about copper and mask, in mil.
#[derive(Debug, Clone, PartialEq)]
pub struct Tables {
    copper: Vec<Copper>,
    mask: Vec<Mask>,
}

impl Tables {
    pub fn read(copper: &Value, mask: &Value) -> Result<Self> {
        let rows = |own: &Value| own.as_array().cloned().unwrap_or_default();
        let of = |row: &Value, key: &str| row[key].as_f64().filter(|own| *own > 0.0);
        let copper = rows(copper).into_iter().filter_map(|row| {
            Some(Copper {
                ounces: of(&row, "systemCopperThickness")?,
                is_outer: row["layerType"] == 1,
                foil: of(&row, "baseCopperThickness")?,
                thick: of(&row, "traceCopperThickness")?,
                slope: of(&row, "traceWidthDelta")?,
            })
        });
        let mask = rows(mask).into_iter().filter(|row| row["layerType"] == 1);
        let mask = mask.filter_map(|row| {
            Some(Mask {
                ounces: of(&row, "systemCopperThickness")?,
                foil: of(&row, "baseCopperThickness")?,
                beside: of(&row, "coatingAboveSubstrate")?,
                over: of(&row, "coatingAboveTrace")?,
                between: of(&row, "coatingBetweenTraces")?,
            })
        });
        let own = Self {
            copper: copper.collect(),
            mask: mask.collect(),
        };
        let has = |is_outer| own.copper.iter().any(|row| row.is_outer == is_outer);
        ensure!(
            has(true) && has(false) && !own.mask.is_empty(),
            "JLCPCB sent its copper thicknesses in another form than before"
        );
        Ok(own)
    }

    fn copper(&self, line: &Line) -> Result<Copper> {
        let rows = self.copper.iter();
        let rows = rows.filter(|row| row.is_outer == line.is_outer());
        nearest(rows, line.copper_mm, |row| (row.ounces, row.foil))
    }

    fn mask(&self, line: &Line) -> Result<Mask> {
        nearest(self.mask.iter(), line.copper_mm, |row| {
            (row.ounces, row.foil)
        })
    }
}

/// The row for a thickness. Of two with the same one, that with half an ounce of
/// foil, as on the page.
fn nearest<'a, T: Copy + 'a>(
    rows: impl Iterator<Item = &'a T>,
    copper_mm: f64,
    of: impl Fn(&T) -> (f64, f64),
) -> Result<T> {
    let far = |row: &T| (of(row).0 * OUNCE_MM / copper_mm).ln().abs();
    let own = rows.min_by(|a, b| {
        let foil = |row: &T| (of(row).1 - 0.5).abs();
        far(a).total_cmp(&far(b)).then(foil(a).total_cmp(&foil(b)))
    });
    own.copied().context("JLCPCB has no such copper")
}

/// Why the calculator does not take it, with the limits of the page.
pub fn check(question: &LineQuestion) -> Result<()> {
    let line = &question.line;
    let track = line.track;
    if let Some(ohms) = question.ohms {
        let (from, to) = match line.is_pair() {
            true => (50.0, 150.0),
            false => (20.0, 90.0),
        };
        let kind = if line.is_pair() {
            "a pair"
        } else {
            "a single line"
        };
        ensure!(
            (from..=to).contains(&ohms),
            "the calculator of JLCPCB takes {from} to {to} Ω for {kind}"
        );
    } else {
        let (from, to) = (NARROWEST_MIL * MIL, WIDEST_MIL * MIL);
        ensure!(
            (from..=to).contains(&track.width),
            "the calculator of JLCPCB takes widths from {from:.2} to {to:.2} mm"
        );
    }
    let gaps = [
        (track.gap, "between the tracks of a pair", 100.0),
        (track.ground_gap, "to the ground beside a line", 80.0),
    ];
    for (gap, what, most) in gaps {
        let (from, to) = (2.5 * MIL, most * MIL);
        ensure!(
            gap.is_none_or(|own| (from..=to).contains(&own)),
            "the calculator of JLCPCB takes {from:.3} to {to:.2} mm {what}"
        );
    }
    let (least, most) = match line.is_outer() {
        true => (0.012, 0.1),
        false => (0.012, 0.08),
    };
    ensure!(
        (least..=most).contains(&line.copper_mm),
        "JLCPCB has no copper of {} mm there",
        line.copper_mm
    );
    Ok(())
}

/// One request, without what ties it to its answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub mark: String,
    pub args: Value,
}

fn kind(line: &Line) -> &'static str {
    let track = line.track;
    match (
        line.is_outer(),
        track.gap.is_some(),
        track.ground_gap.is_some(),
    ) {
        (true, false, false) => "CoatedMicrostrip1B",
        (true, true, false) => "DiffEdgeCoupledCoatedMicrostrip1B",
        (true, false, true) => "CoatedCoplanarWaveguideWithLowerGnd1B",
        (true, true, true) => "DiffCoatedCoplanarWaveguideWithLowerGnd1B",
        (false, false, false) => "OffsetStripline1B1A",
        (false, true, false) => "DiffOffsetStripline1B1A",
        (false, false, true) => "OffsetCoplanarWaveguide1B1A",
        (false, true, true) => "DiffOffsetCoplanarWaveguide1B1A",
    }
}

/// Four digits, as the page sends them.
fn mil(mm: f64) -> f64 {
    (mm / MIL * 1e4).round() / 1e4
}

pub fn request(question: &LineQuestion, tables: &Tables) -> Result<Request> {
    let line = &question.line;
    let track = line.track;
    let copper = tables.copper(line)?;
    // Before a search the width is only a place to start from.
    let foot = match question.ohms {
        Some(_) => 10.0,
        None => mil(track.width),
    };
    let mut args = json!({
        "H1": mil(line.base.mm),
        "Er1": line.base.epsilon,
        "W1": foot,
        "W2": ((foot - copper.slope) * 1e4).round() / 1e4,
        "T1": copper.thick,
        "dCalculateMode": 3,
        "isLinkComputingMode": false,
        "W2LinkW1Incr": copper.slope,
        "ZoTol": TOLERANCE_OHMS,
    });
    match line.cover {
        // The way up counts from the foot of the track, so its copper is in it.
        Some(cover) => {
            args["H2"] = json!(mil(cover.mm + line.copper_mm));
            args["Er2"] = json!(cover.epsilon);
        }
        None => {
            let mask = tables.mask(line)?;
            args["C1"] = json!(mask.beside);
            args["C2"] = json!(mask.over);
            args["CEr"] = json!(MASK_EPSILON);
            if track.gap.is_some() {
                args["C3"] = json!(mask.between);
            }
        }
    }
    if let Some(gap) = track.gap {
        args["S1"] = json!(mil(gap));
    }
    if let Some(gap) = track.ground_gap {
        args["D1"] = json!(mil(gap));
    }
    let mut mark = kind(line).to_string();
    if let Some(ohms) = question.ohms {
        mark = format!("W2_{mark}");
        args["Zo"] = json!(ohms);
        args["MinW2"] = json!(NARROWEST_MIL);
        args["MaxW2"] = json!(WIDEST_MIL);
    }
    Ok(Request { mark, args })
}

/// The foot of the track, which is what is drawn.
pub fn width_mm(result: &Value) -> Option<f64> {
    result["jBackCalc"]["W1"].as_f64().map(|own| own * MIL)
}

#[cfg(test)]
pub(super) mod tests {
    use pcbcraft_domain::stackup::{Side, Track};

    use super::*;

    /// The answers of the server on 2026-12-29, without the numbers of the rows.
    pub fn tables() -> Tables {
        let copper = json!([
            {"baseCopperThickness": 0.33, "systemCopperThickness": 1.0, "traceCopperThickness": 1.2, "traceWidthDelta": 0.5, "layerType": 1},
            {"baseCopperThickness": 0.5, "systemCopperThickness": 1.0, "traceCopperThickness": 1.6, "traceWidthDelta": 0.5, "layerType": 1},
            {"baseCopperThickness": 1.5, "systemCopperThickness": 2.0, "traceCopperThickness": 2.85, "traceWidthDelta": 1.0, "layerType": 1},
            {"baseCopperThickness": 1.0, "systemCopperThickness": 1.0, "traceCopperThickness": 1.2, "traceWidthDelta": 0.8, "layerType": 2},
            {"baseCopperThickness": 0.5, "systemCopperThickness": 0.5, "traceCopperThickness": 0.6, "traceWidthDelta": 0.5, "layerType": 2},
        ]);
        let mask = json!([
            {"systemCopperThickness": 1.0, "coatingAboveSubstrate": 1.0, "coatingAboveTrace": 0.6, "coatingBetweenTraces": 1.0, "layerType": 1, "baseCopperThickness": 0.5},
            {"systemCopperThickness": 0.5, "coatingAboveSubstrate": 9.0, "coatingAboveTrace": 9.0, "coatingBetweenTraces": 9.0, "layerType": 2, "baseCopperThickness": 0.5},
            {"systemCopperThickness": 2.0, "coatingAboveSubstrate": 1.2, "coatingAboveTrace": 0.8, "coatingBetweenTraces": 1.2, "layerType": 1, "baseCopperThickness": 1.5},
        ]);
        Tables::read(&copper, &mask).unwrap()
    }

    pub fn line(is_outer: bool, copper_mm: f64) -> Line {
        let side = |mm, plane| Side {
            mm,
            epsilon: 4.3,
            plane,
        };
        Line {
            layer: usize::from(!is_outer),
            track: Track {
                width: 0.35,
                gap: None,
                ground_gap: None,
            },
            copper_mm,
            base: side(0.2104, 2),
            cover: (!is_outer).then(|| side(0.0994, 0)),
        }
    }

    fn asked(line: Line, ohms: Option<f64>) -> Request {
        request(&LineQuestion { line, ohms }, &tables()).unwrap()
    }

    #[test]
    fn a_line_outside_has_mask_and_one_inside_has_a_second_plane() {
        let own = asked(line(true, 0.035), Some(50.0));
        assert_eq!(own.mark, "W2_CoatedMicrostrip1B");
        let wanted = json!({
            "H1": 8.2835, "Er1": 4.3, "W1": 10.0, "W2": 9.5, "T1": 1.6,
            "C1": 1.0, "C2": 0.6, "CEr": 3.8,
            "Zo": 50.0, "MinW2": 2.0, "MaxW2": 150.0, "ZoTol": 0.02,
            "dCalculateMode": 3, "isLinkComputingMode": false, "W2LinkW1Incr": 0.5,
        });
        assert_eq!(own.args, wanted);
        let own = asked(line(false, 0.0152), None);
        assert_eq!(own.mark, "OffsetStripline1B1A");
        // 0.0994 mm of prepreg and 0.0152 mm of copper, as the page has it.
        assert_eq!(own.args["H2"], 4.5118);
        assert_eq!(own.args["W1"], 13.7795);
        assert_eq!(own.args["W2"], 13.2795);
        assert!(own.args.get("C1").is_none() && own.args.get("Zo").is_none());
    }

    #[test]
    fn every_kind_of_line_has_its_name_and_its_gaps() {
        let named = |is_outer, gap, ground_gap| {
            let mut own = line(is_outer, 0.035);
            (own.track.gap, own.track.ground_gap) = (gap, ground_gap);
            let own = asked(own, None);
            let has = |key: &str| own.args.get(key).is_some();
            assert_eq!(has("S1"), gap.is_some());
            assert_eq!(has("D1"), ground_gap.is_some());
            assert_eq!(has("C3"), is_outer && gap.is_some());
            own.mark
        };
        let gap = Some(0.15);
        let mut names = vec![
            named(true, None, None),
            named(true, gap, None),
            named(true, None, gap),
            named(true, gap, gap),
            named(false, None, None),
            named(false, gap, None),
            named(false, None, gap),
            named(false, gap, gap),
        ];
        assert_eq!(names[3], "DiffCoatedCoplanarWaveguideWithLowerGnd1B");
        assert_eq!(names[5], "DiffOffsetStripline1B1A");
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 8);
    }

    #[test]
    fn copper_is_what_the_factory_makes_of_it() {
        let thick = |is_outer, mm| asked(line(is_outer, mm), None).args["T1"].as_f64().unwrap();
        assert_eq!(thick(true, 0.035), 1.6);
        assert_eq!(thick(true, 0.07), 2.85);
        assert_eq!(thick(false, 0.0152), 0.6);
        assert_eq!(thick(false, 0.0175), 0.6);
        assert_eq!(thick(false, 0.03), 1.2);
        let own = asked(line(true, 0.07), None);
        assert_eq!(
            (&own.args["C1"], &own.args["W2LinkW1Incr"]),
            (&json!(1.2), &json!(1.0))
        );
    }

    #[test]
    fn what_the_page_does_not_take_is_refused_here() {
        let told = |change: &dyn Fn(&mut Line), ohms| {
            let mut line = line(true, 0.035);
            change(&mut line);
            check(&LineQuestion { line, ohms }).map_err(|err| err.to_string())
        };
        assert!(told(&|_| (), Some(50.0)).is_ok());
        assert!(told(&|_| (), Some(100.0)).unwrap_err().contains("20 to 90"));
        assert!(told(&|own| own.track.gap = Some(0.15), Some(100.0)).is_ok());
        assert!(told(&|own| own.track.gap = Some(0.05), Some(100.0)).is_err());
        assert!(told(&|own| own.track.ground_gap = Some(3.0), None).is_err());
        assert!(told(&|own| own.track.width = 5.0, None).is_err());
        assert!(told(&|own| own.copper_mm = 0.2, None).is_err());
    }
}
