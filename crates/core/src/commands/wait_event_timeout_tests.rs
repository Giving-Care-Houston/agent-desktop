use super::*;
use crate::ErrorPayload;
use crate::RetryDisposition;
use crate::adapter::NoopAdapter;

fn expired_event_wait() -> AdapterError {
    let request = EventWaitInput {
        event: "window-opened".into(),
        app: None,
        window_id: None,
        window_title: None,
        timeout_ms: 0,
    };
    let error = wait_for_event(request, &NoopAdapter, None)
        .expect_err("a zero timeout must end the event wait");
    let AppError::Adapter(error) = error else {
        panic!("expected an adapter timeout")
    };
    error
}

#[test]
fn event_timeout_is_not_retryable_by_default() {
    let error = expired_event_wait();

    assert_eq!(error.code, ErrorCode::Timeout);
    assert!(!error.is_explicitly_retryable());
    assert!(!error.permits_retry_by_default());
    assert_eq!(error.disposition.retry(), RetryDisposition::Unsafe);
}

#[test]
fn event_timeout_wire_carries_no_retry_hint() {
    let error = expired_event_wait();
    let payload = ErrorPayload::from_app_error(&AppError::Adapter(error));
    let wire = serde_json::to_value(&payload).expect("payload serializes");

    assert!(wire.get("recovery").is_none());
    assert_eq!(wire["disposition"]["retry"], "unsafe");
    assert_eq!(wire["details"]["retryable"], false);
}

#[test]
fn event_timeout_suggestion_explains_the_baseline_race() {
    let error = expired_event_wait();
    let suggestion = error.suggestion.expect("the timeout carries a suggestion");

    assert!(suggestion.contains("baseline is captured when this wait starts"));
    assert!(suggestion.contains("already happened"));
    assert!(suggestion.contains("wait --window <title>"));
    assert!(suggestion.contains("wait --surface <kind>"));
    assert!(suggestion.contains("list-windows"));
    assert!(suggestion.contains("batch"));
}
