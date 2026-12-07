//! The only test of `LIMIT`'s value. Its binary runs after the library's unit tests.

use coverage_scope_app::under_limit;

#[test]
fn nine_is_under_the_limit_and_ten_is_not() {
    assert!(under_limit(9));
    assert!(!under_limit(10));
}
