//! Addresses of the web that stand in a text without the marks of a link. The
//! source of a limit is often written so.

use super::{Span, Style};

const SCHEMES: [&str; 2] = ["https://", "http://"];

/// Makes a link of each address in `span`.
pub fn linked(span: Span) -> Vec<Span> {
    if span.style.code || span.style.link.is_some() {
        return vec![span];
    }
    let mut out = Vec::new();
    let mut rest = span.text.as_str();
    let mut add = |text: &str, link: Option<String>| {
        if !text.is_empty() {
            out.push(Span {
                text: text.into(),
                style: Style {
                    link,
                    ..span.style.clone()
                },
            });
        }
    };
    while let Some((start, end)) = first_address(rest) {
        add(&rest[..start], None);
        add(&rest[start..end], Some(rest[start..end].into()));
        rest = &rest[end..];
    }
    add(rest, None);
    out
}

/// Where the first address in `text` begins and ends.
fn first_address(text: &str) -> Option<(usize, usize)> {
    let starts = text.char_indices().map(|(at, _)| at);
    starts.into_iter().find_map(|start| {
        let own = &text[start..];
        let scheme = SCHEMES.iter().find(|scheme| own.starts_with(**scheme))?;
        let end = own.find(|c: char| c.is_whitespace() || "<>\"|".contains(c));
        let address = without_punctuation(&own[..end.unwrap_or(own.len())]);
        (address.len() > scheme.len()).then_some((start, start + address.len()))
    })
}

/// A full stop or a bracket behind an address belongs to the sentence, unless the
/// bracket was opened in the address.
fn without_punctuation(mut address: &str) -> &str {
    while let Some(last) = address.chars().last() {
        let count = |sign| address.matches(sign).count();
        let is_closing = last == ')' && count('(') >= count(')');
        if is_closing || !".,;:!?'*)]".contains(last) {
            break;
        }
        address = &address[..address.len() - last.len_utf8()];
    }
    address
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(text: &str) -> Vec<String> {
        let span = Span {
            text: text.into(),
            style: Style::default(),
        };
        let all = linked(span);
        let whole: String = all.iter().map(|span| span.text.as_str()).collect();
        assert_eq!(whole, text);
        all.into_iter().filter_map(|span| span.style.link).collect()
    }

    #[test]
    fn an_address_in_a_sentence_is_a_link_without_the_punctuation_behind_it() {
        assert_eq!(
            links("Siehe https://a.eu/b, (http://c.eu/d_(e)) und https://f.eu."),
            ["https://a.eu/b", "http://c.eu/d_(e)", "https://f.eu"]
        );
        assert!(links("żółć https:// and ftp://x").is_empty());
    }
}
