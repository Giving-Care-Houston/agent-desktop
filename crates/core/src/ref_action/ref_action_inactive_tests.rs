use std::time::Duration;

use super::*;

const AFTER_GRACE: Duration = Duration::from_millis(1_000);
const BEFORE_GRACE: Duration = Duration::from_millis(999);

#[test]
fn every_input_combination_refuses_only_a_headless_disabled_target_in_a_background_app_after_the_grace()
 {
    for headed in [false, true] {
        for enabled_failed in [false, true] {
            for elapsed in [BEFORE_GRACE, AFTER_GRACE] {
                for frontmost in [None, Some(true), Some(false)] {
                    let refused =
                        refuses_inactive_app(headed, enabled_failed, elapsed, || frontmost);
                    let expected = !headed
                        && enabled_failed
                        && elapsed >= DISABLED_GRACE
                        && frontmost == Some(false);
                    assert_eq!(refused, expected);
                }
            }
        }
    }
}

#[test]
fn the_frontmost_question_is_asked_only_when_every_cheaper_condition_holds() {
    let asked = std::cell::Cell::new(0);
    let ask = || {
        asked.set(asked.get() + 1);
        Some(false)
    };
    assert!(!refuses_inactive_app(true, true, AFTER_GRACE, ask));
    assert!(!refuses_inactive_app(false, false, AFTER_GRACE, ask));
    assert!(!refuses_inactive_app(false, true, BEFORE_GRACE, ask));
    assert_eq!(asked.get(), 0);
    assert!(refuses_inactive_app(false, true, AFTER_GRACE, ask));
    assert_eq!(asked.get(), 1);
}

#[test]
fn the_refusal_names_the_cause_sends_nothing_and_points_at_headed_mode() {
    let error = inactive_app_error();
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    assert_eq!(
        error.details.unwrap()["kind"],
        "target_disabled_app_inactive"
    );
    let suggestion = error.suggestion.unwrap();
    assert!(suggestion.contains("--headed"));
    assert!(!suggestion.contains("busy or unresponsive"));
}
