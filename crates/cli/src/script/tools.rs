//! One script function per registry tool, all from the same code.

use std::rc::Rc;

use rhai::{Dynamic, EvalAltResult, Map, NativeCallContext, Position};
use serde_json::Value;

use crate::commands::output::{Outcome, Product};
use crate::commands::Tool;

use super::api::{script_tools, Registrar};
use super::{convert, runtime, Session};

pub fn register(registrar: &mut Registrar, session: &Rc<Session>) {
    for tool in script_tools() {
        let with_args = Rc::clone(session);
        registrar.tool(
            tool.name,
            tool.description,
            move |context: NativeCallContext, args: Map| {
                call(&with_args, tool, args, context.call_position())
            },
        );
        let without_args = Rc::clone(session);
        registrar.tool(
            tool.name,
            tool.description,
            move |context: NativeCallContext| {
                call(&without_args, tool, Map::new(), context.call_position())
            },
        );
    }
}

fn call(
    session: &Session,
    tool: &'static Tool,
    args: Map,
    position: Position,
) -> Result<Dynamic, Box<EvalAltResult>> {
    let fail = |message: String| runtime(format!("{}: {message}", tool.name), position);
    let Value::Object(mut object) = convert::from_script(session, args.into()).map_err(fail)?
    else {
        unreachable!("a map converts to an object");
    };
    if object.contains_key("cwd") {
        return Err(fail("cwd is set by the script run".into()));
    }
    if let Some(format) = machine_format(tool, &object) {
        object.insert("format".into(), format.into());
    }
    object.insert("cwd".into(), session.cwd().display().to_string().into());
    let outcome = (tool.run)(&Value::Object(object));
    if outcome.code != 0 && !reports_failure(&outcome) {
        return Err(tool_error(tool, &outcome, position));
    }
    for line in outcome.notes.lines() {
        session.note(&format!("[{}] {line}", tool.name));
    }
    session.read(outcome.files);
    convert::into_script(session, outcome.product).map_err(fail)
}

/// Whether a failed tool has an answer all the same: data that says `ok: false`,
/// as a failed test run does, or a file, as an export whose lists do not match.
/// A script reads the findings from the data and the reason from the log, so it
/// is not an error.
fn reports_failure(outcome: &Outcome) -> bool {
    match &outcome.product {
        Product::Data { value, .. } => value["ok"] == false,
        Product::File { .. } => true,
        _ => false,
    }
}

/// Scripts get data by default: the first of `json` and `yaml` the tool
/// accepts, when the call does not choose a format.
fn machine_format(tool: &Tool, args: &serde_json::Map<String, Value>) -> Option<&'static str> {
    if args.contains_key("format") {
        return None;
    }
    let allowed = tool.input_schema["properties"]["format"]["enum"].as_array()?;
    ["json", "yaml"]
        .into_iter()
        .find(|name| allowed.iter().any(|value| value == name))
}

/// The `ToolError` map a failed tool throws. A failed test run reports on
/// stdout, not stderr, so `output` carries that report and `message` falls
/// back to it.
fn tool_error(tool: &Tool, outcome: &Outcome, position: Position) -> Box<EvalAltResult> {
    let output = match &outcome.product {
        Product::Text(text)
        | Product::Data {
            text: Some(text), ..
        } => text.trim_end().to_owned(),
        Product::Data { value, .. } => value.to_string(),
        _ => String::new(),
    };
    let notes = outcome.notes.trim_end();
    let notes = notes.strip_prefix("pcbcraft: ").unwrap_or(notes);
    let message = if notes.is_empty() {
        output.as_str()
    } else {
        notes
    };
    thrown(tool.name, outcome.code, message, &output, position)
}

/// A `ToolError` map, thrown by a tool or by a method that answers like one.
pub fn thrown(
    name: &str,
    code: i32,
    message: &str,
    output: &str,
    position: Position,
) -> Box<EvalAltResult> {
    let mut map = Map::new();
    map.insert("tool".into(), name.into());
    map.insert("code".into(), Dynamic::from(i64::from(code)));
    map.insert("message".into(), format!("{name}: {message}").into());
    map.insert("output".into(), output.into());
    EvalAltResult::ErrorRuntime(map.into(), position).into()
}
