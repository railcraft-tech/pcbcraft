//! What a radio sends with its antenna, against limits that the file of the test
//! gives with their source.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use pcbcraft_domain::chart::labelled;
use pcbcraft_domain::circuit::Unit;
use pcbcraft_domain::radio::{chains_db, near_field_ends, radiated_dbm, Strength};
use serde::Deserialize;
use serde_json::Value;

use super::{is_band, line, told, told_band};
use crate::circuit::arguments::amount;
use crate::circuit::short;
use crate::ports::{Finding, Held, Limit, TestStatus};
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

/// The power of all chains together, the gain, and the loss of a radio, or the
/// names of those that nobody has given.
fn numbers(radio: &Radio) -> Result<[f64; 3], String> {
    let own = [
        ("power", radio.power),
        ("gain", radio.gain),
        ("loss", radio.loss),
    ];
    match own.map(|(_, value)| value) {
        [Some(power), Some(gain), Some(loss)] => Ok([power + more_chains(radio), gain, loss]),
        _ => {
            let missing = own.iter().filter(|(_, value)| value.is_none());
            let missing: Vec<&str> = missing.map(|(key, _)| *key).collect();
            Err(missing.join(", "))
        }
    }
}

/// What the other chains add to the power of one, in dB.
fn more_chains(radio: &Radio) -> f64 {
    radio.chains.map_or(0.0, chains_db)
}

/// More than one chain, when somebody said so.
fn several_chains(radio: &Radio) -> Option<u32> {
    radio.chains.filter(|own| *own > 1)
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
        let more = more_chains(radio);
        let chains = several_chains(radio)
            .map(|count| format!(" + {} for {count} chains", db(more)))
            .unwrap_or_default();
        let sum = format!(
            "{}{chains} + {} - {} = {}",
            dbm(power - more),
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
                let each = several_chains(radio).map_or("", |_| " on each chain");
                let text = format!(
                    "{} radiates {own_text}, above {max_text}; with this antenna the transmitter \
                     may give {} at most{each}",
                    told(radio),
                    dbm(rounded_down(max - gain + loss - more))
                );
                let finding = beyond(text, own, *max, Unit::DecibelMilliwatt);
                findings.push(finding.part(&radio.part));
            } else {
                let what = format!("the radiated power of {}", told(radio));
                held.push(within(&what, own, Limit::Max(*max), Unit::DecibelMilliwatt));
            }
        }
    }
    notes.extend(chain_notes(radios));
    Ok(Line {
        held,
        ..line("radiated-power", notes, findings)
    })
}

/// What `power` and `gain` have to have in them when a radio sends from several
/// outputs at once.
fn chain_notes(radios: &[Radio]) -> Vec<String> {
    let known = || radios.iter().filter(|radio| numbers(radio).is_ok());
    let several = known().filter_map(|radio| {
        let most = db(chains_db(several_chains(radio)?));
        Some(format!(
            "{}: beamforming can add up to {most} more, and only counts when `gain` has it",
            told(radio)
        ))
    });
    let mut notes: Vec<String> = several.collect();
    if known().any(|radio| radio.chains.is_none()) {
        notes.push(
            "without `chains`, `power` has to be that of all transmit chains together, and `gain` \
             has to include beamforming"
                .into(),
        );
    }
    notes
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

/// How much of its limit a radio takes where somebody may be.
#[derive(Clone, Copy)]
struct Share<'a> {
    radio: &'a Radio,
    /// 1 is the whole limit.
    of_limit: f64,
}

fn percent(share: f64) -> String {
    labelled(share * 100.0, "%")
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
    let mut findings = Vec::new();
    let mut held = Vec::new();
    let mut shares = Vec::new();
    // Radios of which no share is known.
    let mut open = Vec::new();
    for radio in radios {
        let Ok([power, gain, loss]) = numbers(radio) else {
            let text = "the radiated power is not known, so no distance is either";
            findings.push(warning(radio, text.into()));
            open.push(radio);
            continue;
        };
        let limits = match limits_for(radio, &limits, "exposure") {
            Ok(own) => own,
            Err(text) => {
                findings.push(warning(radio, text));
                open.push(radio);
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
            // Closer than that the formula says nothing.
            let from = centimetres(reached.max(near));
            if *distance < near {
                let text = format!(
                    "{kept} is closer than half a wavelength, {}, and there the field of a small \
                     antenna can be stronger than this estimate, so nothing is said about it; keep \
                     {from} or more, or have it calculated or measured by the standard for this use",
                    centimetres(near)
                );
                findings.push(warning(radio, text));
                open.push(radio);
                continue;
            }
            let of_limit = limit.strength.share_at(radiated, *distance);
            shares.push(Share { radio, of_limit });
            notes.push(format!(
                "{}: {} is below {max} from {from} on, and has {} of that power at {kept} ({source})",
                told(radio),
                dbm(radiated),
                percent(of_limit)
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
    let together = together(radios, &shares, &open);
    notes.extend(together.notes);
    held.extend(together.held);
    findings.extend(together.finding);
    Ok(Line {
        held,
        ..line("exposure-distance", notes, findings)
    })
}

#[derive(Default)]
struct Together {
    notes: Vec<String>,
    held: Option<Held>,
    finding: Option<Finding>,
}

/// What the shares of different parts add up to. The entries of one part are its
/// bands, modes, and antennas, and nobody says which of them can run at once. So
/// the strongest one stands for the part, and a note says that the rest is left.
fn together(radios: &[Radio], shares: &[Share], open: &[&Radio]) -> Together {
    let mut own = Together::default();
    let parts: BTreeSet<&str> = radios.iter().map(|radio| radio.part.as_str()).collect();
    let is_a_choice = |part: &&str| radios.iter().filter(|own| own.part == *part).count() > 1;
    let choices: Vec<&str> = parts.iter().copied().filter(is_a_choice).collect();
    if !choices.is_empty() {
        own.notes.push(format!(
            "the entries of one part ({}) are taken as ways to choose from: when two of them send \
             at the same time, add up their shares",
            choices.join(", ")
        ));
    }
    if parts.len() < 2 {
        return own;
    }
    let strongest = parts.iter().filter_map(|part| {
        let mine = shares.iter().filter(|share| share.radio.part == *part);
        mine.copied()
            .max_by(|a, b| a.of_limit.total_cmp(&b.of_limit))
    });
    let strongest: Vec<Share> = strongest.collect();
    let is_open = |part: &&str| open.iter().any(|radio| radio.part == *part);
    let unknown: Vec<&str> = parts.iter().copied().filter(is_open).collect();
    if !unknown.is_empty() {
        own.notes.push(format!(
            "what all parts take together is not known, because it is not of {}",
            unknown.join(", ")
        ));
    }
    if strongest.len() < 2 {
        return own;
    }
    let sum: f64 = strongest.iter().map(|share| share.of_limit).sum();
    let all = strongest.iter().map(|share| told(share.radio));
    let all = all.collect::<Vec<_>>().join(" and ");
    let added = strongest.iter().map(|share| percent(share.of_limit));
    let added = added.collect::<Vec<_>>().join(" + ");
    own.notes.push(format!(
        "{all} at the same time: {added} = {} of the limits, each at its distance",
        percent(sum)
    ));
    if is_above(sum, 1.0) {
        // One that is too strong alone has its finding already.
        let is_kept_alone = strongest.iter().all(|share| !is_above(share.of_limit, 1.0));
        let text = format!(
            "{all} together take {} of the limits when they send at the same time: more distance, \
             less power, or a firmware that lets only one of them send",
            percent(sum)
        );
        let finding = Finding::new(TestStatus::Warning, text);
        let finding = finding.measured(sum * 100.0, 100.0, "%");
        own.finding = is_kept_alone.then_some(finding);
    } else if unknown.is_empty() {
        own.held = Some(Held {
            what: format!("what {all} take together of the limits"),
            value: short(sum * 100.0),
            limit: Limit::Max(100.0),
            unit: "%",
        });
    }
    own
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
            chains: Some(1),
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

    fn exposure_of(radios: &[Radio], max: &str, distance: &str) -> Line {
        let limit = json!([{
            "band": "2.4GHz", "max": max, "distance": distance, "source": "1999/519/EC"
        }]);
        let limits: Vec<ExposureLimit> = serde_json::from_value(limit).unwrap();
        exposure(radios, &limits).unwrap()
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
        let line = exposure_of(&[radio(None)], "10W/m2", "20cm");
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
    fn several_chains_add_up_and_beamforming_counts_only_when_the_gain_has_it() {
        let two = |gain| Radio {
            chains: Some(2),
            loss: Some(0.0),
            ..radio(Some(gain))
        };
        let line = radiated_by(&[two(2.0)], "2.4GHz");
        assert_eq!(line.status, TestStatus::Failed);
        assert_eq!(
            line.notes[1..],
            [
                "U1 at 2.4 GHz: 17 dBm + 3.01 dB for 2 chains + 2 dBi - 0 dB = 22 dBm, 2.01 dB \
                 above 20 dBm (EN 300 328)",
                "U1 at 2.4 GHz: beamforming can add up to 3.01 dB more, and only counts when \
                 `gain` has it"
            ]
        );
        assert_eq!(
            line.texts(),
            [
                "U1 at 2.4 GHz radiates 22 dBm, above 20 dBm; with this antenna the transmitter may \
              give 14.9 dBm at most on each chain"
            ]
        );
        let formed = radiated_by(&[two(5.0)], "2.4GHz");
        assert!(formed.texts()[0].contains("radiates 25 dBm"));
        let exposure = exposure_of(&[two(2.0)], "10W/m2", "20cm");
        assert!(exposure.notes[1].starts_with("U1 at 2.4 GHz: 22 dBm is below"));
    }

    #[test]
    fn a_power_without_the_number_of_its_chains_has_to_be_the_sum() {
        let open = Radio {
            chains: None,
            ..radio(Some(2.0))
        };
        let line = radiated_by(&[open, radio(Some(2.0))], "2.4GHz");
        assert_eq!(line.status, TestStatus::Passed);
        assert_eq!(line.notes.len(), 4);
        assert!(line.notes[1].starts_with("U1 at 2.4 GHz: 17 dBm + 2 dBi"));
        assert!(line.notes[3].starts_with("without `chains`, `power` has to be that of all"));
        let known = radiated_by(&[radio(Some(2.0))], "2.4GHz");
        assert_eq!(known.notes.len(), 2);
    }

    #[test]
    fn the_field_has_to_fall_below_its_limit_before_somebody_is_there() {
        let strong = || Radio {
            power: Some(30.0),
            ..radio(Some(7.0))
        };
        let far = exposure_of(&[strong()], "10W/m2", "20cm");
        assert_eq!(far.status, TestStatus::Passed);
        assert_eq!(
            far.notes[1..],
            [
                "U1 at 2.4 GHz: 36 dBm is below 10 W/m² from 17.8 cm on, and has 79.2 % of that power at \
              20 cm (1999/519/EC)"
            ]
        );
        let close = exposure_of(&[strong()], "61V/m", "10cm");
        assert_eq!(close.status, TestStatus::Failed);
        assert_eq!(
            close.texts(),
            ["U1 at 2.4 GHz is below 61 V/m only from 17.9 cm on, and the distance is 10 cm"]
        );
    }

    #[test]
    fn nothing_is_said_closer_than_half_a_wavelength() {
        let line = exposure_of(&[radio(Some(2.0))], "10W/m2", "5cm");
        assert_eq!(line.status, TestStatus::Warning);
        assert_eq!(line.held, []);
        assert!(line.texts()[0].contains("5 cm is closer than half a wavelength, 6.25 cm"));
        assert!(line.texts()[0].contains("keep 6.25 cm or more, or have it calculated"));
        // The formula would give less than that for a weak radio.
        let line = exposure_of(&[radio(Some(2.0))], "10W/m2", "20cm");
        assert!(
            line.notes[1].contains("from 6.25 cm on"),
            "{:?}",
            line.notes
        );
        // What is too strong at the border has to stay farther away than that.
        let strong = Radio {
            power: Some(30.0),
            ..radio(Some(7.0))
        };
        let line = exposure_of(&[strong], "10W/m2", "5cm");
        assert!(line.texts()[0].contains("keep 17.8 cm or more"));
    }

    /// 79.2 % of the limit at 20 cm with 30 dBm.
    fn second(power: f64) -> Radio {
        Radio {
            part: "U2".into(),
            power: Some(power),
            ..radio(Some(7.0))
        }
    }

    #[test]
    fn two_parts_that_send_at_the_same_time_share_the_limit() {
        let small = exposure_of(&[radio(Some(4.0)), second(20.0)], "10W/m2", "20cm");
        assert_eq!(small.status, TestStatus::Passed);
        assert_eq!(
            small.notes[3..],
            [
                "U1 at 2.4 GHz and U2 at 2.4 GHz at the same time: 1.99 % + 7.92 % = 9.91 % of the \
              limits, each at its distance"
            ]
        );
        let sum = serde_json::to_value(&small.held[2]).unwrap();
        assert_eq!(sum["unit"], "%");
        assert_eq!(sum["max"], 100.0);

        // Each is below the limit alone, and nobody said that they take turns.
        let first = Radio {
            part: "U1".into(),
            ..second(30.0)
        };
        let large = exposure_of(&[first, second(30.0)], "10W/m2", "20cm");
        assert_eq!(large.status, TestStatus::Warning);
        assert_eq!(large.held.len(), 2);
        assert!(large.texts()[0]
            .starts_with("U1 at 2.4 GHz and U2 at 2.4 GHz together take 158 % of the limits"));

        // What is too strong alone is one finding, not two.
        let alone = exposure_of(&[radio(Some(2.0)), second(33.0)], "10W/m2", "20cm");
        assert_eq!(alone.details.len(), 1);
        assert_eq!(alone.status, TestStatus::Failed);
    }

    /// Half of a field is a quarter of the power.
    #[test]
    fn shares_of_a_field_add_up_as_squares() {
        let first = Radio {
            part: "U1".into(),
            ..second(30.0)
        };
        // 36 dBm make 54.6 V/m at 20 cm.
        let line = exposure_of(&[first, second(30.0)], "109.3V/m", "20cm");
        assert!(
            line.notes[3].contains("25 % + 25 % = 50 %"),
            "{:?}",
            line.notes
        );
    }

    #[test]
    fn two_antennas_to_choose_from_are_not_added_up() {
        let named = |name: &str, power| Radio {
            part: "U1".into(),
            name: Some(name.into()),
            ..second(power)
        };
        let choice = [named("stub", 30.0), named("panel", 29.0)];
        let line = exposure_of(&choice, "10W/m2", "20cm");
        assert_eq!(line.status, TestStatus::Passed);
        assert_eq!(line.notes.len(), 4);
        assert!(line.notes[3].starts_with("the entries of one part (U1) are taken as ways"));
        // Beside another part the stronger one counts.
        let line = exposure_of(
            &[named("stub", 20.0), named("panel", 19.0), second(20.0)],
            "10W/m2",
            "20cm",
        );
        let sum = line.notes.last().unwrap();
        assert!(sum.contains("U1, stub, at 2.4 GHz and U2 at 2.4 GHz at the same time"));
        assert!(sum.contains("7.92 % + 7.92 % = 15.8 %"), "{sum}");
    }

    #[test]
    fn a_part_without_a_share_leaves_the_sum_open() {
        let unknown = Radio {
            gain: None,
            ..second(20.0)
        };
        let line = exposure_of(&[radio(Some(2.0)), unknown], "10W/m2", "20cm");
        assert_eq!(line.status, TestStatus::Warning);
        assert_eq!(
            line.notes.last().unwrap(),
            "what all parts take together is not known, because it is not of U2"
        );
        assert_eq!(line.held.len(), 1);
    }
}
