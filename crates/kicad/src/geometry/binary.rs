//! Compact binary form of a parsed board. It is read straight back into the
//! domain types, with no JSON tree in between, and keeps every field exactly.
//!
//! Layout: magic, format byte, a table of strings, then the board. Names such
//! as layers and nets repeat on thousands of shapes, so shapes refer to the
//! table by index. Numbers are little-endian `f64` and LEB128 varints.

use std::collections::HashMap;

use pcbcraft_domain::geometry::{
    BoardGeometry, ClearanceClass, CopperItem, Curve, FootprintName, Forbids, Hold, IslandRule,
    NamedArea, Outline, PadForm, PadLink, PathOutline, Point, Pour, Print, Relief, Shape, Snag,
    Source, Text,
};
use pcbcraft_domain::schematic::Align;

const MAGIC: &[u8; 4] = b"PCBG";
/// Bump when the layout below changes, or what is read from the same board.
const FORMAT: u8 = 15;

const SOURCES: [Source; 9] = [
    Source::Track,
    Source::Pad,
    Source::Via,
    Source::Zone,
    Source::Keepout,
    Source::Courtyard,
    Source::Hole,
    Source::Edge,
    Source::Graphic,
];

const PAD_FORMS: [PadForm; 4] = [
    PadForm::Smd,
    PadForm::Contact,
    PadForm::Through,
    PadForm::NonPlated,
];

const PAD_LINKS: [PadLink; 4] = [
    PadLink::Solid,
    PadLink::Thermal,
    PadLink::ThermalThrough,
    PadLink::None,
];

const ALIGNS: [Align; 3] = [Align::Start, Align::Centre, Align::End];

const FLAG_BLOCKS: u8 = 1;
const FLAG_INSET: u8 = 2;
const FLAG_INWARD: u8 = 4;
/// The clearance outline equals the occupied one, so it is stored once.
const FLAG_SAME_OUTLINE: u8 = 8;

pub fn encode(board: &BoardGeometry) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.varint(board.copper_layers.len() as u64);
    for layer in &board.copper_layers {
        writer.string(layer);
    }
    writer.opt_f64(board.outer_copper_mm);
    writer.opt_f64(board.inner_copper_mm);
    writer.varint(board.footprints.len() as u64);
    for footprint in &board.footprints {
        writer.string(&footprint.reference);
        writer.string(&footprint.name);
        writer.string(&footprint.value);
        writer.f64(footprint.at.x);
        writer.f64(footprint.at.y);
        writer.f64(footprint.rotation);
        writer.u8(u8::from(footprint.back));
        writer.u8(u8::from(footprint.locked));
        let own = footprint.snags.iter();
        let own = own.filter_map(|snag| Snag::ALL.iter().position(|one| one == snag));
        let own: Vec<u8> = own.map(|index| index as u8).collect();
        writer.varint(own.len() as u64);
        own.into_iter().for_each(|index| writer.u8(index));
    }
    writer.varint(board.shapes.len() as u64);
    for shape in &board.shapes {
        writer.shape(shape);
    }
    writer.varint(board.copper.len() as u64);
    for item in &board.copper {
        writer.string(&item.id);
        writer.varint(item.shapes.start as u64);
        writer.varint(item.shapes.len() as u64);
        writer.point(item.ends[0]);
        writer.point(item.ends[1]);
        writer.f64(item.length_mm);
        let hold = Hold::ALL.iter().position(|hold| Some(*hold) == item.hold);
        writer.u8(hold.map_or(0, |index| index as u8 + 1));
    }
    writer.varint(board.pours.len() as u64);
    for pour in &board.pours {
        writer.pour(pour);
    }
    writer.varint(board.areas.len() as u64);
    for area in &board.areas {
        writer.string(&area.name);
        writer.opt_string(area.part.as_deref());
        writer.varint(area.layers.len() as u64);
        area.layers.iter().for_each(|layer| writer.string(layer));
        writer.outline(&area.outline);
    }
    writer.varint(board.prints.len() as u64);
    board.prints.iter().for_each(|print| writer.print(print));
    writer.finish()
}

/// `None` when the bytes are not a cache this version wrote.
pub fn decode(bytes: &[u8]) -> Option<BoardGeometry> {
    let mut reader = Reader::new(bytes)?;
    let copper_layers = reader.list(1, |reader| reader.string())?;
    let outer_copper_mm = reader.opt_f64()?;
    let inner_copper_mm = reader.opt_f64()?;
    let footprints = reader.list(30, |reader| {
        Some(FootprintName {
            reference: reader.string()?,
            name: reader.string()?,
            value: reader.string()?,
            at: Point::new(reader.f64()?, reader.f64()?),
            rotation: reader.f64()?,
            back: reader.u8()? != 0,
            locked: reader.u8()? != 0,
            snags: reader.list(1, |reader| {
                Snag::ALL.get(usize::from(reader.u8()?)).copied()
            })?,
        })
    })?;
    let shapes = reader.list(30, |reader| reader.shape())?;
    let copper = reader.list(44, |reader| {
        let id = reader.string()?;
        let first = usize::try_from(reader.varint()?).ok()?;
        let count = usize::try_from(reader.varint()?).ok()?;
        let end = first.checked_add(count)?;
        Some(CopperItem {
            id,
            shapes: (count > 0 && end <= shapes.len()).then_some(first..end)?,
            ends: [reader.point()?, reader.point()?],
            length_mm: reader.f64()?,
            hold: match reader.u8()? {
                0 => None,
                index => Some(*Hold::ALL.get(usize::from(index) - 1)?),
            },
        })
    })?;
    let pours = reader.list(60, |reader| reader.pour())?;
    let areas = reader.list(19, |reader| {
        let name = reader.string()?;
        let part = reader.opt_string()?;
        let layers = reader.list(1, |reader| reader.string())?;
        Some(NamedArea::new(name, layers, reader.outline()?).of_part(part))
    })?;
    let prints = reader.list(6, |reader| reader.print(shapes.len()))?;
    reader.done()?;
    Some(BoardGeometry {
        copper_layers,
        shapes,
        outer_copper_mm,
        inner_copper_mm,
        footprints,
        copper,
        pours,
        areas,
        prints,
        windows: Default::default(),
    })
}

#[derive(Default)]
struct Writer {
    body: Vec<u8>,
    strings: Vec<String>,
    index: HashMap<String, u64>,
}

impl Writer {
    fn finish(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.body.len() + 4096);
        out.extend_from_slice(MAGIC);
        out.push(FORMAT);
        put_varint(&mut out, self.strings.len() as u64);
        for text in &self.strings {
            put_varint(&mut out, text.len() as u64);
            out.extend_from_slice(text.as_bytes());
        }
        out.extend_from_slice(&self.body);
        out
    }

    fn u8(&mut self, value: u8) {
        self.body.push(value);
    }

    fn varint(&mut self, value: u64) {
        put_varint(&mut self.body, value);
    }

    fn f64(&mut self, value: f64) {
        self.body.extend_from_slice(&value.to_le_bytes());
    }

    fn opt_f64(&mut self, value: Option<f64>) {
        match value {
            Some(value) => {
                self.u8(1);
                self.f64(value);
            }
            None => self.u8(0),
        }
    }

    fn point(&mut self, point: Point) {
        self.f64(point.x);
        self.f64(point.y);
    }

    /// Index into the string table, added on first use.
    fn intern(&mut self, text: &str) -> u64 {
        if let Some(index) = self.index.get(text) {
            return *index;
        }
        let index = self.strings.len() as u64;
        self.strings.push(text.to_string());
        self.index.insert(text.to_string(), index);
        index
    }

    fn string(&mut self, text: &str) {
        let index = self.intern(text);
        self.varint(index);
    }

    /// 0 for none, otherwise the table index plus one.
    fn opt_string(&mut self, text: Option<&str>) {
        match text {
            Some(text) => {
                let index = self.intern(text);
                self.varint(index + 1);
            }
            None => self.varint(0),
        }
    }

    fn shape(&mut self, shape: &Shape) {
        let source = SOURCES.iter().position(|item| *item == shape.source);
        self.u8(source.unwrap_or(0) as u8);
        self.string(&shape.layer);
        self.opt_string(shape.reference.as_deref());
        self.opt_string(shape.pad.as_deref());
        self.opt_string(shape.net.as_deref());
        self.opt_f64(shape.width);
        let same = shape.clearance == shape.occupied;
        let mut flags = 0;
        if shape.blocks {
            flags |= FLAG_BLOCKS;
        }
        if shape.inset {
            flags |= FLAG_INSET;
        }
        if shape.inward {
            flags |= FLAG_INWARD;
        }
        if same {
            flags |= FLAG_SAME_OUTLINE;
        }
        self.u8(flags);
        match &shape.clearance_class {
            ClearanceClass::None => self.u8(0),
            ClearanceClass::Hole => self.u8(1),
            ClearanceClass::Edge => self.u8(2),
            ClearanceClass::Copper { net } => {
                self.u8(3);
                self.opt_string(net.as_deref());
            }
            ClearanceClass::Keepout(forbids) => {
                self.u8(4);
                let all = [
                    forbids.tracks,
                    forbids.vias,
                    forbids.pads,
                    forbids.pours,
                    forbids.parts,
                ];
                let bits = all.iter().rev();
                self.u8(bits.fold(0, |bits, one| bits << 1 | u8::from(*one)));
            }
        }
        self.f64(shape.clearance_mm);
        self.f64(shape.mask_expansion_mm);
        self.opt_f64(shape.drill_length_mm);
        let form = shape
            .pad_form
            .and_then(|form| PAD_FORMS.iter().position(|item| *item == form));
        self.u8(form.map_or(0, |index| index as u8 + 1));
        self.opt_f64(shape.text_height_mm);
        self.varint(u64::from(shape.pad_nth));
        self.u8(u8::from(shape.relief.is_some()));
        if let Some(relief) = &shape.relief {
            self.f64(relief.turn);
            self.opt_f64(relief.first);
            let link = relief
                .link
                .and_then(|own| PAD_LINKS.iter().position(|link| *link == own));
            self.u8(link.map_or(0, |index| index as u8 + 1));
            self.opt_f64(relief.gap_mm);
            self.opt_f64(relief.bridge_mm);
        }
        self.opt_f64(shape.own_clearance_mm);
        self.outline(&shape.occupied);
        if !same {
            self.outline(&shape.clearance);
        }
    }

    fn pour(&mut self, pour: &Pour) {
        self.string(&pour.id);
        self.string(&pour.name);
        self.opt_string(pour.net.as_deref());
        self.varint(pour.layers.len() as u64);
        for layer in &pour.layers {
            self.string(layer);
        }
        self.outline(&pour.outline);
        self.varint(pour.holes.len() as u64);
        for hole in &pour.holes {
            self.outline(hole);
        }
        self.varint(u64::from(pour.priority));
        self.f64(pour.gap_mm);
        self.f64(pour.min_width_mm);
        let link = PAD_LINKS.iter().position(|link| *link == pour.pads);
        self.u8(link.unwrap_or(0) as u8);
        self.f64(pour.thermal_gap_mm);
        self.f64(pour.bridge_mm);
        match pour.islands {
            IslandRule::Remove => self.u8(0),
            IslandRule::Keep => self.u8(1),
            IslandRule::RemoveBelow(area) => {
                self.u8(2);
                self.f64(area);
            }
        }
    }

    fn print(&mut self, print: &Print) {
        self.opt_string(print.id.as_deref());
        self.string(&print.layer);
        self.opt_string(print.part.as_deref());
        self.u8(u8::from(print.locked));
        self.varint(print.shapes.start as u64);
        self.varint(print.shapes.len() as u64);
        self.u8(u8::from(print.text.is_some()));
        if let Some(text) = &print.text {
            self.string(&text.words);
            self.opt_string(text.field.as_deref());
            self.point(text.at);
            self.f64(text.rotation);
            self.f64(text.height);
            self.f64(text.width);
            self.opt_f64(text.stroke);
            for own in [text.across, text.down] {
                let align = ALIGNS.iter().position(|align| *align == own);
                self.u8(align.unwrap_or(1) as u8);
            }
            self.u8(u8::from(text.is_mirrored));
            self.u8(u8::from(text.is_italic));
            self.u8(u8::from(text.has_other_font));
            self.u8(u8::from(text.stays_upright));
            self.u8(u8::from(text.is_hidden));
        }
    }

    fn outline(&mut self, outline: &Outline) {
        match outline {
            Outline::Circle { center, radius } => {
                self.u8(0);
                self.point(*center);
                self.f64(*radius);
            }
            Outline::Path(path) => {
                self.u8(1);
                self.point(path.start);
                self.varint(path.segments.len() as u64);
                for curve in &path.segments {
                    match curve {
                        Curve::Line { to } => {
                            self.u8(0);
                            self.point(*to);
                        }
                        Curve::Arc { to, mid } => {
                            self.u8(1);
                            self.point(*to);
                            self.point(*mid);
                        }
                    }
                }
            }
        }
    }
}

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value & 0x7f) as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    strings: Vec<String>,
}

impl<'a> Reader<'a> {
    /// Checks the header and reads the string table.
    fn new(data: &'a [u8]) -> Option<Self> {
        let mut reader = Reader {
            data,
            at: 0,
            strings: Vec::new(),
        };
        if reader.take(MAGIC.len())? != MAGIC || reader.u8()? != FORMAT {
            return None;
        }
        let count = reader.count(1)?;
        let mut strings = Vec::with_capacity(count);
        for _ in 0..count {
            let length = reader.count(1)?;
            let bytes = reader.take(length)?;
            strings.push(String::from_utf8(bytes.to_vec()).ok()?);
        }
        reader.strings = strings;
        Some(reader)
    }

    fn done(&self) -> Option<()> {
        (self.at == self.data.len()).then_some(())
    }

    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(length)?;
        let bytes = self.data.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..70).step_by(7) {
            let byte = self.u8()?;
            value |= u64::from(byte & 0x7f).checked_shl(shift)?;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    /// A length or element count. Each element needs at least `min_bytes` more
    /// bytes, so a corrupt count cannot ask for a huge allocation.
    fn count(&mut self, min_bytes: usize) -> Option<usize> {
        let value = usize::try_from(self.varint()?).ok()?;
        let left = self.data.len() - self.at;
        (value.checked_mul(min_bytes)? <= left).then_some(value)
    }

    fn list<T>(
        &mut self,
        min_bytes: usize,
        mut item: impl FnMut(&mut Self) -> Option<T>,
    ) -> Option<Vec<T>> {
        let count = self.count(min_bytes)?;
        let mut items = Vec::with_capacity(count);
        for _ in 0..count {
            items.push(item(self)?);
        }
        Some(items)
    }

    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn opt_f64(&mut self) -> Option<Option<f64>> {
        match self.u8()? {
            0 => Some(None),
            1 => Some(Some(self.f64()?)),
            _ => None,
        }
    }

    fn point(&mut self) -> Option<Point> {
        Some(Point::new(self.f64()?, self.f64()?))
    }

    fn string(&mut self) -> Option<String> {
        let index = usize::try_from(self.varint()?).ok()?;
        self.strings.get(index).cloned()
    }

    fn opt_string(&mut self) -> Option<Option<String>> {
        match usize::try_from(self.varint()?).ok()? {
            0 => Some(None),
            index => Some(Some(self.strings.get(index - 1)?.clone())),
        }
    }

    fn pour(&mut self) -> Option<Pour> {
        Some(Pour {
            id: self.string()?,
            name: self.string()?,
            net: self.opt_string()?,
            layers: self.list(1, Self::string)?,
            outline: self.outline()?,
            holes: self.list(18, Self::outline)?,
            priority: u32::try_from(self.varint()?).ok()?,
            gap_mm: self.f64()?,
            min_width_mm: self.f64()?,
            pads: *PAD_LINKS.get(usize::from(self.u8()?))?,
            thermal_gap_mm: self.f64()?,
            bridge_mm: self.f64()?,
            islands: match self.u8()? {
                0 => IslandRule::Remove,
                1 => IslandRule::Keep,
                2 => IslandRule::RemoveBelow(self.f64()?),
                _ => return None,
            },
        })
    }

    /// `shapes` is how many the board has.
    fn print(&mut self, shapes: usize) -> Option<Print> {
        let id = self.opt_string()?;
        let layer = self.string()?;
        let part = self.opt_string()?;
        let locked = self.u8()? != 0;
        let first = usize::try_from(self.varint()?).ok()?;
        let end = first.checked_add(usize::try_from(self.varint()?).ok()?)?;
        let text = match self.u8()? {
            0 => None,
            _ => Some(Text {
                words: self.string()?,
                field: self.opt_string()?,
                at: self.point()?,
                rotation: self.f64()?,
                height: self.f64()?,
                width: self.f64()?,
                stroke: self.opt_f64()?,
                across: *ALIGNS.get(usize::from(self.u8()?))?,
                down: *ALIGNS.get(usize::from(self.u8()?))?,
                is_mirrored: self.u8()? != 0,
                is_italic: self.u8()? != 0,
                has_other_font: self.u8()? != 0,
                stays_upright: self.u8()? != 0,
                is_hidden: self.u8()? != 0,
            }),
        };
        Some(Print {
            id,
            layer,
            part,
            locked,
            shapes: (end <= shapes).then_some(first..end)?,
            text,
        })
    }

    fn shape(&mut self) -> Option<Shape> {
        let source = *SOURCES.get(usize::from(self.u8()?))?;
        let layer = self.string()?;
        let reference = self.opt_string()?;
        let pad = self.opt_string()?;
        let net = self.opt_string()?;
        let width = self.opt_f64()?;
        let flags = self.u8()?;
        let clearance_class = match self.u8()? {
            0 => ClearanceClass::None,
            1 => ClearanceClass::Hole,
            2 => ClearanceClass::Edge,
            3 => ClearanceClass::Copper {
                net: self.opt_string()?,
            },
            4 => {
                let bits = self.u8()?;
                let bit = |place: u8| bits >> place & 1 == 1;
                ClearanceClass::Keepout(Forbids {
                    tracks: bit(0),
                    vias: bit(1),
                    pads: bit(2),
                    pours: bit(3),
                    parts: bit(4),
                })
            }
            _ => return None,
        };
        let clearance_mm = self.f64()?;
        let mask_expansion_mm = self.f64()?;
        let drill_length_mm = self.opt_f64()?;
        let pad_form = match self.u8()? {
            0 => None,
            index => Some(*PAD_FORMS.get(usize::from(index) - 1)?),
        };
        let text_height_mm = self.opt_f64()?;
        let pad_nth = u16::try_from(self.varint()?).ok()?;
        let relief = match self.u8()? {
            0 => None,
            _ => Some(Relief {
                turn: self.f64()?,
                first: self.opt_f64()?,
                link: match self.u8()? {
                    0 => None,
                    index => Some(*PAD_LINKS.get(usize::from(index) - 1)?),
                },
                gap_mm: self.opt_f64()?,
                bridge_mm: self.opt_f64()?,
            }),
        };
        let own_clearance_mm = self.opt_f64()?;
        let occupied = self.outline()?;
        let clearance = if flags & FLAG_SAME_OUTLINE != 0 {
            occupied.clone()
        } else {
            self.outline()?
        };
        Some(Shape {
            source,
            layer,
            reference,
            pad,
            net,
            width,
            blocks: flags & FLAG_BLOCKS != 0,
            clearance_class,
            clearance_mm,
            mask_expansion_mm,
            drill_length_mm,
            pad_form,
            text_height_mm,
            relief,
            own_clearance_mm,
            pad_nth,
            inset: flags & FLAG_INSET != 0,
            inward: flags & FLAG_INWARD != 0,
            occupied,
            clearance,
        })
    }

    fn outline(&mut self) -> Option<Outline> {
        match self.u8()? {
            0 => Some(Outline::Circle {
                center: self.point()?,
                radius: self.f64()?,
            }),
            1 => {
                let start = self.point()?;
                // A line is a tag and a point, so at least 17 bytes each.
                let segments = self.list(17, |reader| match reader.u8()? {
                    0 => Some(Curve::Line {
                        to: reader.point()?,
                    }),
                    1 => Some(Curve::Arc {
                        to: reader.point()?,
                        mid: reader.point()?,
                    }),
                    _ => None,
                })?;
                Some(Outline::Path(PathOutline { start, segments }))
            }
            _ => None,
        }
    }
}
