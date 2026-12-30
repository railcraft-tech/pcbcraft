//! What a radio sends with its antenna, against limits that the file of the test
//! gives with their source.

use anyhow::{Context, Result};
use pcbcraft_domain::chart::labelled;
use pcbcraft_domain::circuit::Unit;
use pcbcraft_domain::radio::{near_field_ends, radiated_dbm, Strength};
use serde::Deserialize;
use serde_json::Value;

use super::{is_band, line, told, told_band};
use crate::circuit::arguments::amount;
use crate::ports::{Finding, Limit, TestStatus};
use crate::product::Radio;
use crate::validate::limits::{beyond, is_above, told as told_beside, within};
use crate::validate::validator::Line;

#[derive(Debug, Clone, Deserialize)]
pub(super) struct RadiatedLimit {
    pub band: Value,
    max: Value,
    source: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct ExposureLimit {
    pub band: Value,
    max: Value,
    /// The least that anybody is away from the antenna.
    distance: Value,
    source: String,
}

/// The three numbers of a radio, or the names of those that nobody has given.
fn numbers(radio: &Radio) -> Result<[f64; 3], String> {
    let own = [
        ("power", radio.power),
        ("gain", radio.gain),
        ("loss", radio.loss),
    ];
    match own.map(|(_, value)| value) {
        [Some(power), Some(gain), Some(loss)] => Ok([power, gain, loss]),
        _ => {
            let missing = own.iter().filter(|(_, value)| value.is_none());
            let missing: Vec<&str> = missing.map(|(key, _)| *key).collect();
            Err(missing.join(", "))
        }
    }
}

fn dbm(value: f64) -> String {
    labelled(value, Unit::DecibelMilliwatt.symbol())
}

fn db(value: f64) -> String {
    labelled(value, Unit::Decibel.symbol())
}

/// What somebody sets has to stay inside the limit, so no digit is rounded up.
fn rounded_down(value: f64) -> f64 {
    (value * 10.0 + 1e-6).floor() / 10.0
}

fn warning(radio: &Radio, text: String) -> Finding {
    let text = format!("{}: {text}", told(radio));
    Finding::new(TestStatus::Warning, text).part(&radio.part)
}

/// The limits for the band of a radio, or that there is none.
fn limits_for<'a, T>(
    radio: &Radio,
    limits: &'a [(f64, T)],
    key: &str,
) -> Result<Vec<&'a T>, String> {
    let own = limits.iter().filter(|(band, _)| is_band(radio, *band));
    let own: Vec<&T> = own.map(|(_, limit)| limit).collect();
    match own.is_empty() {
        true => {
            let band = told_band(radio.band);
            Err(format!("this test has no limit for {band} under {key}"))
        }
        false => Ok(own),
    }
}

pub(super) fn radiated(radios: &[Radio], limits: &[RadiatedLimit]) -> Result<Line> {
    let limits = limits.iter().enumerate().map(|(index, limit)| {
        let read = || {
            let max = amount(&limit.max, Unit::DecibelMilliwatt).context("max")?;
            let band = amount(&limit.band, Unit::Hertz).context("band")?;
            anyhow::Ok((band, (max, &limit.source)))
        };
        read().with_context(|| format!("radiated, entry {}", index + 1))
    });
    let limits: Vec<(f64, (f64, &String))> = limits.collect::<Result<_>>()?;
    let mut notes = vec![
        "added up from product.radio and not measured; power density, unwanted emissions, and \
         which antennas the documents of the module allow are not looked at"
            .to_string(),
    ];
    let mut findings = Vec::new();
    let mut held = Vec::new();
    for radio in radios {
        let [power, gain, loss] = match numbers(radio) {
            Ok(own) => own,
            Err(missing) => {
                let text = format!(
                    "the radiated power is not known, because product.radio does not say: {missing}"
                );
                findings.push(warning(radio, text));
                continue;
            }
        };
        let own = radiated_dbm(power, gain, loss);
        let sum = format!(
            "{} + {} - {} = {}",
            dbm(power),
            labelled(gain, Unit::DecibelIsotropic.symbol()),
            db(loss),
            dbm(own)
        );
        let limits = match limits_for(radio, &limits, "radiated") {
            Ok(own) => own,
            Err(text) => {
                notes.push(format!("{}: {sum}", told(radio)));
                findings.push(warning(radio, text));
                continue;
            }
        };
        for (max, source) in limits {
            let room = max - own;
            let is_over = is_above(own, *max);
            let side = if is_over { "above" } else { "below" };
            let room = db(room.abs());
            notes.push(format!(
                "{}: {sum}, {room} {side} {} ({source})",
                told(radio),
                dbm(*max)
            ));
            if is_over {
                let [own_text, max_text] = told_beside(own, *max, Unit::DecibelMilliwatt);
                let text = format!(
                    "{} radiates {own_text}, above {max_text}; with this antenna the transmitter \
                     may give {} at most",
                    told(radio),
                    dbm(rounded_down(max - gain + loss))
                );
                let finding = beyond(text, own, *max, Unit::DecibelMilliwatt);
                findings.push(finding.part(&radio.part));
            } else {
                let what = format!("the radiated power of {}", told(radio));
                held.push(within(&what, own, Limit::Max(*max), Unit::DecibelMilliwatt));
            }
        }
    }
    Ok(Line {
        held,
        ..line("radiated-power", notes, findings)
    })
}

struct Exposure<'a> {
    strength: Strength,
    told: String,
    distance: f64,
    source: &'a str,
}

impl ExposureLimit {
    fn read(&self) -> Result<(f64, Exposure<'_>)> {
        let density = amount(&self.max, Unit::WattPerSquareMetre);
        let (strength, value, unit) = match density {
            Ok(own) => (Strength::PowerDensity(own), own, Unit::WattPerSquareMetre),
            Err(_) => {
                let own = amount(&self.max, Unit::VoltPerMetre).context("max")?;
                (Strength::ElectricField(own), own, Unit::VoltPerMetre)
            }
        };
        let distance = amount(&self.distance, Unit::Metre).context("distance")?;
        anyhow::ensure!(value > 0.0, "max: has to be above 0");
        anyhow::ensure!(distance > 0.0, "distance: has to be above 0");
        let own = Exposure {
            strength,
            told: labelled(value, unit.symbol()),
            distance,
            source: &self.source,
        };
        Ok((amount(&self.band, Unit::Hertz).context("band")?, own))
    }
}

/// A distance in the unit that people use for it.
fn centimetres(metres: f64) -> String {
    labelled(metres * 100.0, "cm")
}

pub(super) fn exposure(radios: &[Radio], limits: &[ExposureLimit]) -> Result<Line> {
    let limits = limits.iter().enumerate().map(|(index, limit)| {
        let own = limit.read();
        own.with_context(|| format!("exposure, entry {}", index + 1))
    });
    let limits: Vec<(f64, Exposure)> = limits.collect::<Result<_>>()?;
    let mut notes = vec![
        "an estimate for free space and far from the antenna; it does not hold for what is worn \
         or held, for a large antenna, or beside metal"
            .to_string(),
    ];
    if radios.len() > 1 {
        notes.push("each entry alone; what sends at the same time adds up".into());
    }
    let mut findings = Vec::new();
    let mut held = Vec::new();
    for radio in radios {
        let Ok([power, gain, loss]) = numbers(radio) else {
            let text = "the radiated power is not known, so no distance is either";
            findings.push(warning(radio, text.into()));
            continue;
        };
        let limits = match limits_for(radio, &limits, "exposure") {
            Ok(own) => own,
            Err(text) => {
                findings.push(warning(radio, text));
                continue;
            }
        };
        let radiated = radiated_dbm(power, gain, loss);
        let near = near_field_ends(radio.band);
        for limit in limits {
            let Exposure {
                told: max,
                distance,
                source,
                ..
            } = limit;
            let reached = limit.strength.reached_at(radiated);
            let kept = centimetres(*distance);
            if *distance < near {
                let text = format!(
                    "{kept} is in the near field, which ends at {} or farther, so nothing can be \
                     said about it here; that takes a calculation or a measurement of its own",
                    centimetres(near)
                );
                findings.push(warning(radio, text));
                continue;
            }
            // Closer than that the formula says nothing.
            let from = centimetres(reached.max(near));
            notes.push(format!(
                "{}: {} is below {max} from {from} on, and {kept} is kept ({source})",
                told(radio),
                dbm(radiated)
            ));
            if is_above(reached, *distance) {
                let text = format!(
                    "{} is below {max} only from {from} on, and the distance is {kept}",
                    told(radio)
                );
                let finding = Finding::new(TestStatus::Failed, text).part(&radio.part);
                findings.push(finding.measured(reached * 1e3, distance * 1e3, "mm"));
            } else {
                let what = format!("where the field of {} is below {max}", told(radio));
                let limit = Limit::Max(*distance);
                held.push(within(&what, reached.max(near), limit, Unit::Metre));
            }
        }
    }
    Ok(Line {
        held,
        ..line("exposure-distance", notes, findings)
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn radio(gain: Option<f64>) -> Radio {
        Radio {
            part: "U1".into(),
            name: None,
            band: 2.4e9,
            power: Some(17.0),
            gain,
            loss: Some(1.0),
            is_external: false,
        }
    }

    fn radiated_by(radios: &[Radio], band: &str) -> Line {
        let limit = json!([{ "band": band, "max": "20dBm", "source": "EN 300 328" }]);
        let limits: Vec<RadiatedLimit> = serde_json::from_value(limit).unwrap();
        radiated(radios, &limits).unwrap()
    }

    fn exposure_of(radio: Radio, max: &str, distance: &str) -> Line {
        let limit = json!([{
            "band": "2.4GHz", "max": max, "distance": distance, "source": "1999/519/EC"
        }]);
        let limits: Vec<ExposureLimit> = serde_json::from_value(limit).unwrap();
        exposure(&[radio], &limits).unwrap()
    }

    #[test]
    fn a_better_antenna_turns_a_margin_into_an_excess() {
        let good = radiated_by(&[radio(Some(2.0))], "2.4GHz");
        assert_eq!(good.status, TestStatus::Passed);
        assert_eq!(
            good.notes[1],
            "U1 at 2.4 GHz: 17 dBm + 2 dBi - 1 dB = 18 dBm, 2 dB below 20 dBm (EN 300 328)"
        );
        assert_eq!(
            serde_json::to_value(&good.held).unwrap(),
            json!([{ "what": "the radiated power of U1 at 2.4 GHz", "value": 18.0, "max": 20.0, "unit": "dBm" }])
        );
        let bad = radiated_by(&[radio(Some(5.0))], "2.4GHz");
        assert_eq!(bad.status, TestStatus::Failed);
        assert_eq!(bad.held, []);
        assert_eq!(
            bad.texts(),
            [
                "U1 at 2.4 GHz radiates 21 dBm, above 20 dBm; with this antenna the transmitter may \
              give 16 dBm at most"
            ]
        );
        let found = &bad.details[0];
        assert_eq!(
            (found.value, found.limit, found.unit),
            (Some(21.0), Some(20.0), Some("dBm"))
        );
        let uneven = radiated_by(&[radio(Some(5.23))], "2.4GHz");
        assert!(uneven.texts()[0].ends_with("may give 15.7 dBm at most"));
        let at_the_limit = radiated_by(&[radio(Some(4.0))], "2.4GHz");
        assert_eq!(at_the_limit.status, TestStatus::Passed);
    }

    #[test]
    fn an_unknown_gain_asks_and_gives_no_number() {
        let line = radiated_by(&[radio(None)], "2.4GHz");
        assert_eq!(line.status, TestStatus::Warning);
        assert_eq!(line.notes.len(), 1);
        assert_eq!(
            line.texts(),
            [
                "U1 at 2.4 GHz: the radiated power is not known, because product.radio does not \
              say: gain"
            ]
        );
        assert_eq!(line.details[0].value, None);
        let line = exposure_of(radio(None), "10W/m2", "20cm");
        assert_eq!(line.status, TestStatus::Warning);
        assert_eq!(line.notes.len(), 1);
    }

    #[test]
    fn a_band_without_a_limit_warns() {
        let line = radiated_by(&[radio(Some(2.0))], "5.2GHz");
        assert_eq!(line.status, TestStatus::Warning);
        assert_eq!(
            line.texts(),
            ["U1 at 2.4 GHz: this test has no limit for 2.4 GHz under radiated"]
        );
        assert!(line.notes[1].ends_with("= 18 dBm"), "{:?}", line.notes);
    }

    #[test]
    fn two_antennas_of_one_radio_are_told_apart() {
        let named = |name: &str, gain| Radio {
            name: Some(name.into()),
            ..radio(Some(gain))
        };
        let line = radiated_by(&[named("stub", 2.0), named("panel", 9.0)], "2.4GHz");
        assert_eq!(line.details.len(), 1);
        assert!(line.texts()[0].starts_with("U1, panel, at 2.4 GHz radiates 25 dBm"));
    }

    #[test]
    fn the_field_has_to_fall_below_its_limit_before_somebody_is_there() {
        let strong = || Radio {
            power: Some(30.0),
            ..radio(Some(7.0))
        };
        let far = exposure_of(strong(), "10W/m2", "20cm");
        assert_eq!(far.status, TestStatus::Passed);
        assert_eq!(
            far.notes[1],
            "U1 at 2.4 GHz: 36 dBm is below 10 W/m² from 17.8 cm on, and 20 cm is kept \
             (1999/519/EC)"
        );
        let close = exposure_of(strong(), "61V/m", "10cm");
        assert_eq!(close.status, TestStatus::Failed);
        assert_eq!(
            close.texts(),
            ["U1 at 2.4 GHz is below 61 V/m only from 17.9 cm on, and the distance is 10 cm"]
        );
    }

    #[test]
    fn nothing_is_said_about_the_near_field() {
        let line = exposure_of(radio(Some(2.0)), "10W/m2", "5mm");
        assert_eq!(line.status, TestStatus::Warning);
        assert!(line.texts()[0].contains("0.5 cm is in the near field, which ends at 1.99 cm"));
        // The formula would give less than the near field for a weak radio.
        let weak = Radio {
            power: Some(4.0),
            ..radio(Some(2.0))
        };
        let line = exposure_of(weak, "10W/m2", "20cm");
        assert!(
            line.notes[1].contains("from 1.99 cm on"),
            "{:?}",
            line.notes
        );
    }
}
