//! Embed `dist/.skills` so `pcbcraft skills install` does not need the source tree,
//! and the commit, so that a result can say which build it is from.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let build = commit(&manifest).map_or(String::new(), |own| format!(" ({own})"));
    println!("cargo:rustc-env=PCBCRAFT_VERSION={version}{build}");
    let skills = manifest.join("../../dist/.skills");
    println!("cargo:rerun-if-changed={}", skills.display());
    let mut files = Vec::new();
    if skills.is_dir() {
        collect(&skills, &mut files);
    } else {
        panic!("missing skill directory {}", skills.display());
    }
    files.sort();
    let mut text = String::from(
        "pub struct SkillFile {\n    pub path: &'static str,\n    pub bytes: &'static [u8],\n}\n\npub static SKILLS: &[SkillFile] = &[\n",
    );
    for path in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        let rel = path
            .strip_prefix(&skills)
            .unwrap()
            .to_str()
            .unwrap_or_else(|| panic!("skill path is not utf-8: {}", path.display()))
            .replace('\\', "/");
        let abs = path
            .to_str()
            .unwrap_or_else(|| panic!("skill path is not utf-8: {}", path.display()));
        text.push_str(&format!(
            "    SkillFile {{ path: {rel:?}, bytes: include_bytes!({abs:?}) }},\n"
        ));
    }
    text.push_str("];\n");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("skills_bundle.rs");
    fs::write(out, text).unwrap();
}

/// `a03e14b`, or `a03e14b+` with changes that are not committed. Nothing for
/// sources without their repository.
fn commit(manifest: &Path) -> Option<String> {
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(manifest)
            .args(args)
            .output();
        let output = output.ok().filter(|own| own.status.success())?;
        String::from_utf8(output.stdout).ok()
    };
    // The repository of somebody who only has these sources in a folder of it is
    // another one.
    git(&["ls-files", "--error-unmatch", "Cargo.toml"])?;
    // It changes with each commit and each checkout.
    let log = git(&["rev-parse", "--git-path", "logs/HEAD"])?;
    println!(
        "cargo:rerun-if-changed={}",
        manifest.join(log.trim()).display()
    );
    let crates = fs::read_dir(manifest.join("..")).ok()?;
    for own in crates.flatten() {
        println!(
            "cargo:rerun-if-changed={}",
            own.path().join("src").display()
        );
    }
    let commit = git(&["rev-parse", "--short=7", "HEAD"])?;
    let changed = git(&[
        "status",
        "--porcelain",
        "--untracked-files=no",
        "--",
        "..",
        "../../dist",
    ])?;
    let mark = if changed.trim().is_empty() { "" } else { "+" };
    Some(format!("{}{mark}", commit.trim()))
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries = fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("cannot read {}: {err}", dir.display()))
        .map(|entry| {
            entry
                .unwrap_or_else(|err| panic!("cannot read {}: {err}", dir.display()))
                .path()
        })
        .collect::<Vec<_>>();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}
