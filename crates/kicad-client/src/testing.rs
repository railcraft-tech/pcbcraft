//! A bridge for tests: a script that answers what a test says.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A directory of one test, gone when it ends.
pub(crate) struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("pcbcraft-client-{}-{count}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The text of a program that answers a request with the line beside a part of
/// it, writes the request into `<itself>.log`, and ends at any other request.
pub(crate) fn script(answers: &[(&str, &str)]) -> String {
    let mut text = String::from(
        "#!/bin/sh\nwhile IFS= read -r line; do\nprintf '%s\\n' \"$line\" >> \"$0.log\"\ncase \
         \"$line\" in\n",
    );
    for (part, answer) in answers {
        text.push_str(&format!("*'{part}'*) printf '%s\\n' '{answer}';;\n"));
    }
    text.push_str("*) exit 1;;\nesac\ndone\n");
    text
}

/// Such a program at `path`. Another process writes the file: this one could
/// start a program in another thread meanwhile, which would inherit the open file,
/// and then the new program does not run ("Text file busy").
pub(crate) fn program(path: &Path, answers: &[(&str, &str)]) {
    let source = path.with_extension("source");
    fs::write(&source, script(answers)).unwrap();
    let status = std::process::Command::new("/bin/sh")
        .args(["-c", "cp \"$0\" \"$1\" && chmod 755 \"$1\""])
        .args([&source, path])
        .status()
        .unwrap();
    assert!(status.success());
}

/// What the program at `path` was asked for.
pub(crate) fn requests(path: &Path) -> Vec<serde_json::Value> {
    let log = fs::read_to_string(format!("{}.log", path.display())).unwrap_or_default();
    let lines = log.lines();
    lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}
