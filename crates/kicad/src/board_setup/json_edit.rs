//! Span-preserving edits of KiCad's project JSON.
//!
//! The text is edited in place so KiCad's own formatting, key order and number
//! spelling survive. Only the touched value changes.

use anyhow::{bail, ensure, Context, Result};

use super::{format_mm, Change};

pub(crate) fn object_fields(text: &str, object: (usize, usize)) -> Result<Vec<(String, String)>> {
    let mut fields = Vec::new();
    let mut index = object.0 + 1;
    while index < object.1 {
        index = skip_ws(text, index);
        if index >= object.1 || text.as_bytes().get(index) == Some(&b'}') {
            break;
        }
        let (name, after_key) = parse_string(text, index)?;
        index = skip_ws(text, after_key);
        if text.as_bytes().get(index) != Some(&b':') {
            bail!("expected ':' after {name}");
        }
        index = skip_ws(text, index + 1);
        let end = end_of_value(text, index)?;
        let value = text[index..end].trim();
        if !value.starts_with('{') && !value.starts_with('[') {
            fields.push((name, value.trim_matches('"').to_string()));
        }
        index = skip_ws(text, end);
        if text.as_bytes().get(index) == Some(&b',') {
            index += 1;
        }
    }
    Ok(fields)
}

pub(crate) fn class_object(
    text: &str,
    path: &[&str],
    name: &str,
) -> Result<Option<(usize, usize)>> {
    let array = find_value(text, path)?;
    let mut index = array.0 + 1;
    while index < array.1 {
        index = skip_ws(text, index);
        if text.as_bytes().get(index) == Some(&b',') {
            index += 1;
            continue;
        }
        if index >= array.1 || text.as_bytes().get(index) == Some(&b']') {
            break;
        }
        let end = end_of_value(text, index)?;
        let body = &text[index..end];
        if object_string(body, "name").as_deref() == Some(name) {
            return Ok(Some((index, end)));
        }
        index = end;
    }
    Ok(None)
}

pub(crate) fn raise_number(
    text: &mut String,
    path: &[&str],
    key: &str,
    floor: f64,
    label: &str,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let object = find_value(text, path)?;
    raise_inside(text, object, key, floor, label, changes, true)
}

pub(crate) fn set_number(
    text: &mut String,
    path: &[&str],
    key: &str,
    value: f64,
    label: &str,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let object = find_value(text, path)?;
    force_inside(text, object, key, value, label, changes)
}

pub(crate) fn raise_inside(
    text: &mut String,
    object: (usize, usize),
    key: &str,
    floor: f64,
    label: &str,
    changes: &mut Vec<Change>,
    insert_missing: bool,
) -> Result<()> {
    let body = text[object.0..object.1].to_string();
    if let Some((relative, token)) = object_number_token(&body, key) {
        let current: f64 = token
            .parse()
            .with_context(|| format!("{label} is not a number"))?;
        if current + 1e-9 >= floor {
            return Ok(());
        }
        let start = object.0 + relative;
        let end = start + token.len();
        let next = format_mm(floor);
        changes.push(Change {
            label: label.to_string(),
            from: token,
            to: next.clone(),
        });
        text.replace_range(start..end, &next);
        return Ok(());
    }
    if !insert_missing {
        return Ok(());
    }
    let next = format_mm(floor);
    insert_key(text, object, key, &next)?;
    changes.push(Change {
        label: label.to_string(),
        from: "missing".into(),
        to: next,
    });
    Ok(())
}

pub(crate) fn force_inside(
    text: &mut String,
    object: (usize, usize),
    key: &str,
    value: f64,
    label: &str,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let body = text[object.0..object.1].to_string();
    let next = format_mm(value);
    if let Some((relative, token)) = object_number_token(&body, key) {
        let start = object.0 + relative;
        let end = start + token.len();
        if token == next {
            return Ok(());
        }
        changes.push(Change {
            label: label.to_string(),
            from: token,
            to: next.clone(),
        });
        text.replace_range(start..end, &next);
        return Ok(());
    }
    insert_key(text, object, key, &next)?;
    Ok(())
}

pub(crate) fn bump(
    text: &mut String,
    path: &[&str],
    key: &str,
    at_least: &str,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let object = match find_value(text, path) {
        Ok(span) => span,
        Err(_) => return Ok(()),
    };
    let body = text[object.0..object.1].to_string();
    let target = rank(at_least);
    if let Some((relative, token)) = object_string_token(&body, key) {
        let current = rank(&token);
        if current >= target {
            return Ok(());
        }
        let start = object.0 + relative;
        let end = start + token.len();
        changes.push(Change {
            label: format!("{}.{}", path.join("."), key),
            from: token,
            to: at_least.to_string(),
        });
        text.replace_range(start..end, at_least);
        return Ok(());
    }
    insert_key(text, object, key, &format!("\"{at_least}\""))?;
    changes.push(Change {
        label: format!("{}.{}", path.join("."), key),
        from: "missing".into(),
        to: at_least.to_string(),
    });
    Ok(())
}

fn rank(value: &str) -> u8 {
    match value {
        "error" => 2,
        "warning" => 1,
        _ => 0,
    }
}

pub(crate) fn insert_key(
    text: &mut String,
    object: (usize, usize),
    key: &str,
    literal: &str,
) -> Result<()> {
    let end = object.1;
    let close = end
        .checked_sub(1)
        .filter(|index| text.as_bytes().get(*index) == Some(&b'}'))
        .context("object does not end with }")?;
    let interior = text[object.0 + 1..close].trim();
    let piece = if interior.is_empty() {
        format!("\"{key}\": {literal}")
    } else {
        format!(", \"{key}\": {literal}")
    };
    text.insert_str(close, &piece);
    Ok(())
}

pub(crate) fn object_exists(text: &str, path: &[&str]) -> bool {
    find_value(text, path).is_ok()
}

pub(crate) fn find_value(text: &str, path: &[&str]) -> Result<(usize, usize)> {
    let mut span = (skip_ws(text, 0), text.len());
    if text.as_bytes().get(span.0) != Some(&b'{') {
        bail!("project JSON must be an object");
    }
    span.1 = end_of_value(text, span.0)?;
    for key in path {
        let body_start = span.0;
        let found = object_key_span(text, span, key)?;
        let Some(next) = found else {
            bail!("missing {key} under the project");
        };
        if next.0 < body_start {
            bail!("missing {key}");
        }
        span = next;
    }
    Ok(span)
}

fn object_key_span(
    text: &str,
    object: (usize, usize),
    key: &str,
) -> Result<Option<(usize, usize)>> {
    let mut index = object.0 + 1;
    while index < object.1 {
        index = skip_ws(text, index);
        if index >= object.1 || text.as_bytes().get(index) == Some(&b'}') {
            return Ok(None);
        }
        let (name, after_key) = parse_string(text, index)?;
        index = skip_ws(text, after_key);
        if text.as_bytes().get(index) != Some(&b':') {
            bail!("expected ':' after {name}");
        }
        index = skip_ws(text, index + 1);
        let end = end_of_value(text, index)?;
        if name == key {
            return Ok(Some((index, end)));
        }
        index = skip_ws(text, end);
        if text.as_bytes().get(index) == Some(&b',') {
            index += 1;
        }
    }
    Ok(None)
}

pub(crate) fn object_number_token(object_text: &str, key: &str) -> Option<(usize, String)> {
    let span = object_key_span(object_text, (0, object_text.len()), key).ok()??;
    let token = object_text[span.0..span.1].trim().to_string();
    if token.starts_with('"') {
        return None;
    }
    Some((
        span.0 + (object_text[span.0..].len() - object_text[span.0..].trim_start().len()),
        token,
    ))
}

fn object_string_token(object_text: &str, key: &str) -> Option<(usize, String)> {
    let span = object_key_span(object_text, (0, object_text.len()), key).ok()??;
    let raw = object_text[span.0..span.1].trim();
    let value = raw.trim_matches('"').to_string();
    let start = span.0 + (object_text[span.0..].len() - object_text[span.0..].trim_start().len());
    let inner = start + 1;
    Some((inner, value))
}

pub(crate) fn object_string(object_text: &str, key: &str) -> Option<String> {
    object_string_token(object_text, key).map(|(_, value)| value)
}

pub(crate) fn end_of_value(text: &str, start: usize) -> Result<usize> {
    let bytes = text.as_bytes();
    match bytes.get(start) {
        Some(b'{') => end_of_container(text, start, b'{', b'}'),
        Some(b'[') => end_of_container(text, start, b'[', b']'),
        Some(b'"') => {
            let (_, end) = parse_string(text, start)?;
            Ok(end)
        }
        Some(_) => {
            let mut index = start;
            while index < text.len()
                && !matches!(
                    bytes[index],
                    b',' | b'}' | b']' | b' ' | b'\n' | b'\r' | b'\t'
                )
            {
                index += 1;
            }
            Ok(index)
        }
        None => bail!("truncated JSON"),
    }
}

pub(crate) fn end_of_container(text: &str, start: usize, open: u8, close: u8) -> Result<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0_i32;
    let mut index = start;
    while index < text.len() {
        let byte = bytes[index];
        if byte == b'"' {
            let (_, end) = parse_string(text, index)?;
            index = end;
            continue;
        }
        if byte == open {
            depth += 1;
        } else if byte == close {
            depth -= 1;
            if depth == 0 {
                return Ok(index + 1);
            }
        }
        index += 1;
    }
    bail!("unclosed JSON value")
}

pub(crate) fn parse_string(text: &str, start: usize) -> Result<(String, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        bail!("expected a string at {start}");
    }
    let mut out = String::new();
    let mut index = start + 1;
    while index < text.len() {
        let byte = bytes[index];
        if byte == b'\\' {
            if let Some(next) = bytes.get(index + 1) {
                out.push(*next as char);
                index += 2;
                continue;
            }
        }
        if byte == b'"' {
            return Ok((out, index + 1));
        }
        out.push(byte as char);
        index += 1;
    }
    bail!("unclosed string")
}

pub(crate) fn skip_ws(text: &str, mut index: usize) -> usize {
    while text
        .as_bytes()
        .get(index)
        .is_some_and(u8::is_ascii_whitespace)
    {
        index += 1;
    }
    index
}

/// One entry of an array or object: where it starts (the key for an object),
/// the key, and the span of its value.
pub(crate) struct Member {
    pub start: usize,
    pub key: Option<String>,
    pub value: (usize, usize),
}

/// Entries of the array or object at `container`. An error when `container`
/// is not where one is, which happens after an edit in front of its end.
pub(crate) fn members(text: &str, container: (usize, usize)) -> Result<Vec<Member>> {
    let is_object = text.as_bytes().get(container.0) == Some(&b'{');
    let close = container.1 - 1;
    let mut out = Vec::new();
    let mut index = container.0 + 1;
    loop {
        index = skip_ws(text, index);
        if index >= close {
            break;
        }
        let start = index;
        let mut key = None;
        if is_object {
            let (name, after) = parse_string(text, index)?;
            index = skip_ws(text, after);
            if text.as_bytes().get(index) != Some(&b':') {
                bail!("expected ':' after {name}");
            }
            index = skip_ws(text, index + 1);
            key = Some(name);
        }
        let end = end_of_value(text, index)?;
        ensure!(end > index, "expected a value at byte {index}");
        out.push(Member {
            start,
            key,
            value: (index, end),
        });
        index = skip_ws(text, end);
        match text.as_bytes().get(index) {
            Some(b',') => index += 1,
            _ => ensure!(index >= close, "expected ',' at byte {index}"),
        }
    }
    ensure!(index == close, "the list does not end where it should");
    Ok(out)
}

/// Removes entry `which` of `container` with the comma that separates it.
pub(crate) fn remove_member(
    text: &mut String,
    container: (usize, usize),
    which: usize,
) -> Result<()> {
    let all = members(text, container)?;
    let member = all.get(which).context("no such entry")?;
    let range = if all.len() == 1 {
        container.0 + 1..container.1 - 1
    } else if let Some(next) = all.get(which + 1) {
        member.start..next.start
    } else {
        let previous = &all[which - 1];
        previous.value.1..member.value.1
    };
    text.replace_range(range, "");
    Ok(())
}

/// Appends `literal` to the array at `array`, indented like its last entry.
/// `literal` is written with `{indent}` where each of its lines should start
/// one level deeper than the entry; see [`indent_of`].
pub(crate) fn append_array_item(
    text: &mut String,
    array: (usize, usize),
    literal: &str,
) -> Result<()> {
    let all = members(text, array)?;
    match all.last() {
        Some(last) => {
            let indent = indent_of(text, last.start);
            text.insert_str(last.value.1, &format!(",{indent}{literal}"));
        }
        None => {
            let close_indent = indent_of(text, array.0);
            let indent = format!("{close_indent}  ");
            text.replace_range(
                array.0 + 1..array.1 - 1,
                &format!("{indent}{literal}{close_indent}"),
            );
        }
    }
    Ok(())
}

/// The newline and spaces before the line that holds `index`, or one space
/// when the JSON is on one line.
pub(crate) fn indent_of(text: &str, index: usize) -> String {
    let line_start = text[..index].rfind('\n').map(|i| i + 1);
    match line_start {
        Some(start) => {
            let spaces = text[start..]
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect::<String>();
            format!("\n{spaces}")
        }
        None => " ".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scalar_ends_at_the_first_separator() {
        let text = r#"{"a": 0.25, "b": true}"#;
        assert_eq!(&text[6..end_of_value(text, 6).unwrap()], "0.25");
        assert_eq!(&text[17..end_of_value(text, 17).unwrap()], "true");
        let spaced = "[1 ,2]";
        assert_eq!(end_of_value(spaced, 1).unwrap(), 2);
        assert!(end_of_value("", 0).is_err());
    }

    #[test]
    fn a_container_skips_brackets_inside_strings_and_nested_values() {
        let text = r#"{"a": {"b": "}]{", "c": [1, {"d": "]"}]}, "e": 1}"#;
        let start = text.find("{\"b\"").unwrap();
        let end = end_of_value(text, start).unwrap();
        assert_eq!(&text[start..end], r#"{"b": "}]{", "c": [1, {"d": "]"}]}"#);
        let array = text.find('[').unwrap();
        let close = end_of_container(text, array, b'[', b']').unwrap();
        assert_eq!(&text[array..close], r#"[1, {"d": "]"}]"#);
        assert!(end_of_container(r#"{"a": [1, 2}"#, 6, b'[', b']').is_err());
        assert!(end_of_value(r#"{"a": "}"#, 0).is_err());
    }

    #[test]
    fn a_string_unescapes_and_returns_the_index_after_the_quote() {
        let text = r#"x"a\"b\\c" y"#;
        let (value, end) = parse_string(text, 1).unwrap();
        assert_eq!(value, r#"a"b\c"#);
        assert_eq!(&text[end..], " y");
        assert!(parse_string(text, 0).is_err());
        assert!(parse_string(r#""open"#, 0).is_err());
    }

    #[test]
    fn find_value_walks_nested_keys_and_ignores_lookalikes_at_other_depths() {
        let text = r#"{"min_clearance": 9, "rules": {"inner": {"min_clearance": 1}, "min_clearance": 0.2}}"#;
        let span = find_value(text, &["rules", "min_clearance"]).unwrap();
        assert_eq!(&text[span.0..span.1], "0.2");
        assert!(find_value(text, &["rules", "missing"]).is_err());
        assert!(find_value("[1]", &["rules"]).is_err());
    }

    #[test]
    fn a_nested_raise_rewrites_one_number_and_keeps_every_other_byte() {
        let text = "{\n  \"board\": {\n    \"rules\": {\n      \"min_clearance\":   0.050,\n      \"note\": \"min_clearance\",\n      \"min_track_width\": 0.2\n    }\n  },\n  \"tail\": [ 1,2 ]\n}\n";
        let mut edited = text.to_string();
        let mut changes = Vec::new();
        for (key, floor) in [("min_clearance", 0.1), ("min_track_width", 0.1)] {
            raise_number(
                &mut edited,
                &["board", "rules"],
                key,
                floor,
                key,
                &mut changes,
            )
            .unwrap();
        }
        assert_eq!(edited, text.replace("0.050", "0.1"));
        assert_eq!(
            changes,
            vec![Change {
                label: "min_clearance".into(),
                from: "0.050".into(),
                to: "0.1".into(),
            }]
        );
    }

    #[test]
    fn a_missing_key_is_appended_inside_its_object() {
        let mut text = r#"{"rules": {"a": 1}, "empty": {}}"#.to_string();
        let mut changes = Vec::new();
        raise_number(&mut text, &["rules"], "b", 0.5, "b", &mut changes).unwrap();
        raise_number(&mut text, &["empty"], "c", 2.0, "c", &mut changes).unwrap();
        assert_eq!(text, r#"{"rules": {"a": 1, "b": 0.5}, "empty": {"c": 2}}"#);
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].from, "missing");
    }

    #[test]
    fn removing_an_entry_keeps_the_rest_valid_json() {
        for (which, want) in [(0, "[2, 3]"), (1, "[1, 3]"), (2, "[1, 2]")] {
            let mut text = "[1, 2, 3]".to_string();
            remove_member(&mut text, (0, 9), which).unwrap();
            assert_eq!(text, want);
        }
        let mut one = "{\"a\": [ 1 ]}".to_string();
        let array = find_value(&one, &["a"]).unwrap();
        remove_member(&mut one, array, 0).unwrap();
        assert_eq!(one, "{\"a\": []}");
        let mut object = "{\"a\": 1, \"b\": 2}".to_string();
        let whole = (0, object.len());
        remove_member(&mut object, whole, 1).unwrap();
        assert_eq!(object, "{\"a\": 1}");
    }

    #[test]
    fn an_appended_entry_follows_the_last_entry_indent() {
        let mut text = "{\n  \"c\": [\n    1\n  ],\n  \"e\": []\n}".to_string();
        let array = find_value(&text, &["c"]).unwrap();
        append_array_item(&mut text, array, "2").unwrap();
        let empty = find_value(&text, &["e"]).unwrap();
        append_array_item(&mut text, empty, "3").unwrap();
        assert_eq!(
            text,
            "{\n  \"c\": [\n    1,\n    2\n  ],\n  \"e\": [\n    3\n  ]\n}"
        );
    }

    #[test]
    fn a_severity_only_rises() {
        let mut text = r#"{"s": {"a": "ignore", "b": "error"}}"#.to_string();
        let mut changes = Vec::new();
        bump(&mut text, &["s"], "a", "warning", &mut changes).unwrap();
        bump(&mut text, &["s"], "b", "warning", &mut changes).unwrap();
        assert_eq!(text, r#"{"s": {"a": "warning", "b": "error"}}"#);
        assert_eq!(changes.len(), 1);
    }

    #[test]
    fn a_place_that_is_out_of_date_is_an_error() {
        let list = r#"[ {"a": 1}, {"b": 2} ]"#;
        let mut text = format!(r#"{{"x": {list}, "y": [3]}}"#);
        let place = find_value(&text, &["x"]).unwrap();
        assert_eq!(members(&text, place).unwrap().len(), 2);
        assert!(members("[]", (0, 2)).unwrap().is_empty());
        remove_member(&mut text, place, 1).unwrap();
        assert!(members(&text, place).is_err(), "{text}");
        for (text, place) in [("[1 2]", (0, 5)), ("[]]", (0, 3)), ("[1,,2]", (0, 6))] {
            assert!(members(text, place).is_err(), "{text}");
        }
    }
}
