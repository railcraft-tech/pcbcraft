//! Sets Markdown files as one PDF. The files are read here, and nothing else: no
//! picture is loaded from the network.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use pcbcraft_domain::document::{from_markdown, Document, Picture};
use pcbcraft_render::{report_pdf, ReportPart, ReportPdf, ReportPicture};

use super::args::ReportArgs;
use super::output::{place, MediaType, Outcome, Target};

pub fn export(cwd: &Path, args: &ReportArgs) -> Outcome {
    Outcome::from_result(export_result(cwd, args))
}

fn export_result(cwd: &Path, args: &ReportArgs) -> Result<Outcome> {
    let Some(first) = args.files.first() else {
        bail!("name at least one Markdown file");
    };
    let output = first.with_extension("pdf");
    let target = Target::of(cwd, args.output.as_deref(), &output);
    let mut sources = Sources::default();
    for file in &args.files {
        let path = place(cwd, file);
        if matches!(&target, Target::Default(own) | Target::Given(own) if *own == path) {
            let file = file.display();
            bail!("{file} would be written over: name another output");
        }
        sources.add(file, &path)?;
    }
    let Sources {
        parts,
        notes,
        problems,
    } = sources;
    // A note would be overlooked, and the report goes to somebody who cannot know
    // that a picture belongs there.
    if !problems.is_empty() {
        return Ok(Outcome::error(1, problems + "No report was written.\n"));
    }
    let title = args.title.clone().or_else(|| parts[0].document.title());
    let title = title.filter(|own| !own.trim().is_empty());
    let title = title.unwrap_or_else(|| stem(first));
    let report = report_pdf(title.trim(), &parts)?;
    let notes = format!("Pages: {}\n{notes}{}", report.pages, letters_note(&report));
    let name = output.file_name().unwrap_or_default().to_string_lossy();
    Ok(Outcome::file(name, MediaType::Pdf, report.bytes, target).after(&notes))
}

/// The files that are read, and what is to be said about them.
#[derive(Default)]
struct Sources {
    parts: Vec<ReportPart>,
    notes: String,
    /// The pictures that cannot be shown, one on each line.
    problems: String,
}

impl Sources {
    fn add(&mut self, file: &Path, path: &Path) -> Result<()> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("{} cannot be read as text", file.display()))?;
        let document = from_markdown(&text);
        self.notes += &html_note(file, &document);
        let folder = path.parent().unwrap_or(path);
        let mut pictures = BTreeMap::new();
        for picture in document.pictures() {
            match read(folder, picture) {
                Ok(own) => {
                    pictures.insert(picture.source.clone(), own);
                }
                Err(err) => {
                    let place = format!("{}:{}", file.display(), picture.line);
                    self.problems += &format!("{place}: the picture {}: {err:#}\n", picture.source);
                }
            }
        }
        self.parts.push(ReportPart { document, pictures });
        Ok(())
    }
}

fn stem(file: &Path) -> String {
    let stem = file.file_stem().unwrap_or_default();
    stem.to_string_lossy().into_owned()
}

fn read(folder: &Path, picture: &Picture) -> Result<ReportPicture> {
    if picture.source.contains("://") {
        bail!("nothing is loaded from the network, so save it beside the text");
    }
    let path = folder.join(&picture.source);
    let path = if path.is_file() {
        path
    } else {
        folder.join(without_percents(&picture.source))
    };
    if !path.is_file() {
        bail!("there is no such file");
    }
    ReportPicture::from_png(&fs::read(&path)?)
}

/// `board%20front.png` names `board front.png`: Markdown has no spaces in a link.
fn without_percents(source: &str) -> PathBuf {
    let mut bytes = Vec::new();
    let mut rest = source.as_bytes();
    while let Some((first, behind)) = rest.split_first() {
        let digits = behind.get(..2).filter(|_| *first == b'%');
        let digits = digits.and_then(|own| std::str::from_utf8(own).ok());
        let byte = digits.and_then(|own| u8::from_str_radix(own, 16).ok());
        bytes.push(byte.unwrap_or(*first));
        rest = if byte.is_some() { &behind[2..] } else { behind };
    }
    String::from_utf8_lossy(&bytes).into_owned().into()
}

fn html_note(file: &Path, document: &Document) -> String {
    if document.raw_html.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = document.raw_html.iter().map(usize::to_string).collect();
    format!(
        "{}, line {}: HTML stands in the report as text, except for <br>\n",
        file.display(),
        lines.join(", ")
    )
}

fn letters_note(report: &ReportPdf) -> String {
    if report.unknown_letters.is_empty() {
        return String::new();
    }
    let letter = |(letter, count): (&char, &usize)| {
        let times = if *count == 1 { "once" } else { "times" };
        let count = if *count == 1 {
            String::new()
        } else {
            format!("{count} ")
        };
        format!("{letter} (U+{:04X}, {count}{times})", *letter as u32)
    };
    let letters: Vec<String> = report.unknown_letters.iter().map(letter).collect();
    format!(
        "� stands for what the font does not have: {}\n",
        letters.join(", ")
    )
}
