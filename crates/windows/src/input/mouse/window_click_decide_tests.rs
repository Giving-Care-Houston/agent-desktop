use super::*;

const FRAME: Rect = Rect {
    x: 100.0,
    y: 50.0,
    width: 300.0,
    height: 200.0,
};

fn at(x: f64, y: f64) -> Point {
    Point { x, y }
}

#[test]
fn an_inside_point_maps_to_the_screen() {
    let screen = to_screen(&FRAME, &at(10.0, 20.0)).expect("inside");
    assert_eq!((screen.x, screen.y), (110.0, 70.0));
}

#[test]
fn a_point_outside_or_negative_has_no_screen_point() {
    for (x, y) in [
        (300.0, 10.0),
        (10.0, 200.0),
        (-1.0, 10.0),
        (10.0, -0.5),
        (5000.0, 5000.0),
    ] {
        assert!(to_screen(&FRAME, &at(x, y)).is_none(), "{x},{y}");
    }
}

#[test]
fn a_hit_of_another_process_is_refused() {
    assert_eq!(
        admit_hit(Some(9), Some(77), 4, 77),
        Err(Refusal::CoveredByOtherProcess { hit_pid: Some(9) })
    );
    assert_eq!(
        admit_hit(None, Some(77), 4, 77),
        Err(Refusal::CoveredByOtherProcess { hit_pid: None })
    );
}

#[test]
fn a_hit_in_another_top_level_window_is_refused() {
    assert_eq!(
        admit_hit(Some(4), Some(78), 4, 77),
        Err(Refusal::CoveredByOtherWindow)
    );
    assert_eq!(
        admit_hit(Some(4), None, 4, 77),
        Err(Refusal::CoveredByOtherWindow)
    );
}

#[test]
fn a_hit_of_the_target_process_and_window_is_admitted() {
    assert_eq!(admit_hit(Some(4), Some(77), 4, 77), Ok(()));
}

#[test]
fn a_refusal_is_an_unsent_action_failed() {
    let error = Refusal::CoveredByOtherWindow.into_error("w-77");
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(
        error.disposition,
        agent_desktop_core::DeliverySemantics::not_delivered()
    );
}

#[test]
fn the_pattern_order_is_invoke_then_toggle_then_selection() {
    let all = PatternSet {
        invoke: true,
        toggle: true,
        selection_item: true,
    };
    assert_eq!(choose_pattern(all), Some(Pattern::Invoke));
    let rest = PatternSet {
        invoke: false,
        ..all
    };
    assert_eq!(choose_pattern(rest), Some(Pattern::Toggle));
    let last = PatternSet {
        toggle: false,
        ..rest
    };
    assert_eq!(choose_pattern(last), Some(Pattern::SelectionItem));
    assert_eq!(choose_pattern(PatternSet::default()), None);
}

fn only(node: u8, pattern: Pattern) -> PatternSet {
    let mut set = PatternSet::default();
    if node == 0 {
        return set;
    }
    match pattern {
        Pattern::Invoke => set.invoke = true,
        Pattern::Toggle => set.toggle = true,
        Pattern::SelectionItem => set.selection_item = true,
    }
    set
}

#[test]
fn the_hit_is_acted_on_before_any_ancestor() {
    let found = find_actionable(
        3u8,
        ANCESTOR_DEPTH,
        |n| only(*n, Pattern::Toggle),
        |n| Some(n - 1),
    );
    assert_eq!(found, Some((3, Pattern::Toggle)));
}

#[test]
fn the_climb_stops_after_the_ancestor_depth() {
    let reached = find_actionable(
        9u8,
        ANCESTOR_DEPTH,
        |n| only(u8::from(*n <= 5), Pattern::Invoke),
        |n| Some(n - 1),
    );
    assert_eq!(reached, Some((5, Pattern::Invoke)));
    let missed = find_actionable(
        9u8,
        ANCESTOR_DEPTH,
        |n| only(u8::from(*n <= 4), Pattern::Invoke),
        |n| Some(n - 1),
    );
    assert_eq!(missed, None);
}

#[test]
fn a_missing_parent_ends_the_climb() {
    assert_eq!(
        find_actionable(1u8, 4, |_| PatternSet::default(), |_| None),
        None
    );
}
