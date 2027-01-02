//! The record of a test run for the technical documentation of a product. The
//! tests run as `tests run` runs them, and once: a report of an earlier run does
//! not say of which files it is.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;
use pcbcraft_application::calendar::moment;
use pcbcraft_application::config::Config;
use pcbcraft_application::digest::sha256_hex;
use pcbcraft_application::export::{
    Asked, AskedTest, Document, Evidence, FileState, ProgramState, Question,
};
use pcbcraft_application::validate::{relative_path, LoadedTest, RunReport};
use pcbcraft_domain::validate::TestFile;
use pcbcraft_kicad::command::KiCadCli;
use pcbcraft_kicad::project::resolve_in;
use pcbcraft_kicad::project_files::{files_of, title_of};
use pcbcraft_kicad::saved::SavedFile;
use pcbcraft_render::chart_png;

use super::args::{EvidenceArgs, OutputFormat};
use super::output::{place, MediaType, Outcome, Product, ScratchDir, Target, INLINE};
use super::programs;
use super::tests_cmd::{files_named, project_files, run_all, Asking, Selection};
use crate::junit::Capture;
use crate::printer::ConsolePrinter;

pub fn export(cwd: &Path, args: &EvidenceArgs) -> Outcome {
    Outcome::from_result(export_result(cwd, args))
}

fn export_result(cwd: &Path, args: &EvidenceArgs) -> Result<Outcome> {
    let mut files = Files::new(cwd);
    let settings = cwd.join("pcbcraft.yaml");
    if settings.is_file() {
        files.add(&settings);
    }
    let config = match super::load_config(cwd) {
        Ok(config) => config,
        Err(err) => return Ok(Outcome::error(2, format!("pcbcraft: {err:#}\n"))),
    };
    let asking = Asking {
        directory: args.directory.as_deref(),
        name: args.name.as_deref(),
        group: args.group.as_deref(),
    };
    let selection = match asking.select(cwd, &config) {
        Ok(selection) => selection,
        Err(message) => return Ok(Outcome::error(2, message)),
    };
    let made = moment(SystemTime::now());
    // Before anything reads them: a file that changes from here on is seen.
    let asked = asked(cwd, &asking, &selection, &mut files);
    let (tests, broken) = selection.load()?;
    for path in named_by(cwd, &tests, &config) {
        files.add(&path);
    }
    let saved = project_files(cwd, &tests);

    let mut unread = Vec::new();
    let mut printer = Capture::new(ConsolePrinter::new(&mut unread, false));
    let totals = run_all(cwd, (tests, broken), &config, &mut printer, None)?;
    let (_, lines) = printer.finish();

    let name = name_of(cwd);
    let mut record = Evidence::new(name.clone(), made, RunReport::new(lines, &totals, None));
    record.programs = programs();
    record.asked = asked;
    record.files = files.after_the_run();
    record.documents = documents(cwd, &config);
    let targets = targets(cwd, args, &name);
    let mut products = Vec::new();
    if let Some((beside, folder)) = picture_folder(&targets) {
        record.picture_in(&folder);
        for own in &record.pictures {
            let target = Target::Given(beside.join(&own.picture));
            let bytes = chart_png(&own.chart)?;
            let file = Outcome::file(&own.picture, MediaType::Png, bytes, target);
            products.push(file.product);
        }
    }
    for (format, target) in targets {
        let text = match format {
            OutputFormat::Json => serde_json::to_string_pretty(&record)? + "\n",
            _ => record.page(),
        };
        let media = match format {
            OutputFormat::Json => MediaType::Json,
            _ => MediaType::Text,
        };
        let file = Outcome::file(file_name(&name, format), media, text.into_bytes(), target);
        products.push(file.product);
    }
    let mut notes = format!("{}\n", record.summary());
    let is_of_one_state = record.is_of_one_state();
    if !is_of_one_state {
        notes += "a file changed while the tests ran, so nobody knows which state the results belong to: make the record again\n";
    }
    let one = products.len() == 1;
    let product = match products.pop() {
        Some(product) if one => product,
        last => Product::Many(products.into_iter().chain(last).collect()),
    };
    let outcome = Outcome {
        product,
        code: i32::from(!is_of_one_state),
        ..Outcome::note(notes)
    };
    Ok(outcome.about(saved))
}

/// The files that a record is about, each once.
struct Files<'a> {
    cwd: &'a Path,
    own: Vec<(PathBuf, FileState)>,
}

impl<'a> Files<'a> {
    fn new(cwd: &'a Path) -> Self {
        Self {
            cwd,
            own: Vec::new(),
        }
    }

    /// Takes its state as it is now, and returns what is in it.
    fn add(&mut self, path: &Path) -> Option<Vec<u8>> {
        let content = fs::read(path).ok();
        let name = relative_path(self.cwd, path);
        if !self.own.iter().any(|(_, own)| own.path == name) {
            let mut state = FileState::of(name, content.as_deref());
            state.open_in_kicad = SavedFile::of(path).open;
            let text = content
                .as_deref()
                .and_then(|own| std::str::from_utf8(own).ok());
            state.title = text.and_then(|text| title_of(path, text)).map(Into::into);
            self.own.push((path.to_path_buf(), state));
        }
        content
    }

    fn after_the_run(mut self) -> Vec<FileState> {
        for (path, state) in &mut self.own {
            state.compare(fs::read(path).ok().as_deref());
        }
        self.own.into_iter().map(|(_, state)| state).collect()
    }
}

fn asked(cwd: &Path, asking: &Asking, selection: &Selection, files: &mut Files) -> Asked {
    let test = |(name, path): &(String, PathBuf)| {
        let content = files.add(path);
        // As it is written: what a test names is relative to it, and says nothing
        // about this computer.
        let own = content.and_then(|own| serde_json::from_slice::<TestFile>(&own).ok());
        AskedTest {
            file: name.clone(),
            path: relative_path(cwd, path),
            content: own.map(|own| Question {
                type_name: own.type_name,
                spec: own.spec,
            }),
        }
    };
    let tests = selection.files.iter().map(test).collect();
    let group = asking.group.map(|own| format!("the group {own}"));
    Asked {
        directory: relative_path(cwd, &asking.directory(cwd)),
        only: group.or(asking.name.map(|own| format!("the test {own}"))),
        tests,
        not_run: selection.left_out.clone(),
    }
}

/// The files of the designs that tests are about, and what else the tests and the
/// settings name.
fn named_by(cwd: &Path, tests: &[LoadedTest], config: &Config) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    for test in tests {
        let mut spec = test.spec.clone();
        let named = files_named(&mut spec).into_iter();
        for path in named.filter_map(|own| own.as_str().map(PathBuf::from)) {
            let design = resolve_in(cwd, Some(&path), None, None);
            let own = design.map(|own| files_of(&own)).unwrap_or_default();
            if own.is_empty() {
                // Also when it is not there: then the record says so.
                found.insert(path);
            }
            found.extend(own);
        }
    }
    let corrections = config.export.corrections.as_ref();
    found.extend(corrections.map(|own| place(cwd, own)));
    found
}

fn documents(cwd: &Path, config: &Config) -> Vec<Document> {
    let own = config.product.documents.iter();
    own.map(|(name, file)| Document {
        name: name.clone(),
        file: file.as_ref().map(|own| own.display().to_string()),
        sha256: file
            .as_ref()
            .and_then(|own| fs::read(place(cwd, own)).ok())
            .map(|own| sha256_hex(&own)),
    })
    .collect()
}

fn programs() -> Vec<ProgramState> {
    let own = std::env::current_exe().and_then(fs::read);
    let kicad = KiCadCli::from_env().full_version();
    let mut all = vec![
        ProgramState {
            name: "pcbcraft".into(),
            version: Some(crate::VERSION.into()),
            // A build with changes that are not committed has no number of its own.
            sha256: own.ok().map(|own| sha256_hex(&own)),
            missing: None,
        },
        ProgramState {
            name: "KiCad".into(),
            missing: kicad.as_ref().err().map(|err| format!("{err:#}")),
            version: kicad.ok(),
            sha256: None,
        },
    ];
    all.extend(programs::of_tests(&ScratchDir::new("evidence")));
    all
}

fn name_of(cwd: &Path) -> String {
    let folder = || {
        let name = cwd.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    };
    resolve_in(cwd, None, None, None).map_or_else(|_| folder(), |own| own.stem())
}

fn file_name(name: &str, format: OutputFormat) -> String {
    format!("{name}-evidence.{}", ending(format))
}

fn ending(format: OutputFormat) -> &'static str {
    match format {
        OutputFormat::Json => "json",
        _ => "md",
    }
}

/// Which files to write, and where. The page and the data are of the same run, so
/// both are written unless `args` names one.
fn targets(cwd: &Path, args: &EvidenceArgs, name: &str) -> Vec<(OutputFormat, Target)> {
    let output = args.output.as_deref();
    let both = [OutputFormat::Human, OutputFormat::Json];
    let named = output.and_then(Path::extension).and_then(|own| {
        let is_it = |format: &OutputFormat| own.eq_ignore_ascii_case(ending(*format));
        both.into_iter().find(is_it)
    });
    let is_answer = output.is_some_and(|own| [Path::new("-"), Path::new(INLINE)].contains(&own));
    let default = is_answer.then_some(OutputFormat::Human);
    if let Some(format) = args.format.or(named).or(default) {
        let target = Target::of(cwd, output, file_name(name, format));
        return vec![(format, target)];
    }
    let target = |format: OutputFormat| {
        // `board-1.2` has no ending that could be replaced.
        let own = output.map(|own| format!("{}.{}", own.display(), ending(format)));
        let own = own.as_deref().map(Path::new);
        (format, Target::of(cwd, own, file_name(name, format)))
    };
    both.map(target).into()
}

/// Where the pictures of a page go: its folder, and the name of theirs in it. A
/// page that is no file has nothing beside it.
fn picture_folder(targets: &[(OutputFormat, Target)]) -> Option<(PathBuf, String)> {
    let page = targets.iter().find_map(|(format, target)| match target {
        Target::Default(path) | Target::Given(path) if *format != OutputFormat::Json => Some(path),
        _ => None,
    })?;
    let stem = page.file_stem()?.to_string_lossy();
    Some((page.parent()?.to_path_buf(), format!("{stem}-charts")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(output: Option<&str>, format: Option<OutputFormat>) -> Vec<(OutputFormat, Target)> {
        let args = EvidenceArgs {
            output: output.map(PathBuf::from),
            format,
            ..EvidenceArgs::default()
        };
        targets(Path::new("/work"), &args, "board")
    }

    #[test]
    fn one_run_gives_the_page_and_the_data() {
        let default = |own: &str| Target::Default(PathBuf::from(own));
        assert_eq!(
            written(None, None),
            [
                (OutputFormat::Human, default("/work/board-evidence.md")),
                (OutputFormat::Json, default("/work/board-evidence.json")),
            ]
        );
        let given = |own: &str| Target::Given(PathBuf::from(own));
        assert_eq!(
            written(Some("out/board-1.2"), None),
            [
                (OutputFormat::Human, given("/work/out/board-1.2.md")),
                (OutputFormat::Json, given("/work/out/board-1.2.json")),
            ]
        );
    }

    #[test]
    fn pictures_go_beside_a_page_that_is_a_file() {
        let folder = |output, format| picture_folder(&written(output, format));
        let there = |own: &str, name: &str| Some((PathBuf::from(own), name.to_string()));
        assert_eq!(folder(None, None), there("/work", "board-evidence-charts"));
        let own = folder(Some("out/board-1.2"), None);
        assert_eq!(own, there("/work/out", "board-1.2-charts"));
        for output in ["-", "inline", "own.json"] {
            assert_eq!(folder(Some(output), None), None, "{output}");
        }
    }

    #[test]
    fn a_named_ending_or_format_gives_one_file() {
        let given = |own: &str| Target::Given(PathBuf::from(own));
        let (page, data) = (OutputFormat::Human, OutputFormat::Json);
        for (output, format, wanted) in [
            (Some("own.md"), None, (page, given("/work/own.md"))),
            (Some("own.JSON"), None, (data, given("/work/own.JSON"))),
            (Some("own"), Some(data), (data, given("/work/own"))),
            (Some("-"), None, (page, Target::Stdout)),
            (Some("-"), Some(data), (data, Target::Stdout)),
            (Some("inline"), None, (page, Target::Inline)),
        ] {
            assert_eq!(written(output, format), [wanted], "{output:?}");
        }
    }
}
