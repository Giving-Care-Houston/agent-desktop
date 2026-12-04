use super::*;
use agent_desktop_core::ErrorCode;

#[test]
fn invoke_beats_toggle_beats_selection_item() {
    assert_eq!(choose_pattern(true, true, true), Some(Pattern::Invoke));
    assert_eq!(choose_pattern(false, true, true), Some(Pattern::Toggle));
    assert_eq!(
        choose_pattern(false, false, true),
        Some(Pattern::SelectionItem)
    );
    assert_eq!(choose_pattern(false, false, false), None);
}

#[test]
fn a_hit_of_another_process_or_top_level_window_is_refused() {
    for (pid, root) in [
        (Some(9), Some(77)),
        (None, Some(77)),
        (Some(4), Some(78)),
        (Some(4), None),
    ] {
        let error = admit_hit(pid, root, 4, 77).expect_err("covered");
        assert_eq!(error.code, ErrorCode::ActionFailed, "{pid:?} {root:?}");
    }
}

#[test]
fn a_hit_of_the_target_process_and_window_is_admitted() {
    assert!(admit_hit(Some(4), Some(77), 4, 77).is_ok());
}
