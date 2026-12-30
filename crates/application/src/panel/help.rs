//! What to change when the tabs that somebody wants do not hold all boards. The
//! panel is made in each of these ways before one is named, so nobody has to try.

use std::collections::BTreeSet;

use pcbcraft_domain::panel::{Layout, Side, Wishes, BITE_PITCH_MM};

use super::hundredths;
use super::places::{Finder, Found, Placed, TabSides};

const STEP_MM: f64 = 0.5;
/// Two holes, and less is no row.
const NARROWEST_MM: f64 = 2.0 * BITE_PITCH_MM;

impl Finder<'_> {
    /// `name` is that of the board, when there are several.
    pub fn help(mut self, sides: &TabSides, name: Option<&str>) -> String {
        self.is_told = false;
        let prefix = name.map_or(String::new(), |name| format!("{name}:"));
        let prefix = prefix.as_str();
        let others = others(sides);
        let widths = narrower(self.layout.wishes.tab_mm);
        // The two do not go together.
        let instead = match sides {
            TabSides::At(_) => " in place of --tab-at",
            _ => "",
        };
        let mut ways: Vec<String> = Vec::new();
        ways.extend(self.on_turned(sides, prefix));
        ways.extend(self.on_others(&others, instead, prefix));
        for width in &widths {
            self.layout.wishes.tab_mm = *width;
            if let Ok(placed) = self.place(sides) {
                ways.push(self.told(&format!("--tab-width {width}"), &placed));
                break;
            }
        }
        if ways.is_empty() {
            ways.extend(widths.iter().find_map(|width| {
                self.layout.wishes.tab_mm = *width;
                let way = self.on_others(&others, instead, prefix)?;
                Some(format!("--tab-width {width} {way}"))
            }));
        }
        if ways.is_empty() {
            return format!("Tabs down to {NARROWEST_MM} mm do not hold them either, whatever --tab-sides says. Move what is in the way, or try other --rails");
        }
        let all = name.map_or("all boards".into(), |name| format!("all copies of {name}"));
        format!("This holds {all}: {}", ways.join("; or "))
    }

    /// The same sides, with one of them outside at every board.
    fn on_turned(&mut self, sides: &TabSides, prefix: &str) -> Option<String> {
        let own = self.layout.clone();
        if own.wishes.outside.is_some() {
            return None;
        }
        let way = Side::ALL.into_iter().find_map(|side| {
            // Nobody wished for a side, and a rail holds the one that is outside.
            let (alone, flag) = match sides {
                TabSides::Auto => (
                    TabSides::On([side].into()),
                    format!("--tab-sides {prefix}{} ", side.as_str()),
                ),
                own if own.has(side) => (own.clone(), String::new()),
                _ => return None,
            };
            let outside = Some(side);
            let wishes = Wishes {
                outside,
                ..own.wishes
            };
            self.layout = Layout::new(self.outline(), wishes).ok()?;
            let placed = self.place(&alone).ok()?;
            Some(self.told(
                &format!("{flag}--outside {prefix}{}", side.as_str()),
                &placed,
            ))
        });
        self.layout = own;
        way
    }

    /// The first of these choices of sides that holds all boards.
    fn on_others(&self, others: &[BTreeSet<Side>], instead: &str, prefix: &str) -> Option<String> {
        // Many choices, but only two pairs and four single sides to look at.
        let mut known: Vec<Found> = Vec::new();
        others.iter().find_map(|on| {
            let sides = self.together(on);
            for own in &sides {
                if !known.iter().any(|found| found.sides == *own) {
                    known.push(self.search(own));
                }
            }
            let found = known.iter().filter(|found| sides.contains(&found.sides));
            let placed = self.place_on(on, &found.collect::<Vec<_>>()).ok()?;
            let names = on.iter().map(|side| format!("{prefix}{}", side.as_str()));
            let names: Vec<String> = names.collect();
            let flag = format!("--tab-sides {}{instead}", names.join(","));
            Some(self.told(&flag, &placed))
        })
    }

    /// `--tab-width 4 (tabs at left=104.5, right=104.5, but jlcpcb asks for 5 mm)`
    fn told(&self, flag: &str, placed: &Placed) -> String {
        let least = self.fab.panel.and_then(|panel| panel.tab_mm);
        let least = least.filter(|least| self.layout.wishes.tab_mm < least - 1e-9);
        let but = least.map_or(String::new(), |least| {
            format!(", but {} asks for {least} mm", self.fab.name)
        });
        format!("{flag} (tabs at {}{but})", at(placed))
    }
}

/// `left=104.5, right=104.5`, as `--tab-at` takes them.
fn at(placed: &Placed) -> String {
    let sides = placed.sides();
    let places = sides.iter().flat_map(|side| {
        let own = placed.places.on(*side).iter();
        own.map(|along| format!("{}={}", side.as_str(), hundredths(*along)))
    });
    places.collect::<Vec<_>>().join(", ")
}

/// The widest first.
fn narrower(wanted: f64) -> Vec<f64> {
    let steps = (wanted / STEP_MM - 1e-9).floor() as i64;
    let widths = (1..=steps).rev().map(|step| step as f64 * STEP_MM);
    let widths = widths.filter(|width| *width < wanted - 1e-9);
    widths
        .take_while(|width| *width >= NARROWEST_MM - 1e-9)
        .collect()
}

/// Other sides to try. First those that somebody wants with more beside them, as
/// few as possible, and then the others, where more sides hold better. Two that
/// face each other hold better than two at a corner. Where somebody named places,
/// the same sides may have better ones.
fn others(sides: &TabSides) -> Vec<BTreeSet<Side>> {
    let wanted = match sides {
        TabSides::Auto => BTreeSet::new(),
        TabSides::On(sides) => sides.clone(),
        TabSides::At(places) => {
            let has_some = |side: &Side| !places.on(*side).is_empty();
            Side::ALL.into_iter().filter(has_some).collect()
        }
    };
    let all = (1..1 << Side::ALL.len()).map(|bits: usize| {
        let own = Side::ALL.into_iter().enumerate();
        let own = own.filter(|(index, _)| bits & (1 << index) != 0);
        own.map(|(_, side)| side).collect::<BTreeSet<Side>>()
    });
    let is_new = |own: &BTreeSet<Side>| *sides != TabSides::On(own.clone());
    let mut all: Vec<BTreeSet<Side>> = all.filter(is_new).collect();
    all.sort_by_key(|own| {
        let has_wanted = !wanted.is_empty() && own.is_superset(&wanted);
        let count = own.len() as i64;
        let at_corners = own.iter().filter(|side| !own.contains(&side.opposite()));
        let count = if has_wanted { count } else { -count };
        (!has_wanted, count, at_corners.count())
    });
    all
}
