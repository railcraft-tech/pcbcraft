//! The user guide, for those who have the program and not its repository. The
//! pages of the script API link to it.

use super::api::Page;

macro_rules! pages {
    ($($file:literal),* $(,)?) => {
        &[$(Page {
            file: $file,
            text: include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../docs/user-guide/",
                $file
            )),
        }),*]
    };
}

/// The pages of `docs/user-guide/`, and one for each type of test. The index has
/// nothing that the one of the script API needs.
pub static GUIDE: &[Page] = pages![
    "ai.md",
    "board-setup.md",
    "evidence.md",
    "exporting.md",
    "fields.md",
    "geometry.md",
    "ghdl.md",
    "jlcpcb.md",
    "kicad.md",
    "net-classes.md",
    "nets.md",
    "panels.md",
    "parts.md",
    "product.md",
    "report.md",
    "scripting.md",
    "spice.md",
    "stackups.md",
    "tests.md",
    "tests/Attributes.md",
    "tests/BoardStack.md",
    "tests/CatalogValue.md",
    "tests/CplRotation.md",
    "tests/DRCValidator.md",
    "tests/Divider.md",
    "tests/EMCValidator.md",
    "tests/ERCValidator.md",
    "tests/Enumeration.md",
    "tests/FootprintSync.md",
    "tests/FrequencyResponse.md",
    "tests/JLCPCBDFM.md",
    "tests/Logic.md",
    "tests/MetalClearance.md",
    "tests/Models3D.md",
    "tests/NetNames.md",
    "tests/PadMask.md",
    "tests/ParallelPassives.md",
    "tests/PartAvailability.md",
    "tests/PortImmunity.md",
    "tests/RadioIntegration.md",
    "tests/ResistorPower.md",
    "tests/RoutingAngles.md",
    "tests/SeriesPassives.md",
    "tests/Simulation.md",
    "tests/SpectrumLimits.md",
    "tests/ThermalVias.md",
    "tests/TimeConstant.md",
    "tests/VoltageRating.md",
];

/// The names of the pages, without those of the types of tests.
pub fn names() -> impl Iterator<Item = &'static str> {
    let own = GUIDE.iter().filter(|page| !page.file.contains('/'));
    own.map(|page| name_of(page.file))
}

/// The name of the page behind a path or a link.
fn name_of(file: &str) -> &str {
    let name = file.rsplit_once('/').map_or(file, |(_, name)| name);
    name.strip_suffix(".md").unwrap_or(name)
}

/// What somebody asks for: the name of a page or of a type of test, or a link as
/// pages have them, `../kicad.md#saving-a-schematic`.
#[derive(Debug, PartialEq, Eq)]
pub struct Link<'a> {
    pub name: &'a str,
    pub anchor: Option<&'a str>,
    /// It leads from a page of the script API to the guide.
    pub is_to_guide: bool,
}

impl<'a> Link<'a> {
    pub fn of(asked: &'a str) -> Self {
        let (file, anchor) = asked
            .split_once('#')
            .map_or((asked, None), |(file, anchor)| (file, Some(anchor)));
        let file = file.trim();
        Self {
            name: name_of(file),
            anchor,
            is_to_guide: file.starts_with("../"),
        }
    }

    pub fn is(&self, page: &Page) -> bool {
        name_of(page.file) == self.name
    }

    pub fn page(&self) -> Option<&'static Page> {
        GUIDE.iter().find(|page| self.is(page))
    }
}

/// A Markdown heading and everything in its section, including subsections.
pub fn section<'a>(text: &'a str, anchor: &str) -> Option<(&'a str, &'a str)> {
    let mut start = None;
    let mut offset = 0;
    let mut fence = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let marker = trimmed.as_bytes().first().copied();
        if matches!(marker, Some(b'`' | b'~')) {
            let len = trimmed
                .bytes()
                .take_while(|byte| Some(*byte) == marker)
                .count();
            if len >= 3 {
                match fence {
                    None => fence = Some((marker, len)),
                    Some((own, n))
                        if own == marker && len >= n && trimmed[len..].trim().is_empty() =>
                    {
                        fence = None
                    }
                    _ => {}
                }
            }
        }
        if fence.is_none() && line.starts_with('#') {
            let depth = line.bytes().take_while(|&byte| byte == b'#').count();
            if let Some(heading) = line[depth..].strip_prefix(' ') {
                let heading = heading.trim().trim_end_matches('#').trim_end();
                if let Some((from, level, title)) = start {
                    if depth <= level {
                        return Some((&text[from..offset], title));
                    }
                } else {
                    let slug: String = heading
                        .chars()
                        .filter_map(|ch| {
                            if ch.is_alphanumeric() || matches!(ch, '-' | '_') {
                                Some(ch)
                            } else if ch.is_whitespace() {
                                Some('-')
                            } else {
                                None
                            }
                        })
                        .flat_map(char::to_lowercase)
                        .collect();
                    if slug == anchor {
                        start = Some((offset, depth, heading));
                    }
                }
            }
        }
        offset += line.len();
    }
    start.map(|(from, _, title)| (&text[from..], title))
}
