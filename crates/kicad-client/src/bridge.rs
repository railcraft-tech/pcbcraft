//! The conversation with one bridge: a line of JSON there, a line back.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use anyhow::{anyhow, Context, Result};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Answer<T> {
    Ok(T),
    Error(String),
}

/// A bridge that runs. It ends when this is dropped, and finishes what it was
/// asked for before.
#[derive(Debug)]
pub(crate) struct Bridge {
    child: Child,
    /// Taken away to tell the bridge that nothing more comes.
    requests: Option<ChildStdin>,
    answers: BufReader<ChildStdout>,
}

impl Bridge {
    pub fn start(program: &Path) -> Result<Self> {
        let mut child = Command::new(program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .with_context(|| format!("cannot run {}", program.display()))?;
        let requests = child.stdin.take();
        let answers = child.stdout.take().context("the bridge has no output")?;
        Ok(Self {
            child,
            requests,
            answers: BufReader::new(answers),
        })
    }

    pub fn version(&mut self) -> Result<String> {
        self.ask(&json!({"do": "version"}))
    }

    pub fn ask<T: DeserializeOwned>(&mut self, request: &Value) -> Result<T> {
        let line = self
            .exchange(request)
            .context("the connection to pcbcraft-kicad-bridge was lost")?;
        let answer = serde_json::from_str(&line)
            .context("the answer of pcbcraft-kicad-bridge was not understood")?;
        match answer {
            Answer::Ok(value) => Ok(value),
            Answer::Error(why) => Err(anyhow!(why)),
        }
    }

    fn exchange(&mut self, request: &Value) -> Result<String> {
        let requests = self.requests.as_mut().context("it has ended")?;
        requests.write_all(format!("{request}\n").as_bytes())?;
        let mut line = String::new();
        self.answers.read_line(&mut line)?;
        // Without its end a line was cut short.
        line.ends_with('\n')
            .then_some(line)
            .context("it ended without an answer")
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.requests = None;
        let _ = self.child.wait();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::{program, Folder};

    #[test]
    fn a_bridge_answers_refuses_and_can_die() {
        let folder = Folder::new();
        let path = folder.path().join("bridge");
        program(
            &path,
            &[
                (r#""do":"nets""#, r#"{"ok":["GND"]}"#),
                (r#""do":"save""#, r#"{"error":"KiCad is busy"}"#),
                (r#""do":"text""#, "soon"),
            ],
        );
        let mut bridge = Bridge::start(&path).unwrap();
        let nets: Vec<String> = bridge.ask(&json!({"do": "nets"})).unwrap();
        assert_eq!(nets, ["GND"]);
        let refused = bridge.ask::<()>(&json!({"do": "save"})).unwrap_err();
        assert_eq!(refused.to_string(), "KiCad is busy");
        let odd = bridge.ask::<String>(&json!({"do": "text"})).unwrap_err();
        assert!(odd.to_string().contains("not understood"), "{odd:#}");
        // The program of the test ends at what it does not know.
        for _ in 0..2 {
            let lost = bridge.ask::<()>(&json!({"do": "undo"})).unwrap_err();
            assert!(lost.to_string().contains("was lost"), "{lost:#}");
        }
    }
}
