use super::{frame_listed, has_children, may_own_popup, surfaces_of};
use crate::tree::AtspiElement;
use crate::tree::test_support::helpers::{read_of, words};
use crate::tree::vocabulary::role_numbers::{
    COMBO_BOX, LIST, MENU, MENU_ITEM, PUSH_BUTTON, TOGGLE_BUTTON,
};
use crate::tree::vocabulary::states::{EXPANDED, HAS_POPUP, SHOWING, StateBits};
use crate::tree::{Field, ObservedRead, WalkedNode};

fn node(
    role: u32,
    states: &[u32],
    children: Vec<WalkedNode<ObservedRead>>,
) -> WalkedNode<ObservedRead> {
    let mut read = read_of(role, "n", &[]);
    read.node.traits.states = Field::Present(words(states));
    WalkedNode {
        payload: read,
        children,
        truncated: false,
        child_count: None,
        source_index: 0,
        in_web_document: false,
    }
}

#[test]
fn the_surfaces_of_a_target_are_the_popups_that_show_below_it() {
    let shown = || node(MENU, &[SHOWING], Vec::new());
    let hidden = || node(MENU, &[], Vec::new());
    assert_eq!(
        surfaces_of(&node(COMBO_BOX, &[], vec![shown(), shown()])),
        Some(2)
    );
    assert_eq!(surfaces_of(&node(COMBO_BOX, &[], vec![hidden()])), Some(0));
    assert_eq!(
        surfaces_of(&node(COMBO_BOX, &[EXPANDED], vec![hidden()])),
        Some(1)
    );
    let mut unread = node(COMBO_BOX, &[], Vec::new());
    unread.payload.node.traits.states = Field::Failed("gone".to_owned());
    assert_eq!(surfaces_of(&unread), None);
}

#[test]
fn a_popup_count_that_missed_a_menu_is_unknown() {
    let mut menu_unread = node(MENU, &[], Vec::new());
    menu_unread.payload.node.traits.states = Field::Failed("gone".to_owned());
    assert_eq!(surfaces_of(&node(COMBO_BOX, &[], vec![menu_unread])), None);

    let mut cut = node(COMBO_BOX, &[], vec![node(MENU, &[], Vec::new())]);
    cut.children[0].truncated = true;
    assert_eq!(surfaces_of(&cut), None);

    let mut rows_cut = node(COMBO_BOX, &[], vec![node(LIST, &[], Vec::new())]);
    rows_cut.children[0].truncated = true;
    assert_eq!(surfaces_of(&rows_cut), Some(0));
}

#[test]
fn a_frame_is_present_while_the_application_still_lists_it() {
    let frame = AtspiElement::new(":1.2", "/frame", 7);
    let listed = vec![
        (":1.2".to_owned(), "/other".to_owned()),
        (":1.2".to_owned(), "/frame".to_owned()),
    ];
    assert!(frame_listed(&listed, &frame));
    assert!(!frame_listed(&listed[..1], &frame));
    assert!(!frame_listed(
        &[(":1.3".to_owned(), "/frame".to_owned())],
        &frame
    ));
}

#[test]
fn a_combo_a_popup_or_expanded_element_or_a_button_with_children_is_searched_for_popups() {
    let none = words(&[]);
    let popup = words(&[HAS_POPUP]);
    let expanded = words(&[EXPANDED]);
    assert!(may_own_popup(
        Some(COMBO_BOX),
        &StateBits::new(&none),
        Some(false)
    ));
    assert!(may_own_popup(
        Some(LIST),
        &StateBits::new(&popup),
        Some(false)
    ));
    assert!(may_own_popup(
        Some(LIST),
        &StateBits::new(&expanded),
        Some(false)
    ));
    assert!(!may_own_popup(
        Some(LIST),
        &StateBits::new(&none),
        Some(true)
    ));
    assert!(!may_own_popup(None, &StateBits::new(&none), Some(true)));
    assert!(may_own_popup(
        Some(PUSH_BUTTON),
        &StateBits::new(&none),
        Some(true)
    ));
    assert!(may_own_popup(
        Some(TOGGLE_BUTTON),
        &StateBits::new(&none),
        None
    ));
    assert!(!may_own_popup(
        Some(PUSH_BUTTON),
        &StateBits::new(&none),
        Some(false)
    ));
}

#[test]
fn menu_items_that_show_straight_below_the_opener_are_one_popup() {
    let item = |states: &[u32]| node(MENU_ITEM, states, Vec::new());
    let opener = |states: &[u32]| {
        node(
            TOGGLE_BUTTON,
            &[],
            vec![item(states), item(states), item(states)],
        )
    };
    assert_eq!(surfaces_of(&opener(&[])), Some(0));
    assert_eq!(surfaces_of(&opener(&[SHOWING])), Some(1));
    let wrapped = node(
        TOGGLE_BUTTON,
        &[],
        vec![node(MENU, &[SHOWING], vec![item(&[SHOWING])])],
    );
    assert_eq!(surfaces_of(&wrapped), Some(1));
}

#[test]
fn has_children_reads_present_absent_and_failed_child_lists() {
    use crate::tree::properties::field::Field;
    assert_eq!(
        has_children(&Field::Present(vec![("a".into(), "/b".into())])),
        Some(true)
    );
    assert_eq!(has_children(&Field::Present(Vec::new())), Some(false));
    assert_eq!(has_children(&Field::Absent), Some(false));
    assert_eq!(has_children(&Field::Failed("x".into())), None);
}
