//! The result file of ngspice: a header of text lines, then the numbers of each
//! point as eight bytes, the low byte first.

use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RawError {
    #[error("the result has no '{0}' line")]
    Missing(&'static str),
    #[error("the result ends before its last point")]
    Short,
    #[error("the result has no points")]
    Empty,
    #[error("the result has something that is not a number")]
    NotANumber,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RawPlot {
    /// `Transient Analysis`.
    pub analysis: String,
    /// `time`, `v(n1)`, `i(vi2)`.
    pub names: Vec<String>,
    /// `time`, `voltage`, `current`, for each name.
    pub kinds: Vec<String>,
    /// One list for each name.
    pub real: Vec<Vec<f64>>,
    /// The same over frequency, and empty over time.
    pub imaginary: Vec<Vec<f64>>,
}

impl RawPlot {
    /// The first result in a file.
    pub fn parse(bytes: &[u8]) -> Result<Self, RawError> {
        let (plot, _) = Self::first(bytes)?;
        if plot.real.first().is_none_or(Vec::is_empty) {
            return Err(RawError::Empty);
        }
        Ok(plot)
    }

    /// Every result in a file, one for each analysis. One without points, of an
    /// analysis that failed, is left out.
    pub fn parse_all(mut bytes: &[u8]) -> Result<Vec<Self>, RawError> {
        let mut plots = Vec::new();
        while !bytes.trim_ascii().is_empty() {
            let (plot, rest) = Self::first(bytes)?;
            plots.push(plot);
            bytes = rest;
        }
        plots.retain(|plot| plot.real.first().is_some_and(|own| !own.is_empty()));
        if plots.is_empty() {
            return Err(RawError::Empty);
        }
        Ok(plots)
    }

    fn first(bytes: &[u8]) -> Result<(Self, &[u8]), RawError> {
        const MARK: &[u8] = b"\nBinary:";
        let mark = bytes.windows(MARK.len()).position(|own| own == MARK);
        let mark = mark.ok_or(RawError::Missing("Binary"))?;
        let after = &bytes[mark + MARK.len()..];
        let line = after.iter().position(|byte| *byte == b'\n');
        let data = &after[line.ok_or(RawError::Short)? + 1..];

        let header = String::from_utf8_lossy(&bytes[..mark]);
        let field = |name: &'static str| {
            let line = header.lines().find_map(|line| line.strip_prefix(name));
            let text = line.and_then(|rest| rest.strip_prefix(':'));
            text.map(str::trim).ok_or(RawError::Missing(name))
        };
        let count = |name: &'static str| -> Result<usize, RawError> {
            field(name)?.parse().map_err(|_| RawError::Missing(name))
        };
        let is_complex = field("Flags")?.contains("complex");
        let columns = count("No. Variables")?;
        let points = count("No. Points")?;
        let mut lines = header
            .lines()
            .skip_while(|line| !line.starts_with("Variables:"));
        lines.next().ok_or(RawError::Missing("Variables"))?;
        let (names, kinds): (Vec<String>, Vec<String>) = lines
            .filter_map(|line| {
                let mut words = line.split_whitespace().skip(1);
                let name = words.next()?.to_ascii_lowercase();
                Some((name, words.next().unwrap_or_default().to_string()))
            })
            .unzip();
        if names.len() != columns {
            return Err(RawError::Missing("Variables"));
        }
        if columns == 0 {
            return Err(RawError::Empty);
        }
        let numbers = if is_complex { 2 } else { 1 };
        let row = columns * numbers * 8;
        let size = row.checked_mul(points).ok_or(RawError::Short)?;
        let own = data.get(..size).ok_or(RawError::Short)?;
        let mut plot = Self {
            analysis: field("Plotname").unwrap_or_default().to_string(),
            names,
            kinds,
            real: vec![Vec::with_capacity(points); columns],
            imaginary: vec![Vec::new(); if is_complex { columns } else { 0 }],
        };
        for row in own.chunks_exact(row) {
            for (index, bytes) in row.chunks_exact(8).enumerate() {
                let value = f64::from_le_bytes(bytes.try_into().expect("eight bytes"));
                if !value.is_finite() {
                    return Err(RawError::NotANumber);
                }
                let column = index / numbers;
                match index % numbers {
                    0 => plot.real[column].push(value),
                    _ => plot.imaginary[column].push(value),
                }
            }
        }
        Ok((plot, &data[size..]))
    }

    pub fn column(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|own| own == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(flags: &str, points: usize, names: &[&str], numbers: &[f64]) -> Vec<u8> {
        let mut text = format!(
            "Title: * pcbcraft\nPlotname: x\nFlags: {flags}\nNo. Variables: {}\n\
             No. Points: {points}    \nVariables:\n",
            names.len()
        );
        for (index, name) in names.iter().enumerate() {
            text += &format!("\t{index}\t{name}\tvoltage\n");
        }
        let mut bytes = (text + "Binary:\n").into_bytes();
        for number in numbers {
            bytes.extend(number.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn reads_points_over_time_and_over_frequency() {
        let plot = RawPlot::parse(&file("real", 2, &["time", "V(n1)"], &[0.0, 1.0, 0.5, 2.0]));
        let plot = plot.unwrap();
        assert_eq!(plot.names, ["time", "v(n1)"]);
        assert_eq!(plot.real, [[0.0, 0.5], [1.0, 2.0]]);
        assert!(plot.imaginary.is_empty());

        let plot = RawPlot::parse(&file(
            "complex",
            1,
            &["frequency", "v(n1)"],
            &[1e3, 0.0, 3.0, 4.0],
        ));
        let plot = plot.unwrap();
        assert_eq!((plot.real[1][0], plot.imaginary[1][0]), (3.0, 4.0));
    }

    #[test]
    fn reads_one_result_after_another() {
        let sweep = file("complex", 1, &["frequency", "v(a)"], &[1e3, 0.0, 3.0, 4.0]);
        let failed = file("real", 0, &["time", "v(a)"], &[]);
        let point = file("real", 1, &["v(a)"], &[5.0]);
        let plots = RawPlot::parse_all(&[&*sweep, &*failed, &*point].concat()).unwrap();
        let sizes: Vec<_> = plots.iter().map(|plot| plot.names.len()).collect();
        assert_eq!(sizes, [2, 1]);
        assert_eq!((&*plots[1].analysis, &*plots[1].kinds[0]), ("x", "voltage"));
        assert_eq!(plots[1].real, [[5.0]]);
        assert_eq!(RawPlot::parse_all(&failed), Err(RawError::Empty));
        assert_eq!(RawPlot::parse_all(b""), Err(RawError::Empty));
    }

    #[test]
    fn a_result_that_is_cut_off_is_none() {
        let whole = file("real", 2, &["time", "v(n1)"], &[0.0, 1.0, 0.5, 2.0]);
        let parse = |bytes: &[u8]| RawPlot::parse(bytes).unwrap_err();
        assert_eq!(parse(&whole[..whole.len() - 1]), RawError::Short);
        assert_eq!(parse(&whole[..60]), RawError::Missing("Binary"));
        assert_eq!(parse(b""), RawError::Missing("Binary"));
        let huge = file("real", usize::MAX, &["time"], &[0.0]);
        assert_eq!(parse(&huge), RawError::Short);
        assert_eq!(parse(&file("real", 0, &["time"], &[])), RawError::Empty);
        let nan = file("real", 1, &["time"], &[f64::NAN]);
        assert_eq!(parse(&nan), RawError::NotANumber);
    }
}
