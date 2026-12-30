//! What `parts search` does with its standard input. Nothing here asks the
//! network: each search is refused before that.

use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

fn search(supplier: &str, attributes: Option<&str>) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
    command
        .args(["parts", "search", "--query", "resistor", "--supplier"])
        .arg(supplier)
        .args(attributes)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn with_input(mut command: Command, text: &str) -> Output {
    let mut child = command.spawn().expect("spawn pcbcraft");
    let mut input = child.stdin.take().unwrap();
    input.write_all(text.as_bytes()).unwrap();
    drop(input);
    child.wait_with_output().unwrap()
}

/// A program that calls pcbcraft may leave the standard input open for ever.
#[test]
fn a_search_does_not_wait_for_an_open_pipe() {
    let mut child = search("none", None).spawn().expect("spawn pcbcraft");
    let started = Instant::now();
    let mut ended = None;
    while ended.is_none() && started.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
        ended = child.try_wait().unwrap();
    }
    let _ = child.kill();
    let _ = child.wait();
    let status = ended.expect("the search waits for its standard input");
    assert_eq!(status.code(), Some(1));
}

#[test]
fn a_dash_takes_the_attributes_from_the_standard_input() {
    let output = with_input(search("jlcpcb", Some("-")), r#"{"Resistance": 10000}"#);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1));
    assert!(errors.contains("bare number"), "{errors}");

    let empty = with_input(search("jlcpcb", Some("-")), "");
    let errors = String::from_utf8_lossy(&empty.stderr);
    assert_eq!(empty.status.code(), Some(1));
    assert!(errors.contains("product attributes"), "{errors}");
}

/// The pipe is filled before the start, as a here-document of a shell is.
#[cfg(unix)]
#[test]
fn attributes_that_nobody_asked_for_are_named() {
    let (reader, mut writer) = std::io::pipe().unwrap();
    writer.write_all(br#"{"package": "0805"}"#).unwrap();
    drop(writer);
    let output = search("none", None).stdin(reader).output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(errors.contains("was not read"), "{errors}");
}
