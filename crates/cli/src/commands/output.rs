//! What a command produces, and how a front end delivers it.
//!
//! A command returns an [`Outcome`]: a [`Product`] that is not yet written,
//! notes for stderr, and an exit code. [`Outcome::deliver`] is the only code
//! that writes a product, so the CLI and MCP print and save it the same way.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use anyhow::{bail, Context, Result};
use pcbcraft_domain::geometry::PixelFrame;
use pcbcraft_kicad::saved::SavedFile;
use serde_json::Value;

/// What a front end prints or hands to MCP.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
    /// PNGs MCP returns as image content. The CLI writes them instead.
    pub images: Vec<Artifact>,
    text_refused: bool,
}

impl CommandOutput {
    pub fn error(code: i32, stderr: impl Into<String>) -> Self {
        Self {
            stdout: String::new(),
            stderr: stderr.into(),
            code,
            images: Vec::new(),
            text_refused: false,
        }
    }

    fn take(&mut self, product: Product, frontend: Frontend) {
        self.take_from(product, frontend, false);
    }

    /// `scripted` is set for what a script emitted: a file it cannot return
    /// is a note, because the script can save it. A file a tool was asked to
    /// return inline and cannot is a failure.
    fn take_from(&mut self, product: Product, frontend: Frontend, scripted: bool) {
        match product {
            Product::Nothing => {}
            Product::Data {
                compact: Some(compact),
                ..
            } if frontend == Frontend::Mcp => self.print(&compact),
            Product::Text(text)
            | Product::Data {
                text: Some(text), ..
            } => self.print(&text),
            Product::Data { value, .. } => {
                if frontend == Frontend::Mcp {
                    self.compact_json(&value);
                } else {
                    match serde_json::to_string_pretty(&value) {
                        Ok(mut text) => {
                            text.push('\n');
                            self.print(&text);
                        }
                        Err(err) => self.fail(&err.to_string()),
                    }
                }
            }
            Product::InlineJson { value, .. } if frontend == Frontend::Mcp => {
                self.compact_json(&value);
            }
            Product::InlineJson { value, name } => match Product::inline_json_file(&value, name) {
                Ok(product) => self.take_from(product, frontend, scripted),
                Err(err) => self.fail(&err.to_string()),
            },
            Product::Many(items) => {
                for item in items {
                    self.take_from(item, frontend, true);
                }
            }
            Product::File {
                artifact,
                target: Target::Inline,
            } if frontend == Frontend::Mcp => self.attach(*artifact, scripted),
            Product::File { artifact, target } => match write_file(&artifact, &target) {
                Ok(Written::Stdout(text)) => self.print(&text),
                Ok(Written::Path(path)) => {
                    self.stderr.push_str(&wrote(&path));
                    if let (Some(frame), Frontend::Mcp) = (&artifact.frame, frontend) {
                        self.stderr.push_str(&format!("{}\n", frame.describe()));
                    }
                }
                Err(err) => self.fail(&format!("{err:#}")),
            },
        }
    }

    /// A delivery error: noted, and exit code 1 unless the command already failed.
    fn fail(&mut self, message: &str) {
        self.stderr.push_str(&format!("pcbcraft: {message}\n"));
        if self.code == 0 {
            self.code = 1;
        }
    }

    /// Text after earlier text starts on its own line.
    fn print(&mut self, text: &str) {
        if self.text_refused {
            return;
        }
        if !self.stdout.is_empty() && !self.stdout.ends_with('\n') {
            self.stdout.push('\n');
        }
        self.stdout.push_str(text);
    }

    fn compact_json(&mut self, value: &Value) {
        if self.text_refused {
            return;
        }
        let mut bytes = LimitedText::default();
        match serde_json::to_writer(&mut bytes, value) {
            Ok(()) => {
                self.print(std::str::from_utf8(&bytes.text).expect("JSON is UTF-8"));
                self.stdout.push('\n');
            }
            Err(_) if bytes.full => self.text_limit(),
            Err(err) => self.fail(&err.to_string()),
        }
    }

    fn text_limit(&mut self) {
        self.text_refused = true;
        self.stdout.clear();
        self.fail("the reply exceeds 256 KiB. Narrow the request or save the full result to a file. For boards use overview or limit, for tests use summary or report_json, and for geometry use window, layer or net.");
    }

    fn attach(&mut self, artifact: Artifact, scripted: bool) {
        if artifact.media == MediaType::Png {
            match pcbcraft_render::shrink_png(&artifact.bytes, EMITTED_IMAGE_SIDE) {
                Ok((bytes, _)) => {
                    // A model sees pixels; the frame turns them into positions.
                    let frame =
                        artifact
                            .frame
                            .map(|frame| match pcbcraft_render::png_size(&bytes) {
                                Ok((width, height)) => frame.resized(width, height),
                                Err(_) => frame,
                            });
                    if let Some(frame) = &frame {
                        self.stderr
                            .push_str(&format!("{}: {}\n", artifact.name, frame.describe()));
                    }
                    self.images.push(Artifact {
                        bytes: bytes.into(),
                        frame,
                        ..artifact
                    });
                }
                Err(err) => self.fail(&format!("{}: {err:#}", artifact.name)),
            }
            let total: usize = self.images.iter().map(|image| image.bytes.len()).sum();
            if total > MCP_IMAGE_BYTES {
                self.images.clear();
                self.fail(&format!(
                    "the images come to more than {} MiB. Shrink them with img.scale() or save them instead",
                    MCP_IMAGE_BYTES >> 20
                ));
            }
        } else if let Some(text) = artifact.text() {
            self.print(text);
        } else if !scripted {
            self.fail(&format!(
                "{} is a {} file, which cannot be returned inline; pass output as a path",
                artifact.name,
                artifact.media.label()
            ));
        } else {
            self.stderr.push_str(&format!(
                "{} ({} bytes) is not returned over MCP. Save it from the script.\n",
                artifact.name,
                artifact.bytes.len()
            ));
        }
    }
}

/// The combined budget for MCP's answer and notes. The answer gets first use.
pub const MCP_TEXT_BYTES: usize = 256 << 10;
const MCP_NOTE_BYTES: usize = 16 << 10;

#[derive(Default)]
struct LimitedText {
    text: Vec<u8>,
    full: bool,
}

impl Write for LimitedText {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() >= MCP_TEXT_BYTES - self.text.len() {
            self.full = true;
            return Err(io::Error::other("MCP text limit"));
        }
        self.text.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn limit_notes(notes: &mut String, limit: usize) {
    if notes.len() <= limit {
        return;
    }
    const NOTICE: &str = "\nAdditional notes omitted.\n";
    if limit < NOTICE.len() {
        let tail = notes.ceil_char_boundary(notes.len() - limit);
        notes.drain(..tail);
        return;
    }
    // Keep the first context and the last diagnostics.
    let remaining = limit - NOTICE.len();
    let head = notes.floor_char_boundary(remaining / 2);
    let tail = notes.ceil_char_boundary(notes.len() - (remaining - head));
    notes.replace_range(head..tail, NOTICE);
}

/// Emitted and MCP images are shrunk to at most this many pixels on the longer side.
pub const EMITTED_IMAGE_SIDE: u32 = 2048;
/// MCP refuses images that add up to more than this.
const MCP_IMAGE_BYTES: usize = 8 << 20;

/// The `output` that returns a file in the response instead of writing it.
/// `./inline` names a file called inline.
pub const INLINE: &str = "inline";

/// Which front end receives a product. They differ only for [`Target::Inline`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frontend {
    Cli,
    Mcp,
}

/// What one command made, before anything is written.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub product: Product,
    /// What goes to stderr: progress, reports, warnings.
    pub notes: String,
    /// 0 ok, 1 failure, 2 schema or setup error.
    pub code: i32,
    /// The KiCad files the answer is about, as they were when they were read.
    pub files: Vec<SavedFile>,
}

#[derive(Debug, Clone)]
pub enum Product {
    Nothing,
    /// A report for a person.
    Text(String),
    /// Machine-readable data. `text` is how the CLI prints it, and MCP too
    /// unless there is a `compact` form, which MCP prints instead.
    /// `value` is boxed, so an `Outcome` stays small.
    Data {
        value: Box<Value>,
        text: Option<String>,
        compact: Option<String>,
    },
    InlineJson {
        value: Box<Value>,
        name: &'static str,
    },
    /// A file the command made but did not write.
    /// Boxed, so an `Outcome` stays small.
    File {
        artifact: Box<Artifact>,
        target: Target,
    },
    /// What a script emitted, in order.
    Many(Vec<Product>),
}

/// File contents in memory.
#[derive(Debug, Clone, PartialEq)]
pub struct Artifact {
    /// Default file name, for example `board-bom.csv`.
    pub name: String,
    pub media: MediaType,
    pub bytes: Arc<[u8]>,
    /// Board millimetres to pixels, for a picture of the board.
    pub frame: Option<PixelFrame>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaType {
    Csv,
    Json,
    Text,
    Png,
    Pdf,
    Zip,
}

impl MediaType {
    /// The type a file name's extension names. Anything unknown is text.
    pub fn of_name(name: &str) -> Self {
        Self::of_extension(name).unwrap_or(Self::Text)
    }

    /// The type a known extension names: csv, json, png, pdf, or zip.
    pub fn of_extension(name: &str) -> Option<Self> {
        let extension = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "csv" => Some(Self::Csv),
            "json" => Some(Self::Json),
            "png" => Some(Self::Png),
            "pdf" => Some(Self::Pdf),
            "zip" => Some(Self::Zip),
            "txt" => Some(Self::Text),
            _ => None,
        }
    }

    /// Text that can go to a terminal.
    pub fn is_text(self) -> bool {
        matches!(self, Self::Csv | Self::Json | Self::Text)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Text => "text",
            Self::Png => "png",
            Self::Pdf => "pdf",
            Self::Zip => "zip",
        }
    }
}

/// Where a file product goes when a front end writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The command's default path, because `output` was not given.
    Default(PathBuf),
    /// `output` was given.
    Given(PathBuf),
    /// `output` was `-`.
    Stdout,
    /// Emitted by a script, or `output` was `inline`. MCP returns it; the
    /// CLI writes it under its name.
    Inline,
}

impl Target {
    /// `output` resolved against `cwd`. `-` is stdout, and `inline` returns the
    /// file in the response. No `output` is `default`.
    pub fn of(cwd: &Path, output: Option<&Path>, default: impl AsRef<Path>) -> Self {
        match output {
            Some(path) if path == Path::new("-") => Self::Stdout,
            Some(path) if path == Path::new(INLINE) => Self::Inline,
            Some(path) => Self::Given(place(cwd, path)),
            None => Self::Default(place(cwd, default.as_ref())),
        }
    }
}

impl Outcome {
    fn new(product: Product, notes: impl Into<String>, code: i32) -> Self {
        Self {
            product,
            notes: notes.into(),
            code,
            files: Vec::new(),
        }
    }

    pub fn text(stdout: impl Into<String>) -> Self {
        Self::status(0, stdout, "")
    }

    pub fn note(stderr: impl Into<String>) -> Self {
        Self::new(Product::Nothing, stderr, 0)
    }

    pub fn status(code: i32, stdout: impl Into<String>, stderr: impl Into<String>) -> Self {
        let stdout = stdout.into();
        let product = if stdout.is_empty() {
            Product::Nothing
        } else {
            Product::Text(stdout)
        };
        Self::new(product, stderr, code)
    }

    pub fn error(code: i32, stderr: impl Into<String>) -> Self {
        Self::new(Product::Nothing, stderr, code)
    }

    /// Data printed as indented JSON, and as compact JSON over MCP.
    pub fn json(value: Value) -> Result<Self> {
        Ok(Self::new(Product::json(value)?, "", 0))
    }

    pub fn inline_json(value: Value, name: &'static str) -> Self {
        Self::new(
            Product::InlineJson {
                value: Box::new(value),
                name,
            },
            "",
            0,
        )
    }

    /// Data printed as JSON in the field order of `data`'s own type.
    /// `Value` sorts object keys, so it is used only for the data, not the text.
    pub fn serialized(data: &impl serde::Serialize) -> Result<Self> {
        let (text, compact) = json_texts(data)?;
        Ok(Self::new(
            Product::Data {
                value: Box::new(serde_json::to_value(data)?),
                text: Some(text),
                compact: Some(compact),
            },
            "",
            0,
        ))
    }

    /// Data printed as `text`, for formats whose field order `Value` would lose.
    pub fn data(value: Value, text: impl Into<String>) -> Self {
        Self::new(
            Product::Data {
                value: Box::new(value),
                text: Some(text.into()),
                compact: None,
            },
            "",
            0,
        )
    }

    /// A file named `name` with `bytes`, going to `target` when it is delivered.
    pub fn file(
        name: impl Into<String>,
        media: MediaType,
        bytes: impl Into<Arc<[u8]>>,
        target: Target,
    ) -> Self {
        let artifact = Artifact {
            name: name.into(),
            media,
            bytes: bytes.into(),
            frame: None,
        };
        Self::new(
            Product::File {
                artifact: Box::new(artifact),
                target,
            },
            "",
            0,
        )
    }

    /// A PNG of the board whose pixels map to board millimetres through `frame`.
    pub fn image(
        name: impl Into<String>,
        bytes: impl Into<Arc<[u8]>>,
        frame: PixelFrame,
        target: Target,
    ) -> Self {
        let mut outcome = Self::file(name, MediaType::Png, bytes, target);
        if let Product::File { artifact, .. } = &mut outcome.product {
            artifact.frame = Some(frame);
        }
        outcome
    }

    /// Notes that come before the ones this outcome already has.
    pub fn after(mut self, notes: &str) -> Self {
        self.notes.insert_str(0, notes);
        self
    }

    /// The KiCad files this outcome is about.
    pub fn about(mut self, files: impl IntoIterator<Item = SavedFile>) -> Self {
        self.files.extend(files);
        self
    }

    pub fn from_result(result: Result<Self>) -> Self {
        result.unwrap_or_else(|err| Self::error(1, format!("pcbcraft: {err:#}\n")))
    }

    /// Write or print the product. A file that cannot be written is exit code 1.
    pub fn deliver(self, frontend: Frontend) -> CommandOutput {
        let mut output = CommandOutput {
            stdout: String::new(),
            stderr: self.notes,
            code: self.code,
            images: Vec::new(),
            text_refused: false,
        };
        output.take(self.product, frontend);
        // An agent keeps answers from many calls and has to know how old each
        // is. In a terminal only the warning is worth a line.
        for file in &self.files {
            if frontend == Frontend::Mcp || file.open {
                output
                    .stderr
                    .push_str(&describe_file(file, SystemTime::now()));
            }
        }
        if frontend == Frontend::Mcp {
            if output.stdout.len() > MCP_TEXT_BYTES {
                output.text_limit();
            }
            let notes_budget = MCP_NOTE_BYTES.min(MCP_TEXT_BYTES - output.stdout.len());
            limit_notes(&mut output.stderr, notes_budget);
        }
        output
    }
}

/// `board.kicad_pcb: saved 2026-12-22 14:02:11, 3 min ago`, and a warning when
/// it has the lock file of an editor. That says who made it and not whether the
/// editor still runs.
fn describe_file(file: &SavedFile, now: SystemTime) -> String {
    let name = file.path.file_name().unwrap_or_default().to_string_lossy();
    let mut parts = Vec::new();
    if let Some(saved) = file.saved {
        // A clock set back makes a save look later than now.
        let age = now.duration_since(saved).unwrap_or_default().as_secs();
        let age = match age {
            0..60 => format!("{age} s"),
            60..3600 => format!("{} min", age / 60),
            3600..172_800 => format!("{} h", age / 3600),
            _ => format!("{} days", age / 86_400),
        };
        parts.push(format!("saved {}, {age} ago", local_time(saved)));
    }
    if file.open {
        parts.push(format!(
            "KiCad has it open, or left ~{name}.lck behind in a crash. Edits not saved there are \
             not in this answer"
        ));
    }
    if parts.is_empty() {
        return String::new();
    }
    format!("{name}: {}\n", parts.join("; "))
}

/// `2026-12-22 14:02:11` in the time zone of this computer. Asked from the C
/// library: `chrono::Local` needs a framework of macOS, which the build on Linux
/// does not have.
#[cfg(unix)]
fn local_time(time: SystemTime) -> String {
    let since = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = since.as_secs() as libc::time_t;
    // Sound: `tm` holds integers and a pointer, for which zeros are values, and
    // `localtime_r` writes only into what it is given.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&seconds, &mut tm) }.is_null() {
        return "at an unknown time".into();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

#[cfg(windows)]
fn local_time(time: SystemTime) -> String {
    let local = chrono::DateTime::<chrono::Local>::from(time);
    local.format("%Y-%m-%d %H:%M:%S").to_string()
}

impl Product {
    /// Data printed as indented JSON, and as compact JSON over MCP.
    pub fn json(value: Value) -> Result<Self> {
        Ok(Self::Data {
            value: Box::new(value),
            text: None,
            compact: None,
        })
    }

    pub fn inline_json_file(value: &Value, name: &'static str) -> Result<Self> {
        Ok(Outcome::file(
            name,
            MediaType::Json,
            serde_json::to_vec_pretty(value)?,
            Target::Inline,
        )
        .product)
    }
}

/// Indented JSON for a terminal, and compact JSON for a model, each ending in a newline.
fn json_texts(data: &impl serde::Serialize) -> Result<(String, String)> {
    let mut text = serde_json::to_string_pretty(data)?;
    text.push('\n');
    let mut compact = serde_json::to_string(data)?;
    compact.push('\n');
    Ok((text, compact))
}

impl Artifact {
    /// The contents when the media type is text and the bytes are UTF-8.
    pub fn text(&self) -> Option<&str> {
        if self.media.is_text() {
            std::str::from_utf8(&self.bytes).ok()
        } else {
            None
        }
    }
}

pub enum Written {
    Stdout(String),
    Path(PathBuf),
}

/// Write `artifact` to `target`. An inline artifact goes under its own name
/// in the current directory, which is the project directory on the CLI.
pub fn write_file(artifact: &Artifact, target: &Target) -> Result<Written> {
    let inline;
    let path = match target {
        Target::Stdout => {
            if !artifact.media.is_text() {
                bail!("{} output cannot be stdout", artifact.media.label());
            }
            let text = std::str::from_utf8(&artifact.bytes)
                .with_context(|| format!("{} is not UTF-8", artifact.name))?;
            return Ok(Written::Stdout(text.to_string()));
        }
        Target::Default(path) | Target::Given(path) => path,
        Target::Inline => {
            inline = std::env::current_dir()?.join(&artifact.name);
            &inline
        }
    };
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, &artifact.bytes).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(Written::Path(path.clone()))
}

/// The note for a written file, the same wherever a file is written.
pub fn wrote(path: &Path) -> String {
    format!("Wrote {}\n", path.display())
}

/// Join `path` onto `cwd` when it is relative. `-` stays `-` so stdout outputs still work.
pub fn place(cwd: &Path, path: &Path) -> PathBuf {
    if path == Path::new("-") || path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

#[cfg(test)]
pub use pcbcraft_kicad::scratch::scratch;
pub use pcbcraft_kicad::scratch::ScratchDir;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = scratch(label);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn text_and_data_go_to_stdout_and_notes_to_stderr() {
        let text = Outcome::text("report\n")
            .after("progress\n")
            .deliver(Frontend::Cli);
        assert_eq!(text.stdout, "report\n");
        assert_eq!(text.stderr, "progress\n");
        assert_eq!(text.code, 0);

        let data = Outcome::json(json!({"a": 1}))
            .unwrap()
            .deliver(Frontend::Cli);
        assert_eq!(data.stdout, "{\n  \"a\": 1\n}\n");

        let nothing = Outcome::error(2, "bad\n").deliver(Frontend::Cli);
        assert_eq!((nothing.stdout.as_str(), nothing.code), ("", 2));
    }

    #[test]
    fn mcp_gets_compact_json_and_no_reply_too_big_to_read() {
        let data = Outcome::json(json!({"a": [1, 2]}))
            .unwrap()
            .deliver(Frontend::Mcp);
        assert_eq!(data.stdout, "{\"a\":[1,2]}\n");

        let big = json!({"points": vec![1.5; MCP_TEXT_BYTES / 2]});
        let cli = Outcome::json(big.clone()).unwrap().deliver(Frontend::Cli);
        assert_eq!(cli.code, 0);
        let mcp = Outcome::json(big).unwrap().deliver(Frontend::Mcp);
        assert_eq!(mcp.code, 1);
        assert!(mcp.stdout.is_empty());
        assert!(mcp.stderr.contains("Narrow the request"), "{}", mcp.stderr);
    }

    #[test]
    fn mcp_bounds_utf8_notes_and_preserves_a_small_answer() {
        let response = Outcome::json(json!(42))
            .unwrap()
            .after(&"żółć\n".repeat(MCP_TEXT_BYTES / 4))
            .deliver(Frontend::Mcp);
        assert_eq!(response.code, 0);
        assert_eq!(response.stdout, "42\n");
        assert!(response.stderr.contains("Additional notes omitted."));
        assert!(response.stderr.len() <= MCP_NOTE_BYTES);
        assert!(response.stdout.len() + response.stderr.len() < MCP_TEXT_BYTES);
    }

    #[test]
    fn mcp_keeps_an_answer_that_fits_and_shortens_its_notes() {
        let answer = "x".repeat(250_000);
        let notes = "żółć\n".repeat(1600) + "last note\n";
        assert!(notes.len() <= MCP_NOTE_BYTES);
        assert!(answer.len() + notes.len() > MCP_TEXT_BYTES);
        let response = Outcome::status(0, answer.clone(), notes).deliver(Frontend::Mcp);
        assert_eq!(response.code, 0);
        assert_eq!(response.stdout, answer);
        assert!(response.stderr.starts_with("żółć\n"));
        assert!(response.stderr.contains("Additional notes omitted."));
        assert!(response.stderr.ends_with("last note\n"));
        assert!(response.stdout.len() + response.stderr.len() <= MCP_TEXT_BYTES);

        let response =
            Outcome::status(0, "x".repeat(MCP_TEXT_BYTES), "note\n").deliver(Frontend::Mcp);
        assert_eq!(response.code, 0);
        assert_eq!(response.stdout.len(), MCP_TEXT_BYTES);
        assert!(response.stderr.is_empty());
    }

    #[test]
    fn an_oversized_script_answer_does_not_return_only_its_last_value() {
        let items = vec![
            Product::json(json!("x".repeat(MCP_TEXT_BYTES))).unwrap(),
            Product::json(json!(42)).unwrap(),
        ];
        let output = Outcome::new(Product::Many(items), "", 0).deliver(Frontend::Mcp);
        assert_eq!(output.code, 1);
        assert!(output.stdout.is_empty());
        assert!(output.stderr.contains("exceeds 256 KiB"));
    }

    #[test]
    fn a_reply_says_how_old_its_board_is_and_warns_when_kicad_has_it_open() {
        use std::time::Duration;
        let now = SystemTime::now();
        let file = |age: u64, open: bool| SavedFile {
            path: "/boards/radio.kicad_pcb".into(),
            saved: Some(now - Duration::from_secs(age)),
            open,
        };
        for (age, text) in [
            (5, "5 s ago"),
            (200, "3 min ago"),
            (7300, "2 h ago"),
            (200_000, "2 days ago"),
        ] {
            let line = super::describe_file(&file(age, false), now);
            assert!(line.starts_with("radio.kicad_pcb: saved 20"), "{line}");
            assert!(line.ends_with(&format!(", {text}\n")), "{line}");
        }
        let reply = |open: bool, frontend: Frontend| {
            let outcome = Outcome::json(json!({"a": 1})).unwrap();
            outcome.about([file(200, open)]).deliver(frontend)
        };
        assert_eq!(reply(false, Frontend::Cli).stderr, "");
        assert!(reply(true, Frontend::Cli)
            .stderr
            .contains("not saved there"));
        let closed = reply(false, Frontend::Mcp);
        assert_eq!(closed.stdout, "{\"a\":1}\n");
        assert!(closed.stderr.contains("3 min ago"), "{}", closed.stderr);
        assert!(!closed.stderr.contains("open"), "{}", closed.stderr);
    }

    #[test]
    fn a_file_is_written_to_its_target_and_noted() {
        let dir = temp_dir("deliver-file");
        let target = Target::of(&dir, Some(Path::new("out/x.csv")), "default.csv");
        assert_eq!(target, Target::Given(dir.join("out/x.csv")));
        let output = Outcome::file("default.csv", MediaType::Csv, b"a,b\n".to_vec(), target)
            .after("report\n")
            .deliver(Frontend::Cli);
        assert_eq!(output.code, 0, "{}", output.stderr);
        assert_eq!(fs::read(dir.join("out/x.csv")).unwrap(), b"a,b\n");
        assert_eq!(
            output.stderr,
            format!("report\nWrote {}\n", dir.join("out/x.csv").display())
        );

        let default = Target::of(&dir, None, "default.csv");
        assert_eq!(default, Target::Default(dir.join("default.csv")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stdout_takes_text_files_and_refuses_binary_ones() {
        let dir = temp_dir("deliver-stdout");
        let target = Target::of(&dir, Some(Path::new("-")), "x.csv");
        assert_eq!(target, Target::Stdout);
        let csv = Outcome::file("x.csv", MediaType::Csv, b"a\n".to_vec(), target.clone())
            .deliver(Frontend::Cli);
        assert_eq!(csv.stdout, "a\n");

        let png =
            Outcome::file("x.png", MediaType::Png, vec![0x89, b'P'], target).deliver(Frontend::Cli);
        assert_eq!(png.code, 1);
        assert!(
            png.stderr.contains("png output cannot be stdout"),
            "{}",
            png.stderr
        );
        assert!(fs::read_dir(&dir).unwrap().next().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_is_exit_code_one() {
        let dir = temp_dir("deliver-fail");
        fs::write(dir.join("blocker"), "").unwrap();
        let target = Target::Given(dir.join("blocker/x.csv"));
        let output =
            Outcome::file("x.csv", MediaType::Csv, b"a".to_vec(), target).deliver(Frontend::Cli);
        assert_eq!(output.code, 1);
        assert!(output.stderr.starts_with("pcbcraft: "), "{}", output.stderr);
        let _ = fs::remove_dir_all(&dir);
    }
}
