use super::*;
use crate::geometry::{contains, distance, polygon, rectangle, round_rect, Curve, PathOutline};

const TABS: Wishes = Wishes {
    rows: 2,
    columns: 3,
    cut: Cut::Tabs,
    gap_mm: 2.0,
    rails: Rails::Frame,
    rail_mm: 5.0,
    tab_mm: 5.0,
    marks: true,
};

fn point(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// A board of 30 x 20 mm at 100, 50 with round corners.
fn board() -> Edges {
    let hole = Outline::Circle {
        center: point(105.0, 55.0),
        radius: 1.6,
    };
    Edges {
        outline: round_rect(point(115.0, 60.0), 30.0, 20.0, 2.0, 0.0),
        cutouts: vec![hole],
    }
}

fn places(level: &[f64], upright: &[f64]) -> Places {
    Places {
        level: level.to_vec(),
        upright: upright.to_vec(),
    }
}

fn build(edges: &Edges, wishes: Wishes, places: &Places) -> Result<Panel, PanelError> {
    let layout = Layout::new(&edges.outline, wishes)?;
    Panel::build(&layout, edges, places, 0.3)
}

/// The pieces as closed outlines. Every end has to meet exactly one other.
fn loops(pieces: &[Piece]) -> Vec<Outline> {
    let mut left = pieces.to_vec();
    let mut found = Vec::new();
    while let Some(first) = left.pop() {
        let (start, mut at) = (first.from, first.to);
        let curve = |to, mid: Option<Point>| match mid {
            Some(mid) => Curve::Arc { to, mid },
            None => Curve::Line { to },
        };
        let mut segments = vec![curve(first.to, first.mid)];
        while distance(at, start) > 1e-6 {
            let meets = |own: &Piece| distance(own.from, at).min(distance(own.to, at)) < 1e-6;
            assert_eq!(left.iter().filter(|own| meets(own)).count(), 1, "at {at:?}");
            let next = left.swap_remove(left.iter().position(meets).unwrap());
            at = if distance(next.from, at) < 1e-6 {
                next.to
            } else {
                next.from
            };
            segments.push(curve(at, next.mid));
        }
        found.push(Outline::Path(PathOutline { start, segments }));
    }
    found
}

/// Whether there is board at a point, and not a slot or a hole.
fn is_board(loops: &[Outline], at: Point) -> bool {
    loops.iter().filter(|own| contains(own, at)).count() % 2 == 1
}

#[test]
fn a_frame_holds_all_copies_and_every_slot_is_closed() {
    let panel = build(&board(), TABS, &places(&[115.0], &[60.0])).unwrap();
    let window = panel.window;
    // 3 x 30 + 4 x 2 + 2 x 5, and 2 x 20 + 3 x 2 + 2 x 5.
    assert!((window.width() - 108.0).abs() < 1e-9 && (window.height() - 56.0).abs() < 1e-9);
    let loops = loops(&panel.edges);
    // The outside, 6 holes, and the slots that 17 tabs leave: at each of the
    // 12 crossings of the gaps one.
    assert_eq!(panel.tabs.len(), 17);
    assert_eq!(loops.len(), 1 + 6 + 12);
    for tab in &panel.tabs {
        assert!(is_board(&loops, tab.at), "{tab:?}");
        let aside = if tab.side.is_level() {
            point(tab.at.x + 2.6, tab.at.y)
        } else {
            point(tab.at.x, tab.at.y + 2.6)
        };
        assert!(!is_board(&loops, aside), "{tab:?}");
    }
    for copy in &panel.copies {
        assert!(is_board(&loops, point(115.0 + copy.by.x, 60.0 + copy.by.y)));
        assert!(!is_board(
            &loops,
            point(105.0 + copy.by.x, 55.0 + copy.by.y)
        ));
    }
    assert!(is_board(&loops, point(window.x_min + 2.5, 60.0)));
    assert_eq!(panel.copies[4].by, point(32.0, 22.0));
    assert_eq!(panel.copies[4].name(panel.names), "B5");
}

#[test]
fn holes_are_at_the_boards_and_not_at_the_rails() {
    let panel = build(&board(), TABS, &places(&[115.0], &[60.0])).unwrap();
    let rows: Vec<usize> = panel.tabs.iter().map(|tab| tab.bites.len()).collect();
    // 7 tabs are between two boards.
    assert_eq!(rows.iter().filter(|rows| **rows == 2).count(), 7);
    let first = panel.tabs.iter().find(|tab| tab.copy == 0).unwrap();
    assert_eq!((first.side, first.bites.len()), (Side::Top, 1));
    let row = &first.bites[0];
    assert_eq!(row.len(), 5);
    let mut across: Vec<f64> = row.iter().map(|hole| hole.x).collect();
    across.sort_by(f64::total_cmp);
    for (index, x) in across.iter().enumerate() {
        assert!((x - (113.0 + index as f64)).abs() < 1e-9, "{across:?}");
        // Half in the board, whose edge is at 50.
        assert!((row[index].y - 50.0).abs() < 1e-9);
    }
    let layout = Layout::new(&board().outline, TABS).unwrap();
    let away = Panel::build(&layout, &board(), &places(&[115.0], &[]), 0.1).unwrap();
    let highest = away.tabs[0].bites[0][0].y;
    assert!((highest - 49.8).abs() < 1e-9, "{highest}");
}

#[test]
fn every_kind_of_rails_closes() {
    for (rails, rows, columns) in [
        (Rails::Frame, 1, 1),
        (Rails::TopBottom, 1, 4),
        (Rails::TopBottom, 3, 2),
        (Rails::LeftRight, 2, 2),
        (Rails::None, 2, 2),
    ] {
        let wishes = Wishes {
            rails,
            rows,
            columns,
            ..TABS
        };
        let panel = build(&board(), wishes, &places(&[108.0, 122.0], &[60.0])).unwrap();
        let loops = loops(&panel.edges);
        let tabs = panel.tabs.iter();
        assert!(
            tabs.clone().all(|tab| is_board(&loops, tab.at)),
            "{rails:?}"
        );
        let middles = panel.copies.iter().map(|copy| copy.by);
        for by in middles {
            assert!(is_board(&loops, point(115.0 + by.x, 60.0 + by.y)));
        }
    }
}

#[test]
fn a_panel_that_falls_apart_is_refused() {
    let only_upright = places(&[], &[60.0]);
    let wishes = Wishes {
        rails: Rails::TopBottom,
        ..TABS
    };
    // Two rows and two rails, and nothing between them.
    assert_eq!(
        build(&board(), wishes, &only_upright),
        Err(PanelError::Loose(4))
    );
    assert!(build(&board(), TABS, &only_upright).is_ok());
}

#[test]
fn a_round_board_keeps_its_arcs() {
    let round = Edges {
        outline: Outline::Circle {
            center: point(0.0, 0.0),
            radius: 15.0,
        },
        cutouts: Vec::new(),
    };
    let panel = build(&round, TABS, &places(&[0.0], &[0.0])).unwrap();
    let loops = loops(&panel.edges);
    assert!(panel.tabs.iter().all(|tab| is_board(&loops, tab.at)));
    let arcs = panel.edges.iter().filter(|piece| piece.mid.is_some());
    // At least four for each board, one for each corner of the frame.
    assert!(arcs.count() >= 6 * 4 + 4);
    for hole in &panel.tabs[0].bites[0] {
        assert!((distance(*hole, point(0.0, 0.0)) - 15.0).abs() < 0.01);
    }
    // Beside the middle the edge slopes too much.
    let error = build(&round, TABS, &places(&[9.0], &[0.0])).unwrap_err();
    assert!(error.to_string().contains("notch or a corner"), "{error}");
}

#[test]
fn a_notch_below_a_tab_is_refused() {
    let corners = [
        (0.0, 0.0),
        (40.0, 0.0),
        (40.0, 20.0),
        (22.0, 20.0),
        (22.0, 12.0),
        (18.0, 12.0),
        (18.0, 20.0),
        (0.0, 20.0),
    ]
    .map(|(x, y)| point(x, y));
    let notched = Edges {
        outline: crate::geometry::polygon(&corners),
        cutouts: Vec::new(),
    };
    let on = |x: f64| build(&notched, TABS, &places(&[x], &[10.0]));
    for x in [20.0, 17.0, 38.0] {
        assert!(matches!(on(x), Err(PanelError::NoFoot { .. })), "{x}");
    }
    loops(&on(10.0).unwrap().edges);
    let two = build(&notched, TABS, &places(&[8.0, 11.0], &[10.0]));
    assert_eq!(two, Err(PanelError::TabsMeet));
}

#[test]
fn v_cuts_go_through_the_whole_panel() {
    let square = Edges {
        outline: rectangle(point(20.0, 10.0), 40.0, 20.0),
        cutouts: Vec::new(),
    };
    let wishes = Wishes {
        rows: 3,
        columns: 2,
        cut: Cut::VCut,
        rails: Rails::TopBottom,
        ..TABS
    };
    let panel = build(&square, wishes, &Places::default()).unwrap();
    let window = panel.window;
    assert_eq!((window.width(), window.height()), (80.0, 70.0));
    let level: Vec<f64> = panel.v_cuts.iter().map(|cut| cut.0.y).collect();
    assert_eq!(level[..4], [0.0, 20.0, 40.0, 60.0]);
    assert_eq!(panel.v_cuts.len(), 5);
    assert_eq!(panel.v_cuts[4], (point(40.0, -5.0), point(40.0, 65.0)));
    assert_eq!(loops(&panel.edges).len(), 1);
    let error = build(&board(), wishes, &Places::default()).unwrap_err();
    assert_eq!(error, PanelError::NoRectangle("has round corners or sides"));
}

#[test]
fn marks_are_in_the_rails() {
    let layout = |wishes| Layout::new(&board().outline, wishes).unwrap();
    for rails in [Rails::Frame, Rails::TopBottom, Rails::LeftRight] {
        let own = layout(Wishes { rails, ..TABS });
        let (marks, holes) = (own.fiducials(), own.tooling());
        assert_eq!((marks.len(), holes.len()), (3, 4), "{rails:?}");
        for at in marks {
            let edge = [
                at.x - own.window.x_min,
                own.window.x_max - at.x,
                at.y - own.window.y_min,
                own.window.y_max - at.y,
            ];
            let nearest = edge.into_iter().fold(f64::MAX, f64::min);
            assert!((nearest - 3.85).abs() < 1e-9, "{edge:?}");
        }
    }
    let narrow = layout(Wishes {
        rail_mm: 4.0,
        ..TABS
    });
    assert!(narrow.fiducials().is_empty() && narrow.tooling().len() == 4);
    let plain = layout(Wishes {
        marks: false,
        ..TABS
    });
    assert!(plain.fiducials().is_empty() && plain.tooling().is_empty());
}

#[test]
fn what_makes_no_panel_is_refused() {
    let new = |wishes| Layout::new(&board().outline, wishes).unwrap_err();
    let none = Wishes { rows: 0, ..TABS };
    assert_eq!(new(none), PanelError::TooFew);
    let one = Wishes {
        rows: 1,
        columns: 1,
        rails: Rails::None,
        ..TABS
    };
    assert_eq!(new(one), PanelError::TooFew);
    let many = Wishes { rows: 500, ..TABS };
    assert_eq!(new(many), PanelError::TooMany(1500));
    let flat = Wishes {
        gap_mm: 0.0,
        ..TABS
    };
    assert_eq!(new(flat), PanelError::BadLength("the gap"));
    let narrow = Wishes {
        tab_mm: 1.0,
        ..TABS
    };
    assert!(matches!(new(narrow), PanelError::NarrowTab { .. }));
}

#[test]
fn a_tab_beside_a_wall_or_across_another_one_is_refused() {
    let corners = [
        (0.0, 0.0),
        (60.0, 0.0),
        (60.0, 20.0),
        (30.0, 20.0),
        (30.0, 40.0),
        (0.0, 40.0),
    ];
    let edges = Edges {
        outline: polygon(&corners.map(|(x, y)| point(x, y))),
        cutouts: Vec::new(),
    };
    let one = Wishes {
        rows: 1,
        columns: 1,
        ..TABS
    };
    // From 30.2 to 35.2 the cutter would have to go through the upright edge.
    let beside = build(&edges, one, &places(&[32.7], &[]));
    assert!(
        matches!(beside, Err(PanelError::NoFoot { .. })),
        "{beside:?}"
    );
    assert!(build(&edges, one, &places(&[34.0], &[])).is_ok());
    // One goes down from y = 20 and the other to the right from x = 30.
    let across = build(&edges, one, &places(&[45.0], &[30.0]));
    assert_eq!(across, Err(PanelError::TabsMeet));
    assert!(build(&edges, one, &places(&[45.0], &[10.0])).is_ok());
}
