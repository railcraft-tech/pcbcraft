//! Reads the solids of a GLB file as `kicad-cli pcb export glb` writes it: a
//! JSON text that says what is where, and one block of numbers. Only what KiCad
//! puts there is understood: triangles in metres, with y up.

use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;

use super::{Pose, Solid, Vector};

const MAGIC: &[u8] = b"glTF";
const JSON: &[u8] = b"JSON";
const NUMBERS: &[u8] = b"BIN\0";
const TRIANGLES: u32 = 4;
const FLOAT: u32 = 5126;
const METRE_MM: f64 = 1000.0;
/// A scene is a few levels deep. One that contains itself never ends.
const DEEPEST: usize = 64;
/// Names that the program made up for things without one.
const NO_NAME: &str = "=>";

/// A thing that lies directly in the scene. KiCad puts every 3D model there,
/// with the reference of its part as the name.
#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub name: String,
    /// Where its zero is. The solid is turned as in the scene, but not moved
    /// there.
    pub at: Vector,
    pub solid: Solid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    #[serde(default)]
    scene: usize,
    #[serde(default)]
    scenes: Vec<Scene>,
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    meshes: Vec<Mesh>,
    #[serde(default)]
    accessors: Vec<Accessor>,
    #[serde(default)]
    buffer_views: Vec<View>,
}

#[derive(Deserialize)]
struct Scene {
    #[serde(default)]
    nodes: Vec<usize>,
}

#[derive(Deserialize)]
struct Node {
    #[serde(default)]
    name: String,
    #[serde(default)]
    children: Vec<usize>,
    mesh: Option<usize>,
    /// Column by column. It stands alone or not at all.
    matrix: Option<[f64; 16]>,
    translation: Option<[f64; 3]>,
    rotation: Option<[f64; 4]>,
    scale: Option<[f64; 3]>,
}

#[derive(Deserialize)]
struct Mesh {
    #[serde(default)]
    name: String,
    #[serde(default)]
    primitives: Vec<Primitive>,
}

#[derive(Deserialize)]
struct Primitive {
    attributes: Attributes,
    indices: Option<usize>,
    #[serde(default = "triangles")]
    mode: u32,
}

fn triangles() -> u32 {
    TRIANGLES
}

#[derive(Deserialize)]
struct Attributes {
    #[serde(rename = "POSITION")]
    position: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: Option<usize>,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
    count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct View {
    #[serde(default)]
    byte_offset: usize,
    byte_stride: Option<usize>,
}

/// What lies in the scene of a GLB file, in the order of the file.
pub fn read_glb(bytes: &[u8]) -> Result<Vec<Component>> {
    ensure!(bytes.starts_with(MAGIC), "this is no GLB file");
    let (text, rest) = chunk(bytes.get(12..).unwrap_or_default(), JSON)?;
    let document: Document = serde_json::from_slice(text).context("the text of the GLB file")?;
    // A scene without solids has no numbers.
    let numbers = match rest.is_empty() {
        true => &[],
        false => chunk(rest, NUMBERS)?.0,
    };
    let mut found = Vec::new();
    if let Some(scene) = document.scenes.get(document.scene) {
        let reader = Reader {
            document: &document,
            numbers,
        };
        for node in &scene.nodes {
            reader.components(*node, &Pose::moved(Vector::ZERO), 0, &mut found)?;
        }
    }
    Ok(found)
}

/// The content of the first chunk, and what is behind it.
fn chunk<'a>(bytes: &'a [u8], kind: &[u8]) -> Result<(&'a [u8], &'a [u8])> {
    let length = bytes.get(..4).context("the GLB file ends too early")?;
    let length = u32::from_le_bytes(length.try_into()?) as usize;
    ensure!(
        bytes.get(4..8) == Some(kind),
        "the GLB file has its parts in another order"
    );
    let end = length.checked_add(8).filter(|end| *end <= bytes.len());
    let end = end.context("the GLB file ends too early")?;
    Ok((&bytes[8..end], &bytes[end..]))
}

struct Reader<'a> {
    document: &'a Document,
    numbers: &'a [u8],
}

impl Reader<'_> {
    fn node(&self, index: usize, depth: usize) -> Result<&Node> {
        ensure!(depth < DEEPEST, "the scene of the GLB file has no end");
        let node = self.document.nodes.get(index);
        node.with_context(|| format!("the GLB file has no node {index}"))
    }

    /// A node that has neither a name nor a body only holds others together.
    fn components(
        &self,
        index: usize,
        outer: &Pose,
        depth: usize,
        found: &mut Vec<Component>,
    ) -> Result<()> {
        let node = self.node(index, depth)?;
        let pose = node.pose().within(outer);
        if node.name.is_empty() && node.mesh.is_none() {
            for child in &node.children {
                self.components(*child, &pose, depth + 1, found)?;
            }
            return Ok(());
        }
        let mut solid = Solid::default();
        self.gather(index, outer, "", depth, &mut solid)?;
        let zero = pose.place(Vector::ZERO);
        for point in &mut solid.points {
            *point = of_board(*point - zero);
        }
        found.push(Component {
            name: node.name.clone(),
            at: of_board(zero),
            solid,
        });
        Ok(())
    }

    /// Adds the triangles of a node and of all below it, still in metres. `name`
    /// is the one of the piece that the node belongs to.
    fn gather(
        &self,
        index: usize,
        outer: &Pose,
        name: &str,
        depth: usize,
        solid: &mut Solid,
    ) -> Result<()> {
        let node = self.node(index, depth)?;
        let pose = node.pose().within(outer);
        if let Some(mesh) = node.mesh {
            let mesh = self.document.meshes.get(mesh);
            let mesh = mesh.context("the GLB file lacks a mesh")?;
            let name = Some(name).filter(|name| !name.is_empty());
            let name = name.unwrap_or(&mesh.name).to_string();
            solid.pieces.push((solid.triangles.len(), name));
            for primitive in &mesh.primitives {
                self.triangles(primitive, &pose, solid)?;
            }
        }
        for child in &node.children {
            let own = &self.node(*child, depth + 1)?.name;
            let is_named = !own.is_empty() && !own.starts_with(NO_NAME);
            let name = if is_named { own } else { name };
            self.gather(*child, &pose, name, depth + 1, solid)?;
        }
        Ok(())
    }

    fn triangles(&self, primitive: &Primitive, pose: &Pose, solid: &mut Solid) -> Result<()> {
        // Lines and points have no body.
        let (TRIANGLES, Some(position)) = (primitive.mode, primitive.attributes.position) else {
            return Ok(());
        };
        let first = u32::try_from(solid.points.len())?;
        let accessor = self.accessor(position)?;
        ensure!(
            accessor.component_type == FLOAT,
            "the GLB file has places in a form that is not known"
        );
        for at in self.items(accessor, 12)? {
            let number = |index: usize| {
                let bytes = [0, 1, 2, 3].map(|byte| at[index * 4 + byte]);
                f64::from(f32::from_le_bytes(bytes))
            };
            let at = Vector::new(number(0), number(1), number(2));
            solid.points.push(pose.place(at));
        }
        let count = u32::try_from(accessor.count)?;
        let corners: Vec<u32> = match primitive.indices {
            Some(indices) => self.indices(self.accessor(indices)?)?,
            None => (0..count).collect(),
        };
        ensure!(
            corners.iter().all(|index| *index < count),
            "a triangle of the GLB file has a corner that is not there"
        );
        let triangles = corners.as_chunks::<3>().0.iter();
        solid
            .triangles
            .extend(triangles.map(|own| own.map(|index| index + first)));
        Ok(())
    }

    fn accessor(&self, index: usize) -> Result<&Accessor> {
        let accessor = self.document.accessors.get(index);
        accessor.with_context(|| format!("the GLB file has no list {index}"))
    }

    fn indices(&self, accessor: &Accessor) -> Result<Vec<u32>> {
        let size = match accessor.component_type {
            5121 => 1,
            5123 => 2,
            5125 => 4,
            other => bail!("the GLB file has numbers of the unknown kind {other}"),
        };
        let items = self.items(accessor, size)?;
        let read = |own: &[u8]| {
            let digits = own.iter().rev();
            digits.fold(0, |sum, byte| (sum << 8) | u32::from(*byte))
        };
        Ok(items.map(read).collect())
    }

    /// The bytes of each entry of a list.
    fn items<'b>(
        &'b self,
        accessor: &Accessor,
        size: usize,
    ) -> Result<impl Iterator<Item = &'b [u8]>> {
        let view = accessor.buffer_view.unwrap_or(usize::MAX);
        let view = self.document.buffer_views.get(view);
        let view = view.context("the GLB file has a list without numbers")?;
        let step = view.byte_stride.unwrap_or(size).max(size);
        let count = accessor.count;
        let start = view.byte_offset.checked_add(accessor.byte_offset);
        let length = count
            .checked_sub(1)
            .map_or(Some(0), |gaps| gaps.checked_mul(step)?.checked_add(size));
        let end = start.zip(length).and_then(|(a, b)| a.checked_add(b));
        let bytes = start.zip(end).and_then(|(a, b)| self.numbers.get(a..b));
        let bytes = bytes.context("a list of the GLB file is longer than its numbers")?;
        Ok((0..count).map(move |index| &bytes[index * step..][..size]))
    }
}

/// Metres with y up, as in the file, in millimetres with y down and z up.
fn of_board(own: Vector) -> Vector {
    Vector::new(own.x, own.z, own.y) * METRE_MM
}

impl Node {
    fn pose(&self) -> Pose {
        if let Some(m) = &self.matrix {
            let column = |at: usize| Vector::new(m[at], m[at + 1], m[at + 2]);
            return Pose::new([column(0), column(4), column(8)], column(12));
        }
        let [x, y, z, w] = self.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let axis = Vector::new(x, y, z);
        let turned = |own: Vector| {
            let side = axis.cross(own) * 2.0;
            own + side * w + axis.cross(side)
        };
        let [x, y, z] = self.scale.unwrap_or([1.0; 3]);
        let [right, up, front] = self.translation.unwrap_or([0.0; 3]);
        Pose::new(
            [
                turned(Vector::new(x, 0.0, 0.0)),
                turned(Vector::new(0.0, y, 0.0)),
                turned(Vector::new(0.0, 0.0, z)),
            ],
            Vector::new(right, up, front),
        )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;

    fn glb(document: &Value, numbers: &[u8]) -> Vec<u8> {
        let mut text = document.to_string().into_bytes();
        text.resize(text.len().next_multiple_of(4), b' ');
        let mut bytes = [MAGIC, &2_u32.to_le_bytes(), &0_u32.to_le_bytes()].concat();
        for (kind, content) in [(JSON, &text[..]), (NUMBERS, numbers)] {
            bytes.extend((content.len() as u32).to_le_bytes());
            bytes.extend(kind);
            bytes.extend(content);
        }
        bytes
    }

    /// One triangle, (1, 2, 3), (4, 2, 3), (1, 5, 3) in millimetres.
    fn numbers() -> Vec<u8> {
        let places = [1.0_f32, 2.0, 3.0, 4.0, 2.0, 3.0, 1.0, 5.0, 3.0];
        let places = places.iter().flat_map(|own| (own / 1000.0).to_le_bytes());
        places
            .chain([0_u16, 1, 2, 0].iter().flat_map(|own| own.to_le_bytes()))
            .collect()
    }

    fn scene(nodes: Value) -> Value {
        json!({
            "scenes": [{ "nodes": [0] }],
            "nodes": nodes,
            "meshes": [{ "name": "R_0603", "primitives": [
                { "attributes": { "POSITION": 0 }, "indices": 1 },
                { "attributes": { "POSITION": 0 }, "indices": 1, "mode": 1 }
            ] }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" },
                { "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" }
            ],
            "bufferViews": [
                { "buffer": 0, "byteLength": 36, "byteStride": 12 },
                { "buffer": 0, "byteOffset": 36, "byteLength": 6 }
            ]
        })
    }

    fn rounded(own: Vector) -> [f64; 3] {
        [own.x, own.y, own.z].map(|own| (own * 1000.0).round() / 1000.0)
    }

    #[test]
    fn a_part_is_turned_as_in_the_scene_and_its_place_is_told_apart() {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let nodes = json!([
            { "children": [1, 3] },
            { "name": "R1", "children": [2], "translation": [0.01, 0.0016, 0.02],
              "rotation": [0, half, 0, half] },
            { "name": "=>[0:1:1:3]", "mesh": 0 },
            { "name": "R2", "children": [2] }
        ]);
        let found = read_glb(&glb(&scene(nodes), &numbers())).unwrap();
        let names: Vec<&str> = found.iter().map(|own| own.name.as_str()).collect();
        assert_eq!(names, ["R1", "R2"]);
        assert_eq!(rounded(found[0].at), [10.0, 20.0, 1.6]);
        // y of the file is up, and its z is down on the board.
        assert_eq!(rounded(found[1].solid.points[0]), [1.0, 3.0, 2.0]);
        // To the left as seen from above.
        assert_eq!(rounded(found[0].solid.points[0]), [3.0, -1.0, 2.0]);
        assert_eq!(found[0].solid.triangles, [[0, 1, 2]]);
    }

    #[test]
    fn the_pieces_of_a_case_keep_their_names() {
        let nodes = json!([
            { "name": "case", "children": [1] },
            { "name": "=>[0:1:1:3]", "children": [2, 3, 5] },
            { "name": "Lid", "mesh": 0 },
            { "name": "Wall", "children": [4] },
            { "name": "=>[0:1:1:4]", "mesh": 0 },
            { "mesh": 0, "matrix": [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, 1, 0, 0, 1] }
        ]);
        let found = read_glb(&glb(&scene(nodes), &numbers())).unwrap();
        let [case] = &found[..] else {
            panic!("{found:?}")
        };
        let names: Vec<&str> = (0..3).filter_map(|own| case.solid.piece(own)).collect();
        assert_eq!(names, ["Lid", "Wall", "R_0603"]);
        assert_eq!(rounded(case.solid.points[6]), [1002.0, 6.0, 4.0]);
    }

    #[test]
    fn what_is_broken_is_an_error_and_not_a_crash() {
        let good = scene(json!([{ "name": "R1", "mesh": 0 }]));
        let whole = glb(&good, &numbers());
        assert!(read_glb(&whole).is_ok());
        for end in 0..whole.len() {
            assert!(read_glb(&whole[..end]).is_err(), "cut at {end}");
        }
        let refused = |change: &dyn Fn(&mut Value)| {
            let mut own = good.clone();
            change(&mut own);
            read_glb(&glb(&own, &numbers())).is_err()
        };
        assert!(refused(&|own| own["nodes"][0]["children"] = json!([0])));
        assert!(refused(&|own| own["nodes"][0]["mesh"] = json!(7)));
        assert!(refused(
            &|own| own["accessors"][0]["count"] = json!(u64::MAX)
        ));
        assert!(refused(&|own| own["accessors"][0]["count"] = json!(2)));
    }

    #[test]
    fn a_scene_without_solids_has_none() {
        let empty = json!({ "scenes": [{ "nodes": [0] }], "nodes": [{ "name": "R1" }] });
        let found = read_glb(&glb(&empty, &[])).unwrap();
        assert!(found[0].solid.is_empty());
        assert!(read_glb(&glb(&json!({}), &[])).unwrap().is_empty());
    }
}
