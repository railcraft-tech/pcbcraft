//! Full-board geometry cache next to the project.
//!
//! The `-hash` file holds the board hash on its first line, and on its second
//! the board's size, modification time and rules digest when that hash was
//! taken. A matching second line skips reading and hashing the board.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use pcbcraft_domain::geometry::{apply_clearance, BoardGeometry, ClearanceRules, CustomRules};
use sha2::{Digest, Sha256};

use super::binary::{decode, encode};
use super::{parse_board, read_all_rules};
use crate::memo::{Memo, Stamp};
use crate::own_folder;

/// The clearance rules of a `.kicad_pro` with the custom rules beside the
/// board, shared while both files are unchanged.
pub fn load_clearance_rules(pro: &Path, board: &Path) -> Result<Arc<ClearanceRules>> {
    static RULES: Memo<ClearanceRules> = Memo::new();
    let custom = board.with_extension("kicad_dru");
    let has_custom = custom.is_file();
    let key = match has_custom {
        true => format!("{} {:?}", custom.display(), Stamp::of(&custom)?),
        false => String::new(),
    };
    RULES.get_or_build(pro, &key, || {
        let read = |path: &Path| {
            fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
        };
        let custom = has_custom.then(|| read(&custom)).transpose()?;
        let rules = read_all_rules(&read(pro)?, custom.as_deref());
        rules.with_context(|| pro.display().to_string())
    })
}

/// Load the whole board from `.pcbcraft/geometry`, rebuilding when the pcb file hash differs.
/// Within one process the parsed board is shared while the file is unchanged.
pub fn load_cached(
    cache_dir: &Path,
    board_path: &Path,
    rules: &ClearanceRules,
) -> Result<Arc<BoardGeometry>> {
    static BOARDS: Memo<BoardGeometry> = Memo::new();
    let key = format!("{}\n{}", cache_dir.display(), rules_digest(rules));
    BOARDS.get_or_build(board_path, &key, || {
        load_from_disk(cache_dir, board_path, rules)
    })
}

fn load_from_disk(
    cache_dir: &Path,
    board_path: &Path,
    rules: &ClearanceRules,
) -> Result<BoardGeometry> {
    let name = cache_name(board_path);
    let cache_path = cache_dir.join("geometry").join(format!("{name}.bin"));
    let hash_path = cache_dir.join("geometry").join(format!("{name}-hash"));
    let stamp = stamp_line(&Stamp::of(board_path)?, rules);
    let stored = read_hash_file(&hash_path)?;
    if let (Some((_, Some(seen))), Some(stamp)) = (&stored, &stamp) {
        if seen == stamp {
            if let Some(geometry) = read_cache(&cache_path)? {
                return Ok(geometry);
            }
        }
    }
    let bytes =
        fs::read(board_path).with_context(|| format!("cannot read {}", board_path.display()))?;
    let hash = board_hash(&bytes, rules);
    let record = hash_record(&hash, stamp.as_deref());
    if matches!(&stored, Some((seen, _)) if *seen == hash) {
        if let Some(geometry) = read_cache(&cache_path)? {
            // Only the stamp is refreshed; without it the next call hashes again.
            let _ = write_new(&hash_path, record.as_bytes());
            return Ok(geometry);
        }
    }
    let text = std::str::from_utf8(&bytes)
        .with_context(|| format!("cannot read {}", board_path.display()))?;
    let mut geometry = parse_board(&text)?;
    apply_clearance(&mut geometry, rules);
    // The cache only saves time. A read-only checkout or a full disk must not
    // fail a query whose board was parsed.
    let _ = write_cache(&cache_path, &hash_path, &record, &geometry);
    Ok(geometry)
}

pub fn cache_name(board_path: &Path) -> String {
    let name = board_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "board.kicad_pcb".into());
    name.chars()
        .map(|symbol| {
            if symbol.is_ascii_alphanumeric() || matches!(symbol, '.' | '_' | '-') {
                symbol
            } else {
                '-'
            }
        })
        .collect()
}

/// The stored hash and, when present, the stamp line written with it.
fn read_hash_file(hash_path: &Path) -> Result<Option<(String, Option<String>)>> {
    let stored = match fs::read_to_string(hash_path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(err).with_context(|| format!("cannot read {}", hash_path.display()));
        }
    };
    let mut lines = stored.lines();
    let hash = lines.next().unwrap_or_default().trim().to_string();
    let stamp = lines.next().map(|line| line.trim().to_string());
    Ok(Some((hash, stamp)))
}

fn read_cache(cache_path: &Path) -> Result<Option<BoardGeometry>> {
    let bytes = match fs::read(cache_path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(err).with_context(|| format!("cannot read {}", cache_path.display()));
        }
    };
    // A cache that does not decode is rebuilt, never an error.
    Ok(decode(&bytes))
}

/// `None` when the platform reports no modification time: then only the hash counts.
fn stamp_line(stamp: &Stamp, rules: &ClearanceRules) -> Option<String> {
    stamp.modified?;
    Some(format!(
        "{} {} {}",
        stamp.len,
        stamp.modified_ns(),
        rules_digest(rules)
    ))
}

fn hash_record(hash: &str, stamp: Option<&str>) -> String {
    match stamp {
        Some(stamp) => format!("{hash}\n{stamp}\n"),
        None => format!("{hash}\n"),
    }
}

fn write_cache(
    cache_path: &Path,
    hash_path: &Path,
    record: &str,
    geometry: &BoardGeometry,
) -> Result<()> {
    for path in [cache_path, hash_path] {
        if let Some(parent) = path.parent() {
            own_folder::create(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
    }
    // Older versions kept a JSON cache, and its hash one directory up.
    let _ = fs::remove_file(cache_path.with_extension("json"));
    if let (Some(dir), Some(name)) = (
        hash_path.parent().and_then(Path::parent),
        hash_path.file_name(),
    ) {
        let _ = fs::remove_file(dir.join(name));
    }
    write_new(cache_path, &encode(geometry))?;
    write_new(hash_path, record.as_bytes())?;
    Ok(())
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = temp_beside(path);
    fs::write(&tmp, bytes).with_context(|| format!("cannot write {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("cannot replace {}", path.display()))?;
    Ok(())
}

fn temp_beside(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "geometry".into());
    path.with_file_name(format!(".{name}.{}.tmp", crate::scratch::unique_suffix()))
}

/// Bump when the parser or the stored shape changes, so old caches are rebuilt.
/// 4: pads resolve their net through the board's net table, so every cache
/// written before that holds net numbers and the wrong netclass clearance.
/// 5: rotated rectangles, multi-layer keepouts, drill offsets and other parser fixes.
/// 19: a shape without a fill has nothing inside it.
const CACHE_VERSION: u32 = 21;

/// What the halos of a cached board follow from. The custom rules are not in
/// them: they are asked for each pair of things.
fn halo_rules(rules: &ClearanceRules) -> String {
    let plain = ClearanceRules {
        custom: CustomRules::default(),
        ..rules.clone()
    };
    format!("cache-v{CACHE_VERSION}\n{plain:?}")
}

fn rules_digest(rules: &ClearanceRules) -> String {
    let mut hasher = Sha256::new();
    hasher.update(halo_rules(rules).as_bytes());
    format!("{:x}", hasher.finalize())
}

/// The cache holds clearance halos, so the key covers the board and the rules.
fn board_hash(bytes: &[u8], rules: &ClearanceRules) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.update(format!("\n{}", halo_rules(rules)).as_bytes());
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry::{point_blocked, Point, Source};

    const BOARD: &str = r#"
(kicad_pcb
  (layers (0 "F.Cu" signal))
  (segment (start 0 0) (end 10 0) (width 0.25) (layer "F.Cu") (net "GND"))
  (gr_line (start 0 2) (end 1 2) (stroke (width 0.1)) (layer "F.SilkS"))
)
"#;

    fn rules() -> ClearanceRules {
        ClearanceRules {
            min_clearance: 0.15,
            min_hole_clearance: 0.25,
            min_copper_edge_clearance: 0.5,
            classes: vec![pcbcraft_domain::geometry::NetClass {
                name: "Default".into(),
                clearance: Some(0.15),
                priority: 1,
                ..Default::default()
            }],
            patterns: Vec::new(),
            ..Default::default()
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pcbcraft-geometry-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_matching_hash_reuses_the_cache_and_a_new_file_rebuilds_it() {
        let dir = scratch("cache");
        let board = dir.join("My Board.kicad_pcb");
        fs::write(&board, BOARD).unwrap();
        let cache = dir.join(".pcbcraft");
        let first = load_from_disk(&cache, &board, &rules()).unwrap();
        let name = cache_name(&board);
        assert_eq!(name, "My-Board.kicad_pcb");
        let cache_path = cache.join("geometry").join(format!("{name}.bin"));
        let hash_path = cache.join("geometry").join(format!("{name}-hash"));
        assert!(cache_path.is_file());
        let stored_hash = fs::read_to_string(&hash_path).unwrap();
        let first_line = stored_hash.lines().next().unwrap();
        assert_eq!(first_line, board_hash(&fs::read(&board).unwrap(), &rules()));

        // Swap in a cache without the graphics. It is used while the hash matches.
        let mut trimmed = first.clone();
        trimmed
            .shapes
            .retain(|shape| shape.source != Source::Graphic);
        trimmed.prints.clear();
        fs::write(&cache_path, encode(&trimmed)).unwrap();
        let second = load_from_disk(&cache, &board, &rules()).unwrap();
        assert_eq!(second, trimmed);
        assert_eq!(first.shapes.len(), second.shapes.len() + 1);
        assert_eq!(fs::read_to_string(&hash_path).unwrap(), stored_hash);
        let track = second
            .shapes
            .iter()
            .find(|shape| shape.source == Source::Track)
            .unwrap();
        assert!(point_blocked(track, Point::new(5.0, 0.2)));

        fs::write(&board, format!("{BOARD}\n")).unwrap();
        let third = load_from_disk(&cache, &board, &rules()).unwrap();
        assert_eq!(third, first);
        assert_ne!(
            fs::read_to_string(&hash_path).unwrap().lines().next(),
            stored_hash.lines().next()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn changed_rules_and_a_damaged_cache_both_rebuild() {
        let dir = scratch("rebuild");
        let board = dir.join("b.kicad_pcb");
        fs::write(&board, BOARD).unwrap();
        let cache = dir.join(".pcbcraft");
        let first = load_from_disk(&cache, &board, &rules()).unwrap();
        let mut wider = rules();
        wider.classes[0].clearance = Some(1.0);
        let second = load_from_disk(&cache, &board, &wider).unwrap();
        assert_ne!(first, second);
        let cache_path = cache.join("geometry").join("b.kicad_pcb.bin");
        let bytes = fs::read(&cache_path).unwrap();
        fs::write(&cache_path, &bytes[..bytes.len() / 2]).unwrap();
        assert_eq!(load_from_disk(&cache, &board, &wider).unwrap(), second);
        fs::write(&cache_path, b"not a cache").unwrap();
        assert_eq!(load_from_disk(&cache, &board, &wider).unwrap(), second);
        // The healed file is a good cache again.
        assert_eq!(decode(&fs::read(&cache_path).unwrap()).unwrap(), second);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unchanged_board_skips_hashing_and_is_shared_in_process() {
        let dir = scratch("stamp");
        let board = dir.join("s.kicad_pcb");
        fs::write(&board, BOARD).unwrap();
        let cache = dir.join(".pcbcraft");
        let first = load_from_disk(&cache, &board, &rules()).unwrap();
        let hash_path = cache.join("geometry").join("s.kicad_pcb-hash");
        let record = fs::read_to_string(&hash_path).unwrap();
        let stamp = record.lines().nth(1).expect("stamp line").to_string();

        // A wrong hash with the right stamp still hits: the board is not re-hashed.
        fs::write(&hash_path, format!("not-the-hash\n{stamp}\n")).unwrap();
        assert_eq!(load_from_disk(&cache, &board, &rules()).unwrap(), first);

        // Other rules change the stamp line, so the hash decides again.
        let mut wider = rules();
        wider.classes[0].clearance = Some(1.0);
        assert_ne!(load_from_disk(&cache, &board, &wider).unwrap(), first);

        let shared = load_cached(&cache, &board, &rules()).unwrap();
        let again = load_cached(&cache, &board, &rules()).unwrap();
        assert!(Arc::ptr_eq(&shared, &again));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_rules_are_read_again_when_their_file_changes() {
        let dir = scratch("custom-rules");
        let (pro, board) = (dir.join("b.kicad_pro"), dir.join("b.kicad_pcb"));
        let project = r#"{"board":{"design_settings":{"rules":{"min_clearance":0.1}}}}"#;
        fs::write(&pro, project).unwrap();
        let plain = load_clearance_rules(&pro, &board).unwrap();
        assert!(plain.custom.is_empty());
        let file = "(version 1) (rule a (constraint disallow via))";
        fs::write(dir.join("b.kicad_dru"), file).unwrap();
        let custom = load_clearance_rules(&pro, &board).unwrap();
        assert_eq!(custom.custom.rules.len(), 1);
        assert!(Arc::ptr_eq(
            &custom,
            &load_clearance_rules(&pro, &board).unwrap()
        ));
        // The cached board does not depend on them.
        assert_eq!(rules_digest(&plain), rules_digest(&custom));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_binary_form_keeps_every_field_of_a_board() {
        let mut board = parse_board(include_str!("binary_sample.kicad_pcb")).unwrap();
        apply_clearance(&mut board, &rules());
        assert!(board.shapes.iter().any(|shape| shape.pad_form.is_some()));
        assert!(!board.copper_layers.is_empty());
        assert!(board.footprints.iter().any(|part| part.locked));
        assert!(!board.footprints[0].snags.is_empty());
        assert!(board.copper.iter().any(|item| item.hold.is_some()));
        let bytes = encode(&board);
        assert_eq!(decode(&bytes).unwrap(), board);
        // No prefix of the bytes may decode, and none may panic.
        for length in (0..bytes.len()).step_by(7) {
            assert!(decode(&bytes[..length]).is_none(), "{length}");
        }
        let mut flipped = bytes.clone();
        for index in (0..flipped.len()).step_by(11) {
            flipped[index] ^= 0xff;
            let _ = decode(&flipped);
            flipped[index] ^= 0xff;
        }
    }
}
