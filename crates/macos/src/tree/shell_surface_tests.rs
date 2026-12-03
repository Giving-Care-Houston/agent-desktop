use super::{StatusItemPlacement, is_grouping_wrapper, unique_status_item};
use agent_desktop_core::{AdapterError, DeliverySemantics, ErrorCode};

const CLOCK: &str = "com.apple.menuextra.clock";
const SUBMENU: &str = "com.example.submenu";

#[derive(Clone, Debug)]
struct Node {
    role: &'static str,
    identifier: Option<&'static str>,
    children: Vec<Node>,
}

fn node(role: &'static str, id: Option<&'static str>, children: Vec<Node>) -> Node {
    Node {
        role,
        identifier: id,
        children,
    }
}

fn bar(children: Vec<Node>) -> Node {
    node("AXExtrasMenuBar", None, children)
}

fn item(id: Option<&'static str>) -> Node {
    node("AXMenuBarItem", id, Vec::new())
}

fn item_with(id: Option<&'static str>, children: Vec<Node>) -> Node {
    node("AXMenuBarItem", id, children)
}

fn hosted(id: Option<&'static str>) -> Node {
    node("AXMenuItem", id, Vec::new())
}

fn group(children: Vec<Node>) -> Node {
    node("AXGroup", None, children)
}

fn menu(children: Vec<Node>) -> Node {
    node("AXMenu", None, children)
}

fn children_of(node: &Node) -> Result<Vec<Node>, AdapterError> {
    Ok(node.children.clone())
}

fn identifier_of(node: &Node) -> Result<Option<String>, AdapterError> {
    Ok(node.identifier.map(str::to_string))
}

fn is_wrapper(node: &Node) -> Result<bool, AdapterError> {
    Ok(is_grouping_wrapper(Some(node.role)))
}

fn blocked(_node: &Node) -> Result<Option<String>, AdapterError> {
    Err(AdapterError::new(
        ErrorCode::AppUnresponsive,
        "status item read was blocked",
    ))
}

fn search(
    bars: &[Node],
    wanted: &str,
) -> Result<Option<(Node, StatusItemPlacement)>, AdapterError> {
    unique_status_item(bars, wanted, children_of, identifier_of, is_wrapper)
}

#[test]
fn a_legacy_direct_status_item_is_found_without_a_wrapper() {
    let bars = [bar(vec![item(Some(CLOCK))])];

    let (found, placement) = search(&bars, CLOCK).unwrap().expect("clock is present");

    assert_eq!(found.identifier, Some(CLOCK));
    assert_eq!(placement, StatusItemPlacement::Direct);
}

#[test]
fn a_hosted_status_item_is_found_through_one_grouping_wrapper() {
    let wrapper = group(vec![hosted(Some(CLOCK))]);
    let bars = [bar(vec![wrapper])];

    let (found, placement) = search(&bars, CLOCK).unwrap().expect("clock is present");

    assert_eq!(found.identifier, Some(CLOCK));
    assert_eq!(placement, StatusItemPlacement::Grouped);
}

#[test]
fn a_wrapper_that_also_carries_the_identifier_is_not_the_clickable_item() {
    let wrapper = node("AXGroup", Some(CLOCK), vec![hosted(Some(CLOCK))]);
    let bars = [bar(vec![wrapper])];

    let (found, placement) = search(&bars, CLOCK).unwrap().expect("clock is present");

    assert_eq!(found.role, "AXMenuItem");
    assert_eq!(placement, StatusItemPlacement::Grouped);
}

#[test]
fn a_wrapper_alone_is_not_a_status_item() {
    let wrapper = node("AXGroup", Some(CLOCK), Vec::new());
    let bars = [bar(vec![wrapper])];

    assert!(search(&bars, CLOCK).unwrap().is_none());
}

#[test]
fn a_menu_inside_a_direct_status_item_is_not_searched() {
    let submenu = menu(vec![hosted(Some(SUBMENU))]);
    let bars = [bar(vec![item_with(Some(CLOCK), vec![submenu])])];

    assert!(search(&bars, SUBMENU).unwrap().is_none());
    let (found, placement) = search(&bars, CLOCK).unwrap().expect("clock is present");
    assert_eq!(found.identifier, Some(CLOCK));
    assert_eq!(placement, StatusItemPlacement::Direct);
}

#[test]
fn a_menu_inside_a_hosted_status_item_is_not_searched() {
    let submenu = menu(vec![hosted(Some(SUBMENU))]);
    let wrapper = group(vec![item_with(Some(CLOCK), vec![submenu])]);
    let bars = [bar(vec![wrapper])];

    assert!(search(&bars, SUBMENU).unwrap().is_none());
    assert!(search(&bars, CLOCK).unwrap().is_some());
}

#[test]
fn an_unrecognized_wrapper_is_not_opened() {
    let splitter = node("AXSplitter", None, vec![hosted(Some(CLOCK))]);
    let bars = [bar(vec![splitter])];

    assert!(search(&bars, CLOCK).unwrap().is_none());
}

#[test]
fn two_status_items_with_the_same_identifier_fail_closed() {
    let hosted_clock = bar(vec![group(vec![hosted(Some(CLOCK))])]);
    let bars = [bar(vec![item(Some(CLOCK))]), hosted_clock];

    let error = search(&bars, CLOCK).unwrap_err();

    assert_eq!(error.code, ErrorCode::AmbiguousTarget);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    let details = error.details.expect("ambiguous details");
    assert_eq!(details["kind"], "status_item_ambiguous");
    assert_eq!(details["identifier"], CLOCK);
    assert_eq!(details["candidate_count"], 2);
}

#[test]
fn an_unreadable_identifier_fails_closed() {
    let bars = [bar(vec![item(Some(CLOCK))])];

    let error = unique_status_item(&bars, CLOCK, children_of, blocked, is_wrapper).unwrap_err();

    assert_eq!(error.code, ErrorCode::AppUnresponsive);
}

#[test]
fn a_reader_that_runs_out_of_time_fails_closed() {
    let bars = [bar(vec![item(Some(CLOCK))])];
    let timed_out = |_: &Node| -> Result<Vec<Node>, AdapterError> {
        Err(AdapterError::timeout("observation deadline passed"))
    };

    let found = unique_status_item(&bars, CLOCK, timed_out, identifier_of, is_wrapper);

    assert_eq!(found.unwrap_err().code, ErrorCode::Timeout);
}

#[test]
fn only_group_roles_count_as_a_wrapper() {
    for role in ["AXGroup", "AXGenericElement", "AXSplitGroup"] {
        assert!(is_grouping_wrapper(Some(role)), "{role}");
    }
    let rejected = ["AXMenu", "AXMenuItem", "AXMenuBar", "AXMenuBarItem"];
    for role in rejected {
        assert!(!is_grouping_wrapper(Some(role)), "{role}");
    }
    assert!(!is_grouping_wrapper(Some("AXButton")));
    assert!(!is_grouping_wrapper(None));
}
