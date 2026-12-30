//! Line charts: panels under each other over one axis.

use std::collections::HashMap;

use anyhow::{anyhow, Result};
use pcbcraft_domain::chart::{labelled, Axis, Chart, Course, Level, Line, Panel};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, StrokeDash,
    Transform,
};

use crate::text::{measure, text_path};

type Rgb = [u8; 3];

const SURFACE: Rgb = [255, 255, 255];
const INK: Rgb = [0x19, 0x19, 0x19];
const QUIET_INK: Rgb = [0x66, 0x66, 0x66];
const GRID: Rgb = [0xe4, 0xe4, 0xe4];
/// In an order in which neighbours stay apart for the colour-blind.
const LINES: [Rgb; pcbcraft_domain::chart::MOST_LINES] = [
    [0x25, 0x7d, 0xe0],
    [0xf4, 0x72, 0x30],
    [0x00, 0xb8, 0x94],
    [0xf2, 0xa6, 0x00],
    [0xee, 0x7f, 0xac],
    [0x00, 0x8a, 0x17],
    [0x6a, 0x4c, 0xe2],
    [0xec, 0x46, 0x47],
];

const WIDTH: f32 = 1200.0;
/// Of the part of a panel that the lines are in.
const PLOT_HEIGHT: f32 = 330.0;
const EDGE: f32 = 24.0;
const TITLE: f32 = 24.0;
const TEXT: f32 = 18.0;
/// From one baseline to the next.
const LEADING: f32 = 26.0;
const GAP: f32 = 10.0;
const LINE: f32 = 2.5;
const DOT: f32 = 5.0;
/// The names at the right take at most this much.
const MOST_MARGIN: f32 = 300.0;

pub fn chart_png(chart: &Chart) -> Result<Vec<u8>> {
    chart.check()?;
    let margins = Margins::of(chart);
    let mut sheet = Sheet::new(margins.height)?;
    let mut top = EDGE;
    if let Some(title) = &chart.title {
        let title = fitting(title, TITLE, WIDTH - 2.0 * EDGE);
        sheet.text(&title, TITLE, EDGE, top + TITLE, INK);
        top += TITLE + 2.0 * GAP;
    }
    let (from, to) = chart.ends();
    let across = Axis::exactly(from, to, chart.scale, &chart.unit);
    let mut colour = 0;
    for (panel, axis) in chart.panels.iter().zip(&margins.axes) {
        top += legend(&mut sheet, panel, axis, colour, top) + GAP;
        let area = Area {
            left: margins.left,
            right: WIDTH - margins.right,
            top,
            bottom: top + PLOT_HEIGHT,
            across: &across,
            up: axis,
        };
        draw_panel(&mut sheet, panel, &area, colour);
        colour += panel.lines.len();
        top = area.bottom + LEADING + GAP;
    }
    let name = with_unit(&chart.across, &across.unit);
    let middle = (margins.left + WIDTH - margins.right - measure(&name, TEXT).width) / 2.0;
    sheet.text(&name, TEXT, middle, top + TEXT, QUIET_INK);
    encode(&sheet.0)
}

/// Lines on white have few colours, also with their soft edges, so a palette
/// loses nothing and takes a sixth of the bytes.
fn encode(sheet: &Pixmap) -> Result<Vec<u8>> {
    let mut palette = Vec::new();
    let mut known: HashMap<Rgb, usize> = HashMap::new();
    let mut places = Vec::with_capacity(sheet.pixels().len());
    // The sheet is opaque.
    let pixels = sheet.pixels().iter();
    let colours = pixels.map(|own| [own.red(), own.green(), own.blue()]);
    for colour in colours.clone() {
        let place = *known.entry(colour).or_insert_with(|| {
            palette.extend(colour);
            palette.len() / 3 - 1
        });
        places.push(place as u8);
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, sheet.width(), sheet.height());
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Best);
    encoder.set_filter(png::FilterType::NoFilter);
    if known.len() <= 256 {
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_palette(palette);
    } else {
        encoder.set_color(png::ColorType::Rgb);
        places = colours.flatten().collect();
    }
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&places)?;
    drop(writer);
    Ok(bytes)
}

fn with_unit(name: &str, unit: &str) -> String {
    match unit {
        "" => name.to_string(),
        _ => format!("{name}, {unit}"),
    }
}

struct Margins {
    axes: Vec<Axis>,
    left: f32,
    right: f32,
    height: u32,
}

impl Margins {
    /// Room for each number at the left and each name at the right.
    fn of(chart: &Chart) -> Self {
        let axes: Vec<Axis> = chart.panels.iter().map(Panel::axis).collect();
        let widest = |texts: &mut dyn Iterator<Item = f32>| texts.fold(0.0, f32::max);
        let ticks = axes.iter().flat_map(|axis| &axis.ticks);
        let left = widest(&mut ticks.map(|tick| measure(&tick.text, TEXT).width));
        let names = chart.panels.iter().flat_map(names_at_the_end);
        let right = widest(&mut names.map(|name| measure(&name, TEXT).width));
        let mut height = 2.0 * EDGE + LEADING;
        if chart.title.is_some() {
            height += TITLE + 2.0 * GAP;
        }
        for (panel, axis) in chart.panels.iter().zip(&axes) {
            let rows = legend_rows(panel, axis).1 as f32 + 1.0;
            height += rows * LEADING + GAP + PLOT_HEIGHT + LEADING + GAP;
        }
        Self {
            left: EDGE + left + GAP,
            // The last number of the axis across is wider than its place.
            right: EDGE + GAP + right.clamp(GAP, MOST_MARGIN),
            height: height.ceil() as u32,
            axes,
        }
    }
}

fn names_at_the_end(panel: &Panel) -> Vec<String> {
    // One line is named above the panel already.
    let is_named = |_: &&Line| panel.lines.len() > 1;
    let lines = panel.lines.iter().filter(is_named);
    let lines = lines.map(|line| line.name.clone());
    let levels = panel.levels.iter();
    lines
        .chain(levels.map(|own| format!("{}{}", own.name, height(own, &panel.unit))))
        .collect()
}

/// What stands behind the name of a level: its value, when it has only one.
fn height(level: &Level, unit: &str) -> String {
    match level.course {
        Course::Flat(value) => format!(" {}", labelled(value, unit)),
        Course::Pieces(_) => String::new(),
    }
}

/// `text`, or as much of it as fits.
fn fitting(text: &str, size: f32, width: f32) -> String {
    if measure(text, size).width <= width {
        return text.to_string();
    }
    let mut kept: String = text.to_string();
    while kept.pop().is_some() {
        let short = format!("{}…", kept.trim_end());
        if measure(&short, size).width <= width {
            return short;
        }
    }
    String::new()
}

const KEY: f32 = 28.0;

/// Where each line stands in the legend, as (left, row), and the last row. The
/// row 0 begins after the name of the panel.
fn legend_rows(panel: &Panel, axis: &Axis) -> (Vec<(f32, usize)>, usize) {
    let mut x = EDGE + measure(&with_unit(&panel.name, &axis.unit), TEXT).width + 3.0 * GAP;
    let mut row = 0;
    let places = panel.lines.iter().map(|line| {
        let width = KEY + GAP + measure(&legend_name(line), TEXT).width;
        if x + width > WIDTH - EDGE && x > EDGE {
            (x, row) = (EDGE, row + 1);
        }
        let place = (x, row);
        x += width + 3.0 * GAP;
        place
    });
    (places.collect(), row)
}

fn legend_name(line: &Line) -> String {
    fitting(&line.name, TEXT, WIDTH - 2.0 * EDGE - KEY - GAP)
}

/// The name of the panel and of its lines. Returns the height that it takes.
fn legend(sheet: &mut Sheet, panel: &Panel, axis: &Axis, colour: usize, top: f32) -> f32 {
    let baseline = |row: usize| top + row as f32 * LEADING + TEXT;
    let name = with_unit(&panel.name, &axis.unit);
    sheet.text(&name, TEXT, EDGE, baseline(0), QUIET_INK);
    let (places, last) = legend_rows(panel, axis);
    for (index, (line, (x, row))) in panel.lines.iter().zip(places).enumerate() {
        let y = baseline(row) - TEXT * 0.35;
        let key = path(&[(x, y), (x + KEY, y)]);
        sheet.stroke(key, LINES[colour + index], 2.0 * LINE, None);
        let left = x + KEY + GAP;
        sheet.text(&legend_name(line), TEXT, left, baseline(row), INK);
    }
    (last as f32 + 1.0) * LEADING
}

/// Where a panel is, and what its places mean.
struct Area<'a> {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    across: &'a Axis,
    up: &'a Axis,
}

impl Area<'_> {
    fn x(&self, value: f64) -> f32 {
        self.left + self.across.share(value) as f32 * (self.right - self.left)
    }

    fn y(&self, value: f64) -> f32 {
        self.bottom - self.up.share(value) as f32 * (self.bottom - self.top)
    }

    fn places(&self, points: &[(f64, f64)]) -> Vec<(f32, f32)> {
        let points = points.iter();
        points.map(|(x, y)| (self.x(*x), self.y(*y))).collect()
    }

    /// The straight and bent pieces of a level.
    fn pieces(&self, level: &Level) -> Vec<Vec<(f32, f32)>> {
        match &level.course {
            Course::Flat(value) => {
                let y = self.y(*value);
                vec![vec![(self.left, y), (self.right, y)]]
            }
            Course::Pieces(pieces) => pieces.iter().map(|own| self.places(own)).collect(),
        }
    }
}

fn draw_panel(sheet: &mut Sheet, panel: &Panel, area: &Area, colour: usize) {
    for tick in &area.up.ticks {
        let y = area.y(tick.value).round() + 0.5;
        sheet.stroke(path(&[(area.left, y), (area.right, y)]), GRID, 1.0, None);
        let size = measure(&tick.text, TEXT);
        let left = area.left - GAP - size.width;
        sheet.text(&tick.text, TEXT, left, y + TEXT * 0.35, QUIET_INK);
    }
    let mut free = f32::NEG_INFINITY;
    for tick in &area.across.ticks {
        let x = area.x(tick.value).round() + 0.5;
        sheet.stroke(path(&[(x, area.top), (x, area.bottom)]), GRID, 1.0, None);
        let width = measure(&tick.text, TEXT).width;
        let left = x - width / 2.0;
        // On a logarithmic axis the numbers may come close to each other.
        if left > free {
            sheet.text(&tick.text, TEXT, left, area.bottom + TEXT + 6.0, QUIET_INK);
            free = left + width + GAP;
        }
    }
    let margin = WIDTH - EDGE - area.right - GAP;
    let mut taken = Vec::new();
    for level in &panel.levels {
        let pieces = area.pieces(level);
        for own in &pieces {
            sheet.stroke(path(own), QUIET_INK, 1.5, Some((6.0, 4.0)));
        }
        let height = height(level, &panel.unit);
        let room = margin - measure(&height, TEXT).width;
        let name = format!("{}{height}", fitting(&level.name, TEXT, room));
        if let Some((_, y)) = pieces.last().and_then(|own| own.last()) {
            sheet.beside(&name, area, *y, &mut taken);
        }
    }
    for (index, line) in panel.lines.iter().enumerate() {
        let points = area.places(&line.points);
        sheet.stroke(path(&points), LINES[colour + index], LINE, None);
    }
    // One line is named above already, and lines that end together only there.
    let ends = panel.lines.iter().map(|line| {
        let (x, y) = line.points[line.points.len() - 1];
        (line, area.x(x), area.y(y))
    });
    let ends: Vec<_> = ends.collect();
    for (index, (line, x, y)) in ends.iter().enumerate() {
        let mut others = ends.iter().enumerate().filter(|(other, _)| *other != index);
        let is_alone = !others.any(|(_, end)| is_near(end.2, *y));
        if ends.len() > 1 && is_alone && *x > area.right - 1.0 {
            sheet.beside(&fitting(&line.name, TEXT, margin), area, *y, &mut taken);
        }
    }
    let mut taken = Taken::of(panel, area);
    for (index, line) in panel.lines.iter().enumerate() {
        for (is_top, peak) in peaks(line, area.up) {
            sheet.peak(peak, is_top, panel, area, LINES[colour + index], &mut taken);
        }
    }
}

/// What a label should not lie on.
struct Taken {
    labels: Vec<Rect>,
    lines: Vec<[(f32, f32); 2]>,
}

impl Taken {
    fn of(panel: &Panel, area: &Area) -> Self {
        let lines = panel.lines.iter().map(|line| area.places(&line.points));
        let levels = panel.levels.iter().flat_map(|level| area.pieces(level));
        let steps = |own: Vec<(f32, f32)>| {
            let steps = own.windows(2).map(|step| [step[0], step[1]]);
            steps.collect::<Vec<_>>()
        };
        Self {
            labels: Vec::new(),
            lines: lines.chain(levels).flat_map(steps).collect(),
        }
    }

    fn has_line_in(&self, place: &Rect) -> bool {
        self.lines.iter().any(|line| crosses(*line, place))
    }
}

/// Whether some of a straight line lies in a rectangle.
fn crosses([from, to]: [(f32, f32); 2], place: &Rect) -> bool {
    let (mut first, mut last) = (0.0f32, 1.0f32);
    for (start, end, low, high) in [
        (from.0, to.0, place.left(), place.right()),
        (from.1, to.1, place.top(), place.bottom()),
    ] {
        let way = end - start;
        if way == 0.0 {
            if start < low || start > high {
                return false;
            }
            continue;
        }
        let (one, other) = ((low - start) / way, (high - start) / way);
        first = first.max(one.min(other));
        last = last.min(one.max(other));
    }
    first <= last
}

/// Names closer to each other than this cannot be read.
fn is_near(one: f32, other: f32) -> bool {
    (one - other).abs() < TEXT * 1.15
}

/// The highest and the lowest point of a line, unless it begins or ends there,
/// and whether it is the highest.
fn peaks(line: &Line, axis: &Axis) -> Vec<(bool, (f64, f64))> {
    let share = |point: &(f64, f64)| axis.share(point.1);
    let ends = [&line.points[0], &line.points[line.points.len() - 1]].map(share);
    let by_height = |a: &&(f64, f64), b: &&(f64, f64)| a.1.total_cmp(&b.1);
    let highest = line.points.iter().max_by(by_height);
    let highest = highest.filter(|own| share(own) - ends[0].max(ends[1]) > 0.03);
    let lowest = line.points.iter().min_by(by_height);
    let lowest = lowest.filter(|own| ends[0].min(ends[1]) - share(own) > 0.03);
    let highest = highest.map(|own| (true, *own));
    highest
        .into_iter()
        .chain(lowest.map(|own| (false, *own)))
        .collect()
}

struct Sheet(Pixmap);

impl Sheet {
    fn new(height: u32) -> Result<Self> {
        let pixmap = Pixmap::new(WIDTH as u32, height);
        let mut pixmap = pixmap.ok_or_else(|| anyhow!("cannot allocate a chart"))?;
        let [r, g, b] = SURFACE;
        pixmap.fill(Color::from_rgba8(r, g, b, 255));
        Ok(Self(pixmap))
    }

    fn fill(&mut self, path: Option<Path>, colour: Rgb) {
        if let Some(path) = path {
            let (paint, rule) = (paint(colour), FillRule::Winding);
            self.0
                .fill_path(&path, &paint, rule, Transform::identity(), None);
        }
    }

    fn stroke(&mut self, path: Option<Path>, colour: Rgb, width: f32, dash: Option<(f32, f32)>) {
        let Some(path) = path else {
            return;
        };
        let stroke = Stroke {
            width,
            line_cap: if dash.is_some() {
                LineCap::Butt
            } else {
                LineCap::Round
            },
            line_join: LineJoin::Round,
            dash: dash.and_then(|(on, off)| StrokeDash::new(vec![on, off], 0.0)),
            ..Stroke::default()
        };
        self.0
            .stroke_path(&path, &paint(colour), &stroke, Transform::identity(), None);
    }

    fn text(&mut self, text: &str, size: f32, left: f32, baseline: f32, colour: Rgb) {
        self.fill(text_path(text, size, left, baseline), colour);
    }

    /// A name right of a line's end, unless another one is there already: the
    /// legend has it too.
    fn beside(&mut self, name: &str, area: &Area, y: f32, taken: &mut Vec<f32>) {
        if taken.iter().any(|own| is_near(*own, y)) {
            return;
        }
        taken.push(y);
        self.text(name, TEXT, area.right + GAP, y + TEXT * 0.35, INK);
    }

    /// A dot with its value, where it lies on no line if there is such a place.
    fn peak(
        &mut self,
        (x, value): (f64, f64),
        is_top: bool,
        panel: &Panel,
        area: &Area,
        colour: Rgb,
        taken: &mut Taken,
    ) {
        let (x, y) = (area.x(x), area.y(value));
        self.fill(PathBuilder::from_circle(x, y, DOT + 2.0), SURFACE);
        self.fill(PathBuilder::from_circle(x, y, DOT), colour);
        let text = labelled(value, &panel.unit);
        let (width, height) = (measure(&text, TEXT).width, TEXT * 1.2);
        let (away, half) = (DOT + 4.0, height / 2.0);
        let (above, below) = (y - away - height, y + away);
        let (outside, inside) = if is_top {
            (above, below)
        } else {
            (below, above)
        };
        let places = [
            (x - width / 2.0, outside),
            (x + away + 4.0, y - half),
            (x - away - 4.0 - width, y - half),
            (x - width / 2.0, inside),
        ];
        let places = places.into_iter().filter_map(|(left, top)| {
            let left = left.clamp(area.left + 2.0, area.right - width - 2.0);
            Rect::from_xywh(left, top, width, height)
        });
        let is_free = |place: &Rect| {
            place.top() >= area.top
                && place.bottom() <= area.bottom
                && taken.labels.iter().all(|own| !overlap(own, place))
        };
        let places: Vec<Rect> = places.filter(is_free).collect();
        let clear = places.iter().find(|place| !taken.has_line_in(place));
        let Some(place) = clear.or(places.first()).copied() else {
            return;
        };
        taken.labels.push(place);
        self.fill(Some(PathBuilder::from_rect(place)), SURFACE);
        let baseline = place.top() + TEXT * 0.95;
        self.text(&text, TEXT, place.left(), baseline, INK);
    }
}

fn overlap(one: &Rect, other: &Rect) -> bool {
    one.left() < other.right()
        && other.left() < one.right()
        && one.top() < other.bottom()
        && other.top() < one.bottom()
}

fn paint([r, g, b]: Rgb) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, 255);
    paint.anti_alias = true;
    paint
}

fn path(points: &[(f32, f32)]) -> Option<Path> {
    let (first, rest) = points.split_first()?;
    let mut path = PathBuilder::new();
    path.move_to(first.0, first.1);
    for (x, y) in rest {
        path.line_to(*x, *y);
    }
    path.finish()
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::chart::Scale;

    use super::*;

    fn line(name: &str, value: impl Fn(f64) -> f64) -> Line {
        let points = (0..=500).map(|index| f64::from(index) * 4e-7);
        Line {
            name: name.into(),
            points: points.map(|time| (time, value(time))).collect(),
        }
    }

    fn chart() -> Chart {
        let ring = |time: f64| (-time / 3e-5).exp() * (time * 2.5e5).cos();
        Chart {
            title: Some("A cable of 1 m".into()),
            across: "Time".into(),
            unit: "s".into(),
            scale: Scale::Linear,
            panels: vec![
                Panel {
                    name: "Voltage".into(),
                    unit: "V".into(),
                    scale: Scale::Linear,
                    lines: vec![
                        line("VIN", |time| 20.0 * (1.0 - ring(time))),
                        line("source", |_| 20.0),
                    ],
                    levels: vec![Level::flat("converter", 36.0)],
                },
                Panel {
                    name: "Current".into(),
                    unit: "A".into(),
                    scale: Scale::Linear,
                    lines: vec![line("I(cable)", |time| 0.02 * ring(time + 6e-6))],
                    levels: Vec::new(),
                },
            ],
        }
    }

    fn has(png: &[u8], colour: Rgb) -> bool {
        let pixmap = Pixmap::decode_png(png).unwrap();
        let mut pixels = pixmap.pixels().iter();
        pixels.any(|own| [own.red(), own.green(), own.blue()] == colour)
    }

    #[test]
    fn each_line_has_its_own_colour() {
        let png = chart_png(&chart()).unwrap();
        if let Ok(path) = std::env::var("CHART_OUT") {
            std::fs::write(path, &png).unwrap();
        }
        // The current is another thing than the first voltage, so it goes on.
        assert!(LINES[..3].iter().all(|colour| has(&png, *colour)));
        assert!(!has(&png, LINES[3]));
        assert_eq!(crate::png_size(&png).unwrap().0, WIDTH as u32);
        assert!(png.len() < 50_000, "{}", png.len());
    }

    #[test]
    fn a_picture_with_many_colours_keeps_all_of_them() {
        let mut sheet = Sheet::new(20).unwrap();
        for shade in 0..300_u32 {
            let colour = [shade as u8, (shade >> 8) as u8, 7];
            let place = Rect::from_xywh(shade as f32, 0.0, 1.0, 1.0).unwrap();
            sheet.fill(Some(PathBuilder::from_rect(place)), colour);
        }
        let png = encode(&sheet.0).unwrap();
        assert_eq!(Pixmap::decode_png(&png).unwrap(), sheet.0);
    }

    #[test]
    fn a_label_sees_the_lines_that_cross_it() {
        let place = Rect::from_ltrb(10.0, 10.0, 30.0, 20.0).unwrap();
        for (line, wanted) in [
            ([(0.0, 15.0), (40.0, 15.0)], true),
            ([(20.0, 0.0), (20.0, 40.0)], true),
            ([(0.0, 0.0), (40.0, 30.0)], true),
            ([(0.0, 25.0), (40.0, 25.0)], false),
            ([(0.0, 20.0), (15.0, 40.0)], false),
            ([(12.0, 12.0), (12.0, 12.0)], true),
        ] {
            assert_eq!(crosses(line, &place), wanted, "{line:?}");
        }
    }

    #[test]
    fn long_names_stay_on_the_picture() {
        let mut chart = chart();
        let long = "a name that goes on and on ".repeat(12);
        chart.title = Some(long.clone());
        for panel in &mut chart.panels {
            for line in &mut panel.lines {
                line.name = long.clone();
            }
            for level in &mut panel.levels {
                level.name = long.clone();
            }
        }
        assert!(measure(&fitting(&long, TEXT, 200.0), TEXT).width <= 200.0);
        let png = chart_png(&chart).unwrap();
        let pixmap = Pixmap::decode_png(&png).unwrap();
        let width = pixmap.width() as usize;
        let rows = pixmap.pixels().chunks(width);
        let mut edges = rows.flat_map(|row| &row[width - 10..]);
        assert!(edges.all(|own| own.red() == 255), "text at the right edge");
    }

    #[test]
    fn a_chart_without_lines_is_refused() {
        let mut chart = chart();
        chart.panels.clear();
        assert!(chart_png(&chart).is_err());
    }
}
