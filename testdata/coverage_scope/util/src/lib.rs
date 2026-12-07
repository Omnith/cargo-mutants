//! A dependency of `app` in the same workspace.

/// Doubles `n`. Only `app`'s tests execute it.
pub fn rate(n: u32) -> u32 {
    n * 2
}
