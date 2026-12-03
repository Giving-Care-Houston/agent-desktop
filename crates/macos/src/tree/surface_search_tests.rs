use super::*;

fn link(role: &str, subrole: Option<&str>, visible: Option<bool>) -> Link {
    Link {
        role: Some(role.into()),
        subrole: subrole.map(Into::into),
        visible,
    }
}

fn item() -> Link {
    link("AXMenuItem", None, Some(true))
}

#[test]
fn a_menu_item_in_a_plain_group_marks_a_popup() {
    let chain = [
        item(),
        link("AXGroup", None, None),
        link("AXWebArea", None, None),
    ];
    assert!(holds_popup(&chain));
}

#[test]
fn a_menu_item_below_a_menu_part_marks_no_popup() {
    for role in MENU_PARTS {
        assert!(!holds_popup(&[item(), link(role, None, None)]), "{role}");
    }
}

#[test]
fn a_landmark_or_hidden_ancestor_marks_no_popup() {
    let landmark = [
        item(),
        link("AXGroup", None, None),
        link("AXGroup", Some("AXLandmarkNavigation"), None),
    ];
    assert!(!holds_popup(&landmark));
    let hidden = [
        item(),
        link("AXGroup", None, None),
        link("AXGroup", None, Some(false)),
    ];
    assert!(!holds_popup(&hidden));
    assert!(!holds_popup(&[
        link("AXMenuItem", None, Some(false)),
        link("AXGroup", None, None)
    ]));
}

#[test]
fn an_item_with_no_parent_marks_no_popup() {
    assert!(!holds_popup(&[item()]));
}
