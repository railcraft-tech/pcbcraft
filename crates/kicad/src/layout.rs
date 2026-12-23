//! Text of KiCad files the way KiCad itself writes it, so a file that both
//! wrote to does not change all over at the next save.

/// Points stay on one line up to this column.
const POINTS_WRAP: usize = 99;
/// Words of one form go on in the next line from this column on.
const WORDS_WRAP: usize = 72;

/// A form with every inner form on a line of its own. `depth` is how many forms
/// are around it. The first line is not indented.
pub(crate) fn laid_out(form: &str, depth: usize) -> String {
    let mut out = String::with_capacity(form.len() * 2);
    let mut depth = depth;
    // KiCad counts every letter and every tab as one.
    let mut column = depth;
    let new_line = |out: &mut String, depth: usize| {
        out.push('\n');
        out.extend(std::iter::repeat_n('\t', depth));
        depth
    };
    let mut last = '\0';
    let (mut in_string, mut is_escaped) = (false, false);
    let (mut in_points, mut has_wrapped) = (false, false);
    let mut letters = form.chars().peekable();
    while let Some(letter) = letters.next() {
        if in_string {
            in_string = letter != '"' || is_escaped;
            is_escaped = letter == '\\' && !is_escaped;
            out.push(letter);
            column += letter.len_utf8();
            last = letter;
            continue;
        }
        match letter {
            '(' => {
                let is_point = letters.clone().take(3).eq("xy ".chars());
                if out.is_empty() {
                    column += 1;
                } else if in_points && is_point && column < POINTS_WRAP {
                    out.push(' ');
                    column += 2;
                } else {
                    column = new_line(&mut out, depth) + 1;
                }
                out.push('(');
                in_points = is_point;
                depth += 1;
            }
            ')' => {
                depth = depth.saturating_sub(1);
                if last == ')' || has_wrapped {
                    column = new_line(&mut out, depth);
                    has_wrapped = false;
                }
                out.push(')');
                column += 1;
            }
            space if space.is_whitespace() => {
                while letters.next_if(|next| next.is_whitespace()).is_some() {}
                let is_needed = last != '(' && !matches!(letters.peek(), Some('(' | ')') | None);
                if !is_needed {
                    continue;
                }
                if in_points || column < WORDS_WRAP {
                    out.push(' ');
                    column += 1;
                } else {
                    column = new_line(&mut out, depth);
                    has_wrapped = true;
                }
                continue;
            }
            _ => {
                in_string = letter == '"';
                out.push(letter);
                column += letter.len_utf8();
            }
        }
        last = letter;
    }
    out
}

/// A string with its quotes.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for letter in text.chars() {
        match letter {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' | '"' => out.extend(['\\', letter]),
            _ => out.push(letter),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inner_forms_stand_on_lines_of_their_own() {
        let form =
            "(wire (pts (xy 1 2)(xy 3 4))\n (stroke  (width 0) (type default) ) (uuid \"a (b\"))";
        let expected = "(wire\n\t\t(pts\n\t\t\t(xy 1 2) (xy 3 4)\n\t\t)\n\t\t(stroke\n\t\t\t(width 0)\n\t\t\t(type default)\n\t\t)\n\t\t(uuid \"a (b\")\n\t)";
        assert_eq!(laid_out(form, 1), expected);
        assert_eq!(laid_out(expected, 1), expected);
    }

    #[test]
    fn long_lists_go_on_in_the_next_line() {
        let ids = ["\"0123456789012345678901234567890123\""; 5].join(" ");
        let text = laid_out(&format!("(group \"\" (members {ids}))"), 1);
        let lines: Vec<&str> = text.lines().collect();
        // Two ids of 36 letters fit in front of column 72.
        assert_eq!(lines.len(), 6, "{text}");
        assert!(lines[1].starts_with("\t\t(members \"0123"), "{text}");
        assert!(lines[2].starts_with("\t\t\t\"0123"), "{text}");
        assert_eq!(lines[4..], ["\t\t)", "\t)"], "{text}");
    }

    #[test]
    fn strings_keep_their_line_breaks_and_quotes() {
        assert_eq!(quoted("a\n\"b\"\\"), r#""a\n\"b\"\\""#);
        let form = r#"(text "a \"(b\" c\\" (at 1 2))"#;
        assert_eq!(
            laid_out(form, 0),
            "(text \"a \\\"(b\\\" c\\\\\"\n\t(at 1 2)\n)"
        );
    }
}
