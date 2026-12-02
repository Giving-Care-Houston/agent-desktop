use super::*;
use agent_desktop_core::ErrorCode;

fn same(a: &i32, b: &i32) -> bool {
    a == b
}

#[test]
fn main_and_focused_windows_outside_the_list_are_returned() {
    let outside = current_outside(
        &[1],
        |attribute| Ok(Some(if attribute == "AXMainWindow" { 2 } else { 3 })),
        |_| Ok(true),
        same,
    )
    .unwrap();
    assert_eq!(outside, vec![2, 3]);
}

#[test]
fn a_window_in_every_source_is_returned_once() {
    let outside = current_outside(&[1], |_| Ok(Some(2)), |_| Ok(true), same).unwrap();
    assert_eq!(outside, vec![2]);
}

#[test]
fn a_listed_window_is_not_read_again_for_its_role() {
    let outside = current_outside(
        &[1],
        |_| Ok(Some(1)),
        |_| panic!("a listed window needs no role read"),
        same,
    )
    .unwrap();
    assert!(outside.is_empty());
}

#[test]
fn an_element_that_is_not_a_window_is_left_out() {
    let outside = current_outside(&[1], |_| Ok(Some(2)), |_| Ok(false), same).unwrap();
    assert!(outside.is_empty());
}

#[test]
fn an_absent_main_and_focused_window_add_nothing() {
    let outside = current_outside(&[1], |_| Ok(None), |_| Ok(true), same).unwrap();
    assert!(outside.is_empty());
}

#[test]
fn a_failed_read_does_not_return_a_partial_list() {
    let error = current_outside(
        &[1],
        |_| Err(AdapterError::new(ErrorCode::PermDenied, "unavailable")),
        |_| Ok(true),
        same,
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::PermDenied);
}

#[test]
fn a_failed_role_read_is_reported() {
    let error = current_outside(
        &[1],
        |_| Ok(Some(2)),
        |_| Err(AdapterError::timeout("window role")),
        same,
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Timeout);
}

#[test]
fn every_listed_main_focused_combination_returns_exactly_the_unlisted_windows() {
    let ids = [None, Some(1), Some(2), Some(3)];
    let mut checked = 0;
    for listed in [vec![], vec![1], vec![1, 2]] {
        for main in ids {
            for focused in ids {
                let outside = current_outside(
                    &listed,
                    |attribute| {
                        Ok(if attribute == "AXMainWindow" {
                            main
                        } else {
                            focused
                        })
                    },
                    |_| Ok(true),
                    same,
                )
                .unwrap();
                let mut expected = Vec::new();
                for candidate in [main, focused].into_iter().flatten() {
                    if !listed.contains(&candidate) && !expected.contains(&candidate) {
                        expected.push(candidate);
                    }
                }
                assert_eq!(outside, expected, "{listed:?} {main:?} {focused:?}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 48);
}
