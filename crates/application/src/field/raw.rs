//! What Elmer and openEMS left behind after a run that somebody else described.

use anyhow::{bail, Result};
use pcbcraft_domain::field::openems::{magnitude, Signal};
use serde_json::{json, Map, Value};

use super::short;
use crate::ports::{RawFile, RawFiles};

const MOST_MESSAGES: usize = 40;
/// Of a log that says nothing about what went wrong.
const LAST_LINES: usize = 12;

/// The messages, the scalars of SaveScalars, and the files.
pub fn elmer_answer(run: &RawFiles) -> Result<Value> {
    let messages = said(&run.log, &["ERROR", "FATAL", "WARN"]);
    refuse("Elmer", run, &messages)?;
    let mut own = json!({ "files": listed(&run.files) });
    let mut scalars = Map::new();
    for file in &run.files {
        let names = run
            .files
            .iter()
            .find(|own| own.name == format!("{}.names", file.name));
        let names = names.and_then(|own| own.text.as_deref());
        if let (Some(text), Some(names)) = (file.text.as_deref(), names) {
            if let Some(found) = scalar(text, names) {
                scalars.insert(file.name.clone(), found);
            }
        }
    }
    if !scalars.is_empty() {
        own["scalars"] = Value::Object(scalars);
    }
    if !messages.is_empty() {
        own["messages"] = json!(messages);
    }
    Ok(own)
}

/// The grid, how the run ended, and each probe at some frequencies.
pub fn openems_answer(run: &RawFiles, hertz: &[f64]) -> Result<Value> {
    let messages = said(&run.log, &["Warning", "Error", "error"]);
    refuse("openEMS", run, &messages)?;
    let mut own = json!({ "files": listed(&run.files) });
    let line = |key: &str| {
        run.log
            .lines()
            .find(|line| line.contains(key))
            .map(str::trim)
    };
    if let Some(cells) = line("-->").and_then(|line| number_before(line, "FDTD cells")) {
        own["cells"] = json!(cells);
    }
    let step = line("FDTD timestep is:").and_then(|line| {
        let own = line.split("is:").nth(1)?.trim();
        own.split_whitespace().next()?.parse::<f64>().ok()
    });
    if let Some(step) = step {
        own["stepSeconds"] = json!(step);
    }
    if let Some(line) = line("RunFDTD:") {
        own["ended"] = json!(line.trim_start_matches("RunFDTD:").trim());
    }
    let mut probes = Map::new();
    for file in &run.files {
        // A probe starts with a comment and goes on with columns.
        let text = file.text.as_deref().filter(|text| text.starts_with('%'));
        let Some(signal) = text.and_then(|text| Signal::parse(text).ok()) else {
            continue;
        };
        let last = signal.times[signal.times.len() - 1];
        let most = signal
            .values
            .iter()
            .map(|own| own.abs())
            .fold(0.0, f64::max);
        let mut probe = json!({
            "samples": signal.times.len(),
            "toSeconds": short(last),
            "peak": short(most),
        });
        if !hertz.is_empty() {
            let rows = hertz.iter().map(|hertz| {
                let own = signal.at(*hertz);
                json!({
                    "hertz": hertz,
                    "magnitude": short(magnitude(own)),
                    "degrees": short(own.1.atan2(own.0).to_degrees()),
                })
            });
            probe["spectrum"] = json!(rows.collect::<Vec<_>>());
        }
        probes.insert(file.name.clone(), probe);
    }
    if !probes.is_empty() {
        own["probes"] = Value::Object(probes);
    }
    if !messages.is_empty() {
        own["messages"] = json!(messages);
    }
    Ok(own)
}

fn refuse(name: &str, run: &RawFiles, messages: &[String]) -> Result<()> {
    if run.is_success {
        return Ok(());
    }
    let lines: Vec<&str> = run
        .log
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let last = lines[lines.len().saturating_sub(LAST_LINES)..].join("\n");
    match messages.is_empty() {
        true => bail!("{name} did not come to its end:\n{last}"),
        false => bail!("{name} did not come to its end:\n{}", messages.join("\n")),
    }
}

fn said(log: &str, words: &[&str]) -> Vec<String> {
    let own = log
        .lines()
        .filter(|line| words.iter().any(|word| line.contains(word)));
    let mut own: Vec<String> = own.map(|line| line.trim().to_string()).collect();
    own.dedup();
    own.truncate(MOST_MESSAGES);
    own
}

fn listed(files: &[RawFile]) -> Vec<Value> {
    let own = files.iter();
    own.map(|file| json!({ "name": file.name, "bytes": file.bytes }))
        .collect()
}

/// The last row of a file of SaveScalars, by the names in the file beside it.
fn scalar(text: &str, names: &str) -> Option<Value> {
    let row = text.lines().rfind(|line| !line.trim().is_empty())?;
    let values: Vec<f64> = row
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let names = names.lines().filter_map(|line| {
        let (number, name) = line.split_once(':')?;
        number.trim().parse::<usize>().ok()?;
        Some(name.trim().to_string())
    });
    let own: Map<String, Value> = names
        .zip(values)
        .map(|(name, own)| (name, json!(own)))
        .collect();
    (!own.is_empty()).then_some(Value::Object(own))
}

fn number_before(line: &str, word: &str) -> Option<u64> {
    let own = line.split(word).next()?;
    own.split_whitespace().next_back()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, text: &str) -> RawFile {
        RawFile {
            name: name.into(),
            bytes: text.len() as u64,
            text: Some(text.into()),
        }
    }

    #[test]
    fn the_scalars_of_elmer_have_their_names() {
        let names = "Metadata for SaveScalars file: ./out.dat\nFile started at: 2026/12/28 18:15:27\n \nVariables in columns of matrix: \n   1: max: temperature\n   2: min: temperature\n";
        let run = RawFiles {
            log: "WARNING:: Something: odd\nALL DONE".into(),
            is_success: true,
            files: vec![
                file("plate/x.dat", "  1.0 2.0\n  1.5E+002 3.0\n"),
                file("plate/x.dat.names", names),
            ],
        };
        let own = elmer_answer(&run).unwrap();
        assert_eq!(own["scalars"]["plate/x.dat"]["max: temperature"], 150.0);
        assert_eq!(own["scalars"]["plate/x.dat"]["min: temperature"], 3.0);
        assert_eq!(own["messages"][0], "WARNING:: Something: odd");
        assert_eq!(own["files"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_run_without_an_end_is_an_error_with_its_reason() {
        let run = |log: &str| RawFiles {
            log: log.into(),
            ..RawFiles::default()
        };
        let err = elmer_answer(&run("a\nLoad: FATAL: Can't load X\nb")).unwrap_err();
        assert!(
            err.to_string().ends_with("end:\nLoad: FATAL: Can't load X"),
            "{err}"
        );
        let err = openems_answer(&run("a\nb"), &[]).unwrap_err();
        assert!(err.to_string().ends_with("end:\na\nb"), "{err}");
    }

    #[test]
    fn the_probes_of_openems_have_a_spectrum() {
        let log = "FDTD simulation size: 51x43x43 --> 94299 FDTD cells \nFDTD timestep is: 6.1304e-14 s; Nyquist rate: 815 timesteps\nRunFDTD: end-criteria of -40.00dB reached after 9541 timesteps (-47.09dB)\n";
        let run = RawFiles {
            log: log.into(),
            is_success: true,
            files: vec![
                file("ut1", "% t/s\tvoltage\n0 2\n1e-9 -4\n2e-9 2\n"),
                file("notes.txt", "0 1\n"),
            ],
        };
        let own = openems_answer(&run, &[0.0]).unwrap();
        assert_eq!(own["cells"], 94299);
        assert_eq!(own["stepSeconds"], 6.1304e-14);
        assert!(own["ended"]
            .as_str()
            .unwrap()
            .starts_with("end-criteria of"));
        let probes = own["probes"].as_object().unwrap();
        assert_eq!(probes.len(), 1);
        assert_eq!(probes["ut1"]["peak"], 4.0);
        assert_eq!(probes["ut1"]["spectrum"][0]["magnitude"], 2e-9);
    }
}
