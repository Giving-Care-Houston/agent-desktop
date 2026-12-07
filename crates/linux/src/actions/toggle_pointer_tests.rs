use std::cell::Cell;

use agent_desktop_core::{Action, ActionStep, DeliverySemantics, ErrorCode, StepMechanism};

use super::click_until_flag;
use crate::actions::toggle_state::Flag;

fn steps() -> Vec<ActionStep> {
    vec![ActionStep::succeeded("XTEST.click").with_mechanism(StepMechanism::PhysicalSynthetic)]
}

#[test]
fn a_click_that_flips_the_state_is_delivered_and_verified() {
    let result = click_until_flag(&Action::Check, true, Flag::Off, || Ok(steps()), || Flag::On)
        .expect("delivered");
    assert_eq!(
        result.disposition(),
        DeliverySemantics::delivered_verified()
    );
    assert_eq!(result.steps[0].verified, Some(true));
}

#[test]
fn a_click_that_leaves_the_state_unchanged_is_delivered_but_never_verified() {
    let result = click_until_flag(
        &Action::Check,
        true,
        Flag::Off,
        || Ok(steps()),
        || Flag::Off,
    )
    .expect("delivered");
    assert_eq!(
        result.disposition(),
        DeliverySemantics::delivered_unverified()
    );
    assert_ne!(result.steps[0].verified, Some(true));
}

#[test]
fn the_wanted_state_already_in_place_sends_no_click() {
    let clicked = Cell::new(false);
    let result = click_until_flag(
        &Action::Check,
        true,
        Flag::On,
        || {
            clicked.set(true);
            Ok(steps())
        },
        || Flag::On,
    )
    .expect("satisfied");
    assert!(!clicked.get());
    assert_eq!(result.disposition(), DeliverySemantics::not_delivered());
}

#[test]
fn an_unread_state_refuses_before_the_click() {
    let error = click_until_flag(
        &Action::Toggle,
        true,
        Flag::Unknown,
        || panic!("no click on an unread state"),
        || Flag::Unknown,
    )
    .expect_err("refused");
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
}
