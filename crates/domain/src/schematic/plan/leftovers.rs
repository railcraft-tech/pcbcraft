//! Takes away what no step for a part would find: texts and drawings, and what
//! is left of parts that are gone.

use super::super::{units, Note, Orphan, Placed, Style};
use super::*;

/// Kinds of things that connect nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoration {
    Text,
    /// Rectangles, circles, lines, and the like. Rule areas are none.
    Graphics,
    /// Pictures and tables.
    Picture,
}

/// A text or a drawing with the place that it is on.
#[derive(Debug, Clone, Copy)]
pub struct Decorated<'a> {
    pub note: &'a Note,
    pub place: Place,
    pub kind: Decoration,
}

/// Something that [`Plan::sweep`] took away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swept {
    pub sheet: usize,
    /// `the label LX`.
    pub what: String,
    pub at: Spot,
}

impl Decoration {
    fn of(note: &Note) -> Option<Self> {
        match note.kind {
            NoteKind::Text { .. } => Some(Self::Text),
            NoteKind::Frame | NoteKind::Shape => Some(Self::Graphics),
            NoteKind::Picture => Some(Self::Picture),
            NoteKind::RuleArea => None,
        }
    }
}

impl Plan {
    /// The texts and drawings of a sheet, without the frames and titles of its
    /// groups.
    pub fn decorations(&self, sheet: usize) -> impl Iterator<Item = Decorated<'_>> {
        self.places_on(sheet).into_iter().flat_map(|place| {
            let notes = self.content(place).notes.iter();
            notes.filter_map(move |note| {
                Some(Decorated {
                    note,
                    place,
                    kind: Decoration::of(note)?,
                })
            })
        })
    }

    /// Takes the texts and drawings of these kinds away that are on a sheet beside
    /// its groups, or in one group. A frame with a title and no parts counts as a
    /// drawing with a text. Returns how many things went.
    pub fn clear(&mut self, place: Place, kinds: &[Decoration]) -> usize {
        let takes = |note: &Note| Decoration::of(note).is_some_and(|kind| kinds.contains(&kind));
        let notes = &mut self.content_mut(place).notes;
        let mut count = notes.extract_if(.., |note| takes(note)).count();
        let has_all = [Decoration::Text, Decoration::Graphics].map(|kind| kinds.contains(&kind));
        if has_all == [true; 2] {
            let groups = match place {
                Place::Group(group) => vec![group],
                Place::Sheet(sheet) => {
                    let places = self.places_on(sheet).into_iter();
                    let groups = places.filter_map(|place| match place {
                        Place::Group(group) => Some(group),
                        Place::Sheet(_) => None,
                    });
                    groups.collect()
                }
            };
            for group in groups {
                let own = &mut self.groups[group];
                if own.framed.is_some() && !own.is_cleared && own.content.connects_nothing() {
                    // Its frame and its title.
                    count += 2 + own.content.notes.len();
                    own.content.notes.clear();
                    own.is_cleared = true;
                }
            }
        }
        count
    }

    /// Takes the texts and drawings with these ids away.
    pub fn remove_notes(&mut self, ids: &[String]) -> Fallible<()> {
        for id in ids {
            let (place, index) = self.note_place(id)?;
            self.content_mut(place).notes.remove(index);
        }
        Ok(())
    }

    /// Gives a text other words, another place, or another size in millimetres.
    /// How it looks otherwise stays. Returns where it is.
    pub fn edit_text(
        &mut self,
        id: &str,
        words: Option<&str>,
        at: Option<Spot>,
        size: Option<f64>,
    ) -> Fallible<Place> {
        let (place, index) = self.note_place(id)?;
        let note = &mut self.content_mut(place).notes[index];
        let NoteKind::Text {
            text,
            at: was,
            style,
        } = &note.kind
        else {
            refuse!("'{id}' is a drawing and has no words")
        };
        let mut new = note.clone();
        if words.is_some() || size.is_some() {
            if note.area != style.ink(text).moved(*was) {
                refuse!("the text '{id}' is turned or in a box. Only its place can be changed here")
            }
            let style = Style {
                size: size.map_or(style.size, units),
                ..*style
            };
            new = Note::text(note.id.clone(), words.unwrap_or(text), *was, style);
        }
        if let Some(at) = at {
            new.shift(at - *was);
        }
        *note = new;
        Ok(place)
    }

    fn note_place(&self, id: &str) -> Fallible<(Place, usize)> {
        let places = (0..self.schematic.sheets.len()).map(Place::Sheet);
        let mut places = places.chain((0..self.groups.len()).map(Place::Group));
        let found = places.find_map(|place| {
            let mut notes = self.content(place).notes.iter();
            Some((place, notes.position(|note| note.id == *id)?))
        });
        match found {
            Some(found) => Ok(found),
            None => refuse!("no text and no drawing has the id '{id}'. s.sheets lists them under notes, without the frames and titles of groups"),
        }
    }

    /// Takes away what no part is connected to on a sheet, and pins of boxes that
    /// no label on the sheet below belongs to. Says what it was.
    pub fn sweep(&mut self, sheet: usize) -> Vec<Swept> {
        let mut found = Vec::new();
        // A label can be the only one that another was left for.
        loop {
            let new = self.sweep_once(sheet);
            if new.is_empty() {
                return found;
            }
            found.extend(new);
        }
    }

    fn sweep_once(&mut self, sheet: usize) -> Vec<Swept> {
        let mut found = Vec::new();
        while let Some((port, name, at)) = self.port_without_label(sheet) {
            self.take_port(&port);
            found.push(Swept {
                sheet,
                what: format!("the pin {name}"),
                at,
            });
        }
        for (place, orphans) in self.orphans(sheet) {
            let path = self.path(self.first_page(sheet)).to_string();
            let content = self.content(place);
            found.extend(orphans.iter().map(|own| Swept {
                sheet,
                what: content.name_of(own.first, &path),
                at: own.at,
            }));
            for id in self.content_mut(place).remove_orphans(&orphans) {
                self.forget(&id);
            }
        }
        found
    }

    /// What [`Plan::sweep`] would take away.
    pub fn sweepings(&self, sheet: usize) -> Vec<Swept> {
        self.clone().sweep(sheet)
    }

    fn orphans(&self, sheet: usize) -> Vec<(Place, Vec<Orphan>)> {
        let places = self.places_on(sheet);
        let path = self.path(self.first_page(sheet));
        let found = places.iter().map(|place| {
            let others = places.iter().filter(|other| *other != place);
            let labels = others.flat_map(|place| &self.content(*place).labels);
            let names: Vec<&str> = labels.map(|label| label.text.as_str()).collect();
            (*place, self.content(*place).orphans(path, &names))
        });
        found.filter(|(_, orphans)| !orphans.is_empty()).collect()
    }

    /// A pin of a box on a sheet that leads to no label, with its name and its
    /// place.
    fn port_without_label(&self, sheet: usize) -> Option<(End, String, Spot)> {
        let page = self.first_page(sheet);
        let below = self.schematic.pages.iter().enumerate();
        let mut below = below.filter(|(index, own)| {
            let above = own.parent.as_ref().map(|(above, _)| *above);
            above == Some(page) && !self.boxes.contains_key(index)
        });
        below.find_map(|(below, own)| {
            let (_, id) = own.parent.as_ref()?;
            let sheet_box = self.sheet_box(id)?;
            let mut pins = sheet_box.pins.iter().enumerate();
            let (index, pin) = pins.find(|(_, pin)| {
                !self.leads_up(own.sheet, &pin.name) && !self.needs(below, &pin.name)
            })?;
            let name = format!("{} of the box {}", shown(&pin.name), sheet_box.name);
            Some((End::port(page, id, index), name, pin.at))
        })
    }
}

impl Sheet {
    /// Whether there are only texts and drawings on it.
    fn connects_nothing(&self) -> bool {
        self.symbols.is_empty()
            && self.wires.is_empty()
            && self.labels.is_empty()
            && self.boxes.is_empty()
            && self.no_connects.is_empty()
            && self
                .notes
                .iter()
                .all(|note| note.kind != NoteKind::RuleArea)
    }
}
