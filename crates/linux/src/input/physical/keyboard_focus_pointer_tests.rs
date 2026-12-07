use agent_desktop_core::InteractionPolicy;

use super::prepare;
use crate::actions::dispatch::tests::fake::{
    FakeWorld, check_of, deadline, element, not_delivered,
};

fn scripted(world: &FakeWorld, grab_reads: usize, focused_after_click: bool) {
    let mut reads = vec![false; grab_reads];
    reads.push(focused_after_click);
    *world.focus_reads.borrow_mut() = reads.into_iter().collect();
}

#[test]
fn a_rejected_grab_on_an_editable_field_is_replaced_by_one_pointer_click_and_a_focused_read() {
    let mut world = FakeWorld::x11();
    world.pointer_focus = true;
    scripted(&world, 12, true);
    prepare(&world, &element(), InteractionPolicy::headed(), deadline())
        .expect("the click gave the field the focus");
    assert_eq!(world.count("focus_target"), 1);
    assert_eq!(world.count("plan_click"), 1);
    assert_eq!(world.count("sent"), 1);
}

#[test]
fn an_element_that_is_not_an_editable_field_is_never_clicked_to_take_the_focus() {
    let world = FakeWorld::x11();
    scripted(&world, 12, true);
    let error = prepare(&world, &element(), InteractionPolicy::headed(), deadline())
        .expect_err("the grab was rejected and a click is not allowed");
    assert_eq!(check_of(&error).as_deref(), Some("target_focus"));
    assert!(not_delivered(&error));
    assert_eq!(world.count("plan_click"), 0);
    assert!(world.sent_nothing());
}

#[test]
fn a_click_that_does_not_produce_a_focused_read_keeps_the_refusal() {
    let mut world = FakeWorld::x11();
    world.pointer_focus = true;
    scripted(&world, 100, true);
    let error = prepare(&world, &element(), InteractionPolicy::headed(), deadline())
        .expect_err("focus was never proven");
    assert_eq!(check_of(&error).as_deref(), Some("target_focus"));
    assert_eq!(world.count("plan_click"), 1);
}
