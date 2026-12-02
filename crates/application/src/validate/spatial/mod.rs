//! Spatial helpers shared by board validators: a 1 mm cell index, window
//! shortcuts, and outline and point indexes in [`outline`].

mod outline;

pub(crate) use outline::{PointGrid, Segments};

use std::collections::HashMap;

use pcbcraft_domain::geometry::{
    contains, outline_window, window_gap, BoardGeometry, Outline, Point, Source, Window,
};

const CELL_MM: f64 = 1.0;

/// Integer cells of the 1 mm grid that `window` grown by `extra` touches.
pub(crate) fn cells(window: Window, extra: f64) -> Vec<(i32, i32)> {
    let x0 = ((window.x_min - extra) / CELL_MM).floor() as i32;
    let x1 = ((window.x_max + extra) / CELL_MM).floor() as i32;
    let y0 = ((window.y_min - extra) / CELL_MM).floor() as i32;
    let y1 = ((window.y_max + extra) / CELL_MM).floor() as i32;
    let mut out = Vec::with_capacity(((x1 - x0 + 1) * (y1 - y0 + 1)).max(0) as usize);
    for x in x0..=x1 {
        for y in y0..=y1 {
            out.push((x, y));
        }
    }
    out
}

/// Diagonal of a window.
pub(crate) fn span(window: Window) -> f64 {
    (window.x_max - window.x_min).hypot(window.y_max - window.y_min)
}

/// The window of a segment.
pub(crate) fn segment_window(start: Point, end: Point) -> Window {
    Window {
        x_min: start.x.min(end.x),
        x_max: start.x.max(end.x),
        y_min: start.y.min(end.y),
        y_max: start.y.max(end.y),
    }
}

/// A point inside the outline: the window centre when it is inside, else the
/// path start, which lies on the boundary.
pub(crate) fn interior(outline: &Outline) -> Point {
    match outline {
        Outline::Circle { center, .. } => *center,
        Outline::Path(path) => {
            let mid = outline_window(outline).center();
            if contains(outline, mid) {
                mid
            } else {
                path.start
            }
        }
    }
}

/// Bounding box of every Edge.Cuts shape.
pub(crate) fn board_box(board: &BoardGeometry) -> Option<Window> {
    board
        .shapes
        .iter()
        .filter(|shape| shape.source == Source::Edge)
        .map(|shape| outline_window(&shape.occupied))
        .reduce(|so_far, next| Window {
            x_min: so_far.x_min.min(next.x_min),
            y_min: so_far.y_min.min(next.y_min),
            x_max: so_far.x_max.max(next.x_max),
            y_max: so_far.y_max.max(next.y_max),
        })
}

/// Item indices bucketed by 1 mm cell. Items marked large stay out of the
/// cells and are matched by window instead, so a board-sized pour does not
/// fill thousands of buckets.
pub(crate) struct Grid {
    windows: Vec<Window>,
    large: Vec<bool>,
    large_items: Vec<usize>,
    cells: HashMap<(i32, i32), Vec<usize>>,
}

impl Grid {
    pub(crate) fn new(items: impl IntoIterator<Item = (Window, bool)>) -> Self {
        let mut grid = Self {
            windows: Vec::new(),
            large: Vec::new(),
            large_items: Vec::new(),
            cells: HashMap::new(),
        };
        for (index, (window, large)) in items.into_iter().enumerate() {
            grid.windows.push(window);
            grid.large.push(large);
            if large {
                grid.large_items.push(index);
                continue;
            }
            for cell in cells(window, 0.0) {
                grid.cells.entry(cell).or_default().push(index);
            }
        }
        grid
    }

    pub(crate) fn window(&self, index: usize) -> Window {
        self.windows[index]
    }

    pub(crate) fn is_large(&self, index: usize) -> bool {
        self.large[index]
    }

    pub(crate) fn large_items(&self) -> &[usize] {
        &self.large_items
    }

    /// Small items whose cells meet `window` grown by `reach`, sorted and
    /// without repeats. Large items are not included.
    pub(crate) fn near_small(&self, window: Window, reach: f64) -> Vec<usize> {
        let mut near = Vec::new();
        for cell in cells(window, reach) {
            if let Some(list) = self.cells.get(&cell) {
                near.extend(list.iter().copied());
            }
        }
        near.sort_unstable();
        near.dedup();
        near
    }

    /// Every item, small or large, whose window lies within `reach` of `window`.
    pub(crate) fn near(&self, window: Window, reach: f64) -> Vec<usize> {
        let mut near = self.near_small(window, reach);
        near.retain(|&index| window_gap(window, self.windows[index]) <= reach);
        near.extend(
            self.large_items
                .iter()
                .copied()
                .filter(|&index| window_gap(window, self.windows[index]) <= reach),
        );
        near
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_item_is_found_by_window_and_a_far_item_is_not() {
        let small = Window::square(0.5, 0.5, 0.4);
        let far = Window::square(10.5, 10.5, 0.4);
        let pour = Window::square(50.0, 50.0, 100.0);
        let grid = Grid::new([(small, false), (far, false), (pour, true)]);
        let found = grid.near(Window::square(1.2, 0.5, 0.2), 0.5);
        assert_eq!(found, vec![0, 2]);
        assert_eq!(grid.near_small(Window::square(1.2, 0.5, 0.2), 0.5), vec![0]);
        assert!(grid.is_large(2));
    }
}
