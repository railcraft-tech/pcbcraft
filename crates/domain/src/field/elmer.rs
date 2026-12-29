//! A [`Diffusion`] as the files of ElmerSolver, and the values that it writes.
//!
//! Heat, a current, and the flux of an electric field follow the same equation,
//! so the solver for heat answers all of them.

use std::fmt::Write;

use thiserror::Error;

use super::{Diffusion, Edge, Nodes, Side};

/// The files that ElmerSolver reads, by name.
#[derive(Debug, Clone)]
pub struct Input {
    pub files: Vec<(&'static str, String)>,
    /// How many values it has to answer with.
    pub nodes: usize,
}

/// The name of the input file. The mesh is beside it.
pub const CASE: &str = "case.sif";
/// The result, which Elmer puts beside the mesh.
pub const RESULT: &str = "case_t0001.vtu";

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("Elmer wrote a result that is not complete: {0}")]
pub struct ResultError(String);

pub fn input(question: &Diffusion) -> Input {
    let bricks = &question.bricks;
    let nodes = bricks.nodes();
    let filled: Vec<usize> = bricks.filled().collect();
    let mut elements = String::new();
    let mut number = vec![0_usize; bricks.body.len()];
    for (index, brick) in filled.iter().enumerate() {
        number[*brick] = index + 1;
        write!(elements, "{} {} 808", index + 1, bricks.body[*brick]).expect("a string");
        for node in bricks.brick_nodes(&nodes, *brick) {
            write!(elements, " {}", node + 1).expect("a string");
        }
        elements.push('\n');
    }
    let mut places = String::new();
    for node in 0..nodes.len() {
        let at = bricks.node_place(&nodes, node).map(|own| own * 1e-3);
        let index = node + 1;
        writeln!(
            places,
            "{index} -1 {:.9e} {:.9e} {:.9e}",
            at[0], at[1], at[2]
        )
        .expect("a string");
    }
    let mut boundary = String::new();
    for (index, face) in question.faces.iter().enumerate() {
        let (edge, element) = (face.edge + 1, number[face.brick]);
        write!(boundary, "{} {edge} {element} 0 404", index + 1).expect("a string");
        for node in bricks.face_nodes(&nodes, face.brick, face.side) {
            write!(boundary, " {}", node + 1).expect("a string");
        }
        boundary.push('\n');
    }
    let (elements_count, faces) = (filled.len(), question.faces.len());
    let header = format!(
        "{} {elements_count} {faces}\n2\n808 {elements_count}\n404 {faces}\n",
        nodes.len()
    );
    Input {
        nodes: nodes.len(),
        files: vec![
            ("mesh.header", header),
            ("mesh.nodes", places),
            ("mesh.elements", elements),
            ("mesh.boundary", boundary),
            (CASE, case(question, nodes.len())),
        ],
    }
}

fn case(question: &Diffusion, nodes: usize) -> String {
    let mut own = match is_thin(question, nodes) {
        true => CASE_HEAD.replace(ITERATIVE, DIRECT),
        false => CASE_HEAD.into(),
    };
    // Bodies that no brick has are an error for Elmer.
    let mut used = vec![false; question.bodies.len()];
    for body in &question.bricks.body {
        if let Some(index) = usize::from(*body).checked_sub(1) {
            used[index] = true;
        }
    }
    let mut add = |text: String| own.push_str(&text);
    let mut forces = 0;
    let bodies = question.bodies.iter().enumerate();
    // Elmer wants them numbered without a gap, but lets each name its bodies.
    let bodies = bodies.filter(|(index, _)| used[*index]);
    for (number, (index, body)) in bodies.enumerate() {
        let (number, id) = (number + 1, index + 1);
        add(format!(
            "Body {number}\n Target Bodies(1) = {id}\n Equation = 1\n Material = {number}\n"
        ));
        let has_source = body.source != 0.0;
        if has_source {
            forces += 1;
            add(format!(" Body Force = {forces}\n"));
        }
        add(format!(
            "End\nMaterial {number}\n Density = 1\n Heat Conductivity = {:e}\nEnd\n",
            body.conductivity
        ));
        if has_source {
            add(format!(
                "Body Force {forces}\n Heat Source = {:e}\nEnd\n",
                body.source
            ));
        }
    }
    let mut used = vec![false; question.edges.len()];
    for face in &question.faces {
        used[usize::from(face.edge)] = true;
    }
    let edges = question.edges.iter().enumerate();
    for (number, (index, edge)) in edges.filter(|(index, _)| used[*index]).enumerate() {
        let what = match edge {
            Edge::Fixed(value) => format!(" Temperature = {value:e}\n"),
            Edge::Flux(value) => format!(" Heat Flux = {value:e}\n"),
            Edge::Air(value) => {
                format!(" Heat Transfer Coefficient = {value:e}\n External Temperature = 0\n")
            }
        };
        add(format!(
            "Boundary Condition {}\n Target Boundaries(1) = {}\n{what}End\n",
            number + 1,
            index + 1
        ));
    }
    own
}

/// Whether most of the bricks have nothing over and under them, as in the copper
/// of one net: then they share few of their corners. Large pads that go through
/// the board do not change that. A cross-section, one brick deep, is not meant.
fn is_thin(question: &Diffusion, nodes: usize) -> bool {
    let bricks = &question.bricks;
    !bricks.counts().contains(&1) && nodes * 2 > bricks.filled().count() * 3
}

const ITERATIVE: &str = " Linear System Solver = Iterative\n";
/// Copper that is long and thin takes the iterative solver some steps for each
/// brick along it, and a net with a branch of 60 mm did not come to an end. This
/// one always does, and is the faster one there. For a thick body it is the
/// slower one by far.
const DIRECT: &str = " Linear System Solver = Direct\n Linear System Direct Method = Umfpack\n";

const CASE_HEAD: &str = r#"Header
 Mesh DB "." "."
End
Simulation
 Coordinate System = Cartesian 3D
 Simulation Type = Steady State
 Steady State Max Iterations = 1
 Max Output Level = 4
End
Constants
 Stefan Boltzmann = 5.67e-8
End
Equation 1
 Active Solvers(1) = 1
End
Solver 1
 Equation = Heat Equation
 Variable = Temperature
 Procedure = "HeatSolve" "HeatSolver"
 Nonlinear System Max Iterations = 1
 Linear System Solver = Iterative
 Linear System Iterative Method = CG
 Linear System Preconditioning = ILU0
 Linear System Max Iterations = 5000
 Linear System Convergence Tolerance = 1e-9
 Linear System Abort Not Converged = True
End
Solver 2
 Exec Solver = After All
 Equation = Result
 Procedure = "ResultOutputSolve" "ResultOutputSolver"
 Output File Name = "case"
 Vtu Format = True
 Ascii Output = True
 Scalar Field 1 = Temperature
 Save Geometry Ids = False
End
"#;

/// The value at each node, from the result file.
pub fn values(text: &str, nodes: usize) -> Result<Vec<f64>, ResultError> {
    let wrong = |what: &str| ResultError(what.to_string());
    let lower = text.find("Name=\"temperature\"");
    let from = lower.ok_or_else(|| wrong("no values"))?;
    let rest = &text[from..];
    let begin = rest.find('>').ok_or_else(|| wrong("it stops"))? + 1;
    let end = rest.find("</DataArray>").ok_or_else(|| wrong("it stops"))?;
    let own = rest[begin..end].split_whitespace().map(str::parse);
    let own: Vec<f64> = own
        .collect::<Result<_, _>>()
        .map_err(|_| wrong("something that is not a number"))?;
    if own.len() != nodes || own.iter().any(|value| !value.is_finite()) {
        let count = own.len();
        return Err(wrong(&format!("{count} values for {nodes} nodes")));
    }
    Ok(own)
}

/// The faces on the outside of the bricks whose body `is_wanted`, looking up or
/// down.
pub fn faces_to(question: &Diffusion, side: Side, is_wanted: impl Fn(usize) -> bool) -> Vec<usize> {
    let bricks = &question.bricks;
    let outside = bricks.filled().filter(|brick| {
        let beyond = bricks.beyond(*brick, side);
        beyond.is_none_or(|other| bricks.body[other] == 0)
    });
    outside.filter(|brick| is_wanted(*brick)).collect()
}

/// The numbers of the corners, for whoever reads values of a brick.
pub fn nodes_of(question: &Diffusion) -> Nodes {
    question.bricks.nodes()
}

#[cfg(test)]
mod tests {
    use super::super::{Body, Bricks, Face};
    use super::*;

    fn question() -> Diffusion {
        let mut bricks = Bricks::new(vec![0.0, 1.0, 2.0], vec![0.0, 1.0], vec![0.0, 1.0]);
        bricks.body = vec![1, 3];
        let body = |conductivity, source| Body {
            conductivity,
            source,
        };
        Diffusion {
            bricks,
            bodies: vec![body(1.0, 0.0), body(5.0, 0.0), body(2.0, 7.0)],
            faces: vec![Face {
                brick: 1,
                side: Side::Up,
                edge: 1,
            }],
            edges: vec![Edge::Fixed(1.0), Edge::Air(10.0)],
        }
    }

    #[test]
    fn the_files_have_what_elmer_reads() {
        let own = input(&question());
        let file = |name: &str| &own.files.iter().find(|(own, _)| *own == name).unwrap().1;
        assert_eq!(own.nodes, 12);
        assert_eq!(file("mesh.header"), "12 2 1\n2\n808 2\n404 1\n");
        assert!(file("mesh.nodes").starts_with("1 -1 0.000000000e0 "));
        let elements: Vec<&str> = file("mesh.elements").lines().collect();
        assert_eq!(
            elements,
            ["1 1 808 1 2 5 4 7 8 11 10", "2 3 808 2 3 6 5 8 9 12 11"]
        );
        assert_eq!(file("mesh.boundary"), "1 2 2 0 404 8 9 12 11\n");
        let case = file(CASE);
        assert!(case.contains("Body 2\n Target Bodies(1) = 3\n"), "{case}");
        assert!(case.contains("Heat Source = 7e0"), "{case}");
        assert!(!case.contains("5e0\n"), "a body without bricks: {case}");
        assert!(
            case.contains("Target Boundaries(1) = 2\n Heat Transfer"),
            "{case}"
        );
        assert!(!case.contains(" Temperature = 1e0"), "{case}");
    }

    #[test]
    fn thin_copper_gets_the_direct_solver_and_a_thick_board_does_not() {
        let lines = |count: usize| (0..=count).map(|own| own as f64).collect::<Vec<_>>();
        // A sheet with a block of 9 by 9 that goes up through all levels.
        let solver = |[x, y, levels]: [usize; 3], is_full: bool| {
            let mut own = question();
            own.bricks = Bricks::new(lines(x), lines(y), lines(levels));
            for brick in 0..own.bricks.body.len() {
                let [column, row, level] = own.bricks.place(brick);
                let is_block = column < 9 && row < 9;
                own.bricks.body[brick] = u16::from(is_full || level == 0 || is_block);
            }
            let case = input(&own).files.pop().unwrap().1;
            let own = case
                .lines()
                .find(|line| line.contains("Linear System Solver"));
            own.unwrap().rsplit(' ').next().unwrap().to_string()
        };
        assert_eq!(solver([30, 30, 7], false), "Direct");
        assert_eq!(solver([30, 30, 7], true), "Iterative");
        // A cross-section.
        assert_eq!(solver([30, 1, 30], true), "Iterative");
    }

    #[test]
    fn values_are_read_and_counted() {
        let text = "<DataArray type=\"Float64\" Name=\"temperature\" format=\"ascii\">\n 0.0 1.5\n 2E-1 </DataArray>";
        assert_eq!(values(text, 3).unwrap(), [0.0, 1.5, 0.2]);
        assert!(values(text, 4)
            .unwrap_err()
            .to_string()
            .contains("3 values"));
        assert!(values("", 1).is_err());
        assert!(values(&text.replace("1.5", "NaN"), 3).is_err());
    }
}
