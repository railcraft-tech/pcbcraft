//! KiCad's ids for the things that a plan added, and its groups without the
//! things that a plan took away.

use std::collections::{HashMap, HashSet};

use super::{Schematic, Sheet};

impl Schematic {
    /// It as it can go into the files: everything that `before` does not have gets
    /// an id from `new_id`, and what is gone leaves its groups. Also returns what
    /// each of the new ids stands for.
    pub fn with_ids(
        &self,
        before: &Self,
        new_id: impl FnMut() -> String,
    ) -> (Self, HashMap<String, String>) {
        let mut known = HashSet::new();
        before.clone().each_id(&mut |id| {
            known.insert(id.clone());
        });
        let mut own = self.clone();
        own.empty_groups(before);
        let mut ids = Ids {
            known,
            given: HashMap::new(),
            new_id,
        };
        own.each_id(&mut |id| ids.replace(id));
        let given = ids.given.into_iter();
        (own, given.map(|(old, new)| (new, old)).collect())
    }

    /// Takes the things that left a sheet out of its groups. A group with nothing
    /// in it goes too.
    fn empty_groups(&mut self, before: &Self) {
        for (sheet, before) in self.sheets.iter_mut().zip(&before.sheets) {
            let left = sheet.ids();
            let mut gone = before.ids();
            gone.retain(|id| !left.contains(id));
            while !gone.is_empty() {
                for group in &mut sheet.groups {
                    group.members.retain(|member| !gone.contains(member));
                }
                let groups = sheet.groups.iter_mut();
                let empty = groups.filter(|group| group.members.is_empty());
                gone = empty.map(|group| group.id.clone()).collect();
                sheet.groups.retain(|group| !gone.contains(&group.id));
            }
        }
    }

    fn each_id(&mut self, change: &mut impl FnMut(&mut String)) {
        for page in &mut self.pages {
            each_in_path(&mut page.path, change);
            if let Some((_, own)) = &mut page.parent {
                change(own);
            }
        }
        for sheet in &mut self.sheets {
            sheet.each_id(change);
            for group in &mut sheet.groups {
                group.members.iter_mut().for_each(&mut *change);
            }
        }
    }
}

impl Sheet {
    fn ids(&self) -> HashSet<String> {
        let mut found = HashSet::new();
        self.clone().each_id(&mut |id| {
            found.insert(id.clone());
        });
        found
    }

    /// The ids of its things, without those that groups name.
    fn each_id(&mut self, change: &mut impl FnMut(&mut String)) {
        change(&mut self.id);
        for symbol in &mut self.symbols {
            change(&mut symbol.id);
            for used in &mut symbol.uses {
                each_in_path(&mut used.path, change);
            }
        }
        self.wires.iter_mut().for_each(|own| change(&mut own.id));
        let marks = self.junctions.iter_mut().chain(&mut self.no_connects);
        marks.for_each(|own| change(&mut own.id));
        self.labels.iter_mut().for_each(|own| change(&mut own.id));
        for own in &mut self.boxes {
            change(&mut own.id);
            own.pins.iter_mut().for_each(|pin| change(&mut pin.id));
        }
        self.notes.iter_mut().for_each(|own| change(&mut own.id));
        self.groups.iter_mut().for_each(|own| change(&mut own.id));
    }
}

struct Ids<F> {
    known: HashSet<String>,
    given: HashMap<String, String>,
    new_id: F,
}

impl<F: FnMut() -> String> Ids<F> {
    fn replace(&mut self, id: &mut String) {
        if !self.known.contains(id) {
            let given = self.given.entry(std::mem::take(id));
            *id = given.or_insert_with(&mut self.new_id).clone();
        }
    }
}

/// The ids in `/main/child`.
fn each_in_path(path: &mut String, change: &mut impl FnMut(&mut String)) {
    let parts = path.split('/').map(|part| {
        let mut part = part.to_string();
        if !part.is_empty() {
            change(&mut part);
        }
        part
    });
    *path = parts.collect::<Vec<_>>().join("/");
}

#[cfg(test)]
mod tests {
    use super::super::test_sheet::*;
    use super::super::*;

    #[test]
    fn new_things_get_new_ids_and_the_others_keep_theirs() {
        let old = symbol("R1", "10k", &part("Device:R", &["1"], &["2"]), at(10, 10));
        let main = Sheet {
            id: "main".to_string(),
            symbols: vec![old],
            ..Sheet::default()
        };
        let before = project(main, Vec::new());
        let mut after = before.clone();
        let mut new = after.sheets[0].symbols[0].clone();
        new.id = "part-1".to_string();
        let page = after.pages[0].path.clone();
        new.uses = vec![Use {
            path: format!("{page}/sheet-1"),
            reference: "R2".to_string(),
            unit: 1,
        }];
        after.sheets[0].symbols.push(new);
        after.sheets[0].wires.push(wire(at(12, 10), at(18, 10)));
        let wire_id = after.sheets[0].wires[0].id.clone();

        let mut count = 0;
        let (own, given) = after.with_ids(&before, || {
            count += 1;
            format!("new-{count}")
        });
        assert_eq!(own.sheets[0].symbols[0], before.sheets[0].symbols[0]);
        let new = &own.sheets[0].symbols[1];
        assert_eq!(given[&new.id], "part-1");
        assert_eq!(given[&own.sheets[0].wires[0].id], wire_id);
        let last = new.uses[0].path.strip_prefix(&format!("{page}/")).unwrap();
        assert_eq!(given[last], "sheet-1");
        assert_eq!(own.pages, before.pages);
        assert_eq!(given.len(), 3);
    }

    #[test]
    fn what_is_gone_leaves_its_groups() {
        let group = |id: &str, members: &[&str]| Group {
            id: id.to_string(),
            name: String::new(),
            members: members.iter().map(|id| id.to_string()).collect(),
        };
        let mark = |id: &str| Mark {
            id: id.to_string(),
            ..junction(at(1, 1))
        };
        let main = Sheet {
            id: "main".to_string(),
            junctions: vec![mark("a"), mark("b")],
            // KiCad has things that are not read here, such as "picture".
            groups: vec![
                group("outer", &["inner", "b", "picture"]),
                group("inner", &["a"]),
            ],
            ..Sheet::default()
        };
        let before = project(main, Vec::new());
        let mut after = before.clone();
        after.sheets[0].junctions.remove(0);
        let (own, _) = after.with_ids(&before, || unreachable!());
        assert_eq!(own.sheets[0].groups, [group("outer", &["b", "picture"])]);
    }
}
