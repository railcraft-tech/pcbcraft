//! Embed `dist/.skills` so `pcbcraft skills install` does not need the source tree.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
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
