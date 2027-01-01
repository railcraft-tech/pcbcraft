//! The record of one test run: what was asked, of which files, with which
//! programs, and everything that came out. It decides nothing. Whoever reads it
//! has to see what failed, what nobody looked at, and what has no result as
//! easily as what is in order.

mod page;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use pcbcraft_domain::chart::Chart;
use pcbcraft_domain::schematic::TitleBlock;
use serde::Serialize;
use serde_json::Value;

use crate::digest::sha256_hex;
use crate::validate::{RunReport, TestName};

/// Of the data. It grows when a reader of the old one would misunderstand it.
const VERSION: u32 = 1;

#[derive(Debug, Serialize)]
pub struct Evidence {
    version: u32,
    /// What the project is called.
    pub name: String,
    /// When the run began, as RFC 3339 has it.
    pub made: String,
    pub programs: Vec<ProgramState>,
    pub asked: Asked,
    pub files: Vec<FileState>,
    /// What the project says that only a document or a laboratory can show.
    pub documents: Vec<Document>,
    pub run: RunReport,
    /// None when nothing stands beside the record that could hold them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<Picture>,
}

/// A curve that a test judged, with its limit.
#[derive(Debug, Serialize)]
pub struct Picture {
    #[serde(flatten)]
    pub name: TestName,
    /// Its file, as seen from the record, with `/` between the folder and the name.
    pub picture: String,
    #[serde(skip)]
    pub chart: Chart,
}

/// A program that the tests could ask, and not one that they did ask.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ProgramState {
    pub name: String,
    /// Not there when the program does not say it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Why it could not be asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    /// Where the files of the tests are.
    pub directory: String,
    /// Such as `the group quick`, when it was not all of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only: Option<String>,
    pub tests: Vec<AskedTest>,
    /// Files of tests in the same folder that this run left out.
    pub not_run: Vec<String>,
}

/// The file of a test, with its limits.
#[derive(Debug, Clone, Default, Serialize)]
pub struct AskedTest {
    /// As the results name it.
    pub file: String,
    pub path: String,
    /// `type` and `spec` as they are written. Not there when nobody can read it.
    #[serde(flatten)]
    pub content: Option<Question>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Question {
    #[serde(rename = "type")]
    pub type_name: String,
    pub spec: Value,
}

/// A file as it was when the run began.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileState {
    pub path: String,
    /// Not there when the file could not be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(flatten)]
    pub title: Option<Title>,
    /// Its editor can hold work that is not saved, and that nobody tested.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub open_in_kicad: bool,
    /// It was another file when the run ended.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
}

/// What the title block says about the state of a design.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Title {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub revision: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub date: String,
}

impl From<TitleBlock> for Title {
    fn from(own: TitleBlock) -> Self {
        Self {
            title: own.title,
            revision: own.stamp.revision,
            date: own.stamp.date,
        }
    }
}

/// Something that no test can show, and the file that shows it. pcbcraft does not
/// read the file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Document {
    pub name: String,
    /// Not there while nobody has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Not there when the file could not be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

impl Evidence {
    pub fn new(name: String, made: String, run: RunReport) -> Self {
        Self {
            version: VERSION,
            name,
            made,
            programs: Vec::new(),
            asked: Asked::default(),
            files: Vec::new(),
            documents: Vec::new(),
            run,
            pictures: Vec::new(),
        }
    }

    /// Gives each curve of the run a file in a folder beside the record.
    pub fn picture_in(&mut self, folder: &str) {
        let mut taken = BTreeSet::new();
        for test in &mut self.run.tests {
            for chart in std::mem::take(&mut test.charts) {
                let file = file_name(&test.name, &mut taken);
                self.pictures.push(Picture {
                    name: test.name.clone(),
                    picture: format!("{folder}/{file}"),
                    chart,
                });
            }
        }
    }

    /// Whether every file is still what the tests saw. Otherwise nobody knows
    /// which state a result belongs to.
    pub fn is_of_one_state(&self) -> bool {
        !self.files.iter().any(|file| file.changed)
    }
}

/// `plug-peak.png`, and a number for the next one of the same test. A name in a
/// file of a test may have signs that no file can have.
fn file_name(name: &TestName, taken: &mut BTreeSet<String>) -> String {
    let parts = [Some(&name.file), name.subtest.as_ref()];
    let parts: Vec<&str> = parts.into_iter().flatten().map(String::as_str).collect();
    let is_plain = |own: char| own.is_alphanumeric() || matches!(own, '-' | '_' | '.');
    let stem = parts.join("-").replace(|own| !is_plain(own), "-");
    let names = (1..).map(|count| match count {
        1 => format!("{stem}.png"),
        _ => format!("{stem}-{count}.png"),
    });
    let mut names = names.skip_while(|own| taken.contains(&own.to_lowercase()));
    let own = names.next().unwrap_or_default();
    taken.insert(own.to_lowercase());
    own
}

impl FileState {
    /// `content` is `None` when the file cannot be read.
    pub fn of(path: String, content: Option<&[u8]>) -> Self {
        Self {
            path,
            sha256: content.map(sha256_hex),
            ..Self::default()
        }
    }

    /// Compares it with the same file after the run.
    pub fn compare(&mut self, content: Option<&[u8]>) {
        self.changed = self.sha256 != content.map(sha256_hex);
    }
}
