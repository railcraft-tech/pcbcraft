//! What is different between two states of a sheet.

use super::{Group, Label, Mark, Note, Sheet, SheetBox, SheetPin, Symbol, Wire};

/// Something on a sheet that KiCad gave an id.
pub trait Identified {
    fn id(&self) -> &str;
}

macro_rules! identified {
    ($($kind:ty),*) => {
        $(impl Identified for $kind {
            fn id(&self) -> &str {
                &self.id
            }
        })*
    };
}
identified!(Symbol, Wire, Mark, Label, SheetBox, SheetPin, Note, Group);

/// What happened to the things of one kind.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference<'a, T> {
    pub removed: Vec<&'a T>,
    /// Each as it was and as it is.
    pub changed: Vec<(&'a T, &'a T)>,
    pub added: Vec<&'a T>,
}

impl<'a, T: Identified + PartialEq> Difference<'a, T> {
    pub fn between(old: &'a [T], new: &'a [T]) -> Self {
        use std::collections::HashMap;
        let by_id = |list: &'a [T]| -> HashMap<&'a str, &'a T> {
            list.iter().map(|one| (one.id(), one)).collect()
        };
        let (before, after) = (by_id(old), by_id(new));
        let gone = |one: &&T| !after.contains_key(one.id());
        let changed = new.iter().filter_map(|one| {
            let was = before.get(one.id())?;
            (**was != *one).then_some((*was, one))
        });
        Self {
            removed: old.iter().filter(gone).collect(),
            changed: changed.collect(),
            added: new
                .iter()
                .filter(|one| !before.contains_key(one.id()))
                .collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.changed.is_empty() && self.added.is_empty()
    }
}

impl Sheet {
    /// The ids of the things that were not on it like this.
    pub fn altered_since(&self, old: &Sheet) -> Vec<String> {
        fn ids<T: Identified + PartialEq>(old: &[T], new: &[T]) -> Vec<String> {
            let difference = Difference::between(old, new);
            let changed = difference.changed.into_iter().map(|(_, own)| own);
            let ids = changed.chain(difference.added).map(|own| own.id());
            ids.map(str::to_string).collect()
        }
        [
            ids(&old.symbols, &self.symbols),
            ids(&old.wires, &self.wires),
            ids(&old.junctions, &self.junctions),
            ids(&old.no_connects, &self.no_connects),
            ids(&old.labels, &self.labels),
            ids(&old.boxes, &self.boxes),
            ids(&old.notes, &self.notes),
        ]
        .concat()
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_sheet::*;
    use super::*;

    #[test]
    fn things_are_told_apart_by_their_ids() {
        let mark = |id: &str, x| Mark {
            id: id.to_string(),
            at: at(x, 0),
        };
        let old = [mark("a", 1), mark("b", 2), mark("c", 3)];
        let new = [mark("c", 3), mark("b", 5), mark("d", 1)];
        let difference = Difference::between(&old, &new);
        assert_eq!(difference.removed, [&old[0]]);
        assert_eq!(difference.changed, [(&old[1], &new[1])]);
        assert_eq!(difference.added, [&new[2]]);
        assert!(!difference.is_empty());
        assert!(Difference::between(&old, &old).is_empty());

        let [old, new] = [old, new].map(|junctions| Sheet {
            junctions: junctions.to_vec(),
            ..Sheet::default()
        });
        assert_eq!(new.altered_since(&old), ["b", "d"]);
    }
}
