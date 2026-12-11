use std::cell::RefCell;

use agent_desktop_core::{
    AdapterError, Deadline, DeliveryObservation, DeliveryOutcome, DeliverySemantics,
};

use super::{
    MenuOpener, first_menu_outcome, opens_menu, settle_by_menu_witness, show_menu_after,
    witness_reading,
};
use crate::tree::AXElement;

const SENT: DeliveryOutcome = DeliveryOutcome::Delivered(DeliveryObservation::Unverified);
const SEEN: DeliveryOutcome = DeliveryOutcome::Delivered(DeliveryObservation::Verified);
const NOTHING: DeliveryOutcome = DeliveryOutcome::NotDelivered;

fn run(outcomes: &[DeliveryOutcome], menu_open: bool) -> (DeliveryOutcome, Vec<usize>) {
    let ran = RefCell::new(Vec::new());
    let mut routes: Vec<_> = outcomes
        .iter()
        .enumerate()
        .map(|(index, outcome)| {
            let ran = &ran;
            move || {
                ran.borrow_mut().push(index);
                Ok::<_, AdapterError>(*outcome)
            }
        })
        .collect();
    let mut as_dyn: Vec<&mut dyn FnMut() -> Result<DeliveryOutcome, AdapterError>> = routes
        .iter_mut()
        .map(|route| route as &mut dyn FnMut() -> Result<DeliveryOutcome, AdapterError>)
        .collect();
    let outcome = first_menu_outcome(&mut as_dyn, &mut || menu_open).unwrap();
    drop(as_dyn);
    drop(routes);
    (outcome, ran.into_inner())
}

#[test]
fn a_pointer_click_that_shows_no_menu_leaves_every_accessibility_route_running() {
    assert_eq!(
        run(&[SENT, NOTHING, NOTHING, NOTHING, NOTHING, NOTHING], false),
        (SENT, vec![0, 1, 2, 3, 4, 5])
    );
}

#[test]
fn a_menu_that_appears_after_the_pointer_click_is_verified_before_another_route_runs() {
    assert_eq!(
        run(&[SENT, NOTHING, NOTHING, NOTHING, NOTHING, NOTHING], true),
        (SEEN, vec![0])
    );
}

#[test]
fn the_first_route_runs_before_any_accessibility_route() {
    let element = AXElement(std::ptr::null_mut());
    let deadline = Deadline::after(1_000).unwrap();

    assert_eq!(
        show_menu_after(|| Ok(SEEN), &element, deadline).unwrap(),
        SEEN
    );
}

#[test]
fn routes_that_send_nothing_leave_the_menu_undelivered_even_when_one_is_open() {
    assert_eq!(
        run(&[NOTHING, NOTHING, NOTHING, NOTHING, NOTHING], true),
        (NOTHING, vec![0, 1, 2, 3, 4])
    );
}

#[test]
fn a_route_that_sees_the_menu_ends_the_search() {
    assert_eq!(run(&[NOTHING, SEEN, SENT], false), (SEEN, vec![0, 1]));
}

#[test]
fn a_route_failing_after_an_unverified_send_keeps_the_send_on_record() {
    let mut first = || Ok::<_, AdapterError>(SENT);
    let mut second = || {
        Err::<DeliveryOutcome, _>(
            AdapterError::internal("route failed")
                .with_disposition(DeliverySemantics::not_delivered()),
        )
    };

    let error = first_menu_outcome(&mut [&mut first, &mut second], &mut || false).unwrap_err();

    assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
}

#[test]
fn only_menu_openers_use_the_menu_witness() {
    for (role, child_menu, expected) in [
        (Some("AXMenuItem"), false, None),
        (Some("AXMenuItem"), true, Some(MenuOpener::SubmenuItem)),
        (Some("AXMenuBarItem"), false, Some(MenuOpener::MenuBarItem)),
        (Some("AXButton"), true, None),
        (None, true, None),
    ] {
        let witness = opens_menu(role, || child_menu);
        assert_eq!(witness, expected);
        let probed = std::cell::Cell::new(false);
        let outcome = if witness.is_some() {
            settle_by_menu_witness(SENT, || {
                probed.set(true);
                Some(false)
            })
        } else {
            SENT
        };
        assert_eq!(outcome, if expected.is_some() { NOTHING } else { SENT });
        assert_eq!(probed.get(), expected.is_some());
    }
}

#[test]
fn submenu_witness_ignores_open_parent_menu() {
    let probed = std::cell::Cell::new(false);
    let settled = settle_by_menu_witness(SENT, || {
        witness_reading(Some(false), MenuOpener::SubmenuItem, || {
            probed.set(true);
            true
        })
    });
    assert_eq!(settled, NOTHING);
    assert!(!probed.get());

    let settled = settle_by_menu_witness(SENT, || {
        witness_reading(Some(false), MenuOpener::MenuBarItem, || {
            probed.set(true);
            true
        })
    });
    assert_eq!(settled, SEEN);
    assert!(probed.get());
}

#[test]
fn menu_witness_settles_every_outcome_and_witness_pair() {
    let unread = DeliveryOutcome::Delivered(DeliveryObservation::Unread);
    for (outcome, witness, expected, probed) in [
        (SENT, Some(true), SEEN, true),
        (SENT, Some(false), NOTHING, true),
        (SENT, None, SENT, true),
        (SEEN, Some(true), SEEN, false),
        (SEEN, Some(false), SEEN, false),
        (NOTHING, Some(true), NOTHING, false),
        (NOTHING, Some(false), NOTHING, false),
        (unread, Some(true), unread, false),
        (unread, Some(false), unread, false),
        (
            DeliveryOutcome::Satisfied,
            Some(false),
            DeliveryOutcome::Satisfied,
            false,
        ),
    ] {
        let asked = std::cell::Cell::new(false);
        let settled = settle_by_menu_witness(outcome, || {
            asked.set(true);
            witness
        });
        assert_eq!(settled, expected, "{outcome:?} witness {witness:?}");
        assert_eq!(asked.get(), probed, "{outcome:?} witness {witness:?}");
    }
}
