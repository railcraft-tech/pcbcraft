//! Tracks and vias as KiCad's messages, and back.

use anyhow::{Context, Result};
use pcbcraft_application::ports::{Copper, Form};
use protobuf::well_known_types::any::Any;
use protobuf::EnumFull;

use crate::messages::base_types::{Distance, Vector2, KIID};
use crate::messages::board_types::{
    BoardLayer, DrillShape, Net, PadStackLayer, PadStackShape, PadStackType, Track, Via, ViaType,
};

pub(crate) fn id_of(id: &str) -> KIID {
    let mut message = KIID::new();
    message.value = id.into();
    message
}

/// A new item with the id of `copper`. `free` is about a via. KiCad reads it
/// since 10.0.7.
pub(crate) fn item_of(copper: &Copper, free: bool) -> Result<Any> {
    let mut net = Net::new();
    net.name.clone_from(&copper.net);
    let (id, net) = (Some(id_of(&copper.id)).into(), Some(net).into());
    let item = match &copper.form {
        Form::Track { layer, width, ends } => {
            let mut track = Track::new();
            (track.id, track.net) = (id, net);
            track.layer = layer_of(layer)?.into();
            let mut thickness = Distance::new();
            thickness.value_nm = *width;
            track.width = Some(thickness).into();
            track.start = Some(vector(ends[0])).into();
            track.end = Some(vector(ends[1])).into();
            Any::pack(&track)
        }
        Form::Via {
            at,
            diameter,
            drill,
        } => {
            let mut via = Via::new();
            (via.id, via.net) = (id, net);
            via.type_ = ViaType::VT_THROUGH.into();
            via.is_free = free;
            via.position = Some(vector(*at)).into();
            let stack = via.pad_stack.mut_or_insert_default();
            stack.type_ = PadStackType::PST_NORMAL.into();
            let ends = [BoardLayer::BL_F_Cu, BoardLayer::BL_B_Cu];
            stack.layers = ends.map(Into::into).to_vec();
            let hole = stack.drill.mut_or_insert_default();
            [hole.start_layer, hole.end_layer] = ends.map(Into::into);
            hole.shape = DrillShape::DS_CIRCLE.into();
            hole.diameter = Some(vector([*drill; 2])).into();
            // One entry for the front layer stands for all of them.
            let mut ring = PadStackLayer::new();
            ring.layer = BoardLayer::BL_F_Cu.into();
            ring.shape = PadStackShape::PSS_CIRCLE.into();
            ring.size = Some(vector([*diameter; 2])).into();
            stack.copper_layers = vec![ring];
            Any::pack(&via)
        }
    };
    Ok(item?)
}

/// `None` for what a [`Copper`] cannot be: arcs, and vias that do not go
/// through the board.
pub(crate) fn copper_of(item: &Any) -> Option<Copper> {
    if let Some(track) = item.unpack::<Track>().ok()? {
        return Some(Copper {
            id: track.id.value.clone(),
            net: track.net.name.clone(),
            form: Form::Track {
                layer: layer_name(track.layer.enum_value().ok()?)?,
                width: track.width.value_nm,
                ends: [nm(&track.start), nm(&track.end)],
            },
        });
    }
    let via = item.unpack::<Via>().ok()??;
    let through = via.type_ == ViaType::VT_THROUGH.into();
    through.then(|| Copper {
        id: via.id.value.clone(),
        net: via.net.name.clone(),
        form: Form::Via {
            at: nm(&via.position),
            diameter: via
                .pad_stack
                .copper_layers
                .first()
                .map_or(0, |ring| ring.size.x_nm),
            drill: via.pad_stack.drill.diameter.x_nm,
        },
    })
}

/// `In1.Cu` is `BL_In1_Cu` in the messages. KiCad can crash on an item whose
/// layer it does not know.
fn layer_of(name: &str) -> Result<BoardLayer> {
    BoardLayer::enum_descriptor()
        .value_by_name(&format!("BL_{}", name.replacen('.', "_", 1)))
        .and_then(|value| protobuf::Enum::from_i32(value.value()))
        .with_context(|| format!("KiCad's API has no layer '{name}'"))
}

fn layer_name(layer: BoardLayer) -> Option<String> {
    let name = layer.descriptor().name().strip_prefix("BL_")?.to_string();
    Some(name.replacen('_', ".", 1))
}

pub(crate) fn vector([x, y]: [i64; 2]) -> Vector2 {
    let mut vector = Vector2::new();
    (vector.x_nm, vector.y_nm) = (x, y);
    vector
}

fn nm(vector: &Vector2) -> [i64; 2] {
    [vector.x_nm, vector.y_nm]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copper_comes_back_as_it_was_sent() {
        for form in [
            Form::Track {
                layer: "In12.Cu".into(),
                width: 200_000,
                ends: [[-1, 2], [3_000_000_000, 4]],
            },
            Form::Via {
                at: [5, -6],
                diameter: 600_000,
                drill: 300_000,
            },
        ] {
            let copper = Copper {
                id: "0c5e3d2a".into(),
                net: "/Bus{slash}D+".into(),
                form,
            };
            for free in [false, true] {
                let item = item_of(&copper, free).unwrap();
                assert_eq!(copper_of(&item).as_ref(), Some(&copper));
                if let Some(via) = item.unpack::<Via>().unwrap() {
                    assert_eq!(via.is_free, free);
                }
            }
        }
    }

    #[test]
    fn layers_have_the_numbers_of_the_messages_and_no_others() {
        for (name, layer) in [
            ("F.Cu", BoardLayer::BL_F_Cu),
            ("In30.Cu", BoardLayer::BL_In30_Cu),
            ("B.Cu", BoardLayer::BL_B_Cu),
        ] {
            assert_eq!(layer_of(name).unwrap(), layer);
            assert_eq!(layer_name(layer).unwrap(), name);
        }
        let err = layer_of("In31.Cu").unwrap_err().to_string();
        assert!(err.contains("In31.Cu"), "{err}");
    }

    #[test]
    fn a_blind_via_is_not_a_through_via() {
        let mut via = Via::new();
        via.type_ = ViaType::VT_BLIND.into();
        assert_eq!(copper_of(&Any::pack(&via).unwrap()), None);
    }
}
