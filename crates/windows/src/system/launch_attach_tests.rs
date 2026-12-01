use super::*;

#[test]
fn no_instance_spawns_one_instance_attaches_and_several_are_ambiguous() {
    assert_eq!(attach_plan(0), AttachPlan::Spawn);
    assert_eq!(attach_plan(1), AttachPlan::Attach);
    assert_eq!(attach_plan(2), AttachPlan::Ambiguous);
    assert_eq!(attach_plan(5), AttachPlan::Ambiguous);
}

fn attached() -> LaunchFacts {
    LaunchArrival::Attached.facts()
}

#[test]
fn a_raise_that_was_read_back_is_delivered_verified() {
    let (facts, note) = activation_outcome(attached(), Ok(DeliverySemantics::delivered_verified()));
    assert_eq!(facts.disposition(), DeliverySemantics::delivered_verified());
    assert!(note.is_none());
}

#[test]
fn a_window_already_in_front_sends_nothing() {
    let (facts, _) = activation_outcome(attached(), Ok(DeliverySemantics::not_delivered()));
    assert_eq!(facts.disposition(), DeliverySemantics::not_delivered());
}

#[test]
fn a_raise_sent_without_a_readback_is_delivered_unverified() {
    let (facts, _) = activation_outcome(attached(), Ok(DeliverySemantics::delivered_unverified()));
    assert_eq!(
        facts.disposition(),
        DeliverySemantics::delivered_unverified()
    );
}

#[test]
fn a_refused_raise_names_the_reason_and_claims_no_delivery() {
    let error = AdapterError::new(ErrorCode::AppUnresponsive, "window is not pumping")
        .with_disposition(DeliverySemantics::not_delivered());
    let (facts, note) = activation_outcome(attached(), Err(error));
    assert_eq!(facts.disposition(), DeliverySemantics::not_delivered());
    assert!(note.unwrap().contains("window is not pumping"));
}
