//! The CSV files that analysers, receivers, and simulators write: some lines about
//! the settings, then rows with a frequency and a level.

use anyhow::{bail, ensure, Context, Result};

use super::{hertz_in, LevelUnit, Point};

/// Where the numbers are, as far as somebody says it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Columns {
    /// The unit of the first column, such as `MHz`. Without it that of the file,
    /// and hertz when the file has none.
    pub frequency: Option<String>,
    /// Which column has the level, counted from 1. Without it the second one, when
    /// there is no third.
    pub level: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// The levels are the numbers of the file.
    pub points: Vec<Point>,
    /// The unit of the levels, when the file says it in a way that is clear.
    pub unit: Option<String>,
}

struct Row {
    line: u64,
    cells: Vec<String>,
}

/// The rows are taken with the separator that gives the most of them: `;`, a tab,
/// or a comma. Whatever could be read in two ways is an error.
pub fn read_table(text: &str, columns: &Columns) -> Result<Table> {
    let text = text.trim_start_matches('\u{feff}');
    let readings = [b';', b'\t', b','].map(|separator| rows(text, separator));
    let count = |rows: &Vec<Row>| rows.iter().filter(|row| row.has_numbers()).count();
    // The last one of those that are alike, so the order is turned.
    let best = readings.into_iter().rev().max_by_key(count);
    let rows = best.unwrap_or_default();
    ensure!(
        count(&rows) > 0,
        "there are no rows with a frequency and a level"
    );
    let level = match columns.level {
        Some(own) => own,
        None => the_only_level(&rows)?,
    };
    ensure!(level > 1, "the first column is the frequency");

    let is_point = |row: &Row| row.number(0).is_some() && row.number(level - 1).is_some();
    let first = rows.iter().position(is_point);
    let first = first.with_context(|| format!("column {level} has no levels"))?;
    let (head, body) = rows.split_at(first);

    let mut points: Vec<Point> = Vec::new();
    let mut last_line = 0;
    let mut text_after = None;
    for row in body {
        let (Some(hertz), line) = (row.number(0), row.line) else {
            text_after = text_after.or(Some(row.line));
            continue;
        };
        if let Some(text) = text_after {
            bail!(
                "line {text} is no point, and more points follow in line {line}; one file \
                 is one trace"
            );
        }
        let value = row.number(level - 1);
        let value = value.with_context(|| format!("line {line} has no level in column {level}"))?;
        ensure!(
            points.last().is_none_or(|own| own.hertz <= hertz),
            "the frequency goes back from line {last_line} to line {line}; one file is one trace"
        );
        last_line = line;
        points.push(Point {
            hertz,
            level: value,
        });
    }

    let named = named_unit(head, 0, "xunit", frequency_unit);
    let scale = match (&columns.frequency, &named) {
        (Some(own), Some(file)) if hertz_in(own)? != hertz_in(file)? => {
            bail!("the file has the frequency in {file}, and the test says {own}")
        }
        (Some(own), _) | (None, Some(own)) => hertz_in(own)?,
        (None, None) => 1.0,
    };
    for own in &mut points {
        own.hertz *= scale;
    }
    Ok(Table {
        points,
        unit: named_unit(head, level - 1, "yunit", level_unit),
    })
}

fn rows(text: &str, separator: u8) -> Vec<Row> {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(separator)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let records = reader.records().filter_map(Result::ok);
    let rows = records.map(|record| {
        let mut cells: Vec<String> = record.iter().map(|own| own.trim().to_string()).collect();
        // Many programs end a line with a separator.
        while cells.last().is_some_and(String::is_empty) {
            cells.pop();
        }
        Row {
            line: record.position().map_or(0, |own| own.line()),
            cells,
        }
    });
    rows.filter(|row| !row.cells.is_empty()).collect()
}

impl Row {
    fn number(&self, index: usize) -> Option<f64> {
        number(self.cells.get(index)?)
    }

    /// A frequency, and something after it that is a number.
    fn has_numbers(&self) -> bool {
        self.number(0).is_some() && (1..self.cells.len()).any(|own| self.number(own).is_some())
    }
}

/// With a decimal point or a decimal comma. With both, one of them separates
/// thousands, and nobody says which.
fn number(cell: &str) -> Option<f64> {
    let commas = cell.matches(',').count();
    let text = match (commas, cell.contains('.')) {
        (0, _) => cell.to_string(),
        (1, false) => cell.replace(',', "."),
        _ => return None,
    };
    let starts = |own: char| own.is_ascii_digit() || matches!(own, '-' | '+' | '.');
    // The words `inf` and `nan` are numbers for a computer.
    if !text.starts_with(starts) {
        return None;
    }
    text.parse().ok().filter(|own: &f64| own.is_finite())
}

/// The second column, when there is no other with numbers. More of them are other
/// traces, or decimal commas in a file whose separator is a comma as well.
fn the_only_level(rows: &[Row]) -> Result<usize> {
    let numbers = |row: &Row| {
        let columns = (1..row.cells.len()).filter(|own| row.number(*own).is_some());
        columns.count()
    };
    let rows = rows.iter().filter(|row| row.has_numbers());
    if let Some(row) = rows.into_iter().find(|row| numbers(row) > 1) {
        bail!(
            "line {} has {} columns with numbers, so `column` has to say which one is the \
             level; a file with decimal commas needs another separator",
            row.line,
            numbers(row) + 1
        );
    }
    Ok(2)
}

/// The unit that the file gives a column: in the line above the numbers, or in a
/// line of its own such as `x-Unit;Hz`.
fn named_unit(
    head: &[Row],
    column: usize,
    key: &str,
    unit_in: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let own_line = head.iter().find_map(|row| {
        let name = row.cells[0].to_ascii_lowercase();
        let name: String = name.chars().filter(char::is_ascii_alphabetic).collect();
        (name == key).then(|| unit_in(row.cells.get(1)?)).flatten()
    });
    // A line about a setting has a number or a single name in it.
    let titles = head.last().filter(|row| {
        row.cells.len() > column.max(1) && (0..row.cells.len()).all(|own| row.number(own).is_none())
    });
    own_line.or_else(|| unit_in(&titles?.cells[column]))
}

/// The unit at the end of a title: `Frequency (MHz)`, `Freq [Hz]`, `Level/dBµV`,
/// or the unit alone.
fn last_word(title: &str) -> &str {
    let title = title.trim_end_matches([')', ']', ' ']);
    let start = title.rfind(['(', '[', ' ']).map_or(0, |own| own + 1);
    &title[start..]
}

fn frequency_unit(title: &str) -> Option<String> {
    let word = last_word(title);
    let word = word.rsplit('/').next().unwrap_or(word);
    let known = ["Hz", "kHz", "MHz", "GHz"].into_iter();
    let mut known = known.filter(|own| own.eq_ignore_ascii_case(word));
    known.next().map(String::from)
}

fn level_unit(title: &str) -> Option<String> {
    let word = last_word(title);
    let known = |text: &str| {
        let text = text.replace(['µ', 'μ'], "u");
        let mut names = LevelUnit::NAMES.into_iter();
        let found = names.find(|own| own.eq_ignore_ascii_case(&text));
        found.map(String::from)
    };
    // `Trace A` is a name, and the A of `Level (A)` a unit.
    let is_name = word.len() == 1 && !title.contains(['(', '[']) && word != title;
    if is_name {
        return None;
    }
    // `Level/dBµV`, but the unit `dBµV/m` has a stroke of its own.
    known(word).or_else(|| known(word.split_once('/')?.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Table> {
        read_table(text, &Columns::default())
    }

    fn with(text: &str, frequency: Option<&str>, level: Option<usize>) -> Result<Table> {
        let frequency = frequency.map(String::from);
        read_table(text, &Columns { frequency, level })
    }

    fn pairs(table: &Table) -> Vec<(f64, f64)> {
        let points = table.points.iter();
        points.map(|own| (own.hertz, own.level)).collect()
    }

    const TWO: [(f64, f64); 2] = [(150e3, 45.5), (154e3, 44.25)];

    #[test]
    fn files_of_different_programs_say_the_same() {
        for (name, text, unit) in [
            (
                "titles",
                "Frequency (Hz),Level (dBuV)\n150000,45.5\n154000,44.25\n",
                Some("dBuV"),
            ),
            ("no titles", "150000,45.5\r\n154000,44.25\r\n", None),
            (
                "settings, semicolons, decimal commas, and a separator at the end",
                "Type;Analyser;\nDate;01.Oct 2026;\nCenter Freq;15075000;Hz\nRBW;9000,000000;Hz\n\
                 x-Unit;Hz;\ny-Unit;dBuV;\nTrace 1;;\nDetector;MAXPEAK;\nValues;2;\n\
                 150000,000000;45,500000;\n154000,000000;44,250000;\n",
                Some("dBuV"),
            ),
            (
                "tabs and megahertz",
                "\u{feff}Freq [MHz]\tdBµV\n0,150\t45,5\n0,154\t44,25\n",
                Some("dBuV"),
            ),
            (
                "commas in quotation marks",
                "Frequency kHz,Level/dBµV\n\"150,0\",\"45,5\"\n\"154,0\",\"44,25\"\n",
                Some("dBuV"),
            ),
            (
                "powers of ten and text at the end",
                "DATA\n1.5E+05, 4.55E+01\n1.54E+05, 4.425E+01\nEND\n",
                None,
            ),
        ] {
            let own = read(text).unwrap_or_else(|err| panic!("{name}: {err:#}"));
            let found = pairs(&own);
            assert_eq!(found.len(), 2, "{name}: {own:?}");
            for (own, wanted) in found.iter().zip(TWO) {
                assert!((own.0 - wanted.0).abs() < 1e-6, "{name}: {own:?}");
                assert!((own.1 - wanted.1).abs() < 1e-9, "{name}: {own:?}");
            }
            assert_eq!(own.unit.as_deref(), unit, "{name}");
        }
    }

    #[test]
    fn one_of_several_columns_has_to_be_named() {
        let text = "Frequency (Hz),Peak (dBuV),Average (dBuV)\n150000,45.5,30\n154000,44.25,31\n";
        let err = read(text).unwrap_err().to_string();
        assert!(
            err.contains("3 columns") && err.contains("`column`"),
            "{err}"
        );
        assert_eq!(pairs(&with(text, None, Some(2)).unwrap()), TWO);
        let average = with(text, None, Some(3)).unwrap();
        assert_eq!(pairs(&average), [(150e3, 30.0), (154e3, 31.0)]);
        assert!(with(text, None, Some(4)).is_err());
        assert!(with(text, None, Some(1)).is_err());
        // With a comma for both, half of a number would be the level.
        assert!(read("0,150,45,5\n0,154,44,25\n").is_err());
    }

    #[test]
    fn a_unit_of_the_file_is_not_overruled() {
        let text = "Freq (MHz);dBm\n1;-20\n2;-30\n";
        assert_eq!(pairs(&read(text).unwrap())[0].0, 1e6);
        assert_eq!(read(text).unwrap().unit.as_deref(), Some("dBm"));
        assert!(with(text, Some("MHz"), None).is_ok());
        let err = with(text, Some("kHz"), None).unwrap_err().to_string();
        assert!(err.contains("in MHz, and the test says kHz"), "{err}");
        let bare = with("1;-20\n2;-30\n", Some("GHz"), None).unwrap();
        assert_eq!((pairs(&bare)[1].0, bare.unit), (2e9, None));
    }

    #[test]
    fn a_title_that_ends_like_a_unit_is_none() {
        for (title, unit) in [
            ("Trace A", None),
            ("Trace A (dBm)", Some("dBm")),
            ("I [A]", Some("A")),
            ("A", Some("A")),
            ("E-field dBµV/m", Some("dBuV/m")),
            ("Level/dBµV", Some("dBuV")),
            ("Level", None),
        ] {
            assert_eq!(level_unit(title).as_deref(), unit, "{title}");
        }
    }

    #[test]
    fn what_can_mean_two_things_is_refused() {
        for (text, wanted) in [
            ("", "no rows"),
            ("just text\nand more\n", "no rows"),
            (
                "150000;45.5\n140000;44\n",
                "goes back from line 1 to line 2",
            ),
            ("1;2\n2;3\nTrace 2\n3;4\n", "one file is one trace"),
            ("1;2\n2;---\n3;4\n", "line 2 has no level"),
            ("1;2\n2;nan\n3;4\n", "line 2 has no level"),
            ("1;1.234,5\n2;1.234,5\n", "no rows"),
        ] {
            let err = format!("{:#}", read(text).unwrap_err());
            assert!(err.contains(wanted), "{text}: {err}");
        }
    }
}
