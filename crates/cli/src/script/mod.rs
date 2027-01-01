//! Rhai scripts that call the command registry.
//!
//! Every name a script can use is on the allowlist in [`api`], and each one
//! is documented in `docs/user-guide/scripting-api/`.

mod api;
mod arrange;
mod board;
mod circuit;
mod compare;
mod convert;
mod draft;
mod draft_areas;
mod engine;
mod fields;
mod guide;
mod helpers;
mod place;
mod prints;
mod routing;
mod schematic;
mod schematic_draft;
mod solids;
mod tools;
mod values;
mod via_places;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pcbcraft_kicad::saved::SavedFile;
use rhai::{Dynamic, EvalAltResult, ParseErrorType, Position, Scope};

use crate::commands::output::{
    write_file, wrote, Artifact, Frontend, Outcome, Product, ScratchDir, Target,
};

pub use api::describe;
pub use engine::Limits;

/// One script run.
pub struct Request {
    pub source: String,
    /// `import "x"` reads `x.rhai` from here.
    pub imports: PathBuf,
    /// ARGS, as JSON so the request can move to the script thread.
    pub args: serde_json::Map<String, serde_json::Value>,
    pub limits: Limits,
    /// Emitted files are also written here, and what a script writes by itself.
    pub output_dir: Option<PathBuf>,
    /// The CLI prints as the script runs and writes emitted files; MCP
    /// collects the output and returns the files.
    pub frontend: Frontend,
}

/// Stack of the thread a script runs on. Rhai recurses on the native stack,
/// and an MCP blocking thread has only 2 MiB, which deep but allowed
/// recursion overflows, taking the whole server down.
const SCRIPT_STACK: usize = 256 << 20;

thread_local! {
    /// Set by the MCP server while it runs one call, so a script started by
    /// that call stops when the client cancels it.
    static CANCEL: std::cell::RefCell<Option<Arc<AtomicBool>>> = const { std::cell::RefCell::new(None) };
}

/// Run `work` with `flag` as the cancel flag of any script it starts.
pub fn with_cancel<T>(flag: Arc<AtomicBool>, work: impl FnOnce() -> T) -> T {
    CANCEL.with(|cell| *cell.borrow_mut() = Some(flag));
    let result = work();
    CANCEL.with(|cell| *cell.borrow_mut() = None);
    result
}

/// The flag of the call that runs here, for work that takes its time.
pub fn cancel_flag() -> Option<Arc<AtomicBool>> {
    CANCEL.with(|cell| cell.borrow().clone())
}

/// Run `request` in `cwd` on a thread of its own. Compile errors are code 2;
/// runtime errors, a failed tool, the time limit, and a cancel are code 1.
pub fn run(cwd: &Path, request: Request) -> Outcome {
    let cwd = cwd.to_path_buf();
    let cancel = cancel_flag();
    let worker = std::thread::Builder::new()
        .name("pcbcraft-script".into())
        .stack_size(SCRIPT_STACK)
        .spawn(move || run_here(&cwd, request, cancel));
    match worker {
        Ok(handle) => handle
            .join()
            .unwrap_or_else(|_| Outcome::error(1, "pcbcraft: script: the run crashed\n")),
        Err(err) => Outcome::error(1, format!("pcbcraft: script: cannot start: {err}\n")),
    }
}

fn run_here(cwd: &Path, request: Request, cancel: Option<Arc<AtomicBool>>) -> Outcome {
    // This thread has none yet, and the programs that a script starts ask here.
    CANCEL.with(|cell| cell.borrow_mut().clone_from(&cancel));
    let is_compared = compare::are_needed(&request.args, &request.source);
    let args = match rhai::serde::to_dynamic(serde_json::Value::Object(request.args)) {
        Ok(args) => args,
        Err(err) => return Outcome::error(2, format!("pcbcraft: script: ARGS: {err}\n")),
    };
    let clock = Clock::start(request.limits.timeout);
    let session = Rc::new(Session::new(
        cwd,
        request.frontend,
        request.output_dir,
        clock,
    ));
    let outcome = {
        let mut engine = engine::build(&session, &request.limits, &request.imports, cancel);
        engine.set_fast_operators(!is_compared);
        match engine.compile(&request.source) {
            Err(err) => {
                let hint = reserved_word_hint(err.err_type());
                return Outcome::error(2, format!("pcbcraft: script: {err}{hint}\n"));
            }
            Ok(ast) => {
                let mut scope = Scope::new();
                scope.push_constant(api::constant("ARGS"), args);
                engine.eval_ast_with_scope::<Dynamic>(&mut scope, &ast)
            }
        }
    };
    let code = match outcome.and_then(|value| session.emit(value)) {
        Ok(()) => 0,
        Err(err) => {
            let error = error_text(&err, &request.source, &request.limits);
            if request.frontend == Frontend::Mcp {
                // The runtime error has priority over the notes of earlier tools.
                return session.finish(1).after(&error);
            }
            session.note(&error);
            1
        }
    };
    session.finish(code)
}

/// How long a run has taken, and how long it may take.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    started: Instant,
    limit: Duration,
}

impl Clock {
    pub fn start(limit: Duration) -> Self {
        Self {
            started: Instant::now(),
            limit,
        }
    }

    pub fn elapsed(self) -> Duration {
        self.started.elapsed()
    }

    pub fn left(self) -> Duration {
        self.limit.saturating_sub(self.elapsed())
    }

    /// `None` for a limit beyond what the computer's clock can say.
    fn deadline(self) -> Option<Instant> {
        self.started.checked_add(self.limit)
    }
}

/// What one run shares between the functions registered for it.
pub struct Session {
    cwd: PathBuf,
    clock: Clock,
    frontend: Frontend,
    /// Bytes of files and output the run has made so far.
    spent: Cell<usize>,
    output_dir: Option<PathBuf>,
    scratch: ScratchDir,
    next_file: Cell<u32>,
    printed: RefCell<String>,
    notes: RefCell<String>,
    emitted: RefCell<Vec<Product>>,
    names: RefCell<BTreeSet<String>>,
    /// KiCad files the tools read, each state of a file once.
    files: RefCell<Vec<SavedFile>>,
    /// What simulated circuits left out, as far as it is said already.
    left_out: RefCell<BTreeSet<String>>,
}

impl Session {
    fn new(cwd: &Path, frontend: Frontend, output_dir: Option<PathBuf>, clock: Clock) -> Self {
        Self {
            cwd: cwd.to_path_buf(),
            clock,
            frontend,
            spent: Cell::new(0),
            output_dir,
            scratch: ScratchDir::new("script"),
            next_file: Cell::new(0),
            printed: RefCell::new(String::new()),
            notes: RefCell::new(String::new()),
            emitted: RefCell::new(Vec::new()),
            names: RefCell::new(BTreeSet::new()),
            files: RefCell::new(Vec::new()),
            left_out: RefCell::new(BTreeSet::new()),
        }
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// Where a file goes that a script writes: into `output_dir`, or into the
    /// project directory without one.
    pub fn path_to_write(&self, path: &str) -> Result<PathBuf, String> {
        let folder = self.output_dir.as_ref().unwrap_or(&self.cwd);
        Ok(folder.join(Self::inside(path)?))
    }

    /// A file that a script reads. What it wrote into `output_dir` comes before what
    /// has the same name in the project directory.
    pub fn path_to_read(&self, path: &str) -> Result<PathBuf, String> {
        let relative = Self::inside(path)?;
        let written = self.output_dir.as_ref().map(|dir| dir.join(relative));
        let written = written.filter(|path| path.is_file());
        Ok(written.unwrap_or_else(|| self.cwd.join(relative)))
    }

    /// A path that a script may name. An absolute one, or one that climbs out with
    /// `..`, is refused.
    fn inside(path: &str) -> Result<&Path, String> {
        let relative = Path::new(path);
        let escapes = relative.components().any(|part| {
            !matches!(
                part,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        });
        if escapes || path.is_empty() {
            return Err(format!(
                "'{path}' is not a path inside the project directory"
            ));
        }
        Ok(relative)
    }

    /// Count `bytes` of files or output against the run's budget.
    pub fn charge(&self, bytes: usize) -> Result<(), String> {
        let spent = self.spent.get().saturating_add(bytes);
        if spent > OUTPUT_BUDGET {
            return Err(format!(
                "the run made more than {} MiB of files and output",
                OUTPUT_BUDGET >> 20
            ));
        }
        self.spent.set(spent);
        Ok(())
    }

    /// A line from `print` or `debug`. Output past the budget is dropped, once noted.
    fn print(&self, line: &str) {
        if self.frontend == Frontend::Cli {
            println!("{line}");
        } else if let Err(err) = self.charge(line.len() + 1) {
            if !self.printed.borrow().ends_with(TRUNCATED) {
                self.note(&err);
                self.printed.borrow_mut().push_str(TRUNCATED);
            }
        } else {
            let mut printed = self.printed.borrow_mut();
            printed.push_str(line);
            printed.push('\n');
        }
    }

    /// How far a long calculation is, for a person who waits at a terminal. The
    /// notes come only after the run, which is too late for it. An MCP client
    /// gets one answer and no lines before it.
    fn progress(&self, text: &str) {
        if self.frontend == Frontend::Cli {
            eprintln!("{text}");
        }
    }

    /// Text for stderr. A missing final newline is added.
    fn note(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut notes = self.notes.borrow_mut();
        notes.push_str(text);
        if !text.ends_with('\n') {
            notes.push('\n');
        }
    }

    /// Tell the reader about `files` once, however many tools read them.
    fn read(&self, files: Vec<SavedFile>) {
        let mut known = self.files.borrow_mut();
        for file in files {
            if !known.contains(&file) {
                known.push(file);
            }
        }
    }

    /// Say what a simulated circuit leaves out. A loop over many circuits says
    /// each thing once.
    fn leaves_out(&self, gaps: Vec<String>) {
        let mut known = self.left_out.borrow_mut();
        for gap in gaps {
            if known.is_empty() {
                self.note("The simulation leaves out what the circuit does not say:");
            }
            if known.insert(gap.clone()) {
                self.note(&format!("- {gap}"));
            }
        }
    }

    /// Write `artifact` into the run's scratch directory and return its path,
    /// so a command that takes a path can read it.
    fn materialize(&self, artifact: &Artifact) -> Result<PathBuf, String> {
        let n = self.next_file.get();
        self.next_file.set(n + 1);
        let dir = self.scratch.join(n.to_string());
        let path = dir.join(file_name(&artifact.name));
        std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&path, &artifact.bytes))
            .map_err(|err| format!("cannot write {}: {err}", path.display()))?;
        Ok(path)
    }

    /// Add `value` to what the run returns. `()` adds nothing, and an array
    /// holding files emits each item.
    fn emit(&self, value: Dynamic) -> Result<(), Box<EvalAltResult>> {
        if convert::holds_files(&value) {
            for item in value.cast::<rhai::Array>() {
                self.emit(item)?;
            }
            return Ok(());
        }
        let fail = |err: String| runtime(err, Position::NONE);
        let product = match convert::emitted(value).map_err(fail)? {
            Product::Nothing => return Ok(()),
            Product::File { mut artifact, .. } => {
                self.charge(artifact.bytes.len()).map_err(fail)?;
                artifact.name = self.unique_name(&artifact.name);
                Product::File {
                    target: self.emitted_target(&artifact).map_err(fail)?,
                    artifact,
                }
            }
            other => other,
        };
        self.emitted.borrow_mut().push(product);
        Ok(())
    }

    /// Where an emitted file goes. The CLI writes it into `output_dir`, or into a
    /// folder of its own when nobody said where. MCP returns it, and writes it too
    /// when there is an `output_dir`.
    fn emitted_target(&self, artifact: &Artifact) -> Result<Target, String> {
        let dir = match (&self.output_dir, self.frontend) {
            (Some(dir), _) => dir.clone(),
            (None, Frontend::Cli) => self.own_folder()?,
            (None, Frontend::Mcp) => return Ok(Target::Inline),
        };
        let path = dir.join(&artifact.name);
        if self.frontend == Frontend::Cli {
            return Ok(Target::Given(path));
        }
        write_file(artifact, &Target::Given(path.clone())).map_err(|err| format!("{err:#}"))?;
        self.note(&wrote(&path));
        Ok(Target::Inline)
    }

    /// The folder for files that nobody asked to have in the project. Git does not
    /// see it, also when the project does not ignore `.pcbcraft`.
    fn own_folder(&self) -> Result<PathBuf, String> {
        let dir = self.cwd.join(".pcbcraft/output");
        std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(dir.join(".gitignore"), "*\n"))
            .map_err(|err| format!("cannot write into {}: {err}", dir.display()))?;
        Ok(dir)
    }

    /// `name`, or `name-2.ext` and so on when an earlier file took it.
    fn unique_name(&self, name: &str) -> String {
        let mut names = self.names.borrow_mut();
        let name = file_name(name);
        let path = Path::new(&name);
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let ext = path
            .extension()
            .map(|ext| format!(".{}", ext.to_string_lossy()))
            .unwrap_or_default();
        let mut candidate = name.clone();
        let mut n = 2;
        while names.contains(&candidate) {
            candidate = format!("{stem}-{n}{ext}");
            n += 1;
        }
        names.insert(candidate.clone());
        candidate
    }

    fn finish(&self, code: i32) -> Outcome {
        let mut products = Vec::new();
        let printed = self.printed.take();
        if !printed.is_empty() {
            products.push(Product::Text(printed));
        }
        products.extend(self.emitted.take());
        Outcome {
            product: Product::Many(products),
            notes: self.notes.take(),
            code,
            files: self.files.take(),
        }
    }
}

/// What a run may make in files and collected output, so a loop cannot
/// exhaust the memory of the MCP server.
const OUTPUT_BUDGET: usize = 512 << 20;

const TRUNCATED: &str = "[output truncated]\n";

/// The last part of `name`, so a file name never names a directory.
pub fn file_name(name: &str) -> String {
    Path::new(name)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "file".into())
}

/// What a registered function returns when it can fail.
pub type Fallible<T> = Result<T, Box<EvalAltResult>>;

/// A runtime error at no particular position.
pub fn fail(message: impl std::fmt::Display) -> Box<EvalAltResult> {
    runtime(message.to_string(), Position::NONE)
}

/// A runtime error a script can catch.
pub fn runtime(message: impl Into<String>, position: Position) -> Box<EvalAltResult> {
    EvalAltResult::ErrorRuntime(Dynamic::from(message.into()), position).into()
}

/// What to do about a name that Rhai keeps for itself.
fn reserved_word_hint(err: &ParseErrorType) -> String {
    match err {
        ParseErrorType::Reserved(word) => format!(
            ". A variable needs another name. As a key of a map write it in quotes: \
             map[\"{word}\"], or #{{ \"{word}\": 1 }}"
        ),
        _ => String::new(),
    }
}

/// The error with its position and source line. A thrown `ToolError` shows its message.
fn error_text(outer: &EvalAltResult, source: &str, limits: &Limits) -> String {
    // A failure inside a script function or a module is wrapped; the message
    // is the innermost error. Inside a function of this script the line is
    // where it failed, followed by the line that called it. Inside a module
    // the inner line belongs to another file, so the line is the call.
    let mut err = outer;
    let mut in_module = false;
    while let EvalAltResult::ErrorInFunctionCall(_, _, inner, _)
    | EvalAltResult::ErrorInModule(_, inner, _) = err
    {
        in_module |= matches!(err, EvalAltResult::ErrorInModule(..));
        err = inner;
    }
    let message = match err {
        EvalAltResult::ErrorTerminated(reason, _) if reason.to_string() == engine::CANCELLED => {
            "cancelled by the client".to_string()
        }
        EvalAltResult::ErrorTerminated(reason, _) if !reason.is_string() => {
            "a draft taken out of its attempt was changed after the attempt had ended".to_string()
        }
        EvalAltResult::ErrorTerminated(..) => {
            format!("timed out after {} s", limits.timeout.as_secs())
        }
        EvalAltResult::ErrorRuntime(value, _) => match value.read_lock::<rhai::Map>() {
            Some(map) if map.contains_key("message") => map["message"].to_string(),
            _ => value.to_string(),
        },
        EvalAltResult::ErrorDataRace(..) => "a function uses the variable that its call is \
             working on, as in b.parts.map(|p| b.part(p.ref)); take the list first: \
             let parts = b.parts; parts.map(|p| b.part(p.ref)). In an attempt use the draft \
             the function is given: |t| { t.track(...); }"
            .to_string(),
        // Rhai ends the message with its own position; the line below says it once.
        other => {
            let text = other.to_string();
            let suffix = format!(" ({})", other.position());
            text.strip_suffix(&suffix).unwrap_or(&text).to_string()
        }
    };
    let called_from = (!in_module && !std::ptr::eq(err, outer) && !err.position().is_none())
        .then(|| outer.position());
    let position = if called_from.is_some() {
        err.position()
    } else {
        outer.position()
    };
    let mut text = format!("pcbcraft: script: {}", message.trim_end());
    if let Some(line) = position.line() {
        text.push_str(&format!(" (line {line}"));
        if let Some(column) = position.position() {
            text.push_str(&format!(", column {column}"));
        }
        text.push(')');
        if let Some(code) = source.lines().nth(line - 1) {
            text.push_str(&format!("\n  {}", code.trim_end()));
        }
    }
    if let Some(line) = called_from.and_then(|call| call.line()) {
        text.push_str(&format!("\n  called from line {line}"));
        if let Some(code) = source.lines().nth(line - 1) {
            text.push_str(&format!(": {}", code.trim()));
        }
    }
    text.push('\n');
    text
}

/// How long a run may take when the caller does not say.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(300);

/// Signatures of everything the allowlist registers, without the Rhai packages.
fn signatures(cwd: &Path) -> Vec<String> {
    let clock = Clock::start(DEFAULT_TIMEOUT);
    let session = Rc::new(Session::new(cwd, Frontend::Mcp, None, clock));
    let engine = engine::build(&session, &Limits::default(), cwd, None);
    let mut packages = rhai::Engine::new_raw();
    api::Registrar::new(&mut packages).packages();
    let library: BTreeSet<String> = packages.gen_fn_signatures(false).into_iter().collect();
    let mut own: Vec<String> = engine
        .gen_fn_signatures(false)
        .into_iter()
        .filter(|signature| !library.contains(signature))
        .collect();
    own.sort();
    own.dedup();
    own
}

#[cfg(test)]
mod tests;
