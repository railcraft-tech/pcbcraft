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

/// The pages of `docs/user-guide/`. Its index has nothing that the one of the
/// script API needs.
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
];

/// What somebody asks for: the name of a page, or a link as pages have them,
/// `../kicad.md#saving-a-schematic`.
#[derive(Debug, PartialEq, Eq)]
pub struct Link<'a> {
    pub name: &'a str,
    /// It leads from a page of the script API to the guide.
    pub is_to_guide: bool,
}

impl<'a> Link<'a> {
    pub fn of(asked: &'a str) -> Self {
        let file = asked.split('#').next().unwrap_or(asked).trim();
        let (folder, name) = file.rsplit_once('/').unwrap_or(("", file));
        Self {
            name: name.strip_suffix(".md").unwrap_or(name),
            is_to_guide: folder == "..",
        }
    }

    pub fn is(&self, page: &Page) -> bool {
        page.file.strip_suffix(".md") == Some(self.name)
    }

    pub fn page(&self) -> Option<&'static Page> {
        GUIDE.iter().find(|page| self.is(page))
    }
}
