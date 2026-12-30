//! The V-cuts of a board on the plot of its outline, where a fabricator looks for
//! them. In the board they are on a layer of their own, because KiCad takes every
//! line on `Edge.Cuts` for a piece of the outline.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use super::board::EDGE;
use super::once::Whole;
use super::own::named_v_cut;
use crate::fabrication::KiCad;
use crate::form::{Edits, Form};
use crate::layout::quoted;
use crate::scratch::ScratchDir;

/// What the plot of the outline says about itself.
const PROFILE: &str = "TF.FileFunction,Profile";

/// The layer of the V-cuts that the boards of a panel have, each with its name. All
/// that is on it gets into the file of the outline, so it cannot be something else on
/// one of them.
pub(super) fn of_all<'a>(boards: &[(&'a str, Whole)]) -> Result<Option<String>> {
    let own = |board: &Whole| named_v_cut(board.text, board.root);
    let mut with_cuts = boards
        .iter()
        .filter_map(|(name, board)| Some((*name, own(board)?)));
    let Some((first, layer)) = with_cuts.next() else {
        return Ok(None);
    };
    let differs = |(_, board): &&(&'a str, Whole)| match own(board) {
        Some(other) => other != layer,
        None => {
            let items = board.root.children(board.text).into_iter();
            let mut items = items.filter(|item| !board.is_setting(*item));
            items.any(|item| is_on(board.text, item, &layer))
        }
    };
    if let Some((other, _)) = boards.iter().find(differs) {
        bail!("{first} has its V-cuts on the layer {layer}, and {other} has them on another one, or something else on {layer}. The file of the outline takes all that is on it. Give the V-cuts the same layer on every board, and that layer nothing else");
    }
    Ok(Some(layer))
}

/// Whether something in an item is on a layer.
fn is_on(text: &str, item: Form, layer: &str) -> bool {
    item.children(text)
        .into_iter()
        .any(|child| match child.head(text) {
            "layer" | "layers" => {
                let mut names = (0..).map_while(|index| child.string(text, index));
                names.any(|own| own == layer)
            }
            _ => is_on(text, child, layer),
        })
}

/// The board with its V-cuts on the layer of the outline, or `None` without any.
fn with_cuts_on_edge(text: &str) -> Option<String> {
    let root = Form::first(text)?;
    let layer = named_v_cut(text, root)?;
    let mut edits = Edits::default();
    let mut has_cuts = false;
    for item in root.children(text) {
        if !item.head(text).starts_with("gr_") {
            continue;
        }
        let own = item.child(text, "layer");
        let is_cut = |own: &Form| own.string(text, 0).as_deref() == Some(&layer);
        if let Some(own) = own.filter(is_cut) {
            edits.replace(own, format!("(layer {})", quoted(EDGE)));
            has_cuts = true;
        }
    }
    has_cuts.then(|| edits.made_in(text))
}

impl KiCad {
    /// Plots the outline once more with the V-cuts and puts it in the place of
    /// the one in `gerbers`.
    pub(crate) fn add_v_cuts(&self, board: &Path, gerbers: &Path) -> Result<()> {
        let text = std::fs::read_to_string(board);
        let text = text.with_context(|| format!("read {}", board.display()))?;
        let Some(text) = with_cuts_on_edge(&text) else {
            return Ok(());
        };
        let dir = ScratchDir::new("v-cut");
        // The files are named after the board.
        let copy = dir.join(board.file_name().context("the board has no name")?);
        std::fs::write(&copy, text)?;
        let plots = dir.join("plots");
        std::fs::create_dir(&plots)?;
        self.plot(&copy, None, &plots)?;
        let (new, old) = (outline_plot(&plots)?, outline_plot(gerbers)?);
        std::fs::copy(new, old).context("write the outline with the V-cuts")?;
        Ok(())
    }
}

fn outline_plot(folder: &Path) -> Result<PathBuf> {
    let files = std::fs::read_dir(folder)?.filter_map(|file| Some(file.ok()?.path()));
    let mut plots = files.filter(|file| {
        let text = std::fs::read(file).unwrap_or_default();
        // It is in the first lines.
        let head = String::from_utf8_lossy(&text[..text.len().min(2000)]).into_owned();
        head.contains(PROFILE)
    });
    plots.next().context(
        "the plot settings of the board leave out Edge.Cuts, so the V-cuts have no file to be in. Turn it on in the plot dialog of KiCad and save the board",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_v_cuts_of_all_boards_are_on_one_layer() {
        let board = |layers: &str, on: &str| {
            format!("(kicad_pcb (layers {layers}) (footprint \"F\" (fp_line (layers \"{on}\" \"F.Mask\"))))")
        };
        let cuts = "(39 \"User.1\" user \"V-Cut\")";
        let own = board(cuts, "User.1");
        let of = |other: &str| {
            let whole = |text| Whole {
                text,
                root: Form::first(text).unwrap(),
            };
            of_all(&[("a", whole(other)), ("b", whole(&own))]).map_err(|error| error.to_string())
        };
        assert_eq!(of(&own), Ok(Some("User.1".into())));
        assert_eq!(
            of(&board("(39 \"User.1\" user)", "User.2")),
            Ok(Some("User.1".into()))
        );
        for other in [
            board("(39 \"User.1\" user \"Notes\")", "User.1"),
            board("(41 \"User.2\" user \"V-Cut\")", "User.2"),
        ] {
            let error = of(&other).unwrap_err();
            assert!(error.contains("a ") && error.contains("b "), "{error}");
        }
    }

    #[test]
    fn only_what_is_on_the_layer_of_that_name_goes_to_the_outline() {
        let board = |name: &str| {
            format!(
                "(kicad_pcb (layers (25 \"Edge.Cuts\" user) (39 \"User.1\" user \"{name}\") (41 \"User.2\" user))\n(gr_line (start 0 0) (end 1 1) (layer \"User.1\"))\n(gr_text \"V-CUT\" (at 1 1) (layer \"User.1\"))\n(gr_line (start 0 0) (end 2 2) (layer \"User.2\")))"
            )
        };
        let made = with_cuts_on_edge(&board("V-Cut")).unwrap();
        assert_eq!(made.matches("(layer \"Edge.Cuts\")").count(), 2, "{made}");
        assert!(made.contains("(end 2 2) (layer \"User.2\")"), "{made}");
        assert_eq!(with_cuts_on_edge(&board("Notes")), None);
    }
}
