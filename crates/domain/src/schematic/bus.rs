//! Names that stand for several nets: `D[0..7]` and `USB{DP DM}`.

use super::font::shown;

/// The nets of a bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bus {
    /// `D[0..7]`. The members of two such buses belong together by their order,
    /// those of the other kind by their names.
    is_vector: bool,
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The name of the net, `USB.DP`.
    pub name: String,
    /// The part of it that the bus does not add, `DP`.
    own: String,
}

impl Bus {
    /// None for the name of a single net. `aliases` are names that stand for
    /// members between braces.
    pub fn parse(name: &str, aliases: &[(String, Vec<String>)]) -> Option<Self> {
        let name = shown(name);
        if let Some(names) = vector(&name) {
            let member = |name: String| Member {
                own: name.clone(),
                name,
            };
            return Some(Self {
                is_vector: true,
                members: names.into_iter().map(member).collect(),
            });
        }
        let (prefix, names) = list(&name)?;
        let prefix = if prefix.is_empty() {
            String::new()
        } else {
            format!("{prefix}.")
        };
        let mut members = Vec::new();
        for name in names {
            let alias = aliases.iter().find(|(alias, _)| *alias == name);
            let meant = alias.map_or(vec![name], |(_, members)| members.clone());
            for name in meant {
                let inner = Self::parse(&name, &[]).map(|bus| bus.members);
                let inner = inner.unwrap_or_else(|| {
                    let own = name.clone();
                    vec![Member { name, own }]
                });
                members.extend(inner.into_iter().map(|member| Member {
                    name: format!("{prefix}{}", member.name),
                    own: member.own,
                }));
            }
        }
        Some(Self {
            is_vector: false,
            members,
        })
    }

    /// Which member goes with a member of another bus on the same line.
    pub fn matching(&self, other: &Self, index: usize) -> Option<usize> {
        let own = &other.members.get(index)?.own;
        let by_name = || self.members.iter().position(|member| member.own == *own);
        if self.is_vector && other.is_vector {
            Some(index).filter(|index| *index < self.members.len())
        } else {
            by_name().or(Some(index).filter(|index| other.is_vector && *index < self.members.len()))
        }
    }
}

/// `~{`, `_{`, and `^{` change how letters look. Other braces hold members.
fn is_mark(before: Option<char>) -> bool {
    matches!(before, Some('~' | '_' | '^'))
}

fn vector(name: &str) -> Option<Vec<String>> {
    let (prefix, rest) = name.split_once('[')?;
    let (range, suffix) = rest.split_once(']')?;
    let (first, last) = range.split_once("..")?;
    let (first, last): (u32, u32) = (first.parse().ok()?, last.parse().ok()?);
    let braces = prefix.match_indices('{');
    let mut marks = braces.map(|(at, _)| is_mark(prefix[..at].chars().last()));
    if first == last
        || prefix.contains([' ', ']'])
        || !suffix.chars().all(|letter| "+-PN}".contains(letter))
        || !marks.all(|mark| mark)
        || format!("{prefix}{suffix}").matches('{').count() != name.matches('}').count()
    {
        return None;
    }
    // In `D_{[0..7]}` the mark is around the numbers and not part of the name.
    let (prefix, suffix) = match prefix.strip_suffix('{') {
        Some(prefix) => (
            prefix.trim_end_matches(['~', '_', '^']),
            suffix.replace('}', ""),
        ),
        None => (prefix, suffix.to_string()),
    };
    let numbers = first.min(last)..=first.max(last);
    Some(numbers.map(|n| format!("{prefix}{n}{suffix}")).collect())
}

/// The name before the braces and the members between them.
fn list(name: &str) -> Option<(String, Vec<String>)> {
    let mut before = None;
    let opens = name.char_indices().find_map(|(at, letter)| {
        let found = letter == '{' && !is_mark(before);
        before = Some(letter);
        found.then_some(at)
    })?;
    let prefix = &name[..opens];
    if prefix.contains([' ', '[', ']']) {
        return None;
    }
    let mut members = vec![String::new()];
    let mut depth = 0;
    let mut before = None;
    for letter in name[opens + 1..].chars() {
        let last = members.last_mut()?;
        match letter {
            '{' if is_mark(before) => depth += 1,
            '{' => return None,
            '}' if depth == 0 => {
                members.retain(|member| !member.is_empty());
                return Some((prefix.to_string(), members));
            }
            '}' => depth -= 1,
            _ => {}
        }
        if matches!(letter, ' ' | ',') {
            members.push(String::new());
        } else {
            last.push(letter);
        }
        before = Some(letter);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(name: &str) -> Vec<String> {
        let aliases = [("I2C".to_string(), vec!["SDA".into(), "SCL".into()])];
        let bus = Bus::parse(name, &aliases);
        let members = bus.map(|bus| bus.members).unwrap_or_default();
        members.into_iter().map(|member| member.name).collect()
    }

    #[test]
    fn a_bus_stands_for_its_members() {
        assert_eq!(names("D[2..0]"), ["D0", "D1", "D2"]);
        assert_eq!(names("TX[1..2]+"), ["TX1+", "TX2+"]);
        assert_eq!(names("~{CS[0..1]}"), ["~{CS0}", "~{CS1}"]);
        assert_eq!(names("A_{[0..1]}"), ["A0", "A1"]);
        assert_eq!(names("USB{DP DM}"), ["USB.DP", "USB.DM"]);
        assert_eq!(names("{~{CS} D[0..1]}"), ["~{CS}", "D0", "D1"]);
        assert_eq!(names("S{I2C, INT}"), ["S.SDA", "S.SCL", "S.INT"]);
        for net in [
            "D0", "~{RESET}", "V_{CC}", "I2C", "A[3]", "D[1..1]", "a [0..1]",
        ] {
            assert_eq!(names(net), Vec::<String>::new(), "{net}");
        }
    }

    #[test]
    fn members_of_two_buses_go_together() {
        let bus = |name| Bus::parse(name, &[]).unwrap();
        let data = bus("DATA[8..15]");
        assert_eq!(data.matching(&bus("D[0..3]"), 2), Some(2));
        assert_eq!(bus("D[0..3]").matching(&data, 5), None);
        let usb = bus("USB{DM DP}");
        assert_eq!(usb.matching(&bus("HOST{DP DM}"), 0), Some(1));
        assert_eq!(usb.matching(&bus("HOST{ID}"), 0), None);
    }
}
