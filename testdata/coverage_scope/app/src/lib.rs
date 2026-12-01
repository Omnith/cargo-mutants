//! Functions whose tests reach across files, packages and a text file.

pub mod kinds;
pub mod pack;

/// A limit whose mutants can't be embedded in a schema.
pub const LIMIT: u32 = 5 + 5;

/// True if `n` is under [`LIMIT`].
pub fn under_limit(n: u32) -> bool {
    n < LIMIT
}

/// Tested by exactly one test.
pub fn add(a: u32, b: u32) -> u32 {
    a + b
}

/// Calls into another package.
pub fn total(n: u32) -> u32 {
    coverage_scope_util::rate(n) + 1
}

/// Reads a text file at compile time.
pub fn greeting() -> &'static str {
    include_str!("../data/greeting.txt").trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_small_numbers() {
        assert_eq!(add(2, 3), 5);
    }

    #[test]
    fn total_doubles_and_adds_one() {
        assert_eq!(total(4), 9);
    }

    #[test]
    fn greeting_is_hello() {
        assert_eq!(greeting(), "hello");
    }

    #[test]
    fn breaks_when_asked() {
        assert!(std::env::var_os("COVERAGE_SCOPE_BREAK").is_none());
    }
}
