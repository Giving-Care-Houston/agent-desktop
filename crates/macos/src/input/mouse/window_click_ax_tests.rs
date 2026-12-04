use super::*;

#[test]
fn the_hit_element_is_pressed_before_any_ancestor() {
    let found = find_pressable(3, 4, |n| *n <= 3, |n| Some(n - 1));
    assert_eq!(found, Some(3));
}

#[test]
fn the_search_climbs_at_most_the_ancestor_depth() {
    let found = find_pressable(10, ANCESTOR_DEPTH, |n| *n == 6, |n| Some(n - 1));
    assert_eq!(found, Some(6));
    let missed = find_pressable(10, ANCESTOR_DEPTH, |n| *n == 5, |n| Some(n - 1));
    assert_eq!(missed, None);
}

#[test]
fn a_missing_parent_ends_the_search() {
    assert_eq!(find_pressable(1, 4, |_| false, |_| None), None);
}

#[test]
fn a_soft_read_failure_is_absence_but_a_timeout_is_not() {
    let failed: Result<Option<u8>, _> = Err(AdapterError::new(ErrorCode::ActionFailed, "x"));
    assert_eq!(soft(failed).unwrap(), None);
    let timeout: Result<Option<u8>, _> = Err(AdapterError::new(ErrorCode::Timeout, "x"));
    assert!(soft(timeout).is_err());
}
