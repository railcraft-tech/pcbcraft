use std::hash::{BuildHasher, Hasher, RandomState};

/// A name that nobody else has.
pub fn unique() -> String {
    let random = || RandomState::new().build_hasher().finish();
    let (a, b) = (random(), random());
    // The form of a UUID of version 4.
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        0x8000 | (b >> 48) & 0x3fff,
        b & 0xffff_ffff_ffff
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_the_form_of_a_uuid() {
        let own = unique();
        let lengths: Vec<usize> = own.split('-').map(str::len).collect();
        assert_eq!(lengths, [8, 4, 4, 4, 12]);
        assert_ne!(own, unique());
    }
}
