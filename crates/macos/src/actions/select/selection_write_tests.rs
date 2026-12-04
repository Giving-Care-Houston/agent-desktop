use accessibility_sys::{
    kAXErrorAPIDisabled, kAXErrorActionUnsupported, kAXErrorAttributeUnsupported,
    kAXErrorCannotComplete, kAXErrorFailure, kAXErrorIllegalArgument, kAXErrorInvalidUIElement,
    kAXErrorNoValue, kAXErrorNotImplemented, kAXErrorSuccess,
};

use super::{FULL_SETTLE, REFUSED_SETTLE, Resolution, WriteCode};

#[test]
fn ax_codes_classify_by_whether_the_write_may_have_landed() {
    for error in [
        kAXErrorActionUnsupported,
        kAXErrorAttributeUnsupported,
        kAXErrorNotImplemented,
        kAXErrorNoValue,
        kAXErrorIllegalArgument,
    ] {
        assert_eq!(WriteCode::from_ax(error), WriteCode::Refused);
    }
    for error in [kAXErrorFailure, kAXErrorCannotComplete] {
        assert_eq!(WriteCode::from_ax(error), WriteCode::Uncertain);
    }
    for error in [kAXErrorAPIDisabled, kAXErrorInvalidUIElement] {
        assert_eq!(WriteCode::from_ax(error), WriteCode::NotSent);
    }
    assert_eq!(WriteCode::from_ax(kAXErrorSuccess), WriteCode::Accepted);
}

#[test]
fn every_write_that_was_sent_is_read_back_and_only_a_visible_refusal_changes_nothing() {
    use Resolution as R;
    use WriteCode as W;
    let table = [
        (W::Accepted, true, R::Verified),
        (W::Accepted, false, R::Unverified),
        (W::Uncertain, true, R::Verified),
        (W::Uncertain, false, R::Uncertain),
        (W::Refused, true, R::Verified),
        (W::Refused, false, R::NotDelivered),
        (W::NotSent, true, R::NotSent),
        (W::NotSent, false, R::NotSent),
    ];
    for (code, shown, expected) in table {
        assert_eq!(code.resolve(shown), expected, "{code:?} shown={shown}");
    }
}

#[test]
fn a_refused_write_waits_briefly_while_an_accepted_or_uncertain_one_gets_the_full_settle() {
    assert_eq!(WriteCode::Refused.readback_budget(), Some(REFUSED_SETTLE));
    assert!(REFUSED_SETTLE.as_millis() <= 40);
    assert_eq!(WriteCode::Accepted.readback_budget(), Some(FULL_SETTLE));
    assert_eq!(WriteCode::Uncertain.readback_budget(), Some(FULL_SETTLE));
    assert_eq!(WriteCode::NotSent.readback_budget(), None);
}
