use super::*;
use agent_desktop_core::ErrorCode;
use std::cell::Cell;

#[test]
fn a_target_that_cannot_be_built_stops_the_action_before_it_runs() {
    let ran = Cell::new(false);
    let error = deliver_to_target(
        Err(AdapterError::new(ErrorCode::Internal, "no token")),
        || {
            ran.set(true);
            Ok(ActionResult::delivered_unverified("click"))
        },
    )
    .expect_err("no target");
    assert_eq!(error.code, ErrorCode::Internal);
    assert!(!ran.get());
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
