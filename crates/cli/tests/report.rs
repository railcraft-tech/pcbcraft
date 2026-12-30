//! `pcbcraft export report`: Markdown files become one PDF whose text can be read
//! back, and what cannot be shown is said.

use std::path::PathBuf;
use std::process::Command;

use lopdf::content::Content;
use lopdf::Document;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("pcbcraft-report-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("charts")).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    /// The exit code, and what it says.
    fn export(&self, args: &[&str]) -> (Option<i32>, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
        command.args(["export", "report"]).args(args);
        let output = command.current_dir(&self.0).output().unwrap();
        (
            output.status.code(),
            String::from_utf8(output.stderr).unwrap(),
        )
    }

    /// The text of each page. The codes of the letters are those of UTF-16.
    fn read(&self, name: &str) -> Vec<String> {
        let pdf = Document::load(self.0.join(name)).unwrap();
        let page = |id| {
            let content = Content::decode(&pdf.get_page_content(id).unwrap()).unwrap();
            let shown = content.operations.iter().filter(|own| own.operator == "Tj");
            let text = shown.map(|own| {
                let codes = own.operands[0].as_str().unwrap().chunks(2);
                let codes = codes.map(|own| u16::from_be_bytes([own[0], own[1]]));
                String::from_utf16(&codes.collect::<Vec<_>>()).unwrap()
            });
            text.collect::<Vec<_>>().join("\n")
        };
        pdf.get_pages().into_values().map(page).collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn png() -> Vec<u8> {
    let mut png = Vec::new();
    let mut writer = png::Encoder::new(&mut png, 2, 2).write_header().unwrap();
    writer.write_image_data(&[0; 4]).unwrap();
    writer.finish().unwrap();
    png
}

#[test]
fn a_review_and_a_record_are_one_pdf_whose_text_can_be_read() {
    let folder = Folder::new("both");
    folder.write("charts/supply voltage.png", png());
    folder.write(
        "review.md",
        "# Przegląd płytki\n\nZażółć **gęślą** `VIN` ≤ 36 V\n\n\
         | Pytanie | Wynik |\n|---|---|\n| Impedancja | 0,12 Ω<br>przy 100 kHz |\n\n\
         ![Napięcie](charts/supply%20voltage.png)\n",
    );
    folder.write("record.md", "# What was checked\n\n- one\n  - SPI\\_CLK\n");
    let (code, notes) = folder.export(&["review.md", "record.md"]);
    assert_eq!(code, Some(0), "{notes}");
    assert!(notes.starts_with("Pages: 2\nWrote "), "{notes}");
    let pages = folder.read("review.pdf");
    let wanted = [
        "Przegląd płytki\nZażółć \ngęślą\n \nVIN\n ≤ 36 V\nPytanie\nWynik\nImpedancja\n\
         0,12 Ω\nprzy 100 kHz\nNapięcie\n1 / 2",
        "What was checked\n•\none\n–\nSPI_CLK\nPrzegląd płytki\n2 / 2",
    ];
    assert_eq!(pages, wanted);

    let first = std::fs::read(folder.0.join("review.pdf")).unwrap();
    let (code, _) = folder.export(&["review.md", "record.md", "-o", "again.pdf"]);
    assert_eq!(code, Some(0));
    assert!(first == std::fs::read(folder.0.join("again.pdf")).unwrap());

    folder.export(&["record.md", "--title", "Board C", "-o", "own.pdf"]);
    let own = folder.read("own.pdf");
    assert!(own[0].starts_with("Board C\nWhat was checked\n"), "{own:?}");
}

#[test]
fn every_picture_that_cannot_be_shown_is_named_and_nothing_is_written() {
    let folder = Folder::new("pictures");
    folder.write("photo.jpg", "JFIF");
    folder.write(
        "review.md",
        "# R\n\n![a](no.png)\n\n- ![b](photo.jpg)\n\n![c](https://a.eu/c.png)\n",
    );
    let (code, notes) = folder.export(&["review.md"]);
    assert_eq!(code, Some(1));
    for wanted in [
        "review.md:3: the picture no.png: there is no such file\n",
        "review.md:5: the picture photo.jpg: not a PNG",
        "review.md:7: the picture https://a.eu/c.png: nothing is loaded from the network",
    ] {
        assert!(notes.contains(wanted), "{notes}");
    }
    assert!(!folder.0.join("review.pdf").exists());
}

#[test]
fn letters_without_a_drawing_and_html_are_named() {
    let folder = Folder::new("letters");
    folder.write("review.md", "# R\n\n🔴 one 🔴 漢 ⚠️ ✅\n\na <b>c</b>\n");
    let (code, notes) = folder.export(&["review.md"]);
    assert_eq!(code, Some(0), "{notes}");
    let letters =
        "� stands for what the font does not have: 漢 (U+6F22, once), 🔴 (U+1F534, 2 times)";
    assert!(notes.contains(letters), "{notes}");
    assert!(notes.contains("review.md, line 5: HTML stands"), "{notes}");
    let pages = folder.read("review.pdf");
    assert!(pages[0].contains("� one � � ⚠ ✔\na <b>c</b>"), "{pages:?}");
}

#[test]
fn a_text_is_never_written_over_and_a_missing_one_is_named() {
    let folder = Folder::new("refused");
    folder.write("review.md", "# R\n");
    let (code, notes) = folder.export(&["review.md", "-o", "review.md"]);
    assert_eq!(code, Some(1));
    assert!(notes.contains("review.md would be written over"), "{notes}");
    assert_eq!(std::fs::read(folder.0.join("review.md")).unwrap(), b"# R\n");
    let (code, notes) = folder.export(&["review.md", "none.md"]);
    assert_eq!(code, Some(1));
    assert!(notes.contains("none.md cannot be read"), "{notes}");
}
