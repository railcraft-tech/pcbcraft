//! A solid as bytes, for a cache. Places are kept to a ten-thousandth of a
//! millimetre and better, in half the space of the solid.

use super::{Solid, Vector};

const MAGIC: &[u8; 4] = b"PCBS";
/// Bump when the layout below changes.
const FORMAT: u32 = 1;

pub fn to_bytes(solid: &Solid) -> Vec<u8> {
    let mut bytes = MAGIC.to_vec();
    let mut number = |own: usize| bytes.extend((own as u32).to_le_bytes());
    number(FORMAT as usize);
    number(solid.points.len());
    number(solid.triangles.len());
    number(solid.pieces.len());
    solid
        .triangles
        .iter()
        .flatten()
        .for_each(|own| number(*own as usize));
    for (first, name) in &solid.pieces {
        number(*first);
        number(name.len());
    }
    for (_, name) in &solid.pieces {
        bytes.extend(name.as_bytes());
    }
    for at in &solid.points {
        for own in [at.x, at.y, at.z] {
            bytes.extend((own as f32).to_le_bytes());
        }
    }
    bytes
}

/// `None` when this version did not write the bytes, or not all of them are there.
pub fn from_bytes(bytes: &[u8]) -> Option<Solid> {
    let mut rest = bytes.strip_prefix(MAGIC)?;
    let mut take = |count: usize| {
        let (own, others) = rest.split_at_checked(count)?;
        rest = others;
        Some(own)
    };
    let numbers_in = |own: &[u8]| -> Vec<u32> {
        let (own, _) = own.as_chunks::<4>();
        own.iter().map(|own| u32::from_le_bytes(*own)).collect()
    };
    let mut next = || numbers_in(take(4)?).pop();
    if next()? != FORMAT {
        return None;
    }
    let counts = [next()?, next()?, next()?].map(|own| own as usize);
    let [points, triangles, pieces] = counts;
    let numbers = numbers_in(take(triangles.checked_mul(12)?)?);
    if numbers.iter().any(|index| *index as usize >= points) {
        return None;
    }
    let names = numbers_in(take(pieces.checked_mul(8)?)?);
    let mut solid = Solid::default();
    for [first, length] in names.as_chunks::<2>().0 {
        let name = String::from_utf8(take(*length as usize)?.to_vec()).ok()?;
        solid.pieces.push((*first as usize, name));
    }
    let places = take(points.checked_mul(12)?)?;
    let places = places.as_chunks::<4>().0.iter();
    let places: Vec<f64> = places
        .map(|own| f64::from(f32::from_le_bytes(*own)))
        .collect();
    let places = places.as_chunks::<3>().0.iter();
    solid.points = places.map(|[x, y, z]| Vector::new(*x, *y, *z)).collect();
    solid.triangles = numbers.as_chunks::<3>().0.to_vec();
    rest.is_empty().then_some(solid)
}

#[cfg(test)]
mod tests {
    use super::super::tests::block;
    use super::*;

    #[test]
    fn a_stored_solid_comes_back() {
        let mut solid = block([0.5, 1.0, -2.0], [3.0, 4.0, 0.25]);
        solid.pieces = vec![(0, "Lid".into()), (4, "Ścianka".into())];
        let bytes = to_bytes(&solid);
        assert_eq!(from_bytes(&bytes), Some(solid));
        for end in 0..bytes.len() {
            assert_eq!(from_bytes(&bytes[..end]), None, "cut at {end}");
        }
        assert_eq!(from_bytes(&[&bytes[..], b"x"].concat()), None);
        let empty = Solid::default();
        assert_eq!(from_bytes(&to_bytes(&empty)), Some(empty));
    }
}
