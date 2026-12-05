use super::{
    MAX_GROUP_DEPTH, StatusItemPlacement, has_new_surface_id, is_grouping_wrapper,
    is_status_item_role, panel_hosts_for_status_item, placement_with, unique_status_item,
};
use agent_desktop_core::{AdapterError, DeliverySemantics, ErrorCode};

const CLOCK: &str = "com.apple.menuextra.clock";
const OTHER: &str = "com.example.other";

#[derive(Clone, Debug)]
struct Tree(&'static str, Option<&'static str>, Vec<Tree>);

fn bar(children: Vec<Tree>) -> Tree {
    Tree("AXExtrasMenuBar", None, children)
}

fn leaf(role: &'static str, id: Option<&'static str>) -> Tree {
    Tree(role, id, Vec::new())
}

fn with(role: &'static str, id: Option<&'static str>, children: Vec<Tree>) -> Tree {
    Tree(role, id, children)
}

fn hosted(id: Option<&'static str>) -> Tree {
    with("AXGroup", None, vec![leaf("AXMenuItem", id)])
}

fn children_of(tree: &Tree) -> Result<Vec<Tree>, AdapterError> {
    Ok(tree.2.clone())
}

fn identifier_of(tree: &Tree) -> Result<Option<String>, AdapterError> {
    Ok(tree.1.map(str::to_string))
}

fn is_wrapper(tree: &Tree) -> Result<bool, AdapterError> {
    Ok(is_grouping_wrapper(Some(tree.0)))
}

fn blocked(_tree: &Tree) -> Result<Option<String>, AdapterError> {
    Err(AdapterError::new(ErrorCode::AppUnresponsive, "blocked"))
}

fn expired(_tree: &Tree) -> Result<Vec<Tree>, AdapterError> {
    Err(AdapterError::timeout("observation deadline passed"))
}

fn search(
    bars: &[Tree],
    wanted: &str,
) -> Result<Option<(Tree, StatusItemPlacement)>, AdapterError> {
    unique_status_item(bars, wanted, children_of, identifier_of, is_wrapper)
}

#[test]
fn a_legacy_direct_status_item_is_found_without_a_wrapper() {
    let bars = [bar(vec![leaf("AXMenuBarItem", Some(CLOCK))])];
    let (found, placement) = search(&bars, CLOCK).unwrap().expect("found");
    assert_eq!(found.1, Some(CLOCK));
    assert_eq!(placement, StatusItemPlacement::Direct);
}

#[test]
fn a_hosted_status_item_is_found_through_one_grouping_wrapper() {
    let bars = [bar(vec![hosted(Some(CLOCK))])];
    let (found, placement) = search(&bars, CLOCK).unwrap().expect("found");
    assert_eq!(found.1, Some(CLOCK));
    assert_eq!(placement, StatusItemPlacement::Grouped);
}

#[test]
fn a_wrapper_that_also_carries_the_identifier_is_not_the_clickable_item() {
    let item = leaf("AXMenuItem", Some(CLOCK));
    let wrapper = with("AXGroup", Some(CLOCK), vec![item]);
    let bars = [bar(vec![wrapper])];
    let (found, placement) = search(&bars, CLOCK).unwrap().expect("found");
    assert_eq!(found.0, "AXMenuItem");
    assert_eq!(placement, StatusItemPlacement::Grouped);
}

#[test]
fn a_wrapper_alone_is_not_a_status_item() {
    let bars = [bar(vec![with("AXGroup", Some(CLOCK), Vec::new())])];
    assert!(search(&bars, CLOCK).unwrap().is_none());
}

#[test]
fn a_menu_inside_a_direct_status_item_is_not_searched() {
    let submenu = with("AXMenu", None, vec![leaf("AXMenuItem", Some(OTHER))]);
    let bars = [bar(vec![with("AXMenuBarItem", Some(CLOCK), vec![submenu])])];
    assert!(search(&bars, OTHER).unwrap().is_none());
    assert_eq!(
        search(&bars, CLOCK).unwrap().expect("found").1,
        StatusItemPlacement::Direct
    );
}

#[test]
fn a_menu_inside_a_hosted_status_item_is_not_searched() {
    let submenu = with("AXMenu", None, vec![leaf("AXMenuItem", Some(OTHER))]);
    let clock = with("AXMenuItem", Some(CLOCK), vec![submenu]);
    let bars = [bar(vec![with("AXGroup", None, vec![clock])])];
    assert!(search(&bars, OTHER).unwrap().is_none());
    assert!(search(&bars, CLOCK).unwrap().is_some());
}

#[test]
fn an_unrecognized_wrapper_is_not_opened() {
    let splitter = with("AXSplitter", None, vec![leaf("AXMenuItem", Some(CLOCK))]);
    let bars = [bar(vec![splitter])];
    assert!(search(&bars, CLOCK).unwrap().is_none());
}

#[test]
fn two_status_items_in_one_bar_fail_closed() {
    let group = with("AXGroup", None, vec![leaf("AXMenuItem", Some(CLOCK))]);
    let bars = [bar(vec![leaf("AXMenuBarItem", Some(CLOCK)), group])];
    let error = search(&bars, CLOCK).unwrap_err();
    assert_eq!(error.code, ErrorCode::AmbiguousTarget);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    let details = error.details.expect("details");
    assert_eq!(details["kind"], "status_item_ambiguous");
    assert_eq!(details["candidate_count"], 2);
}

#[test]
fn a_match_in_the_primary_bar_wins_over_a_secondary_bar() {
    let primary = bar(vec![leaf("AXMenuBarItem", Some(CLOCK))]);
    let secondary = bar(vec![hosted(Some(CLOCK))]);
    let result = search(&[primary, secondary], CLOCK);
    let (found, placement) = result.unwrap().expect("found");
    assert_eq!(found.1, Some(CLOCK));
    assert_eq!(placement, StatusItemPlacement::Direct);
}

#[test]
fn an_unreadable_identifier_fails_closed() {
    let bars = [bar(vec![leaf("AXMenuBarItem", Some(CLOCK))])];
    let error = unique_status_item(&bars, CLOCK, children_of, blocked, is_wrapper).unwrap_err();
    assert_eq!(error.code, ErrorCode::AppUnresponsive);
}

#[test]
fn a_reader_that_runs_out_of_time_fails_closed() {
    let bars = [bar(vec![leaf("AXMenuBarItem", Some(CLOCK))])];
    let found = unique_status_item(&bars, CLOCK, expired, identifier_of, is_wrapper);
    assert_eq!(found.unwrap_err().code, ErrorCode::Timeout);
}

#[derive(Clone, Copy)]
struct Node {
    role: &'static str,
    parent: Option<usize>,
}

fn node(role: &'static str, parent: Option<usize>) -> Node {
    Node { role, parent }
}

fn placement(nodes: &[Node], index: usize, extras: usize) -> Option<StatusItemPlacement> {
    placement_with(
        &index,
        &extras,
        |current| nodes[*current].parent,
        |current| is_grouping_wrapper(Some(nodes[*current].role)),
        |left, right| left == right,
    )
}

#[test]
fn a_direct_status_item_is_placed_directly_under_the_extras_bar() {
    let nodes = [node("AXExtrasMenuBar", None), node("AXMenuItem", Some(0))];

    assert_eq!(placement(&nodes, 1, 0), Some(StatusItemPlacement::Direct));
}

#[test]
fn a_single_wrapped_status_item_is_placed_in_a_group() {
    let nodes = [
        node("AXExtrasMenuBar", None),
        node("AXGroup", Some(0)),
        node("AXMenuItem", Some(1)),
    ];

    assert_eq!(placement(&nodes, 2, 0), Some(StatusItemPlacement::Grouped));
}

#[test]
fn a_multi_wrapped_status_item_is_placed_in_a_group() {
    let nodes = [
        node("AXExtrasMenuBar", None),
        node("AXGroup", Some(0)),
        node("AXGenericElement", Some(1)),
        node("AXSplitGroup", Some(2)),
        node("AXMenuItem", Some(3)),
    ];

    assert_eq!(placement(&nodes, 4, 0), Some(StatusItemPlacement::Grouped));
}

#[test]
fn a_status_item_wrapped_deeper_than_the_limit_is_not_placed() {
    let mut nodes = vec![node("AXExtrasMenuBar", None)];
    for depth in 0..=MAX_GROUP_DEPTH {
        nodes.push(node("AXGroup", Some(depth)));
    }
    let item = nodes.len();
    nodes.push(node("AXMenuItem", Some(item - 1)));

    assert_eq!(placement(&nodes, item, 0), None);
}

#[test]
fn a_status_item_under_a_non_extras_parent_is_not_placed() {
    let nodes = [
        node("AXExtrasMenuBar", None),
        node("AXMenu", None),
        node("AXMenuItem", Some(1)),
    ];

    assert_eq!(placement(&nodes, 2, 0), None);
}

#[test]
fn only_menu_items_are_status_item_roles() {
    assert!(is_status_item_role(Some("AXMenuBarItem")));
    assert!(is_status_item_role(Some("AXMenuItem")));
    assert!(!is_status_item_role(Some("AXGroup")));
    assert!(!is_status_item_role(Some("AXMenu")));
    assert!(!is_status_item_role(None));
}

#[test]
fn the_clock_item_opens_only_notification_center() {
    assert_eq!(
        panel_hosts_for_status_item(None, Some(CLOCK)),
        &["com.apple.notificationcenterui"][..]
    );
    assert_eq!(
        panel_hosts_for_status_item(Some("com.example.app"), Some(CLOCK)),
        &["com.apple.notificationcenterui"][..]
    );
}

#[test]
fn other_extras_items_open_only_control_center() {
    assert_eq!(
        panel_hosts_for_status_item(Some("com.apple.MenuBarAgent"), Some(OTHER)),
        &["com.apple.controlcenter"][..]
    );
}

#[test]
fn third_party_items_open_only_their_own_process() {
    assert!(panel_hosts_for_status_item(Some("com.example.app"), Some(OTHER)).is_empty());
}

#[test]
fn a_new_surface_id_is_detected_for_first_and_replacement_ids() {
    let before = vec!["w-1".to_string()];

    assert!(has_new_surface_id(&[], &["w-1".to_string()]));
    assert!(has_new_surface_id(&before, &["w-2".to_string()]));
    assert!(!has_new_surface_id(&before, &before));
}
