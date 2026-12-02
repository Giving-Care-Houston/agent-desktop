use super::*;

fn control_type(id: i32) -> ElementProperties {
    ElementProperties::from_reads(vec![(
        TreeProperty::ControlType,
        PropertyOutcome::Known(PropertyValue::Number(id)),
    )])
}

#[test]
fn every_collection_control_type_is_left_to_the_one_by_one_walk() {
    for id in COLLECTION_CONTROL_TYPES {
        assert!(holds_items(&control_type(id)), "control type {id}");
    }
}

#[test]
fn a_container_that_is_not_a_collection_is_read_in_one_batch() {
    for id in [50000, 50002, 50004, 50020, 50026, 50032, 50033, 50037] {
        assert!(!holds_items(&control_type(id)), "control type {id}");
    }
}

#[test]
fn an_unknown_or_zero_control_type_is_never_batched() {
    assert!(holds_items(&ElementProperties::from_reads(Vec::new())));
    assert!(holds_items(&control_type(0)));
    assert!(holds_items(&ElementProperties::from_reads(vec![(
        TreeProperty::ControlType,
        PropertyOutcome::Unknown,
    )])));
}
