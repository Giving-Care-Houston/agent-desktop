use super::*;

fn reads(value_available: bool, text_available: bool, secure: bool) -> ElementProperties {
    ElementProperties::from_reads(vec![
        (
            TreeProperty::ValueAvailable,
            PropertyOutcome::Known(PropertyValue::Flag(value_available)),
        ),
        (
            TreeProperty::TextAvailable,
            PropertyOutcome::Known(PropertyValue::Flag(text_available)),
        ),
        (
            TreeProperty::IsPassword,
            PropertyOutcome::Known(PropertyValue::Flag(secure)),
        ),
    ])
}

#[test]
fn document_text_is_read_only_for_a_text_pattern_with_no_value_pattern_and_no_secrecy() {
    for value_available in [false, true] {
        for text_available in [false, true] {
            for secure in [false, true] {
                let expected = !value_available && text_available && !secure;
                assert_eq!(
                    wants_document_text(&reads(value_available, text_available, secure)),
                    expected,
                    "value {value_available} text {text_available} secure {secure}"
                );
            }
        }
    }
}

#[test]
fn a_document_past_the_evidence_bound_is_an_oversize_observation_never_a_prefix() {
    for length in [0, 1, MAX_EVIDENCE_CHARS - 1, MAX_EVIDENCE_CHARS] {
        assert!(matches!(
            document_outcome("a".repeat(length)),
            PropertyOutcome::Known(PropertyValue::Text(_))
        ));
    }
    for length in [MAX_EVIDENCE_CHARS + 1, MAX_EVIDENCE_CHARS * 4] {
        assert_eq!(
            document_outcome("a".repeat(length)),
            PropertyOutcome::Oversize(length)
        );
    }
}
