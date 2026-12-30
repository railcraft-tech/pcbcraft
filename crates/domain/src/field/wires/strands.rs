//! The wires of a net as straight pieces of copper with a place, for whoever
//! needs to know more of them than a resistance.

use crate::geometry::{contains, Source};

use super::{away, narrow_side, Form as PieceForm, Inner, Point, Way, Wires, TOUCH_MM};

/// A square with less copper than this share carries nothing.
const LEAST_SHARE: f64 = 0.05;

/// A straight piece of copper between two nodes.
#[derive(Debug, Clone, PartialEq)]
pub struct Strand {
    pub ends: [usize; 2],
    pub form: Form,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Form {
    /// Along a track, or from square to square in a pour.
    Flat {
        layer: usize,
        from: Point,
        to: Point,
        width: f64,
        is_pour: bool,
    },
    /// On the wall of a hole, through the insulation below a layer.
    Wall {
        at: Point,
        layer: usize,
        diameter: f64,
    },
    /// Both ends are one piece, such as a pad with the terminal on it.
    Joint,
    /// Around something that touches a pour, up to so many times its size.
    Contact { layer: usize, times: f64 },
    /// Between two things that touch a pour. It is there in case the squares
    /// between them are not.
    Neck {
        layer: usize,
        from: Point,
        to: Point,
    },
}

impl Wires<'_> {
    pub fn nodes(&self) -> usize {
        self.nodes
    }

    /// The node of a pad, a via, or a pour that is one piece.
    pub fn node_of(&self, shape: usize) -> Option<usize> {
        self.middle(shape)
    }

    /// The pieces, and how many nodes there are with those in the bends of tracks.
    pub fn strands(&self) -> (Vec<Strand>, usize) {
        let mut own = Vec::with_capacity(self.wires.len());
        let mut nodes = self.nodes;
        for wire in &self.wires {
            let form = match wire.way {
                Way::Wall {
                    at,
                    layer,
                    diameter,
                } => Form::Wall {
                    at,
                    layer,
                    diameter,
                },
                Way::Track { piece, from, to } => {
                    let piece = &self.pieces[piece];
                    let PieceForm::Track { line, radius } = &piece.form else {
                        continue;
                    };
                    let mut points = line.part(from, to);
                    points.dedup_by(|a, b| away(*a, *b) < TOUCH_MM);
                    let mut before = wire.ends[0];
                    let count = points.len().saturating_sub(1);
                    // The same copper is there as a part of a pad or a pour.
                    if count > 0 && self.is_twice(piece.layer, line.at((from + to) / 2.0)) {
                        continue;
                    }
                    for (index, pair) in points.windows(2).enumerate() {
                        let after = match index + 1 == count {
                            true => wire.ends[1],
                            false => {
                                nodes += 1;
                                nodes - 1
                            }
                        };
                        own.push(Strand {
                            ends: [before, after],
                            form: Form::Flat {
                                layer: piece.layer,
                                from: pair[0],
                                to: pair[1],
                                width: radius * 2.0,
                                is_pour: false,
                            },
                        });
                        before = after;
                    }
                    if count > 0 {
                        continue;
                    }
                    Form::Joint
                }
                Way::Inside { piece, inner, .. } => {
                    let layer = self.pieces[piece].layer;
                    match inner {
                        Inner::Pad { to, width } => self.rim(piece, to, width),
                        Inner::Shared => Form::Joint,
                        Inner::Square { share, .. } if share <= LEAST_SHARE => continue,
                        Inner::Square {
                            from, to, width, ..
                        } => Form::Flat {
                            layer,
                            from,
                            to,
                            width,
                            is_pour: true,
                        },
                        Inner::Contact { times } => Form::Contact { layer, times },
                        Inner::Neck { from, to } => Form::Neck { layer, from, to },
                    }
                }
            };
            own.push(Strand {
                ends: wire.ends,
                form,
            });
        }
        (own, nodes)
    }

    /// Whether a place on a track lies in other copper that has room for a
    /// current in all directions.
    fn is_twice(&self, layer: usize, at: Point) -> bool {
        let mut own = self.pieces.iter();
        own.any(|own| {
            !matches!(own.form, PieceForm::Track { .. })
                && own.layer == layer
                && own.window.contains_x(at.x)
                && own.window.contains_y(at.y)
                && contains(&own.shape.occupied, at)
        })
    }

    /// From the middle of a pad or a via, where a part or the wall of the hole
    /// is, to a place where something of a width touches it.
    fn rim(&self, piece: usize, to: Point, width: f64) -> Form {
        let own = &self.pieces[piece];
        let from = own.marks[0].at;
        let is_plane = !matches!(own.shape.source, Source::Pad | Source::Via);
        if is_plane || away(from, to) < TOUCH_MM {
            return Form::Joint;
        }
        // The current spreads on its way.
        let narrow = narrow_side(own.window);
        let width = match width > TOUCH_MM {
            true => (narrow * width).sqrt(),
            false => narrow,
        };
        Form::Flat {
            layer: own.layer,
            from,
            to,
            width,
            is_pour: false,
        }
    }
}
