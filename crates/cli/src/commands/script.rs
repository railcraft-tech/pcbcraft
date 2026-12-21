//! `pcbcraft script run` and `pcbcraft script api`.

use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};

use super::args::{OutputFormat, ScriptApiArgs, ScriptListArgs, ScriptRunArgs};
use super::load_config;
use super::output::{place, Frontend, Outcome};
use crate::script::{self, Limits, Request};

/// Run a script for `frontend`: the CLI prints as it runs, MCP collects.
pub fn run(cwd: &Path, args: &ScriptRunArgs, frontend: Frontend) -> Outcome {
    match request(cwd, args, frontend) {
        Ok(request) => script::run(cwd, request),
        Err(err) => Outcome::error(2, format!("pcbcraft: {err:#}\n")),
    }
}

/// The scripts named under `scripts` in pcbcraft.yaml.
pub fn list(cwd: &Path, args: &ScriptListArgs) -> Outcome {
    Outcome::from_result((|| {
        let scripts = load_config(cwd)?.scripts;
        if args.format == OutputFormat::Json {
            let entries = scripts
                .iter()
                .map(|(name, script)| {
                    serde_json::json!({"name": name, "file": script.file, "description": script.description})
                })
                .collect();
            return Outcome::json(serde_json::Value::Array(entries));
        }
        if scripts.is_empty() {
            return Ok(Outcome::text("no scripts under scripts in pcbcraft.yaml\n"));
        }
        let text: String = scripts
            .iter()
            .map(|(name, script)| match script.description.as_str() {
                "" => format!("{name}  {}\n", script.file),
                description => format!("{name}  {}  {description}\n", script.file),
            })
            .collect();
        Ok(Outcome::text(text))
    })())
}

fn named(cwd: &Path, name: &str) -> Result<pcbcraft_application::config::NamedScript> {
    let mut scripts = load_config(cwd)?.scripts;
    let known = scripts.keys().cloned().collect::<Vec<_>>().join(", ");
    scripts.remove(name).with_context(|| {
        if known.is_empty() {
            format!("no script '{name}': pcbcraft.yaml names no scripts")
        } else {
            format!("no script '{name}'. Known: {known}")
        }
    })
}

pub fn api(cwd: &Path, args: &ScriptApiArgs) -> Outcome {
    Outcome::from_result(script::describe(
        cwd,
        args.object.as_deref(),
        args.format == OutputFormat::Json,
    ))
}

/// One day: longer is a mistake, and a far deadline overflows `Instant`.
const MAX_TIMEOUT_SECONDS: u64 = 24 * 60 * 60;

fn request(cwd: &Path, args: &ScriptRunArgs, frontend: Frontend) -> Result<Request> {
    let file = match (&args.file, &args.source, &args.name) {
        (Some(file), None, None) => Some(place(cwd, file)),
        (None, Some(_), None) => None,
        (None, None, Some(name)) => Some(cwd.join(&named(cwd, name)?.file)),
        _ => bail!("pass one of a script file, source, and name"),
    };
    let (source, imports) = match file {
        None => (args.source.clone().unwrap_or_default(), cwd.to_path_buf()),
        Some(path) => {
            let source = fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            let dir = path.parent().unwrap_or(cwd).to_path_buf();
            (source, dir)
        }
    };
    let mut limits = Limits::default();
    if let Some(seconds) = args.timeout {
        if !(1..=MAX_TIMEOUT_SECONDS).contains(&seconds) {
            bail!("timeout must be from 1 to {MAX_TIMEOUT_SECONDS} seconds");
        }
        limits.timeout = std::time::Duration::from_secs(seconds);
    }
    Ok(Request {
        source,
        imports,
        args: script_args(&args.arg)?,
        limits,
        output_dir: args.output_dir.as_ref().map(|dir| place(cwd, dir)),
        frontend,
    })
}

/// `key=value` pairs as the ARGS map. A value that parses as JSON keeps its type.
fn script_args(pairs: &[String]) -> Result<serde_json::Map<String, serde_json::Value>> {
    let mut map = serde_json::Map::new();
    for pair in pairs {
        let Some((key, value)) = pair.split_once('=') else {
            bail!("argument '{pair}' is not key=value");
        };
        let value = serde_json::from_str(value).unwrap_or_else(|_| value.into());
        map.insert(key.trim().into(), value);
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::{list, run, script_args};
    use crate::commands::args::{OutputFormat, ScriptListArgs, ScriptRunArgs};
    use crate::commands::output::{Frontend, ScratchDir};

    #[test]
    fn a_named_script_runs_from_pcbcraft_yaml_and_is_listed() {
        let dir = ScratchDir::new("named-script");
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::write(
            dir.join("scripts/twice.rhai"),
            "import \"half\" as half; half::of(ARGS.n * 4)",
        )
        .unwrap();
        std::fs::write(dir.join("scripts/half.rhai"), "fn of(x) { x / 2 }").unwrap();
        std::fs::write(
            dir.join("pcbcraft.yaml"),
            "scripts:\n  twice:\n    file: scripts/twice.rhai\n    description: Doubles n\n",
        )
        .unwrap();
        let args = ScriptRunArgs {
            name: Some("twice".into()),
            arg: vec!["n=21".into()],
            ..ScriptRunArgs::default()
        };
        let output = run(&dir, &args, Frontend::Mcp).deliver(Frontend::Mcp);
        assert_eq!(
            (output.stdout.as_str(), output.code),
            ("42\n", 0),
            "{}",
            output.stderr
        );

        let missing = ScriptRunArgs {
            name: Some("thrice".into()),
            ..ScriptRunArgs::default()
        };
        let output = run(&dir, &missing, Frontend::Mcp).deliver(Frontend::Mcp);
        assert_eq!(output.code, 2);
        assert!(output.stderr.contains("Known: twice"), "{}", output.stderr);

        let both = ScriptRunArgs {
            name: Some("twice".into()),
            source: Some("1".into()),
            ..ScriptRunArgs::default()
        };
        assert_eq!(run(&dir, &both, Frontend::Mcp).code, 2);

        let human = list(
            &dir,
            &ScriptListArgs {
                format: OutputFormat::Human,
            },
        )
        .deliver(Frontend::Cli);
        assert_eq!(human.stdout, "twice  scripts/twice.rhai  Doubles n\n");
        let json = list(
            &dir,
            &ScriptListArgs {
                format: OutputFormat::Json,
            },
        )
        .deliver(Frontend::Cli);
        assert!(
            json.stdout.contains("\"file\": \"scripts/twice.rhai\""),
            "{}",
            json.stdout
        );
    }

    #[test]
    fn arguments_keep_their_json_type_and_otherwise_are_strings() {
        let map = script_args(&[
            "net=VBUS".into(),
            "count=3".into(),
            "list=[1,2]".into(),
            "eq=a=b".into(),
        ])
        .unwrap();
        assert_eq!(map["net"], "VBUS");
        assert_eq!(map["count"], 3);
        assert!(map["list"].is_array());
        assert_eq!(map["eq"], "a=b");
        assert!(script_args(&["novalue".into()]).is_err());
    }

    #[test]
    fn a_timeout_outside_one_second_to_one_day_is_refused() {
        let dir = ScratchDir::new("script-timeout");
        for timeout in [0, u64::MAX] {
            let args = ScriptRunArgs {
                source: Some("1".into()),
                timeout: Some(timeout),
                ..ScriptRunArgs::default()
            };
            let output = run(&dir, &args, Frontend::Mcp).deliver(Frontend::Mcp);
            assert_eq!(output.code, 2, "{timeout}: {}", output.stderr);
            assert!(output.stderr.contains("timeout"), "{}", output.stderr);
        }
    }
}
