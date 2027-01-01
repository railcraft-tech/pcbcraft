//! Where an EasyEDA model sits on the footprint.

use super::convert::{LibraryFootprint, ModelSpec, PadKind};

/// Two drawings of one part differ by this much at most, in millimetres.
const ALIKE_MM: f64 = 0.05;

#[derive(Debug, Clone, PartialEq)]
pub struct ModelPlacement {
    pub offset: [f64; 3],
    pub rotation: [f64; 3],
    /// False when nothing said how large the model is, so the offset is only the
    /// EasyEDA anchor.
    pub bounds_known: bool,
    /// The file is another drawing than the one EasyEDA shows, so it can also be
    /// turned in another way.
    pub is_another_drawing: bool,
}

/// EasyEDA has two drawings of a part: a mesh, `obj`, by which it is placed there,
/// and the STEP file, which a footprint gets here. Mostly they are the same. `step`
/// are the points of the file, when something could read it.
pub fn place_model(
    footprint: &LibraryFootprint,
    spec: &ModelSpec,
    obj: Option<&str>,
    step: Option<&[[f64; 3]]>,
) -> ModelPlacement {
    let rotation = spec.rotation;
    let shown = obj.and_then(|obj| Bounds::around(mesh_points(obj), rotation));
    let file = step.and_then(|own| Bounds::around(own.iter().copied(), rotation));
    let is_another_drawing = match (&shown, &file) {
        (Some(shown), Some(file)) => !shown.is_like(file),
        _ => false,
    };
    let Some(own) = file.as_ref().or(shown.as_ref()) else {
        return ModelPlacement {
            offset: spec.translation,
            rotation,
            bounds_known: false,
            is_another_drawing,
        };
    };
    // EasyEDA drops the middle of the part, at its lowest point, onto its anchor.
    // Pins and pegs can be longer in one of the drawings, and then the lowest point
    // says nothing about the height of the body.
    let goes_through = footprint.pads.iter().any(|pad| pad.kind != PadKind::Smd);
    let lowest = match shown.as_ref().filter(|_| goes_through) {
        Some(shown) => shown.min[2],
        None => own.min[2],
    };
    let middle = |axis: usize| (own.min[axis] + own.max[axis]) / 2.0;
    ModelPlacement {
        offset: [
            spec.translation[0] - middle(0),
            spec.translation[1] - middle(1),
            spec.translation[2] - lowest,
        ],
        rotation,
        bounds_known: true,
        is_another_drawing,
    }
}

/// The box around a turned model.
struct Bounds {
    min: [f64; 3],
    max: [f64; 3],
}

impl Bounds {
    fn around(points: impl Iterator<Item = [f64; 3]>, rotation: [f64; 3]) -> Option<Self> {
        let is_known = |own: &[f64; 3]| own.iter().all(|value| value.is_finite());
        let turned = points.filter(is_known).map(|own| rotate(rotation, own));
        turned.fold(None, |own, point| {
            let own = own.unwrap_or(Self {
                min: point,
                max: point,
            });
            let each = |pick: fn(f64, f64) -> f64, old: [f64; 3]| {
                [0, 1, 2].map(|axis| pick(old[axis], point[axis]))
            };
            Some(Self {
                min: each(f64::min, own.min),
                max: each(f64::max, own.max),
            })
        })
    }

    fn is_like(&self, other: &Self) -> bool {
        let pairs = self.min.iter().zip(&other.min);
        let mut pairs = pairs.chain(self.max.iter().zip(&other.max));
        pairs.all(|(one, other)| (one - other).abs() <= ALIKE_MM)
    }
}

fn mesh_points(obj: &str) -> impl Iterator<Item = [f64; 3]> + '_ {
    obj.lines().filter_map(|line| {
        let mut parts = line.split_whitespace();
        if parts.next() != Some("v") {
            return None;
        }
        let mut next = || parts.next()?.parse().ok();
        Some([next()?, next()?, next()?])
    })
}

/// KiCad turns the model about X, then Y, then Z, before the offset. A positive
/// angle in the file is clockwise, looking down the axis.
fn rotate(degrees: [f64; 3], vector: [f64; 3]) -> [f64; 3] {
    let [rx, ry, rz] = degrees.map(|angle| -angle.to_radians());

    let x1 = vector[0];
    let y1 = vector[1] * rx.cos() - vector[2] * rx.sin();
    let z1 = vector[1] * rx.sin() + vector[2] * rx.cos();

    let x2 = x1 * ry.cos() + z1 * ry.sin();
    let y2 = y1;
    let z2 = -x1 * ry.sin() + z1 * ry.cos();

    let x3 = x2 * rz.cos() - y2 * rz.sin();
    let y3 = x2 * rz.sin() + y2 * rz.cos();
    [x3, y3, z2]
}

#[cfg(test)]
mod tests {
    use super::super::convert;
    use super::*;
    use serde_json::json;

    fn spec(translation: [f64; 3], rotation: [f64; 3]) -> ModelSpec {
        ModelSpec {
            uuid: "abc".into(),
            translation,
            rotation,
        }
    }

    /// A footprint with one pad, which EasyEDA writes as on layer 1 or as a hole.
    fn footprint(is_drilled: bool) -> LibraryFootprint {
        let layer = if is_drilled { 11 } else { 1 };
        let hole = if is_drilled { 2 } else { 0 };
        let pad = format!("PAD~RECT~4000~3000~10~10~{layer}~~1~{hole}~~0~id~0~~Y~0");
        let data = json!({ "head": { "x": 4000, "y": 3000 }, "shape": [pad] });
        let detail = json!({ "title": "X", "dataStr": data });
        convert("C1", &json!({ "packageDetail": detail })).unwrap()
    }

    fn place(spec: &ModelSpec, obj: Option<&str>) -> ModelPlacement {
        place_model(&footprint(false), spec, obj, None)
    }

    #[test]
    fn a_file_that_is_another_drawing_is_placed_by_itself() {
        let spec = spec([0.0; 3], [0.0; 3]);
        // EasyEDA shows it from 0.1 to 1.1 mm, and the file begins at 0.
        let obj = "v -1 -1 0.1\nv 1 1 1.1\n";
        let step = [[0.0, -1.0, 0.0], [2.0, 1.0, 1.0]];
        let own = place_model(&footprint(false), &spec, Some(obj), Some(&step));
        assert!(own.is_another_drawing && own.bounds_known);
        assert_eq!(own.offset, [-1.0, 0.0, 0.0]);
        // The pins of one of them can be longer.
        let own = place_model(&footprint(true), &spec, Some(obj), Some(&step));
        assert_eq!(own.offset, [-1.0, 0.0, -0.1]);
        let same = [[-1.0, -1.0, 0.1], [1.0, 1.0, 1.12]];
        let own = place_model(&footprint(false), &spec, Some(obj), Some(&same));
        assert!(!own.is_another_drawing);
        let own = place_model(&footprint(false), &spec, None, Some(&step));
        assert!(own.bounds_known && !own.is_another_drawing);
    }

    #[test]
    fn a_mesh_is_centred_and_sat_on_its_lowest_point() {
        let obj = "v 0 0 1\nv 2 0 3\nv 2 2 3\nv 0 2 1\n";
        let placed = place(&spec([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]), Some(obj));
        assert!(placed.bounds_known);
        assert!((placed.offset[0] + 1.0).abs() < 1e-9);
        assert!((placed.offset[1] + 1.0).abs() < 1e-9);
        assert!((placed.offset[2] + 1.0).abs() < 1e-9);
    }

    #[test]
    fn the_easyeda_anchor_is_kept_when_the_mesh_is_missing() {
        let placed = place(&spec([1.0, 2.0, 3.0], [0.0, 0.0, 90.0]), None);
        assert!(!placed.bounds_known);
        assert_eq!(placed.offset, [1.0, 2.0, 3.0]);
        assert_eq!(placed.rotation, [0.0, 0.0, 90.0]);
    }

    #[test]
    fn a_model_laid_on_its_side_still_stands_on_the_board() {
        let obj = "v 0 0 0\nv 1 2 3\n";
        let placed = place(&spec([0.0, 0.0, 0.0], [90.0, 0.0, 0.0]), Some(obj));
        // Clockwise about X takes (x, y, z) to (x, z, -y): lowest at -2.
        assert!((placed.offset[1] + 1.5).abs() < 1e-9, "{:?}", placed.offset);
        assert!((placed.offset[2] - 2.0).abs() < 1e-9, "{:?}", placed.offset);
    }

    #[test]
    fn rotation_about_z_moves_the_anchor_before_the_offset() {
        let obj = "v 0 0 0\nv 2 2 0\n";
        let placed = place(&spec([0.0, 0.0, 0.0], [0.0, 0.0, 90.0]), Some(obj));
        // Centre (1, 1, 0) turned 90° clockwise about Z becomes (1, -1, 0).
        assert!((placed.offset[0] + 1.0).abs() < 1e-9, "{:?}", placed.offset);
        assert!((placed.offset[1] - 1.0).abs() < 1e-9, "{:?}", placed.offset);
        assert!(placed.offset[2].abs() < 1e-9);
    }
}
