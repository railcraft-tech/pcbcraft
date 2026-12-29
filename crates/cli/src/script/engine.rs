//! A fresh engine for one run: limits, output hooks, and the allowlist.

use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use std::path::Component;

use rhai::module_resolvers::FileModuleResolver;
use rhai::{Dynamic, Engine, EvalAltResult, ModuleResolver, Position, Shared};

type SharedModule = Shared<rhai::Module>;

use super::api::Registrar;
use super::{
    board, circuit, compare, draft, helpers, schematic, schematic_draft, tools, values, Session,
    DEFAULT_TIMEOUT,
};

/// Resource limits of one run.
#[derive(Debug, Clone)]
pub struct Limits {
    pub timeout: Duration,
    pub call_levels: usize,
    pub expression_depth: usize,
    pub string_size: usize,
    pub array_size: usize,
    pub map_size: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_TIMEOUT,
            call_levels: 64,
            expression_depth: 64,
            string_size: 64 << 20,
            array_size: 1 << 20,
            map_size: 1 << 20,
        }
    }
}

/// `import` of `.rhai` files under the script's directory only: an absolute
/// path or `..` is refused, like the file functions.
struct ProjectModules(FileModuleResolver);

impl ModuleResolver for ProjectModules {
    fn resolve(
        &self,
        engine: &Engine,
        source: Option<&str>,
        path: &str,
        position: Position,
    ) -> Result<SharedModule, Box<EvalAltResult>> {
        let inside = std::path::Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
        if !inside {
            return Err(super::runtime(
                format!("import '{path}' must stay inside the script's directory"),
                position,
            ));
        }
        self.0.resolve(engine, source, path, position)
    }
}

/// Why a run stopped when its MCP call was cancelled.
pub const CANCELLED: &str = "cancelled";

pub fn build(
    session: &Rc<Session>,
    limits: &Limits,
    imports: &Path,
    cancel: Option<Arc<AtomicBool>>,
) -> Engine {
    let mut engine = Engine::new_raw();
    // No limit on operations: the time limit ends a loop without an end.
    engine
        .set_max_call_levels(limits.call_levels)
        .set_max_expr_depths(limits.expression_depth, limits.expression_depth)
        .set_max_string_size(limits.string_size)
        .set_max_array_size(limits.array_size)
        .set_max_map_size(limits.map_size)
        .set_module_resolver(ProjectModules(FileModuleResolver::new_with_path(imports)))
        .disable_symbol("eval");

    // Checked on every operation: one operation can take long, such as
    // joining two large strings, and the clock is cheap to read.
    let deadline = session.clock.deadline();
    engine.on_progress(move |_| {
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
        {
            return Some(Dynamic::from(CANCELLED));
        }
        deadline
            .is_some_and(|deadline| Instant::now() > deadline)
            .then(|| Dynamic::from("timed out"))
    });

    let printer = Rc::clone(session);
    engine.on_print(move |text| printer.print(text));
    let printer = Rc::clone(session);
    engine.on_debug(move |text, _, position| match position.line() {
        Some(line) => printer.print(&format!("[line {line}] {text}")),
        None => printer.print(text),
    });

    let mut registrar = Registrar::new(&mut engine);
    registrar.packages();
    tools::register(&mut registrar, session);
    values::register(&mut registrar, session);
    helpers::register(&mut registrar, session);
    board::register(&mut registrar, session);
    draft::register(&mut registrar);
    schematic::register(&mut registrar, session);
    schematic_draft::register(&mut registrar);
    circuit::register(&mut registrar, session);
    compare::register(&mut registrar, session);
    engine
}
