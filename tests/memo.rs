//! The in-process memo keeps public matrices only (one test: the memo is process-wide).

use qr_for_rust_laravel::testing::{flush_memo, memoised_matrices};
use qr_for_rust_laravel::{FinderStyle, Sensitivity, WifiSecurity, qr};

#[test]
fn only_public_matrices_are_memoised() {
    flush_memo();
    let secret = qr().wifi("Home", Some("secret-pass"), WifiSecurity::Wpa).unwrap();
    secret.render().unwrap();
    secret.matrix().unwrap();
    qr().email("a@b.co").unwrap().render().unwrap();
    qr().text("personal now")
        .sensitivity(Sensitivity::Personal)
        .render()
        .unwrap();
    assert_eq!(memoised_matrices(), 0);
    let public = qr().text("memo me").finder_style(FinderStyle::Rounded, None).unwrap();
    public.render().unwrap();
    public.render().unwrap();
    assert_eq!(memoised_matrices(), 1);
    // A styling change reuses the matrix.
    qr().text("memo me").size(None).unwrap().render().unwrap();
    assert_eq!(memoised_matrices(), 1);
    flush_memo();
    assert_eq!(memoised_matrices(), 0);
}
