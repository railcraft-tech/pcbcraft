// Microbenchmarks for the review. Built by repro.py against the same release libraries.
use pcbcraft_application::geometry::{dump_json, DumpOptions};
use pcbcraft_application::ports::BoardSource;
use pcbcraft_domain::geometry::{PadAt, PieceKind, Point, TrackLayout, TrackPiece};
use pcbcraft_domain::net::direct_connections;
use pcbcraft_kicad::{geometry, net::load_graph, project::resolve, KiCad};
use std::hint::black_box;
use std::path::Path;
use std::time::Instant;

fn measure<T>(label: &str, count: usize, mut run: impl FnMut() -> T) {
    let mut samples = Vec::new();
    for _ in 0..count {
        let start = Instant::now();
        drop(black_box(run()));
        samples.push(start.elapsed().as_secs_f64() * 1e3);
    }
    let raw = samples
        .iter()
        .map(|n| format!("{n:.3}"))
        .collect::<Vec<_>>();
    samples.sort_by(f64::total_cmp);
    println!("{label}\t{:.3}\t{}", samples[count / 2], raw.join(","));
}

// The two pins, total length and one join are fixed. Only segmentation varies.
fn chain(n: usize) -> TrackLayout {
    let point = |i| Point::new(100.0 * i as f64 / n as f64, 0.0);
    let pads = [0, n].map(|i| PadAt {
        net: "SIG".into(),
        reference: if i == 0 { "R1" } else { "R2" }.into(),
        number: "1".into(),
        at: point(i),
        layers: vec!["F.Cu".into()],
        outlines: vec![],
    });
    let pieces = (0..n).map(|i| TrackPiece {
        net: "SIG".into(),
        layer: "F.Cu".into(),
        width: 0.1,
        kind: PieceKind::Segment {
            start: point(i),
            end: point(i + 1),
        },
    });
    TrackLayout {
        pieces: pieces.collect(),
        pads: pads.to_vec(),
        vias: vec![],
    }
}

fn main() {
    println!("phase\tmedian_ms\tsamples_ms");
    for n in [500, 1000, 2000, 4000, 8000] {
        let layout = chain(n);
        let joins = || direct_connections("SIG", &[], &layout);
        assert_eq!(joins().len(), 1);
        measure(&format!("SIG/{n}"), 5, joins);
    }

    let kicad = KiCad::from_env();
    let pro = std::env::args().nth(1).unwrap();
    let path = Path::new(&pro);
    let project = resolve(Some(path), None, None).unwrap();
    assert!(project.net_cache().is_file());
    let board = project.board.as_ref().unwrap();
    let rules = geometry::load_clearance_rules(path, board).unwrap();
    let cached = || geometry::load_cached(&project.cache_dir(), board, &rules).unwrap();
    measure("Jetson/load_cached/disk", 1, cached);
    measure("Jetson/load_cached/memo", 5, cached);
    // These are independent views in the same process, in this order.
    for pass in ["first", "repeat"] {
        let n = if pass == "first" { 1 } else { 5 };
        measure(&format!("Jetson/load/{pass}"), n, || {
            kicad.load(path).unwrap()
        });
        measure(&format!("Jetson/facts/{pass}"), n, || {
            kicad.facts(path).unwrap()
        });
        measure(&format!("Jetson/footprints/{pass}"), n, || {
            kicad.footprints(path).unwrap()
        });
        measure(&format!("Jetson/tracks/{pass}"), n, || {
            kicad.tracks(path).unwrap()
        });
    }
    let graph = || load_graph(&kicad.cli, &project).unwrap();
    let graph_data = graph();
    measure("Jetson/load_graph/hit", 5, graph);
    let layout = kicad.tracks(path).unwrap();
    for name in ["/CSI/CAM0.CSI2_CLK+", "GND"] {
        let net = graph_data.named(name).next().unwrap();
        let joins = || direct_connections(name, &net.pins, &layout);
        let pieces = layout.pieces.iter().filter(|p| p.net == name).count();
        let vias = layout.vias.iter().filter(|p| p.net == name).count();
        println!(
            "# {name} pins={} pieces={pieces} vias={vias} joins={}",
            net.pins.len(),
            joins().len()
        );
        measure(&format!("Jetson/direct_connections/{name}"), 3, joins);
    }

    let cm = std::env::args().nth(2).unwrap();
    let cm = resolve(Some(Path::new(&cm)), None, None).unwrap();
    let path = cm.board.as_ref().unwrap();
    let rules = geometry::load_clearance_rules(cm.pro.as_ref().unwrap(), path).unwrap();
    let loaded = geometry::load_cached(&cm.cache_dir(), path, &rules).unwrap();
    let value = || dump_json(&loaded, None, &DumpOptions::default()).unwrap();
    let data = value();
    let compact = || serde_json::to_string(&data).unwrap();
    let pretty = || serde_json::to_string_pretty(&data).unwrap();
    println!(
        "# CM5 JSON bytes before LF compact={} pretty={}",
        compact().len(),
        pretty().len()
    );
    measure("CM5/dump_json+drop", 5, value);
    measure("CM5/pretty+drop", 5, pretty);
    measure("CM5/compact+drop", 5, compact);
}
