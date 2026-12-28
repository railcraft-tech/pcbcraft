# Elmer by hand: elmer_run

**The last resort.** `b.impedance`, `b.current`, and `b.heat` take the board as it is. `elmer_run` runs a solver input file (`.sif`) that you wrote, and knows nothing of the board. Use it for:

- heat over time: a pulse, a motor that starts, how long until it is warm
- a heatsink, a thermal pad, a metal case
- the capacitance of a shape, the field in a gap, the inductance or the force of a coil
- a shape in which you want to see the physics before the board exists

Say to the user that you left the usual way, and which simplification you made.

## Make the problem small

**Most questions need two dimensions.** A part on a round board of the same area is `Axi Symmetric`: x is the radius, y the height. A long track, a gap, or a heatsink profile is `Cartesian 2D`, and all results are for each metre of length. Such a run takes a second, and a board in three dimensions takes minutes and a mesh program.

## A complete example

*How warm does a pulse of 5 W for 3 s make a part of 10 × 10 mm on a board of 45 × 45 mm?*

```rhai
// needs: elmer
// Round, with the same areas: 5.6 mm and 25 mm radius. Copper 35 µm on both sides.
let grid = `Version = 210903
Coordinate System = Cartesian 2D
Subcell Divisions in 2D = 2 3
Subcell Limits 1 = 0 5.6 25
Subcell Limits 2 = 0 0.035 1.565 1.6
Material Structure in 2D
 3 1
 2 2
 1 1
End
Materials Interval = 1 3
Boundary Definitions
 1 -1 1 1
 1 -3 1 1
 2 -3 3 1
End
Element Degree = 1
Triangles = False
Element Divisions 1 = 14 24
Element Divisions 2 = 2 10 2
End
`;
let sif = `Header
  Mesh DB "." "mesh"
End
Simulation
  Coordinate System = Axi Symmetric
  Coordinate Scaling = 0.001
  Simulation Type = Transient
  Timestepping Method = BDF
  BDF Order = 2
  Timestep Sizes(1) = 0.05
  Timestep Intervals(1) = 60
  Steady State Max Iterations = 1
  Max Output Level = 4
End
Solver 1
  Equation = Heat Equation
  Variable = Temperature
  Procedure = "HeatSolve" "HeatSolver"
  Linear System Solver = Direct
  Linear System Direct Method = Umfpack
End
Solver 2
  Exec Solver = After Timestep
  Procedure = "SaveData" "SaveScalars"
  Filename = "peak.dat"
  Variable 1 = Temperature
  Operator 1 = max
  Variable 2 = Temperature
  Operator 2 = int mean
End
Equation 1
  Active Solvers(1) = 1
End
Material 1
  Heat Conductivity = 390
  Density = 8900
  Heat Capacity = 385
End
Material 2
  Heat Conductivity = 0.3
  Density = 1850
  Heat Capacity = 1000
End
Initial Condition 1
  Temperature = 0
End
Body 1
  Equation = 1
  Material = 1
  Initial Condition = 1
End
Body 2
  Equation = 1
  Material = 2
  Initial Condition = 1
End
Body 3
  Equation = 1
  Material = 1
  Initial Condition = 1
End
Boundary Condition 1
  Target Boundaries(1) = 1
  Heat Transfer Coefficient = 10
  External Temperature = 0
End
Boundary Condition 2
  Target Boundaries(1) = 2
  Heat Flux = Real MATC "5.0/(pi*0.0056^2)"
End
`;
let own = elmer_run(#{ sif: sif, grid: grid });
let found = own.scalars["peak.dat"];

// 15 J into 6 J/K have to give 2.5 K in the mean. When they do not, the model is wrong.
let expected = 5.0 * 3.0 / 6.0;
let mean = found["int mean: temperature"];
if (mean - expected).abs() > 0.2 * expected { throw `the mean is ${mean} K and should be ${expected} K`; }
#{ peakK: found["max: temperature"], meanK: mean, messages: own.messages }
```

The answer: 50 K at the part while the board as a whole warms by 2.4 K. So a pulse of seconds is decided by the copper around the part, and not by the size of the board. With half the elements it gives the same 50 K, so the mesh is fine enough.

**The check at the end is the important line.** In the first version of this example the heat went into the whole top side by mistake. Elmer finished without a complaint and gave 20 times the power. Only the balance showed it.

## The input

| Section | Says | Remember |
|---|---|---|
| `Header` | Where the mesh is | `Mesh DB "." "mesh"` for the one from `grid` |
| `Simulation` | Coordinates, steady or transient, steps | `Coordinate Scaling = 0.001` for a mesh in millimetres. Everything else is in metres, kilograms, seconds, kelvin, watts |
| `Solver n` | Which equation, with which method | `Procedure = "file" "name"`. `Linear System Solver = Direct` with `Umfpack` is safe up to some 100 000 nodes in 2D |
| `Equation n` | Which solvers a body takes part in | |
| `Material n` | Properties | A missing one ends the run and is named in the error |
| `Body n` | Joins the material number of the mesh with an equation, a material, a body force, and an initial condition | A body without an equation is not calculated, without a warning |
| `Body Force n` | Sources in a volume | `Heat Source` is for each *kilogram*: watts / (volume · density) |
| `Boundary Condition n` | What happens at an edge | **An edge without one lets nothing through.** That is right for a symmetry and wrong for a surface in air |

| Question | `Procedure` | Variable |
|---|---|---|
| Heat | `"HeatSolve" "HeatSolver"` | `Temperature` |
| Capacitance, field between conductors | `"StatElecSolve" "StatElecSolver"` | `Potential` |
| Direct current | `"StatCurrentSolve" "StatCurrentSolver"` | `Potential` |
| Magnetic field of a coil in 2D | `"MagnetoDynamics2D" "MagnetoDynamics2D"` | `Potential` |
| Bending by heat or force | `"StressSolve" "StressSolver"` | `Displacement` |

**Numbers come back through `SaveScalars`.** It writes a file, and `scalars` in the answer has its last row by name: `max`, `min`, `int mean`, `int`, `boundary int`. Without it you only get a list of files. With `output: "folder"` the files stay in the project, and a solver `"ResultOutputSolve" "ResultOutputSolver"` with `Vtu Format = True` writes a picture for ParaView, for the user.

**The mesh** in `grid` is a table of blocks. `Subcell Limits` are the edges, `Material Structure` names a material number for each block with the *top row first*, `Element Divisions` says how fine. `Boundary Definitions` have a number, then on which side (−1 below, −2 right, −3 above, −4 left, or another material), then of which material. A `file` in place of `sif` runs in its own folder and can use a mesh that another program made.

| Material | Heat conductivity | Density | Heat capacity |
|---|---|---|---|
| Copper | 390 | 8900 | 385 |
| FR4, across the board | 0.3 | 1850 | 1000 |
| FR4, along it | 0.8 | | |
| Aluminium, case alloy | 130 to 200 | 2700 | 900 |
| Solder | 50 to 60 | 7400 | 230 |
| Thermal pad | 1 to 6 | | |

## Before you believe the answer

1. **Balance.** Watts in = watts out at the edges, or joules = heat capacity · mean rise. In electric problems the current at both ends.
2. **Estimate**, by hand, of the main number.
3. **Halve the elements.** When the result moves by more than 2 %, go on.
4. **Read `messages`**, and look whether a linear system converged.
5. **Change one input** in a direction whose effect you know, such as the air. When nothing changes, a boundary has the wrong number.
