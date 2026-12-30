//! Files beside a project that other programs wrote.

use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_application::ports::TextFiles;

pub struct ProjectFiles;

impl TextFiles for ProjectFiles {
    fn read(&self, path: &Path) -> Result<String> {
        let bytes = std::fs::read(path);
        let bytes = bytes.with_context(|| format!("cannot read {}", path.display()))?;
        Ok(decoded(bytes))
    }
}

/// Instruments write UTF-8, UTF-16 with a mark at its beginning, or a byte for each
/// letter, in which µ is no UTF-8.
fn decoded(bytes: Vec<u8>) -> String {
    let words = |of: fn([u8; 2]) -> u16| {
        let (pairs, _) = bytes[2..].as_chunks::<2>();
        let words: Vec<u16> = pairs.iter().map(|own| of(*own)).collect();
        String::from_utf16_lossy(&words)
    };
    match bytes.get(..2) {
        Some([0xff, 0xfe]) => return words(u16::from_le_bytes),
        Some([0xfe, 0xff]) => return words(u16::from_be_bytes),
        _ => {}
    }
    match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(err) => err.into_bytes().into_iter().map(char::from).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unit_is_read_in_each_way_to_write_its_letters() {
        let text = "Level (dBµV)\n1;2";
        let words: Vec<u16> = text.encode_utf16().collect();
        let marked = |mark: [u8; 2], of: fn(u16) -> [u8; 2]| {
            let words = words.iter().flat_map(|own| of(*own));
            mark.into_iter().chain(words).collect::<Vec<u8>>()
        };
        let single: Vec<u8> = text.chars().map(|own| own as u8).collect();
        for bytes in [
            text.as_bytes().to_vec(),
            marked([0xff, 0xfe], u16::to_le_bytes),
            marked([0xfe, 0xff], u16::to_be_bytes),
            single,
        ] {
            assert_eq!(decoded(bytes), text);
        }
        assert_eq!(decoded(Vec::new()), "");
    }

    #[test]
    fn a_file_that_is_not_there_is_named() {
        let err = ProjectFiles
            .read(Path::new("/there/is/no/trace.csv"))
            .unwrap_err();
        assert_eq!(err.to_string(), "cannot read /there/is/no/trace.csv");
    }
}
