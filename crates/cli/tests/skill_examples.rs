//! The files of tests and the settings that the skills and the user guide show as
//! examples. An agent copies them, so pcbcraft has to take each as it stands.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Names that the examples of tests take from `pcbcraft.yaml`.
const SETTINGS: &str = "product:\n  frequencies:\n    U3: 500kHz\n";

struct Project {
    dir: PathBuf,
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Project {
    fn new(name: &str) -> Self {
        let name = format!("pcbcraft-examples-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(dir.join("tests/pcbcraft")).unwrap();
        Self { dir }
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.dir.join(file), text).unwrap();
    }

    /// What `tests list` says: it reads the settings and each file of a test.
    fn list(&self) -> Result<String, String> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
        let output = command.args(["tests", "list"]).current_dir(&self.dir);
        let output = output.output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        match output.status.success() {
            true => Ok(text(&output.stdout)),
            false => Err(text(&output.stderr)),
        }
    }
}

struct Example {
    /// The page and the number of the block in it.
    place: String,
    text: String,
}

/// The blocks of one language in every page of the skills and of the guide.
fn examples(language: &str) -> Vec<Example> {
    let mut pages = Vec::new();
    for folder in ["dist/.skills", "docs/user-guide"] {
        collect_pages(&Path::new(ROOT).join(folder), &mut pages);
    }
    pages.sort();
    let mut found = Vec::new();
    for page in pages {
        let text = std::fs::read_to_string(&page).unwrap();
        let start = format!("```{language}\n");
        for (number, block) in text.split(&start).skip(1).enumerate() {
            let place = page.strip_prefix(ROOT).unwrap().display();
            found.push(Example {
                place: format!("{place}, block {}", number + 1),
                text: block.split("```").next().unwrap().to_string(),
            });
        }
    }
    found
}

fn collect_pages(folder: &Path, pages: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_pages(&path, pages);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            pages.push(path);
        }
    }
}

#[test]
fn every_file_of_a_test_that_is_shown_can_run() {
    let project = Project::new("tests");
    project.write("pcbcraft.yaml", SETTINGS);
    let is_test = |example: &Example| {
        let value: Option<Value> = serde_json::from_str(&example.text).ok();
        value.is_some_and(|value| value.get("type").is_some() && value.get("spec").is_some())
    };
    let shown: Vec<_> = examples("json").into_iter().filter(is_test).collect();
    assert!(shown.len() > 10, "only {} examples", shown.len());
    for (number, example) in shown.iter().enumerate() {
        project.write(&format!("tests/pcbcraft/e{number}.json"), &example.text);
    }
    let list = project.list().unwrap();
    let wrong: Vec<_> = list
        .lines()
        .filter(|line| line.contains("cannot run"))
        .map(|line| {
            let number = line.split_whitespace().next().unwrap();
            let number: usize = number.trim_start_matches('e').parse().unwrap();
            format!("{}: {line}", shown[number].place)
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_product_that_is_shown_can_be_read() {
    let shown = examples("yaml").into_iter();
    let shown: Vec<_> = shown
        .filter(|example| example.text.starts_with("product:"))
        .collect();
    assert!(shown.len() > 5, "only {} examples", shown.len());
    let project = Project::new("product");
    for example in shown {
        project.write("pcbcraft.yaml", &example.text);
        if let Err(message) = project.list() {
            panic!("{}: {message}", example.place);
        }
    }
}
