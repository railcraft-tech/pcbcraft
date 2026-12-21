//! Marks as scripts write them: one JSON object with a `kind`, the keys of
//! that kind, and optional style keys.

use pcbcraft_domain::geometry::Point;
use pcbcraft_domain::overlay::{
    Length, Mark, MarkShape, OverlayError, Rgba, Style, MARK_KINDS, STYLE_KEYS,
};
use serde_json::{Map, Value};

use crate::geometry::{outline_from_json, point_from_json};

/// The keys each kind of mark takes besides `kind` and the style keys.
pub fn shape_keys(kind: &str) -> &'static [&'static str] {
    match kind {
        "line" | "arrow" => &["from", "to"],
        "polyline" | "polygon" => &["points"],
        "circle" => &["centre", "radius"],
        "rect" => &["min", "max"],
        "outline" => &["outline"],
        "label" | "marker" => &["at", "text"],
        _ => &[],
    }
}

fn bad(text: impl Into<String>) -> OverlayError {
    OverlayError::BadMark(text.into())
}

/// A mark from `#{ kind: "arrow", from: [x, y], to: [x, y], color: "cyan" }`.
pub fn mark_from_json(value: &Value) -> Result<Mark, OverlayError> {
    let mut object = value
        .as_object()
        .ok_or_else(|| bad("a mark is a map"))?
        .clone();
    // Outlines spell it `center`; a circle mark takes either spelling.
    if object.get("kind").and_then(Value::as_str) == Some("circle")
        && !object.contains_key("centre")
    {
        if let Some(center) = object.remove("center") {
            object.insert("centre".into(), center);
        }
    }
    let object = &object;
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .filter(|kind| MARK_KINDS.contains(kind))
        .ok_or_else(|| bad(format!("kind must be one of {}", MARK_KINDS.join(", "))))?;
    let keys = shape_keys(kind);
    for key in object.keys() {
        if key != "kind" && !keys.contains(&key.as_str()) && !STYLE_KEYS.contains(&key.as_str()) {
            return Err(bad(format!(
                "a {kind} takes {} and the style keys {}, not {key}",
                keys.join(", "),
                STYLE_KEYS.join(", ")
            )));
        }
    }
    let field = |key: &str| {
        object
            .get(key)
            .ok_or_else(|| bad(format!("a {kind} needs {key}")))
    };
    let point = |key: &str| field(key).and_then(|value| point_of(value, key));
    let points = |key: &str| {
        field(key)?
            .as_array()
            .ok_or_else(|| bad(format!("{key} is an array of points")))?
            .iter()
            .map(|value| point_of(value, key))
            .collect::<Result<Vec<_>, _>>()
    };
    let text = |key: &str| {
        field(key).map(|value| match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
    };
    let shape = match kind {
        "line" => MarkShape::Line {
            from: point("from")?,
            to: point("to")?,
        },
        "arrow" => MarkShape::Arrow {
            from: point("from")?,
            to: point("to")?,
        },
        "polyline" => MarkShape::Polyline {
            points: points("points")?,
        },
        "polygon" => MarkShape::Polygon {
            points: points("points")?,
        },
        "circle" => MarkShape::Circle {
            centre: point("centre")?,
            radius: length(field("radius")?)?,
        },
        "rect" => MarkShape::Rect {
            min: point("min")?,
            max: point("max")?,
        },
        "outline" => MarkShape::Outline(
            outline_from_json(field("outline")?).map_err(|err| bad(err.to_string()))?,
        ),
        "label" => MarkShape::Label {
            at: point("at")?,
            text: text("text")?,
        },
        _ => MarkShape::Marker {
            at: point("at")?,
            text: text("text")?,
        },
    };
    Ok(Mark {
        shape,
        style: style_from_json(object)?,
    })
}

/// The style keys of `object`. Keys that are not style keys are ignored here.
pub fn style_from_json(object: &Map<String, Value>) -> Result<Style, OverlayError> {
    let mut style = Style::default();
    if let Some(value) = object.get("color") {
        style.color = color(value)?;
    }
    if let Some(value) = object.get("width") {
        style.width = length(value)?;
    }
    match object.get("fill") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => {}
        Some(Value::Bool(true)) => style.fill = Some(style.color),
        Some(value) => style.fill = Some(color(value)?),
    }
    if let Some(value) = object.get("opacity") {
        style.opacity = value
            .as_f64()
            .filter(|opacity| (0.0..=1.0).contains(opacity))
            .ok_or_else(|| bad("opacity is a number from 0 to 1"))?;
    }
    if let Some(value) = object.get("dash") {
        match value.as_array().map(Vec::as_slice) {
            Some([on, off]) => style.dash = Some((length(on)?, length(off)?)),
            _ => return Err(bad("dash is [dash, gap]")),
        }
    }
    if let Some(value) = object.get("text_size") {
        style.text_size = length(value)?;
    }
    Ok(style)
}

fn point_of(value: &Value, key: &str) -> Result<Point, OverlayError> {
    point_from_json(value).map_err(|_| bad(format!("{key} is a point [x, y]")))
}

fn color(value: &Value) -> Result<Rgba, OverlayError> {
    let text = value
        .as_str()
        .ok_or_else(|| OverlayError::BadColor(value.to_string()))?;
    Rgba::parse(text)
}

/// A number is millimetres; a string is `0.2`, `0.2mm`, or `3px`.
fn length(value: &Value) -> Result<Length, OverlayError> {
    match value {
        Value::Number(number) => number
            .as_f64()
            .filter(|mm| *mm >= 0.0)
            .map(Length::Mm)
            .ok_or_else(|| OverlayError::BadLength(value.to_string())),
        Value::String(text) => Length::parse(text),
        other => Err(OverlayError::BadLength(other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_mark_reads_its_shape_and_style() {
        let mark = mark_from_json(&json!({
            "kind": "arrow", "from": [1, 2], "to": [3.5, 4],
            "color": "cyan", "width": "4px", "dash": [0.5, "2px"], "opacity": 0.5
        }))
        .unwrap();
        assert_eq!(
            mark.shape,
            MarkShape::Arrow {
                from: Point::new(1.0, 2.0),
                to: Point::new(3.5, 4.0)
            }
        );
        assert_eq!(mark.style.color, Rgba(0, 229, 255, 255));
        assert_eq!(mark.style.width, Length::Px(4.0));
        assert_eq!(mark.style.dash, Some((Length::Mm(0.5), Length::Px(2.0))));
        assert_eq!(mark.style.opacity, 0.5);
        assert_eq!(mark.style.text_size, Style::default().text_size);
    }

    #[test]
    fn every_kind_reads_and_wrong_keys_are_named() {
        let outline = json!({"kind": "circle", "center": [0, 0], "radius": 1});
        let examples = [
            json!({"kind": "line", "from": [0, 0], "to": [1, 1]}),
            json!({"kind": "polyline", "points": [[0, 0], [1, 1]]}),
            json!({"kind": "arrow", "from": [0, 0], "to": [1, 1]}),
            json!({"kind": "circle", "centre": [0, 0], "radius": "2px"}),
            json!({"kind": "rect", "min": [0, 0], "max": [1, 1], "fill": true}),
            json!({"kind": "polygon", "points": [[0, 0], [1, 0], [0, 1]]}),
            json!({"kind": "outline", "outline": outline}),
            json!({"kind": "label", "at": [0, 0], "text": "VBUS"}),
            json!({"kind": "marker", "at": [0, 0], "text": 1}),
        ];
        for (example, kind) in examples.iter().zip(MARK_KINDS) {
            assert_eq!(mark_from_json(example).unwrap().shape.kind(), *kind);
        }
        let wrong =
            mark_from_json(&json!({"kind": "line", "from": [0, 0], "to": [1, 1], "radius": 1}));
        assert!(wrong.unwrap_err().to_string().contains("not radius"));
        assert!(mark_from_json(&json!({"kind": "star"})).is_err());
        // A point from is-occupied or get-distance-between, and the outline spelling.
        let distance_point =
            mark_from_json(&json!({"kind": "circle", "center": {"x": 1, "y": 2}, "radius": 1}));
        assert_eq!(distance_point.unwrap().shape.kind(), "circle");
        assert!(mark_from_json(&json!({"kind": "line", "from": [0, 0]})).is_err());
        assert!(mark_from_json(
            &json!({"kind": "line", "from": [0, 0], "to": [1, 1], "opacity": 2})
        )
        .is_err());
    }
}
