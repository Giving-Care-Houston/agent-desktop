use super::*;
use agent_desktop_core::ErrorCode;

fn pick(
    windows: &[(Option<i64>, bool)],
    duplicates: DuplicateWindows,
) -> Result<Vec<(Option<i64>, bool)>, AdapterError> {
    numbered(
        windows,
        42,
        duplicates,
        |window| Ok(window.0),
        |window| Ok(window.1),
    )
}

#[test]
fn every_policy_accepts_one_match_and_none() {
    for duplicates in [DuplicateWindows::Reject, DuplicateWindows::KeepAll] {
        let one = [(Some(7), true), (Some(42), true)];
        assert_eq!(pick(&one, duplicates).unwrap(), vec![(Some(42), true)]);
        assert!(
            pick(&[(Some(7), true), (None, true)], duplicates)
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn reject_refuses_two_windows_with_one_number() {
    let two = [(Some(42), true), (Some(42), true)];
    let error = pick(&two, DuplicateWindows::Reject).unwrap_err();
    assert_eq!(error.code, ErrorCode::AmbiguousTarget);
    let details = error.details.unwrap();
    assert_eq!(details["kind"], "source_window_number_ambiguous");
    assert_eq!(details["candidate_count"], 2);
}

#[test]
fn keep_all_returns_every_window_with_the_number() {
    let two = [(Some(42), true), (Some(7), true), (Some(42), true)];
    assert_eq!(pick(&two, DuplicateWindows::KeepAll).unwrap().len(), 2);
}

#[test]
fn an_element_that_is_not_a_window_never_counts() {
    let mixed = [(Some(42), false), (Some(42), true)];
    for duplicates in [DuplicateWindows::Reject, DuplicateWindows::KeepAll] {
        assert_eq!(pick(&mixed, duplicates).unwrap(), vec![(Some(42), true)]);
    }
}

#[test]
fn a_failed_number_read_is_reported_not_skipped() {
    let error = numbered(
        &[1_i32],
        42,
        DuplicateWindows::KeepAll,
        |_| Err(AdapterError::permission_denied()),
        |_| Ok(true),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::PermDenied);
}

#[test]
fn every_list_of_up_to_four_windows_matches_the_oracle_under_both_policies() {
    let kinds = [
        (None, true),
        (Some(7), true),
        (Some(42), true),
        (Some(42), false),
    ];
    let mut checked = 0;
    for length in 0..=4_u32 {
        for code in 0..kinds.len().pow(length) {
            let windows: Vec<(Option<i64>, bool)> = (0..length as usize)
                .map(|at| kinds[code / kinds.len().pow(at as u32) % kinds.len()])
                .collect();
            let oracle = windows
                .iter()
                .filter(|window| window.0 == Some(42) && window.1)
                .count();
            assert_eq!(
                pick(&windows, DuplicateWindows::KeepAll).unwrap().len(),
                oracle
            );
            match pick(&windows, DuplicateWindows::Reject) {
                Ok(matched) => assert!(oracle <= 1 && matched.len() == oracle),
                Err(error) => {
                    assert!(oracle > 1);
                    assert_eq!(error.code, ErrorCode::AmbiguousTarget);
                }
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 1 + 4 + 16 + 64 + 256);
}
