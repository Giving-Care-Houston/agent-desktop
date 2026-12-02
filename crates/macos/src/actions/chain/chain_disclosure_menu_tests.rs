use std::cell::RefCell;

use agent_desktop_core::{
    AdapterError, DeliveryObservation, DeliveryOutcome, DeliverySemantics, ErrorCode,
};

use super::first_open_outcome;

const SENT: DeliveryOutcome = DeliveryOutcome::Delivered(DeliveryObservation::Unverified);
const SEEN: DeliveryOutcome = DeliveryOutcome::Delivered(DeliveryObservation::Verified);
const NOTHING: DeliveryOutcome = DeliveryOutcome::NotDelivered;

fn unobserved_disclosure() -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionFailed,
        "Disclosure action completed but the requested expanded state was not observed",
    )
    .with_disposition(DeliverySemantics::delivered_unverified())
}

fn run(
    routes: Vec<Result<DeliveryOutcome, AdapterError>>,
) -> (Result<DeliveryOutcome, DeliverySemantics>, Vec<usize>) {
    let ran = RefCell::new(Vec::new());
    let mut routes: Vec<_> = routes
        .into_iter()
        .enumerate()
        .map(|(index, outcome)| {
            let ran = &ran;
            move || {
                ran.borrow_mut().push(index);
                outcome.clone()
            }
        })
        .collect();
    let mut as_dyn: Vec<&mut dyn FnMut() -> Result<DeliveryOutcome, AdapterError>> = routes
        .iter_mut()
        .map(|route| route as &mut dyn FnMut() -> Result<DeliveryOutcome, AdapterError>)
        .collect();
    let outcome = first_open_outcome(&mut as_dyn).map_err(|error| error.disposition);
    drop(as_dyn);
    drop(routes);
    (outcome, ran.into_inner())
}

#[test]
fn show_menu_that_opens_nothing_falls_through_to_a_press_that_opens_the_menu() {
    assert_eq!(
        run(vec![Err(unobserved_disclosure()), Ok(SEEN)]),
        (Ok(SEEN), vec![0, 1])
    );
}

#[test]
fn an_unverified_show_menu_still_tries_the_press() {
    assert_eq!(run(vec![Ok(SENT), Ok(SEEN)]), (Ok(SEEN), vec![0, 1]));
}

#[test]
fn a_verified_show_menu_ends_the_search_before_the_press() {
    assert_eq!(run(vec![Ok(SEEN), Ok(SEEN)]), (Ok(SEEN), vec![0]));
}

#[test]
fn both_actions_opening_nothing_keep_the_dispatch_on_record() {
    assert_eq!(
        run(vec![Err(unobserved_disclosure()), Ok(NOTHING)]),
        (Err(DeliverySemantics::delivered_unverified()), vec![0, 1])
    );
}

#[test]
fn a_sent_show_menu_that_shows_nothing_is_not_reported_as_nothing_delivered() {
    assert_eq!(run(vec![Ok(SENT), Ok(NOTHING)]), (Ok(SENT), vec![0, 1]));
}

#[test]
fn a_press_that_could_not_be_sent_cannot_erase_the_show_menu_dispatch() {
    let refused = AdapterError::new(ErrorCode::ActionFailed, "AXPress was refused")
        .with_disposition(DeliverySemantics::not_delivered());
    assert_eq!(
        run(vec![Ok(SENT), Err(refused)]),
        (Err(DeliverySemantics::delivered_unverified()), vec![0, 1])
    );
}

#[test]
fn routes_that_send_nothing_report_nothing_delivered() {
    assert_eq!(
        run(vec![Ok(NOTHING), Ok(NOTHING)]),
        (Ok(NOTHING), vec![0, 1])
    );
}
