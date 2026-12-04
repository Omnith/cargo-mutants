//! Packs a number with its kind.

use crate::kinds::kind;

/// `n`'s kind, offset by ten.
pub fn pack(n: u32) -> u32 {
    kind(n) + 10
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_offsets_the_kind() {
        assert_eq!(pack(4), 11);
        assert_eq!(pack(5), 12);
    }
}
