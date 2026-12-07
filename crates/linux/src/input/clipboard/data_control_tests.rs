use super::*;

#[test]
fn an_owner_is_named_by_the_marker_it_offers() {
    let formats = vec!["text/plain".to_owned(), marker_for("abcdef0123456789")];
    assert_eq!(marker_window(&formats), Some(window_of("abcdef0123456789")));
}

#[test]
fn a_selection_without_the_marker_names_no_owner_of_ours() {
    assert_eq!(marker_window(&["text/plain".to_owned()]), None);
    assert_ne!(window_of("abcdef0123456789"), window_of("abcdef0123456780"));
}
