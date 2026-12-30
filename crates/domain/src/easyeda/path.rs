//! SVG path data as EasyEDA stores it in `ARC` and `SOLIDREGION` shapes.
//!
//! Lowercase commands are relative to the current point; every step here is
//! in absolute canvas units.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Move((f64, f64)),
    Line((f64, f64)),
    Arc {
        from: (f64, f64),
        radius_x: f64,
        radius_y: f64,
        phi: f64,
        large: bool,
        sweep: bool,
        to: (f64, f64),
    },
    /// Back to the start of the current subpath.
    Close((f64, f64)),
}

/// A command letter outside M, L, H, V, A, Z (either case).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported(pub char);

pub fn steps(path: &str) -> Result<Vec<Step>, Unsupported> {
    let mut steps = Vec::new();
    let mut cursor = (0.0, 0.0);
    let mut start = (0.0, 0.0);
    for (letter, args) in commands(path) {
        let relative = letter.is_ascii_lowercase();
        let base = |cursor: (f64, f64)| if relative { cursor } else { (0.0, 0.0) };
        match letter.to_ascii_uppercase() {
            'M' => {
                for (index, [x, y]) in args.as_chunks().0.iter().enumerate() {
                    let at = base(cursor);
                    cursor = (at.0 + x, at.1 + y);
                    // Pairs after the first are implicit line-tos.
                    if index == 0 {
                        start = cursor;
                        steps.push(Step::Move(cursor));
                    } else {
                        steps.push(Step::Line(cursor));
                    }
                }
            }
            'L' => {
                for [x, y] in args.as_chunks().0 {
                    let at = base(cursor);
                    cursor = (at.0 + x, at.1 + y);
                    steps.push(Step::Line(cursor));
                }
            }
            'H' => {
                for x in &args {
                    cursor.0 = base(cursor).0 + x;
                    steps.push(Step::Line(cursor));
                }
            }
            'V' => {
                for y in &args {
                    cursor.1 = base(cursor).1 + y;
                    steps.push(Step::Line(cursor));
                }
            }
            'A' => {
                for [radius_x, radius_y, phi, large, sweep, x, y] in args.as_chunks().0 {
                    let at = base(cursor);
                    let to = (at.0 + x, at.1 + y);
                    steps.push(Step::Arc {
                        from: cursor,
                        radius_x: *radius_x,
                        radius_y: *radius_y,
                        phi: *phi,
                        large: *large != 0.0,
                        sweep: *sweep != 0.0,
                        to,
                    });
                    cursor = to;
                }
            }
            'Z' => {
                cursor = start;
                steps.push(Step::Close(start));
            }
            _ => return Err(Unsupported(letter)),
        }
    }
    Ok(steps)
}

/// Command letters with their numbers. Accepts commas, glued letters
/// (`M10 10L20 20`), signs as separators (`10-5`) and exponents.
fn commands(path: &str) -> Vec<(char, Vec<f64>)> {
    let mut out: Vec<(char, Vec<f64>)> = Vec::new();
    let chars: Vec<char> = path.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_ascii_alphabetic() {
            out.push((ch, Vec::new()));
            index += 1;
        } else if ch.is_ascii_digit() || matches!(ch, '+' | '-' | '.') {
            let (value, next) = number(&chars, index);
            if let (Some(value), Some(last)) = (value, out.last_mut()) {
                last.1.push(value);
            }
            index = next.max(index + 1);
        } else {
            index += 1;
        }
    }
    out
}

fn number(chars: &[char], from: usize) -> (Option<f64>, usize) {
    let mut end = from;
    if matches!(chars.get(end), Some('+' | '-')) {
        end += 1;
    }
    let mut dot = false;
    while let Some(&ch) = chars.get(end) {
        if ch.is_ascii_digit() {
            end += 1;
        } else if ch == '.' && !dot {
            dot = true;
            end += 1;
        } else {
            break;
        }
    }
    if matches!(chars.get(end), Some('e' | 'E')) {
        let mut exp = end + 1;
        if matches!(chars.get(exp), Some('+' | '-')) {
            exp += 1;
        }
        if chars.get(exp).is_some_and(char::is_ascii_digit) {
            while chars.get(exp).is_some_and(char::is_ascii_digit) {
                exp += 1;
            }
            end = exp;
        }
    }
    let text: String = chars[from..end].iter().collect();
    let value = text.parse::<f64>().ok().filter(|value| value.is_finite());
    (value, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_commands_keep_their_coordinates() {
        let steps = steps("M 10 20 L 30 20 H 40 V 50 Z").unwrap();
        assert_eq!(
            steps,
            vec![
                Step::Move((10.0, 20.0)),
                Step::Line((30.0, 20.0)),
                Step::Line((40.0, 20.0)),
                Step::Line((40.0, 50.0)),
                Step::Close((10.0, 20.0)),
            ]
        );
    }

    #[test]
    fn relative_commands_move_from_the_current_point() {
        let steps = steps("m 10 20 l 5 0 h 5 v -10 z l 1 1").unwrap();
        assert_eq!(
            steps,
            vec![
                Step::Move((10.0, 20.0)),
                Step::Line((15.0, 20.0)),
                Step::Line((20.0, 20.0)),
                Step::Line((20.0, 10.0)),
                Step::Close((10.0, 20.0)),
                Step::Line((11.0, 21.0)),
            ]
        );
    }

    #[test]
    fn a_relative_arc_ends_relative_to_its_start() {
        let steps = steps("M 100 100 a 5 5 0 0 1 10 0").unwrap();
        assert_eq!(
            steps[1],
            Step::Arc {
                from: (100.0, 100.0),
                radius_x: 5.0,
                radius_y: 5.0,
                phi: 0.0,
                large: false,
                sweep: true,
                to: (110.0, 100.0),
            }
        );
    }

    #[test]
    fn extra_move_pairs_are_lines_and_compact_numbers_split() {
        let steps = steps("M10,10 20-5L1e1 .5.5").unwrap();
        assert_eq!(
            steps,
            vec![
                Step::Move((10.0, 10.0)),
                Step::Line((20.0, -5.0)),
                Step::Line((10.0, 0.5)),
            ]
        );
        // The trailing ".5" has no partner and is ignored.
    }

    #[test]
    fn curves_are_reported_as_unsupported() {
        assert_eq!(steps("M 0 0 C 1 1 2 2 3 3"), Err(Unsupported('C')));
        assert_eq!(steps("M 0 0 q 1 1 2 2"), Err(Unsupported('q')));
    }
}
