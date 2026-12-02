use super::*;

#[test]
fn a_window_with_no_space_is_a_hidden_helper_not_an_off_space_window() {
    assert!(!is_another_space(1, &[]));
}

#[test]
fn a_window_on_the_active_space_is_not_off_space() {
    assert!(!is_another_space(1, &[1]));
    assert!(!is_another_space(1, &[3, 1]));
}

#[test]
fn a_window_only_on_other_spaces_is_off_space() {
    assert!(is_another_space(1, &[3]));
    assert!(is_another_space(1, &[3, 4]));
}

#[test]
fn every_active_space_and_window_space_set_matches_the_rule() {
    let mut checked = 0;
    for active in 0..4_u64 {
        for mask in 0..16_u32 {
            let spaces: Vec<u64> = (0..4_u64)
                .filter(|space| mask & (1 << space) != 0)
                .collect();
            let expected = !spaces.is_empty() && !spaces.contains(&active);
            assert_eq!(is_another_space(active, &spaces), expected);
            checked += 1;
        }
    }
    assert_eq!(checked, 64);
}
