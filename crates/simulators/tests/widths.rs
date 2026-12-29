//! The eight kinds of line against the answers of JLCPCB's calculator. Run with
//! `make test-fields`.

use std::time::Duration;

use pcbcraft_application::field::FieldCalculator;
use pcbcraft_application::ports::{ImpedanceCalculator, LineQuestion};
use pcbcraft_domain::stackup::{Line, Side, Track};
use pcbcraft_simulators::Elmer;

/// Copper of the page: 1.6 mil outside, and 0.6 mil inside.
const OUTER: f64 = 0.0406;
const INNER: f64 = 0.0152;

fn line(track: (f64, Option<f64>, Option<f64>), base: f64, cover: Option<f64>, er: f64) -> Line {
    let (width, gap, ground_gap) = track;
    let side = |mm, plane| Side {
        mm,
        epsilon: er,
        plane,
    };
    Line {
        layer: usize::from(cover.is_some()),
        track: Track {
            width,
            gap,
            ground_gap,
        },
        copper_mm: if cover.is_some() { INNER } else { OUTER },
        base: side(base, 2),
        cover: cover.map(|mm| side(mm, 0)),
    }
}

fn ask(lines: &[(Line, f64)], limit: f64) {
    let dir = std::env::temp_dir().join(format!("pcbcraft-widths-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let elmer = Elmer::from_env(dir.clone(), None);
    let own = FieldCalculator {
        solver: &elmer,
        left: &|| Duration::from_secs(60),
    };
    let mut wrong = Vec::new();
    for (line, wanted) in lines {
        let question = LineQuestion {
            line: *line,
            ohms: None,
        };
        let found = own.solve(&[question]).unwrap().remove(0).unwrap();
        let off = found.ohms / wanted - 1.0;
        println!("{:.2} Ω, not {wanted}: {:+.1} %", found.ohms, 100.0 * off);
        if off.abs() > limit {
            wrong.push((*line, found.ohms, *wanted));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
#[ignore = "needs elmer"]
fn elmer_agrees_with_the_calculator_of_jlcpcb() {
    // The way up to the plane counts from the foot of the track there.
    let cover = Some(0.55 - INNER);
    ask(
        &[
            (line((0.35, None, None), 0.2104, None, 4.3), 50.476),
            (line((0.35, None, None), 0.2104, None, 4.4), 49.995),
            (line((0.16, None, None), 0.0994, None, 4.1), 49.521),
            (line((0.24, Some(0.15), None), 0.2104, None, 4.3), 90.786),
            (line((0.14, Some(0.15), None), 0.0994, None, 4.1), 90.385),
            (line((0.28, None, Some(0.15)), 0.2104, None, 4.3), 49.009),
            (line((0.27, Some(0.15), Some(0.15)), 1.5, None, 4.3), 91.528),
            (line((0.13, None, None), 0.11, cover, 4.3), 51.767),
            (line((0.12, Some(0.15), None), 0.11, cover, 4.3), 92.154),
        ],
        0.02,
    );
}
