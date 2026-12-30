//! The record of one test run: what was asked, of which files, with which
//! programs, and everything that came out. It decides nothing. Whoever reads it
//! has to see what failed, what nobody looked at, and what has no result as
//! easily as what is in order.

mod page;
#[cfg(test)]
mod tests;

use serde::Serialize;
use serde_json::Value;

use crate::digest::sha256_hex;
use crate::validate::RunReport;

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
        }
    }

    /// Whether every file is still what the tests saw. Otherwise nobody knows
    /// which state a result belongs to.
    pub fn is_of_one_state(&self) -> bool {
        !self.files.iter().any(|file| file.changed)
    }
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
