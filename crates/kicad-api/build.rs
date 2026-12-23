//! Generates the message types from KiCad's `.proto` files, without `protoc`.

use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let mut inputs = Vec::new();
    collect(Path::new("proto"), &mut inputs);
    inputs.sort();
    println!("cargo:rerun-if-changed=proto");
    protobuf_codegen::Codegen::new()
        .pure()
        .include("proto")
        .inputs(&inputs)
        .cargo_out_dir("messages")
        .run_from_script();
}

fn collect(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("the proto directory is part of the crate") {
        let path = entry.expect("a readable directory entry").path();
        if path.is_dir() {
            collect(&path, found);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "proto")
        {
            found.push(path);
        }
    }
}
