/// Which face of the board a drawing shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Front of the board, KiCad `F.*`.
    Front,
    /// Bottom of the board, KiCad `B.*`, mirrored.
    Back,
}

impl Side {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            // `side` is the older name of the front face.
            "front" | "side" => Some(Self::Front),
            "back" => Some(Self::Back),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Back => "back",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_two_face_names() {
        assert_eq!(Side::parse("front"), Some(Side::Front));
        assert_eq!(Side::parse("side"), Some(Side::Front));
        assert_eq!(Side::parse("back"), Some(Side::Back));
        assert_eq!(Side::parse("top"), None);
        assert_eq!(Side::Back.as_str(), "back");
    }
}
