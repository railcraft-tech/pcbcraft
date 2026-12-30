//! Adds entries to a list in a YAML text without writing the rest of it anew,
//! so that comments, blank lines, and the order stay as somebody wrote them.
//!
//! It knows the usual ways to write such a file, not all of them. The caller
//! reads the result again, and refuses it when it does not say what it should.

/// How deep a new level goes when the text shows no other habit.
const STEP: usize = 2;

/// Adds `entries` to the list at `path`, and makes what is not there yet.
/// `None` when the text is written in a way that this does not know.
pub(super) fn add_to_list(text: &str, path: &[&str], entries: &[String]) -> Option<String> {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut block = Block {
        from: 0,
        to: lines.len(),
        least: 0,
    };
    for (depth, key) in path.iter().enumerate() {
        let is_last = depth + 1 == path.len();
        let Some(at) = block.key(&lines, key) else {
            let indent = block.indent(&lines);
            let new = new_block(&path[depth..], entries, indent)?;
            lines.splice(block.end(&lines)..block.end(&lines), new);
            return Some(joined(text, &lines));
        };
        let (head, value, comment) = parts(&lines[at])?;
        let below = block.below(&lines, at);
        match value {
            "" => block = below,
            "{}" | "[]" | "~" | "null" => {
                if is_last && entries.is_empty() {
                    return Some(joined(text, &lines));
                }
                lines[at] = format!("{head}{comment}");
                block = below;
            }
            // A list in one line stays one.
            _ if is_last => {
                let inner = value.strip_prefix('[')?.strip_suffix(']')?.trim();
                let old = (!inner.is_empty()).then(|| inner.to_string());
                let new: Option<Vec<String>> = entries.iter().map(|own| scalar(own)).collect();
                let all: Vec<String> = old.into_iter().chain(new?).collect();
                let all = all.join(", ");
                lines[at] = format!("{head} [{all}]{comment}");
                return Some(joined(text, &lines));
            }
            _ => return None,
        }
    }
    let indent = block.indent(&lines);
    let new: Option<Vec<String>> = entries.iter().map(|own| item(own, indent)).collect();
    lines.splice(block.end(&lines)..block.end(&lines), new?);
    Some(joined(text, &lines))
}

/// The lines that belong to one key.
#[derive(Debug, Clone, Copy)]
struct Block {
    from: usize,
    to: usize,
    /// How far in it is when it has no line yet.
    least: usize,
}

impl Block {
    fn filled<'a>(&self, lines: &'a [String]) -> impl Iterator<Item = (usize, &'a str)> {
        let range = self.from..self.to;
        let all = range.map(|index| (index, lines[index].as_str()));
        all.filter(|(_, line)| is_filled(line))
    }

    fn indent(&self, lines: &[String]) -> usize {
        let first = self.filled(lines).next();
        first.map_or(self.least, |(_, line)| depth(line))
    }

    /// Behind its last line that says something. A comment after it may be about
    /// what follows.
    fn end(&self, lines: &[String]) -> usize {
        self.filled(lines)
            .last()
            .map_or(self.from, |(index, _)| index + 1)
    }

    fn key(&self, lines: &[String], key: &str) -> Option<usize> {
        let indent = self.indent(lines);
        let mut own = self
            .filled(lines)
            .filter(|(_, line)| depth(line) == indent)
            .filter(|(_, line)| parts(line).is_some_and(|(head, ..)| is_key(head, key)));
        own.next().map(|(index, _)| index)
    }

    /// What stands under the key in line `at`. The entries of a list may be as
    /// far in as their key.
    fn below(&self, lines: &[String], at: usize) -> Self {
        let own = depth(&lines[at]);
        let is_outside = |line: &str| {
            let is_entry = line.trim_start().starts_with('-');
            depth(line) < own || depth(line) == own && !is_entry
        };
        let mut after = self.filled(lines).filter(|(index, _)| *index > at);
        let to = after.find(|(_, line)| is_outside(line));
        Self {
            from: at + 1,
            to: to.map_or(self.to, |(index, _)| index),
            least: own + STEP,
        }
    }
}

fn is_filled(line: &str) -> bool {
    let line = line.trim();
    !line.is_empty() && !line.starts_with('#')
}

fn depth(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// The key with its colon, the value, and the comment with the space before it.
fn parts(line: &str) -> Option<(&str, &str, &str)> {
    let colon = line.find(": ").or_else(|| line.trim_end().rfind(':'))?;
    let (head, rest) = line.split_at(colon + 1);
    let value = rest.find(" #").map_or(rest, |at| &rest[..at]).trim_end();
    let comment = &rest[value.len()..];
    Some((head, value.trim(), comment))
}

fn is_key(head: &str, key: &str) -> bool {
    let name = head.trim().trim_end_matches(':').trim_end();
    let bare = |quote: char| name.strip_prefix(quote)?.strip_suffix(quote);
    bare('"').or_else(|| bare('\'')).unwrap_or(name) == key
}

fn new_block(path: &[&str], entries: &[String], indent: usize) -> Option<Vec<String>> {
    let mut lines = Vec::new();
    let mut indent = indent;
    for (index, key) in path.iter().enumerate() {
        let is_empty = index + 1 == path.len() && entries.is_empty();
        let value = if is_empty { " []" } else { "" };
        lines.push(format!("{}{}:{value}", " ".repeat(indent), scalar(key)?));
        indent += STEP;
    }
    for own in entries {
        lines.push(item(own, indent)?);
    }
    Some(lines)
}

fn item(entry: &str, indent: usize) -> Option<String> {
    Some(format!("{}- {}", " ".repeat(indent), scalar(entry)?))
}

/// The text as YAML, in quotes when it needs them.
fn scalar(text: &str) -> Option<String> {
    let yaml = serde_yaml::to_string(text).ok()?;
    let yaml = yaml.trim_end();
    (!yaml.contains('\n')).then(|| yaml.to_string())
}

/// With the line ends of the old text.
fn joined(old: &str, lines: &[String]) -> String {
    let end = if old.contains("\r\n") { "\r\n" } else { "\n" };
    lines.join(end) + end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn added(text: &str, group: &str, entries: &[&str]) -> Option<String> {
        let entries: Vec<String> = entries.iter().map(|own| own.to_string()).collect();
        add_to_list(text, &["tests", "groups", group], &entries)
    }

    #[test]
    fn everything_that_somebody_wrote_stays() {
        let text = "\
# The board of the radio.
tests:
  skipped:
    - EMCValidator.stackup # two layers

  groups:
    quick:   # before each commit
      - power
      # The next one is slow.
      - angles
    # Needs the net.
    supplier:
      - stock

panels: {}
";
        let new = added(text, "quick", &["hold up", "eft"]).unwrap();
        let on_windows = added(&text.replace("\n", "\r\n"), "quick", &["hold up", "eft"]);
        assert_eq!(on_windows.unwrap(), new.replace("\n", "\r\n"));
        let own = "      - angles\n      - hold up\n      - eft\n    # Needs the net.\n";
        assert_eq!(
            new,
            text.replace("      - angles\n    # Needs the net.\n", own)
        );
        let new = added(text, "pcb", &["drc"]).unwrap();
        let own = "      - stock\n    pcb:\n      - drc\n\npanels";
        assert_eq!(new, text.replace("      - stock\n\npanels", own));
    }

    #[test]
    fn what_is_not_there_yet_is_made() {
        let all = "tests:\n  groups:\n    quick:\n      - a\n";
        for text in ["", "tests:\n", "tests: {}\n", "tests:\n  groups:\n"] {
            assert_eq!(added(text, "quick", &["a"]).as_deref(), Some(all));
        }
        let text = "tests:\n  groups:\n    quick: [] # none yet\n";
        let own = "tests:\n  groups:\n    quick: # none yet\n      - a\n";
        assert_eq!(added(text, "quick", &["a"]).as_deref(), Some(own));
        assert_eq!(added(text, "quick", &[]).as_deref(), Some(text));
        let empty = "tests:\n  groups:\n    quick: []\n";
        assert_eq!(added("", "quick", &[]).as_deref(), Some(empty));
        // Four in, and the entries as far in as their key.
        let text = "tests:\n    groups:\n        quick:\n        - a\n        pcb:\n        - b\n";
        let own = text.replace("- a\n", "- a\n        - c\n");
        assert_eq!(added(text, "quick", &["c"]), Some(own));
    }

    #[test]
    fn a_list_in_one_line_stays_one() {
        let text = "tests:\n  groups:\n    quick: [a, \"b\"]  # fast\n";
        let own = "tests:\n  groups:\n    quick: [a, \"b\", c]  # fast\n";
        assert_eq!(added(text, "quick", &["c"]).as_deref(), Some(own));
        for text in [
            "tests: { groups: { quick: [a] } }\n",
            "tests:\n  groups:\n    quick: [a,\n      b]\n",
        ] {
            assert_eq!(added(text, "quick", &["c"]), None);
        }
    }
}
